package io.github.ghoshsrinjoy.sensation

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioPlaybackConfiguration
import android.media.AudioTrack
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import kotlin.math.PI
import kotlin.math.sin

/**
 * The voice of this phone, with the speed that somebody has chosen in its settings. Music gets quieter while it speaks.
 * [problem] gets a reason why nobody hears anything, or an empty text as soon as it works.
 */
class Speaker(private val context: Context, private val problem: (String) -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val storage = Storage(context)
    private val audio = context.getSystemService(AudioManager::class.java)
    private val kind = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_ASSISTANCE_NAVIGATION_GUIDANCE)
        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
        .build()
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK).setAudioAttributes(kind).build()

    /** Can it speak? */
    var ready = false
        private set
    private var waiting: Pair<String, () -> Unit>? = null
    private var after: () -> Unit = {}
    private var number = 0
    private var until = 0L
    private var asked = 0L
    private val voice = Voice(context, ::opened)

    /**
     * A screen reader has a volume of its own, so nobody may notice that the one for all other sounds is at zero. Then no
     * warning could be heard. Every loudspeaker and every pair of headphones has its own volume, too. Android calls this at
     * the beginning and whenever another one is connected. What somebody changes after that stays as it is, unless nobody
     * could hear the voice any more.
     */
    private val outputs = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(added: Array<AudioDeviceInfo>) {
            if (added.none { it.isSink }) return
            val third = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC) / 3 // nobody hears that next to a street
            if (audio.getStreamVolume(AudioManager.STREAM_MUSIC) <= third) runCatching { audio.setStreamVolume(AudioManager.STREAM_MUSIC, 2 * third, 0) }
        }
    }

    init {
        audio.registerAudioDeviceCallback(outputs, main)
    }

    /** Pages of the settings that can help against a [problem]. */
    fun repair() = voice.repair()

    /** Does it speak now? A voice that never says that it has ended counts as silent after a while. */
    val speaks: Boolean get() = until > SystemClock.elapsedRealtime()

    private fun opened(reason: Int?) {
        if (reason != null) return problem(context.getString(reason))
        voice.engine.setAudioAttributes(kind)
        voice.engine.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(id: String) = WalkService.note("voice begins after ${SystemClock.elapsedRealtime() - asked} ms")
            override fun onDone(id: String) {
                WalkService.note("voice ends after ${SystemClock.elapsedRealtime() - asked} ms")
                ended(id)
            }

            override fun onStop(id: String, interrupted: Boolean) = ended(id)
            override fun onError(id: String, code: Int) = failed(id)
            @Deprecated("Android calls the other one", ReplaceWith(""))
            override fun onError(id: String) = failed(id)
        })
        ready = true
        problem("")
        waiting?.let { say(it.first, it.second) }
    }

    private fun ended(id: String) {
        main.post {
            if (id != number.toString()) return@post // a newer sentence has begun
            until = 0
            audio.abandonAudioFocusRequest(focus)
            after()
        }
    }

    private fun failed(id: String) {
        main.post { problem(context.getString(R.string.voice_error)) }
        ended(id)
    }

    /** Speaks at once instead of what it said before. [then] follows at the end, but not if something else comes first. */
    fun say(text: String, then: () -> Unit = {}) {
        asked = SystemClock.elapsedRealtime()
        // On some phones the volume buttons still change the volume while the screen is off, down to nothing.
        if (audio.getStreamVolume(AudioManager.STREAM_MUSIC) < Keys.least(audio)) runCatching { audio.setStreamVolume(AudioManager.STREAM_MUSIC, Keys.least(audio), 0) }
        val long = Clips.play(storage, text, kind)
        if (long > 0) {
            WalkService.note("sound: $text ($long ms, begins after ${SystemClock.elapsedRealtime() - asked} ms)")
            waiting = null
            after = then
            voice.engine.stop()
            audio.requestAudioFocus(focus)
            until = asked + long
            val id = (++number).toString()
            main.postDelayed({ ended(id) }, long)
            return
        }
        if (!ready) {
            waiting = text to then
            return
        }
        waiting = null
        after = then
        WalkService.note("says: $text")
        audio.requestAudioFocus(focus)
        Clips.stop()
        until = SystemClock.elapsedRealtime() + 3000 + 120L * text.length
        if (voice.engine.speak(text, TextToSpeech.QUEUE_FLUSH, null, (++number).toString()) != TextToSpeech.SUCCESS) failed(number.toString()) else problem("")
    }

    /** A short sound that means: now it is your turn. */
    fun beep() = tone(9000)

    /**
     * A sound that nobody hears. Android gives the buttons to the app that has made the last sound, and a voice does not
     * count, because it belongs to another app.
     */
    fun silence() = tone(0)

    /** Does something else play than the voice of a walk? */
    fun hears(playing: List<AudioPlaybackConfiguration>) = playing.any { it.audioAttributes.usage != kind.usage }

    private fun tone(height: Int) {
        val wave = ShortArray(RATE / 8) { i ->
            val loud = minOf(i, RATE / 8 - i, 400) / 400.0
            (height * loud * sin(2 * PI * 880 * i / RATE)).toInt().toShort()
        }
        val track = AudioTrack.Builder().setAudioAttributes(kind).setTransferMode(AudioTrack.MODE_STATIC).setBufferSizeInBytes(2 * wave.size)
            .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(RATE).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
            .build()
        track.write(wave, 0, wave.size)
        track.play()
        main.postDelayed(track::release, 500)
    }

    fun stop() {
        waiting = null
        after = {}
        number++
        until = 0
        Clips.stop()
        voice.engine.stop()
        audio.abandonAudioFocusRequest(focus)
    }

    fun close() {
        audio.unregisterAudioDeviceCallback(outputs)
        stop()
        voice.close()
    }

    companion object {
        private const val RATE = 22050
    }
}

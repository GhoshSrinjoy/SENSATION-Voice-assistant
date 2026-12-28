package io.github.ghoshsrinjoy.sensation

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs

/**
 * Warnings as finished sounds. The voice of a phone speaks for all apps, one after the other, so a warning would have to wait
 * until a screen reader has read a long message. A sound of this app waits for nobody. It also works if the voice has crashed.
 */
object Clips {
    private val main = Handler(Looper.getMainLooper())
    private val wanted = LinkedHashSet<String>()
    private var maker: TextToSpeech? = null
    private var failures = 0
    private var playing: AudioTrack? = null

    private fun file(s: Storage, text: String) = File(s.folder, "voice/${s.voice}/${text.filter { it.isLetterOrDigit() || it == ' ' }.take(80)}.wav")

    /** Everything that a walk needs at once. */
    fun makeAll(context: Context) = make(context, Native.warnings().lines() + context.getString(R.string.died))

    /** Makes the sounds for these sentences with the voice of the phone, one after the other, if they are not there yet. */
    fun make(context: Context, sentences: List<String>) {
        val s = Storage(context.applicationContext)
        wanted += sentences
        if (maker != null || s.voice.isNotEmpty() && wanted.all { file(s, it).isFile } && s.voice == s.voiceNow) return
        failures = 0
        var voice: TextToSpeech? = null
        voice = TextToSpeech(context.applicationContext) { status ->
            main.post {
                val v = voice
                if (v == null || status != TextToSpeech.SUCCESS || !Speaker.english(v)) return@post end()
                s.voice = s.voiceNow // another voice or another speed needs other sounds
                File(s.folder, "voice").listFiles { f -> f.name != s.voice }?.forEach(File::deleteRecursively)
                next(s, v)
            }
        }
        maker = voice
        voice.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            private fun over(text: String, good: Boolean) {
                main.post {
                    val to = file(s, text)
                    if (!good || !File("$to.part").renameTo(to)) failures++
                    maker?.let { next(s, it) }
                }
            }

            override fun onStart(id: String) = Unit
            override fun onDone(id: String) = over(id, true)
            override fun onError(id: String, code: Int) = over(id, false)
            @Deprecated("Android calls the other one", ReplaceWith(""))
            override fun onError(id: String) = over(id, false)
        })
    }

    private fun next(s: Storage, voice: TextToSpeech) {
        val text = wanted.firstOrNull { !file(s, it).isFile }
        if (text == null || failures > 5) return end()
        wanted -= text
        val to = file(s, text)
        to.parentFile?.mkdirs()
        if (voice.synthesizeToFile(text, Bundle(), File("$to.part"), text) != TextToSpeech.SUCCESS) end()
    }

    private fun end() {
        wanted.clear()
        maker?.shutdown()
        maker = null
    }

    /** Plays the sound for this sentence and returns how many milliseconds it takes, or 0 if there is none. */
    fun play(s: Storage, text: String, kind: AudioAttributes): Long {
        val all = file(s, text).takeIf(File::isFile)?.readBytes() ?: return 0
        val from = String(all, 0, minOf(all.size, 200), Charsets.ISO_8859_1).indexOf("data") + 8
        val head = ByteBuffer.wrap(all).order(ByteOrder.LITTLE_ENDIAN)
        if (from < 44 || all.size < 8000 || head.getShort(22).toInt() != 1 || head.getShort(34).toInt() != 16) return 0
        val rate = head.getInt(24)
        val wave = ShortArray((all.size - from) / 2)
        head.position(from)
        head.asShortBuffer().get(wave)
        // Voices leave some silence at both ends, and a warning has no time for that.
        val begin = (wave.indexOfFirst { abs(it.toInt()) > QUIET } - rate / 200).coerceAtLeast(0)
        val count = wave.indexOfLast { abs(it.toInt()) > QUIET } + rate / 50 - begin
        if (count < rate / 5) return 0
        stop()
        val track = AudioTrack.Builder().setAudioAttributes(kind).setTransferMode(AudioTrack.MODE_STATIC).setBufferSizeInBytes(2 * count)
            .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(rate).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
            .build()
        track.write(wave, begin, minOf(count, wave.size - begin))
        track.play()
        playing = track
        return 1000L * count / rate
    }

    fun stop() {
        playing?.release()
        playing = null
    }

    private const val QUIET = 400
}

/** The voice of the phone with its speed, as a name for a folder. */
val Storage.voiceNow: String
    get() = listOf(Settings.Secure.TTS_DEFAULT_SYNTH, Settings.Secure.TTS_DEFAULT_RATE, Settings.Secure.TTS_DEFAULT_PITCH, "tts_default_locale")
        .joinToString("-") { runCatching { Settings.Secure.getString(resolver, it) }.getOrNull().orEmpty() }.hashCode().toUInt().toString()

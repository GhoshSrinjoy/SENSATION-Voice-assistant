package io.github.ghoshsrinjoy.sensation

import android.content.Context
import android.content.res.Resources
import android.media.AudioAttributes
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.view.KeyEvent

/** Something that the volume buttons can choose. */
class Item(val label: String, val go: () -> Unit)

/**
 * The two volume buttons are enough for everything, because nobody has to see them. The lower one goes to the next thing, the
 * upper one to the one before, and holding one of them chooses. The phone vibrates as soon as that was long enough, and the
 * choice counts when somebody lets go: a button that is still held would change the volume in the next window.
 *
 * On a page the first of the [items] is chosen already. During a walk ([forgets]) the first press names the first one, and
 * after a while it begins there again. [tell] speaks the name of a thing.
 */
class Keys(private val context: Context, private val forgets: Boolean, private val items: () -> List<Item>, private val tell: (Int, Item) -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private var at = start
    private var held = 0
    private var long = false
    private var deaf = 0L
    private val start get() = if (forgets) -1 else 0

    private val hold = Runnable {
        long = true
        context.vibrate(VibrationEffect.createOneShot(70, VibrationEffect.DEFAULT_AMPLITUDE))
        main.postDelayed(over, GIVES_UP) // something presses the button all the time, or Android has not said that it is over
    }
    private val over = Runnable { free() }
    private val forget = Runnable { at = start }

    /** A button goes down: 1 for the next thing, -1 for the one before. While it is held, Android may repeat this. */
    fun press(direction: Int) {
        val now = SystemClock.elapsedRealtime()
        main.removeCallbacks(forget) // what was named last counts until somebody lets go
        when {
            now < deaf -> deaf = now + PAUSE
            held == 0 -> {
                held = direction
                main.postDelayed(hold, HOLD)
            }
            held != direction -> { // both together belong to the phone: on many it starts the screen reader
                free()
                deaf = now + PAUSE
            }
        }
    }

    fun release() {
        val (direction, choose) = held to long
        free()
        if (direction == 0) return
        val all = items()
        if (all.isEmpty()) return
        if (choose) {
            all.getOrNull(at.coerceAtLeast(0))?.go?.invoke()
        } else {
            at = if (at < 0 && direction < 0) all.lastIndex else (at + direction).mod(all.size)
            context.vibrate(VibrationEffect.createOneShot(20, VibrationEffect.DEFAULT_AMPLITUDE))
            tell(at, all[at])
        }
    }

    /** The button does not count any more. */
    private fun free() {
        for (r in listOf(hold, over, forget)) main.removeCallbacks(r)
        if (forgets) main.postDelayed(forget, FORGET)
        held = 0
        long = false
    }

    /** Another page. */
    fun reset() {
        free()
        at = start
    }

    /** Returns false for every other button. */
    fun takes(event: KeyEvent): Boolean {
        val direction = when (event.keyCode) {
            KeyEvent.KEYCODE_VOLUME_DOWN -> 1
            KeyEvent.KEYCODE_VOLUME_UP -> -1
            else -> return false
        }
        when {
            event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0 -> press(direction)
            event.action == KeyEvent.ACTION_UP && event.isCanceled -> free() // for example a picture of the screen
            event.action == KeyEvent.ACTION_UP -> release()
        }
        return true
    }

    companion object {
        /** So many milliseconds are not a short press any more. */
        const val HOLD = 600L
        private const val GIVES_UP = 3000L
        private const val PAUSE = 700L
        private const val FORGET = 20_000L

        /**
         * Do the buttons reach this app while the screen is off? The first version of Android 12 never passes them on to an app
         * that has a volume of its own, and up to Android 15 the maker of the phone decides that.
         */
        val always: Boolean by lazy {
            val all = Resources.getSystem()
            when (Build.VERSION.SDK_INT) {
                31 -> false
                in 32..35 -> all.getIdentifier("config_volumeAdjustmentForRemoteGroupSessions", "bool", "android").let { it == 0 || all.getBoolean(it) }
                else -> true
            }
        }

        /** During a phone call the buttons belong to the call: 1 makes it louder and -1 quieter. False if nobody is calling. */
        fun calls(context: Context, direction: Int): Boolean {
            val audio = context.getSystemService(AudioManager::class.java)
            if (audio.mode != AudioManager.MODE_IN_CALL && audio.mode != AudioManager.MODE_IN_COMMUNICATION) return false
            if (direction != 0) runCatching { audio.adjustStreamVolume(AudioManager.STREAM_VOICE_CALL, direction, 0) }
            return true
        }

        /** The volume of the voice, because the buttons for it do something else now. [tell] speaks what has happened. */
        fun volume(context: Context, tell: (String) -> Unit): List<Item> {
            fun item(name: Int, end: Int, louder: Boolean) = Item(context.getString(name)) { tell(context.getString(if (change(context, louder)) name else end)) }
            return listOf(item(R.string.quieter, R.string.quietest, false), item(R.string.louder, R.string.loudest, true))
        }

        /**
         * Never makes the voice silent: then nobody could hear a warning or find the way back. Returns false if it was at the
         * end already.
         */
        fun change(context: Context, louder: Boolean): Boolean {
            val audio = context.getSystemService(AudioManager::class.java)
            val (before, most) = audio.getStreamVolume(AudioManager.STREAM_MUSIC) to audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
            val step = (most / 8).coerceAtLeast(1)
            val new = (if (louder) before + step else before - step).coerceIn(least(audio), most)
            runCatching { audio.setStreamVolume(AudioManager.STREAM_MUSIC, new, 0) }
            return audio.getStreamVolume(AudioManager.STREAM_MUSIC) != before
        }

        /** Quieter than this nobody hears the voice. */
        fun least(audio: AudioManager) = (audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC) / 5).coerceAtLeast(1)
    }
}

/** Feels the same in every state of the phone, also if it makes no sounds. */
@Suppress("DEPRECATION") // the new one needs a newer version of Android
fun Context.vibrate(effect: VibrationEffect) {
    val vibrator = getSystemService(Vibrator::class.java) ?: return
    if (Build.VERSION.SDK_INT >= 33) {
        vibrator.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_ACCESSIBILITY))
    } else {
        vibrator.vibrate(effect, AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ASSISTANCE_ACCESSIBILITY).build())
    }
}

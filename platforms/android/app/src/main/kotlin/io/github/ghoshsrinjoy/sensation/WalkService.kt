package io.github.ghoshsrinjoy.sensation

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.location.Location
import android.media.AudioManager
import android.media.AudioPlaybackConfiguration
import android.media.VolumeProvider
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.os.VibrationEffect
import android.util.Log
import android.view.KeyEvent
import android.view.accessibility.AccessibilityManager
import androidx.camera.core.ImageProxy
import androidx.lifecycle.LifecycleService
import java.io.File
import java.util.TimeZone
import java.util.concurrent.Executors
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.math.asin
import kotlin.math.atan2
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.roundToInt

/** Something that the engine wants to show: a warning, news of the map, an answer or a problem. */
class Event(val kind: Int, val level: Int, val pattern: LongArray, val text: String) {
    companion object {
        fun read(line: String): Event {
            val (kind, level, _, pattern, _, text) = line.split('\u001f', limit = 6)
            return Event(kind.toInt(), level.toInt(), pattern.split(' ').filter(String::isNotEmpty).map(String::toLong).toLongArray(), text)
        }

        private operator fun <T> List<T>.component6() = this[5]
    }
}

/**
 * One walk. It goes on while the screen is off and the phone hangs around somebody's neck. The engine decides what is said.
 * This passes on what the camera, the satellites, the compass and the microphone give, and lets the voice speak.
 */
class WalkService : LifecycleService() {
    private val main = Handler(Looper.getMainLooper())
    private var models = newThread()
    private val storage by lazy { Storage(this) }
    private val ear by lazy { Ear(this) }
    private var walk = 0L
    private var speaker: Speaker? = null
    private var camera: Eye? = null
    private var place: Place? = null
    private var compass: Compass? = null
    private var level: Level? = null
    private var awake: PowerManager.WakeLock? = null
    private var button: MediaSession? = null
    private var fix: Location? = null
    private var places = 0

    /** A warning has interrupted somebody who asked something. It listens again after that, but not forever. */
    private var interrupted = false
    private var attempts = 0

    /** What somebody wants with a button, and whether the voice names a thing that the volume buttons can choose. */
    private var wish: (() -> Unit)? = null
    private var names = false
    private var sure = 0L

    /** How often the volume buttons have come here while the screen was off. */
    private var blindly = 0

    /** Does another app play something? */
    private var music = false

    /** What the voice of the walk has said last, and the last warning. */
    private var spoken = ""
    private var warning = ""
    private var half = 0L
    private var full = 0L

    @Volatile private var open = false
    @Volatile private var busy = false
    @Volatile private var broken = ""
    @Volatile private var looked = 0L
    private var failures = 0
    private var pictures = 0
    @Volatile private var shape = ""

    /** What the pictures have felt as up on average: to their right, down and ahead. */
    @Volatile private var hangs = listOf(0f, 0f, 0f)

    val listens: Boolean get() = ear.listens

    /** The volume buttons, see [adjust]. While this app is open, it passes them on. */
    val keys by lazy { Keys(this, true, ::things) { _, thing -> name(thing.label) } }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        super.onStartCommand(intent, flags, startId)
        when {
            intent == null -> died()
            intent.action == STOP -> end()
            intent.action == ASK -> listen()
            walk == 0L -> begin()
        }
        return START_STICKY
    }

    /**
     * Android starts this again if the app has crashed or was thrown out of the memory during a walk. The camera may not
     * start in the background, but somebody has to know that no warnings come any more.
     */
    private fun died() {
        vibrate(VibrationEffect.createWaveform(longArrayOf(0, 600, 200, 600), -1))
        speaker = Speaker(this) {}.also { it.say(getString(R.string.died)) { stopSelf() } }
        main.postDelayed(::stopSelf, 20_000)
    }

    private fun begin() {
        val sees = storage.sees && granted(this, Manifest.permission.CAMERA)
        val finds = Place.allowed(this)
        if (!show(sees, finds)) return stopSelf()
        now = this
        walk = Native.open(sees, storage.calm, storage.noSteps)
        speaker = Speaker(this) { if (walk != 0L) Native.voice(walk, it) }
        speaker?.beep()
        for (line in storage.places.lines()) {
            val (lat, lon, name) = line.split(' ', limit = 3).takeIf { it.size == 3 } ?: continue
            Native.place(walk, name, lat.toDouble(), lon.toDouble())
        }
        places = Native.changes(walk)
        awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "sensation:walk").apply { acquire(12 * 3600 * 1000L) }
        openMap()
        if (sees) {
            level = Level(this).also(Level::start)
            camera = newCamera()
        }
        if (finds) {
            compass = Compass(this) { if (walk != 0L) Native.facing(walk, it) }.also(Compass::start)
            place = Place(this) { fix = it; compass?.at(it) }.also { p ->
                val now = SystemClock.elapsedRealtime()
                p.last()?.let { Native.wasAt(walk, it.latitude, it.longitude, it.accuracy, now - it.elapsedRealtimeNanos / 1_000_000, now) }
                p.start()
            }
        }
        button = MediaSession(this, "sensation").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onMediaButtonEvent(intent: Intent): Boolean {
                    @Suppress("DEPRECATION") // the new one needs a newer version of Android
                    val key = intent.getParcelableExtra<KeyEvent>(Intent.EXTRA_KEY_EVENT)
                    if (key?.action == KeyEvent.ACTION_DOWN && key.repeatCount == 0) listen()
                    return true
                }
            })
            if (storage.keys) setPlaybackToRemote(object : VolumeProvider(VOLUME_CONTROL_RELATIVE, 100, 50) {
                override fun onAdjustVolume(direction: Int) = adjust(direction)
            })
            isActive = true
        }
        takeButtons()
        getSystemService(AudioManager::class.java).registerAudioPlaybackCallback(others, main)
        main.post(tick)
        changed()
    }

    /** Opens the map that somebody has chosen. */
    fun openMap() {
        val (number, file) = walk to storage.map.takeIf(String::isNotEmpty)?.let { File(storage.maps, it) }
        thread(name = "map") {
            try {
                Native.map(number, file?.takeIf(File::isFile)?.path.orEmpty())
            } catch (e: RuntimeException) {
                Log.w(TAG, "map: ${e.message}")
            }
        }
    }

    // ---- the camera, on a thread of its own ----

    private fun openEyes() {
        try {
            if (pictures < SURE) {
                if (storage.opening.exists()) storage.careful()
                storage.opening.writeText("")
            }
            val name = storage.of("names")
            val detector = storage.detectors.firstOrNull { it.name == name }
            val file = detector?.let { File(storage.folder, it.file.to).path }.orEmpty()
            Native.runtime()
            Native.eyes(walk, storage.plan, file, detector?.labels ?: "coco", storage.distances.path, camera?.view ?: Eye.USUAL, storage.height)
            broken = ""
            looked = SystemClock.elapsedRealtime()
            open = true
        } catch (e: Exception) { // also if there is no room for a file any more
            fails(e)
        }
    }

    private fun see(picture: ImageProxy, captured: Long) {
        if (!open || SystemClock.elapsedRealtime() - looked < 1000 / PICTURES) return
        val plane = picture.planes[0]
        shape = "${picture.width} x ${picture.height}"
        val thread = models
        busy = true
        val problem = try {
            looked = SystemClock.elapsedRealtime()
            val felt = camera?.takeIf { Eye.known == null }?.let { level?.at(captured, it.rotation) } // a film does not feel the phone
            val (right, down, ahead) = felt ?: FloatArray(3)
            val part = max(0.005f, 1f / (pictures + 1))
            hangs = floatArrayOf(right, down, ahead).mapIndexed { i, v -> hangs[i] + part * (v - hangs[i]) }
            Native.look(walk, plane.buffer, picture.width, picture.height, plane.rowStride, camera?.view ?: Eye.USUAL, right, down, ahead, captured, looked)
            null
        } catch (e: RuntimeException) {
            e
        }
        if (thread !== models) return // it came back much too late, and another thread does the work now
        busy = false
        if (problem != null) return fails(problem)
        failures = 0
        if (++pictures == SURE) storage.opening.delete()
    }

    /**
     * The driver of a chip does not answer any more, so its thread is lost. The models are opened again on a new one, and
     * without that chip, also the next time.
     */
    private fun stuck() {
        if (!storage.careful()) return // the processor alone is only slow, and another thread would make that worse
        Log.w(TAG, "camera: a driver does not answer")
        open = false
        busy = false
        broken = getString(R.string.starts_again)
        storage.opening.delete() // so that nothing else is left out
        camera?.stop()
        models = newThread()
        camera = newCamera()
    }

    private fun newThread() = Executors.newSingleThreadExecutor { Thread(it, "camera") }

    private fun newCamera(): Eye {
        val thread = models
        return Eye(this, this, thread, ::see).also { it.start { thread.execute(::openEyes) } }
    }

    /** Somebody hears that the camera has stopped, and it is started again, first soon and then less and less often. */
    private fun fails(e: Exception) {
        Log.w(TAG, "camera: ${e.message}")
        open = false
        broken = getString(R.string.starts_again)
        storage.opening.delete() // that was a mistake and not a crash
        main.postDelayed({ if (walk != 0L) models.execute(::openEyes) }, 2000L shl failures.coerceAtMost(5))
        failures++
    }

    // ---- ten times in every second ----

    private val tick: Runnable = object : Runnable {
        override fun run() {
            if (walk == 0L) return
            val now = SystemClock.elapsedRealtime()
            val speaks = speaker?.speaks == true
            names = names && speaks
            Native.tick(walk, speaks, ear.listens || names || wish != null, now)
            if (now >= half) {
                half = now + 500
                sometimes(now)
            }
            pass()
            wish?.takeUnless { speaker?.speaks == true && spoken == warning }?.let { does ->
                wish = null
                speaker?.stop()
                does()
            }
            if (interrupted && speaker?.speaks != true) hear()
            main.removeCallbacks(this)
            main.postDelayed(this, 100)
        }
    }

    /** Positions and the state of the camera, twice in every second. */
    private fun sometimes(now: Long) {
        place?.let { p ->
            val l = fix
            fix = null
            Native.received(walk, l != null, l?.latitude ?: 0.0, l?.longitude ?: 0.0, l?.accuracy ?: 0f, (l?.elapsedRealtimeNanos ?: 0) / 1e9, if (l == null) p.problem else "", now)
        }
        if (now >= full) {
            full = now + 30_000
            remember()
            val battery = getSystemService(BatteryManager::class.java)
            val percent = battery.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
            if (percent in 0..100) Native.battery(walk, percent, battery.isCharging, now)
        }
        val c = camera ?: return
        if (busy && now - looked > STUCK) stuck()
        if (broken.isNotEmpty()) {
            Native.stopped(walk, true, broken, now)
        } else if (open && !busy) {
            Native.watch(walk, now)
            if (now - looked > 500) Native.blind(walk, c.problem, now)
        }
    }

    /** Keeps what this walk has shown: how high somebody carries the phone, and what helps to find out why something is wrong. */
    private fun remember() {
        val c = camera ?: return
        val s = numbers().split(' ').takeIf { it.size == 7 && it[0] != "0" } ?: return
        s[6].toFloat().takeIf { it > 0 }?.let { storage.height = it }
        storage.numbers = """
            ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE}, SENSATION ${packageManager.getPackageInfo(packageName, 0).versionName}
            ${c.about}, picture $shape
            the camera is ${s[6]} m above the ground${hanging()}
            ${s[0]} pictures, ${s[2]} ms from a picture to its sentence, ${s[3]} ms in 95 of 100
            the volume buttons ${if (Keys.always) "work" else "may not work"} while the screen is off, and were pressed $blindly times then
            ${storage.plan.lines().filterNot { it.startsWith("words=") }.joinToString(" ")}
        """.trimIndent().trim()
    }

    /** Whether the phone looks at the ground, and how much it leans, as somebody sees it who wears it. */
    private fun hanging(): String {
        val (right, down, ahead) = hangs
        val far = hypot(hypot(right, down), ahead)
        if (far < 1) return ""
        val (tilt, lean) = listOf(asin(-ahead / far), atan2(right, -down)).map { Math.toDegrees(it.toDouble()).roundToInt() }
        return ", looks ${abs(tilt)} degrees ${if (tilt < 0) "up" else "down"} and leans ${abs(lean)} degrees to the ${if (lean < 0) "right" else "left"}"
    }

    /** Lets the voice, the screen and the vibration carry out what the engine wants. */
    private fun pass() {
        for (order in generateSequence { Native.order(walk) }) {
            if (ear.listens) { // only a warning comes now, and it matters more
                ear.stop()
                interrupted = attempts++ < 2
            }
            names = false
            if (order == "stop") speaker?.stop() else speaker?.say(order.substring(4).also { spoken = it }) { main.post(tick) }
        }
        for (e in generateSequence { Native.event(walk) }.map(Event::read)) {
            if (e.kind == 0 && e.level == 3) warning = e.text
            if (e.pattern.isNotEmpty()) vibrate(VibrationEffect.createWaveform(longArrayOf(0) + e.pattern, -1))
            if (e.level > 0 && e.text.isNotEmpty()) last = e.text
            note("${e.kind} ${e.level} ${e.text}")
            if (e.kind == 0 && e.level == 3) Clips.make(this, listOf(e.text)) // the next time it is a sound too
            changed()
        }
        val changes = Native.changes(walk)
        if (changes != places) {
            places = changes
            runCatching { storage.places = Native.places(walk) }.onFailure { Log.w(TAG, "places: ${it.message}") }
        }
    }

    // ---- questions ----

    /** Listens for one question, or stops listening. */
    fun listen() {
        if (walk == 0L) return
        attempts = 0
        if (ear.listens) {
            ear.stop()
            changed()
        } else {
            soon(::hear)
        }
    }

    /** Does something that somebody wants now. Only a warning is spoken to its end before that. */
    private fun soon(what: () -> Unit) {
        interrupted = false
        ear.stop()
        wish = what
        tick.run()
    }

    // ---- the volume buttons ----

    /** The sounds of everything else on this phone. */
    private val others = object : AudioManager.AudioPlaybackCallback() {
        override fun onPlaybackConfigChanged(playing: List<AudioPlaybackConfiguration>) {
            val before = music
            music = speaker?.hears(playing) == true
            if (!before && !music) return
            main.removeCallbacks(take)
            main.postDelayed(take, 500)
        }
    }
    private val take = Runnable(::takeButtons)

    /**
     * Android gives the buttons to the last app that has begun to play something, and while the screen is off, to the phone
     * itself after it has rung. Then nobody could ask anything any more. So the walk pretends to begin to play again.
     */
    private fun takeButtons() {
        for (state in listOf(PlaybackState.STATE_PAUSED, PlaybackState.STATE_PLAYING)) {
            button?.setPlaybackState(PlaybackState.Builder().setActions(PlaybackState.ACTION_PLAY_PAUSE).setState(state, 0, 1f).build())
        }
        if (!music) speaker?.silence()
    }

    /**
     * While the screen is off or another app is open, the volume buttons come here: 1 for the upper one, -1 for the lower
     * one, and 0 when somebody lets go. A screen reader keeps the buttons for itself and only says which volume it wants.
     */
    private fun adjust(direction: Int) {
        val on = getSystemService(PowerManager::class.java).isInteractive
        val reads = on && getSystemService(AccessibilityManager::class.java).isTouchExplorationEnabled
        if (!on && direction != 0) blindly++
        when {
            Keys.calls(this, direction) -> keys.reset()
            reads && direction != 0 -> Keys.change(this, direction > 0)
            direction == 0 -> keys.release()
            else -> keys.press(-direction)
        }
    }

    /** What the volume buttons can choose. Holding one at once is a question, as with the button of the headphones. */
    private fun things(): List<Item> {
        if (walk == 0L) return emptyList()
        fun question(text: Int) = Item(getString(text)) { soon { ask(getString(text)) } }
        val end = Item(getString(R.string.end)) {
            if (SystemClock.elapsedRealtime() < sure) return@Item end()
            sure = SystemClock.elapsedRealtime() + 10_000 // nobody shall lose the warnings by mistake
            name(getString(R.string.end_sure))
        }
        return listOf(Item(getString(R.string.ask)) { listen() }) +
            (if (camera == null) listOf() else listOf(question(R.string.ask_look))) +
            (if (place == null) listOf() else listOf(question(R.string.ask_where), question(R.string.ask_next), question(R.string.ask_around))) +
            question(R.string.say_again) + end + Keys.volume(this, ::name)
    }

    private fun name(text: String) = soon {
        names = true
        speaker?.say(text) { main.post(tick) }
    }

    private fun hear() {
        interrupted = false
        speaker?.stop()
        if (ear.ready) {
            speaker?.beep()
            vibrate(VibrationEffect.createOneShot(60, VibrationEffect.DEFAULT_AMPLITUDE))
        }
        note("listens")
        ear.listen(::unheard) { words -> if (words.isEmpty()) unheard(getString(R.string.ear_nothing)) else ask(words.first()) }
        changed()
    }

    /** Why there is no question, although somebody wanted to ask one. */
    private fun unheard(why: String) {
        Native.unheard(walk, why, SystemClock.elapsedRealtime())
        pass()
        changed()
    }

    fun ask(text: String) {
        if (walk == 0L) return
        val clock = System.currentTimeMillis()
        Native.ask(walk, text, (clock + TimeZone.getDefault().getOffset(clock)) / 1000, SystemClock.elapsedRealtime())
        pass()
        changed()
    }

    /** Pictures, does it warn now, usual milliseconds from a picture to its sentence, the most in 95 of 100, position, route. */
    fun numbers(): String = if (walk == 0L) "" else Native.state(walk, SystemClock.elapsedRealtime())

    /** How it is going, in a few words for the screen. */
    fun state(): String {
        if (walk == 0L) return ""
        val s = numbers().split(' ')
        val eye = when {
            camera == null -> R.string.camera_off
            !open -> R.string.camera_starts
            storage.onlyNames -> R.string.camera_names
            else -> if (s[1] == "1") R.string.camera_warns else R.string.camera_blind
        }
        return getString(R.string.state, getString(eye), getString(if (place == null) R.string.place_off else if (s[4] == "1") R.string.place_known else R.string.place_searched))
    }

    // ---- the notification, without which Android would end the walk ----

    private fun show(sees: Boolean, finds: Boolean): Boolean {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel("walk", getString(R.string.walk), NotificationManager.IMPORTANCE_LOW))
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val to = { action: String, code: Int -> PendingIntent.getService(this, code, Intent(this, WalkService::class.java).setAction(action), flags) }
        val icon = { id: Int -> Icon.createWithResource(this, id) }
        val note = Notification.Builder(this, "walk")
            .setSmallIcon(R.drawable.ic_note)
            .setContentTitle(getString(R.string.walking))
            .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), flags))
            .addAction(Notification.Action.Builder(icon(R.drawable.ic_note), getString(R.string.ask), to(ASK, 1)).build())
            .addAction(Notification.Action.Builder(icon(R.drawable.ic_note), getString(R.string.stop), to(STOP, 2)).build())
            .setOngoing(true)
            .setVisibility(Notification.VISIBILITY_PUBLIC) // the buttons have to work while the phone is locked
            .build()
        var type = 0
        if (Build.VERSION.SDK_INT >= 30) {
            if (sees) type = type or ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
            if (ear.allowed) type = type or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
        }
        if (finds && Build.VERSION.SDK_INT >= 29) type = type or ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION
        return try {
            if (Build.VERSION.SDK_INT >= 29) startForeground(1, note, type) else startForeground(1, note)
            true
        } catch (e: RuntimeException) {
            Log.w(TAG, "start: ${e.message}")
            false
        }
    }

    // ---- the end ----

    /** Ends the walk and says so, because silence could mean everything. */
    fun end() {
        if (walk == 0L) return stopSelf()
        close()
        if (speaker?.ready != true) return stopSelf()
        speaker?.say(getString(R.string.over)) { stopSelf() }
        main.postDelayed(::stopSelf, 5000)
    }

    private fun close() {
        main.removeCallbacksAndMessages(null)
        remember()
        keys.reset()
        ear.stop()
        camera?.stop()
        place?.stop()
        compass?.stop()
        level?.stop()
        getSystemService(AudioManager::class.java).unregisterAudioPlaybackCallback(others)
        button?.release()
        button = null
        if (awake?.isHeld == true) awake?.release()
        models.shutdown()
        if (walk != 0L) {
            Native.close(walk)
            storage.opening.delete()
        }
        walk = 0
    }

    override fun onDestroy() {
        close()
        speaker?.close()
        now = null
        last = ""
        changed()
        super.onDestroy()
    }

    companion object {
        const val TAG = "sensation"
        const val STOP = "stop"
        const val ASK = "ask"

        /** Pictures in a second at most. More would only cost battery. */
        private const val PICTURES = 12

        /** No picture needs so many milliseconds. */
        private const val STUCK = 10_000

        /** After so many of them the models do not crash any more. */
        private const val SURE = 50

        /** The walk that is going on. */
        var now: WalkService? = null
            private set

        /** The last sentence. */
        var last = ""
            private set

        /** Gets a call whenever something has changed. */
        var watcher: (() -> Unit)? = null

        private fun changed() {
            watcher?.invoke()
        }

        /** Writes something down, but only for tests: adb shell setprop log.tag.sensation DEBUG */
        fun note(text: String) {
            if (Log.isLoggable(TAG, Log.DEBUG)) Log.d(TAG, text)
        }

        fun granted(context: Context, permission: String) = context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
    }
}

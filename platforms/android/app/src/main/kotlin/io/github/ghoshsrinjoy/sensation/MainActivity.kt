package io.github.ghoshsrinjoy.sensation

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.ActivityManager
import android.content.Intent
import android.content.pm.PackageManager
import android.location.Location
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityManager
import kotlin.concurrent.thread

/**
 * The first start and the walk. Every page is spoken, and every button can be said, as soon as the microphone is allowed. If a
 * screen reader runs, it does the speaking, and this app stays quiet until the walk begins.
 */
class MainActivity : Activity() {
    private enum class Step { WELCOME, MICROPHONE, PHONE, CAMERA, PLACE, NOTE, MAP, LOADING, CARRY, HOME }

    private val storage by lazy { Storage(this) }
    private val ear by lazy { Ear(this) }
    private val main = Handler(Looper.getMainLooper())
    private var speaker: Speaker? = null
    private var place: Place? = null
    private var page: Page? = null
    private var step = Step.WELCOME

    /** What the back button does. Nothing means that it goes to the step before, or that it leaves the app. */
    private var back: (() -> Unit)? = null

    /** Why this phone does not speak, and whether it does not listen. */
    private var mute = ""
    private var silent = 0
    private var deaf = false
    private var renew = false
    private var told = 0

    /** When Android was asked for a permission, and what comes after its answer. */
    private var asked = 0L
    private var then: () -> Unit = ::next

    private val reader: Boolean
        get() = getSystemService(AccessibilityManager::class.java).isTouchExplorationEnabled

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        step = Step.entries[storage.step.coerceIn(Step.entries.indices)]
        if (Build.VERSION.SDK_INT >= 33) onBackInvokedDispatcher.registerOnBackInvokedCallback(0) { goBack() }
    }

    override fun onStart() {
        super.onStart()
        Setup.watcher = { if (step == Step.LOADING) loading() }
        Setup.quiet = { step == Step.LOADING && speaker?.speaks != true }
        WalkService.watcher = ::walked
        if (step > Step.PHONE) goOn()
        show(step)
        main.post(refresh)
    }

    override fun onStop() {
        Setup.watcher = null
        Setup.quiet = { false } // nobody sees the app now, and then the phone may slow it down
        WalkService.watcher = null
        main.removeCallbacksAndMessages(null)
        page = null
        ear.stop()
        place?.stop()
        speaker?.close()
        speaker = null
        super.onStop()
    }

    @SuppressLint("GestureBackNavigation") // newer versions of Android call the one from onCreate
    @Deprecated("Only old versions of Android call it")
    override fun onBackPressed() = goBack()

    // ---- from page to page ----

    /** Is there nothing to do and nothing to decide any more? */
    private fun done(s: Step) = when (s) {
        Step.MICROPHONE -> ear.allowed
        Step.CAMERA -> !storage.camera || granted(Manifest.permission.CAMERA)
        Step.PLACE -> Place.allowed(this)
        Step.NOTE -> Build.VERSION.SDK_INT < 33 || granted(Manifest.permission.POST_NOTIFICATIONS)
        Step.MAP -> storage.map.isNotEmpty() || storage.wish != null || !Place.allowed(this)
        Step.CARRY -> storage.ready || !storage.sees
        else -> false
    }

    private fun next() = show(Step.entries.drop(step.ordinal + 1).firstOrNull { !done(it) } ?: Step.HOME)

    private fun goBack() {
        val before = Step.entries.take(step.ordinal).lastOrNull { !done(it) && it != Step.LOADING }
        when {
            back != null -> back?.invoke()
            step == Step.HOME || before == null -> finish()
            else -> show(before)
        }
    }

    private fun show(to: Step) {
        step = to
        back = null
        storage.step = to.ordinal
        // Loading would stop with the screen, and nobody has to touch it while the questions are answered by voice.
        if (to == Step.HOME) window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) else window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        when (to) {
            Step.WELCOME -> page(R.string.welcome, getString(R.string.welcome_text), go())
            Step.MICROPHONE -> microphone()
            Step.PHONE -> phone()
            Step.CAMERA -> permission(R.string.camera, getString(R.string.camera_text), Manifest.permission.CAMERA) {
                storage.camera = granted(Manifest.permission.CAMERA)
                next()
            }
            Step.PLACE -> position(R.string.place_text)
            Step.NOTE -> permission(R.string.note, getString(R.string.note_text), Manifest.permission.POST_NOTIFICATIONS)
            Step.MAP -> map()
            Step.LOADING -> loading()
            Step.CARRY -> page(R.string.carry, getString(R.string.carry_text), go())
            Step.HOME -> {
                storage.ready = true
                if (storage.sees) Clips.makeAll(this) // somebody may have chosen another voice
                home()
            }
        }
    }

    private fun go() = Choice(getString(R.string.next), getString(R.string.next_words), Choice.Color.MAIN) { next() }

    private fun page(title: Int, text: String, vararg choices: Choice) = page(getString(title), text, choices.toList())

    /** Shows a page and speaks it. Then it listens, if somebody has allowed that. */
    private fun page(title: String, text: String, choices: List<Choice>, quiet: Boolean = false, document: String? = null) {
        val p = Page(this, title, text, choices, document)
        page = p
        place?.stop()
        setContentView(p)
        p.problem(mute, ::voices)
        if (!reader) p.body.setOnClickListener { speak(p) }
        if (!quiet) speak(p)
    }

    private fun speak(p: Page) {
        ear.stop()
        val ask = when {
            p.choices.isEmpty() -> ""
            ear.ready && !deaf -> getString(R.string.say_or_touch, names(p))
            else -> getString(R.string.touch, p.choices.last().label) + p.choices.dropLast(1).reversed().joinToString("") { getString(R.string.touch_above, it.label) }
        }
        say("${p.heading.text}. ${p.body.text} $ask") { answer(p, 1) }
    }

    private fun names(p: Page) = p.choices.asReversed().joinToString(getString(R.string.or)) { it.label }

    /** A screen reader speaks by itself, and during a walk only the walk speaks. */
    private fun say(text: String, then: () -> Unit = {}) {
        if (reader || WalkService.now != null) return
        val s = speaker ?: Speaker(this) { why -> mute = why; page?.problem(why, ::voices) }.also { speaker = it }
        s.say(text.replace(Regex("https://\\S+"), "a link"), then)
    }

    private fun voices() = open(*speaker?.repair().orEmpty().toTypedArray())

    /** Opens the first of these pages that this phone has. */
    private fun open(vararg pages: Intent) {
        listOf(*pages, Intent(Settings.ACTION_SETTINGS)).firstOrNull { runCatching { startActivity(it) }.isSuccess }
    }

    /** Listens for the name of a button. */
    private fun answer(p: Page, more: Int) {
        if (p.choices.isEmpty() || !ear.ready || deaf || page !== p) return
        speaker?.beep()
        ear.listen({ why -> deaf = true; say(why) }) { said ->
            val choice = said.firstNotNullOfOrNull { s -> p.choices.maxBy { it.fits(s) }.takeIf { it.fits(s) > 0 } }
            when {
                page !== p -> Unit
                choice != null -> choice.go()
                said.any { Choice.longest(getString(R.string.repeat_words), it) > 0 } -> speak(p)
                said.isEmpty() -> say(getString(R.string.heard_nothing, p.choices.last().label)) // it does not listen forever
                more > 0 -> say(getString(R.string.not_understood, names(p))) { answer(p, more - 1) }
            }
        }
    }

    // ---- the first start ----

    private fun microphone() = ear.check { where ->
        if (step != Step.MICROPHONE) return@check
        val text = when (where) {
            Ear.Where.HERE -> R.string.microphone_here
            Ear.Where.LOADS -> R.string.microphone_loads
            Ear.Where.NETWORK -> R.string.microphone_network
            Ear.Where.NOWHERE -> return@check page(R.string.microphone, getString(R.string.ear_missing), go())
        }
        permission(R.string.microphone, "${getString(R.string.microphone_text)} ${getString(text)}", Manifest.permission.RECORD_AUDIO)
    }

    private fun phone() {
        val memory = ActivityManager.MemoryInfo().also(getSystemService(ActivityManager::class.java)::getMemoryInfo).totalMem / 1e9
        val cores = Runtime.getRuntime().availableProcessors()
        val good = packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA) && memory > 2.7 && cores >= 4
        val metered = getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered
        val load = Setup.megabytes(storage)
        val text = getString(if (good) R.string.phone_good else R.string.phone_small, cores, memory) +
            (if (load > 0) getString(R.string.phone_loads, load) else getString(R.string.phone_measures)) +
            if (load > 0 && metered) getString(R.string.metered) else ""
        fun choice(label: Int, words: Int, camera: Boolean) = Choice(getString(label), getString(words), if (camera == good) Choice.Color.MAIN else Choice.Color.PLAIN) {
            storage.camera = camera
            if (camera && renew) {
                storage.plan = ""
                storage.log.delete()
            }
            renew = false
            goOn()
            next()
        }
        val both = listOf(choice(R.string.only_map, R.string.only_map_words, false), choice(R.string.camera_and_map, R.string.camera_and_map_words, true))
        page(getString(R.string.phone), text, if (good) both else both.reversed())
    }

    /** Loads what is still missing. */
    private fun goOn() {
        if (storage.camera && storage.plan.isEmpty() || storage.wish != null) Setup.start(this)
    }

    private fun granted(permission: String) = WalkService.granted(this, permission)

    private fun permission(title: Int, text: String, vararg names: String, then: () -> Unit = ::next) {
        this.then = then
        page(title, text,
            Choice(getString(R.string.without), getString(R.string.without_words)) { then() },
            Choice(getString(R.string.allow), getString(R.string.allow_words), Choice.Color.MAIN) {
                speaker?.stop()
                asked = System.currentTimeMillis()
                requestPermissions(names, 1)
            },
        )
    }

    private fun position(text: Int, then: () -> Unit = ::next) =
        permission(R.string.place, getString(text), Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION, then = then)

    override fun onRequestPermissionsResult(code: Int, names: Array<String>, results: IntArray) {
        if (names.isEmpty()) return // another question came first, and this one is asked again
        val given = results.firstOrNull() == PackageManager.PERMISSION_GRANTED
        // Android asks only twice. After that it says no at once, and only its settings can change that.
        if (!given && System.currentTimeMillis() - asked < 400 && !shouldShowRequestPermissionRationale(names[0])) {
            open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
        } else if (!given && granted(Manifest.permission.ACCESS_COARSE_LOCATION) && names[0] == Manifest.permission.ACCESS_FINE_LOCATION) {
            position(R.string.place_rough, then)
        } else {
            then()
        }
    }

    /** Looks for the map of the place where the phone is now. */
    private fun map() {
        if (!Place.allowed(this)) return position(R.string.place_text) { if (Place.allowed(this)) map() else show(Step.HOME) }
        val later = Choice(getString(R.string.no_map), getString(R.string.no_map_words)) { if (storage.ready) show(Step.HOME) else next() }
        val again = Choice(getString(R.string.retry), getString(R.string.retry_words)) { map() }
        val here = Place(this, rough = true, found = ::region)
        if (here.problem.isNotEmpty()) {
            return page(R.string.map, here.problem, later, again, Choice(getString(R.string.open_settings), getString(R.string.settings_words), Choice.Color.MAIN) { open(Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS)) })
        }
        page(R.string.map, getString(R.string.map_search), later)
        val p = page
        p?.progress(-1)
        place = here
        here.last()?.let(::region) ?: here.start()
        main.postDelayed({ if (page === p && place === here) map() }, 60_000) // says again what it waits for
    }

    /** Finds the map for this position and asks whether to load it. */
    private fun region(l: Location) {
        place?.stop()
        place = null
        val p = page
        val later = Choice(getString(R.string.no_map), getString(R.string.no_map_words)) { if (storage.ready) show(Step.HOME) else next() }
        thread(name = "region") {
            val found = runCatching { Maps(storage).find(l.latitude, l.longitude) }
            main.post {
                if (page !== p || p == null) return@post
                found.fold({ r ->
                    page(R.string.map, getString(R.string.map_found, r.name, r.bytes / 1_000_000, Maps.KM.toInt()), later,
                        Choice(getString(R.string.map_load), getString(R.string.map_load_words), Choice.Color.MAIN) {
                            storage.wish = Wish(r, l.latitude, l.longitude)
                            Setup.start(this)
                            show(Step.LOADING)
                        })
                }, { e -> page(R.string.map, getString(R.string.map_failed, Download.words(e)), later, Choice(getString(R.string.retry), getString(R.string.retry_words), Choice.Color.MAIN) { map() }) })
            }
        }
    }

    /** Shows how far the loading is, and what came out. */
    private fun loading() {
        val s = Setup.state
        if (!Setup.works) {
            val retry = Choice(getString(R.string.retry), getString(R.string.retry_words), Choice.Color.MAIN) { goOn(); show(Step.LOADING) }
            val words = storage.of("words")
            return when {
                s?.problem == true && storage.camera && words.isEmpty() ->
                    page(R.string.loading, s.text, Choice(getString(R.string.without_camera), getString(R.string.without_words)) { storage.camera = false; goOn(); show(Step.LOADING) }, retry)
                s?.problem == true && storage.wish != null ->
                    page(R.string.loading, s.text, Choice(getString(R.string.no_map), getString(R.string.no_map_words)) { storage.wish = null; show(Step.LOADING) }, retry)
                storage.camera && words.isEmpty() || storage.wish != null -> goOn()
                else -> page(R.string.done, if (storage.camera) words else getString(R.string.done_map), go())
            }
        }
        if (s == null || s.problem) return // it begins
        val text = if (s.percent < 0) s.text else getString(R.string.percent, s.text, s.percent)
        val p = page
        // Somebody who listens gets a sentence now and then, and not for every percent.
        val mark = s.text.hashCode() + s.percent.coerceAtLeast(0) / 25
        val whole = getString(R.string.loading_text) + "\n\n" + text
        if (p == null || p.heading.text != getString(R.string.loading) || p.choices.isNotEmpty()) {
            page(R.string.loading, whole)
            page?.body?.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE // a screen reader reads what is new
        } else if (mark != told) {
            say(text)
            p.body.text = text
        } else if (!reader) {
            p.body.text = whole
        }
        told = mark
        page?.progress(s.percent)
    }

    // ---- the walk ----

    /** Something has changed during the walk, or it is over. */
    private fun walked() {
        if (step != Step.HOME || back != null) return
        val over = WalkService.now == null
        home(quiet = !over || page?.heading?.text != getString(R.string.walking))
    }

    private val refresh: Runnable = object : Runnable {
        override fun run() {
            if (WalkService.now != null) walked() else if (mute.isNotEmpty() && speaker?.ready == false && ++silent % 3 == 0) {
                // Somebody may just have loaded a voice, and would not see that the page could be read now.
                mute = ""
                speaker?.close()
                speaker = null
                page?.let(::speak)
            }
            main.postDelayed(this, 1000)
        }
    }

    private fun home(quiet: Boolean = false) {
        val walk = WalkService.now
        val sees = storage.sees && granted(Manifest.permission.CAMERA)
        val more = Choice(getString(R.string.settings), getString(R.string.settings_words)) { settings() }
        if (walk == null) {
            if (!sees && !Place.allowed(this)) return page(R.string.home_nothing, getString(R.string.home_nothing_text), more, Choice(getString(R.string.again), getString(R.string.again_words), Choice.Color.MAIN) { again() })
            val text = listOfNotNull(
                getString(R.string.home_text),
                if (!sees) getString(R.string.home_no_camera) else if (storage.onlyNames) getString(R.string.camera_names) else null,
                if (storage.map.isEmpty()) getString(R.string.home_no_map) else null,
            ).joinToString("\n\n")
            if (quiet && page?.body?.text?.toString() == text) return
            return page(getString(R.string.home), text, listOf(more, Choice(getString(R.string.start), getString(R.string.start_words), Choice.Color.MAIN) {
                ear.stop()
                speaker?.close() // from now on the walk speaks
                speaker = null
                startForegroundService(Intent(this, WalkService::class.java))
            }), quiet)
        }
        val stop = Choice(getString(R.string.stop), "", Choice.Color.STOP) { walk.end() }
        val ask = Choice(getString(if (walk.listens) R.string.listening else R.string.ask), "", Choice.Color.MAIN) { walk.listen() }
        // A screen reader would read every change of this text, while the walk itself speaks.
        val text = if (reader) getString(R.string.walking_text) else listOf(WalkService.last, walk.state()).filter(String::isNotEmpty).joinToString("\n\n")
        val old = page
        // A new page would take the place in the screen reader away, so only the words change.
        if (old != null && old.heading.text == getString(R.string.walking)) {
            if (old.body.text.toString() != text) old.body.text = text
            old.name(1, ask.label)
        } else {
            page(getString(R.string.walking), text, listOf(stop, ask), quiet = true)
        }
    }

    private fun again() {
        renew = true // the phone is measured again, if somebody still wants the camera
        storage.ready = false
        show(Step.WELCOME)
    }

    private fun settings() {
        back = { show(Step.HOME) }
        fun switch(name: Int, on: Boolean, set: (Boolean) -> Unit) = Choice(getString(if (on) R.string.on else R.string.off, getString(name)), "") { set(!on); settings() }
        page(R.string.settings, getString(R.string.settings_text),
            Choice(getString(R.string.about), "") { about() },
            Choice(getString(R.string.again), getString(R.string.again_words)) { again() },
            switch(R.string.no_steps, storage.noSteps) { storage.noSteps = it },
            switch(R.string.calm, storage.calm) { storage.calm = it },
            Choice(getString(R.string.new_map), getString(R.string.new_map_words)) { map() },
            Choice(getString(R.string.back), getString(R.string.back_words), Choice.Color.MAIN) { show(Step.HOME) },
        )
    }

    private fun about() {
        back = ::settings
        val version = packageManager.getPackageInfo(packageName, 0).versionName
        page(R.string.about, getString(R.string.about_text, version),
            Choice(getString(R.string.licenses), getString(R.string.licenses_words)) { licenses() },
            Choice(getString(R.string.back), getString(R.string.back_words), Choice.Color.MAIN) { settings() },
        )
    }

    private fun licenses() {
        back = ::about
        val done = Choice(getString(R.string.back), getString(R.string.back_words), Choice.Color.MAIN) { about() }
        page(getString(R.string.licenses), getString(R.string.licenses_text), listOf(done), document = "licenses.html")
    }
}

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
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityManager
import kotlin.concurrent.thread
import kotlin.reflect.KMutableProperty0

/**
 * The first start and the walk. Every page is spoken. Its buttons can be chosen with the volume buttons, or by saying them as
 * soon as the microphone is allowed. If a screen reader runs, it does the speaking, and this app stays quiet until the walk
 * begins.
 */
class MainActivity : Activity() {
    private enum class Step { WELCOME, MICROPHONE, PHONE, CAMERA, PLACE, NOTE, MAP, LOADING, CARRY, HOME }

    private val storage by lazy { Storage(this) }
    private val ear by lazy { Ear(this) }
    private val keys by lazy { Keys(this, false, ::things, ::chosen) }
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

    /** The page that shows how far the loading is, and whether somebody does not want to wait for it now. */
    private var progress: Page? = null
    private var later = false

    /** When Android was asked for a permission, and what comes after its answer. */
    private var asked = 0L
    private var then: () -> Unit = ::next

    private val reader: Boolean
        get() = getSystemService(AccessibilityManager::class.java).isTouchExplorationEnabled

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        step = Step.entries[storage.step.coerceIn(Step.entries.indices)]
        storage.clean()
        if (Build.VERSION.SDK_INT >= 33) onBackInvokedDispatcher.registerOnBackInvokedCallback(0) { goBack() }
    }

    override fun onStart() {
        super.onStart()
        Setup.watcher = { if (step == Step.LOADING) loading() else if (step == Step.HOME && !Setup.works) walked() }
        Setup.quiet = { step == Step.LOADING && speaker?.speaks != true && !ear.listens }
        WalkService.watcher = ::walked
        if (step > Step.PHONE) goOn()
        when {
            step == Step.HOME && storage.outdated && !later && WalkService.now == null -> show(Step.LOADING)
            step in listOf(Step.MICROPHONE, Step.CAMERA, Step.PLACE, Step.NOTE) && done(step) -> next() // allowed in the settings of the phone
            else -> show(step)
        }
        main.post(refresh)
    }

    override fun onStop() {
        Setup.watcher = null
        Setup.quiet = { false } // nobody sees the app now, and then the phone may slow it down
        if (WalkService.now == null) later = false // the next time there may be some minutes for it
        WalkService.watcher = null
        main.removeCallbacksAndMessages(null)
        keys.reset()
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

    // ---- the volume buttons ----

    /** They choose, because nobody has to see them. A screen reader has its own ways and keeps them for itself. */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val volume = when (event.keyCode) { KeyEvent.KEYCODE_VOLUME_UP -> 1; KeyEvent.KEYCODE_VOLUME_DOWN -> -1; else -> 0 }
        if (reader || !storage.keys || volume == 0) return super.dispatchKeyEvent(event)
        val all = WalkService.now?.keys ?: keys
        if (Keys.calls(this, if (event.action == KeyEvent.ACTION_DOWN) volume else 0)) return true.also { all.reset() }
        stayOn()
        return all.takes(event)
    }

    /** What they can choose on this page, the most important thing first. */
    private fun things(): List<Item> {
        val p = page ?: return emptyList()
        return p.choices.asReversed().map { Item(it.label, it.go) } + Item(getString(R.string.say_again)) { speak(p) } + Keys.volume(this) { say(it) }
    }

    private fun chosen(at: Int, thing: Item) {
        ear.stop()
        page?.run { mark(choices.lastIndex - at) }
        say(thing.label)
    }

    /**
     * Keeps the screen on while somebody may still want to choose something. As soon as it goes off, this app is not open any
     * more, and nobody could find out without seeing it. When everything is ready, some minutes are enough. During a walk it
     * may go off, because nobody shall touch a button by mistake.
     */
    private fun stayOn() {
        if (WalkService.now != null) return sleep.run()
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        main.removeCallbacks(sleep)
        if (step == Step.HOME) main.postDelayed(sleep, 180_000)
    }

    private val sleep = Runnable { window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) }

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
        stayOn() // loading would stop with the screen, too
        when (to) {
            Step.WELCOME -> page(R.string.welcome, getString(R.string.welcome_text) + if (storage.keys && !reader) "\n\n" + getString(R.string.welcome_keys) else "", go())
            Step.MICROPHONE -> microphone()
            Step.PHONE -> phone()
            Step.CAMERA -> permission(R.string.camera, getString(R.string.camera_text), Manifest.permission.CAMERA) {
                storage.camera = granted(Manifest.permission.CAMERA)
                next()
            }
            Step.PLACE -> position()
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
        keys.reset()
        place?.stop()
        setContentView(p)
        p.problem(mute, ::voices)
        if (!reader) p.body.setOnClickListener { speak(p) }
        if (!quiet) speak(p)
    }

    private fun speak(p: Page, before: String = "") {
        ear.stop()
        keys.reset() // the last words promise what holding a button does now
        p.mark(-1)
        say(before + words(p)) { answer(p, 1) }
    }

    private fun words(p: Page): String {
        val all = p.choices.asReversed().map(Choice::label)
        val listens = ear.ready && !deaf
        val ask = when {
            all.isEmpty() -> ""
            storage.keys -> getString(R.string.hold, all[0]) + when (all.size) {
                1 -> ""
                2 -> getString(R.string.press, all[1])
                else -> getString(R.string.press_more, all.size - 1)
            } + if (listens) getString(R.string.or_say) else ""
            listens -> getString(R.string.say_or_touch, names(p))
            else -> getString(R.string.touch, all[0]) + all.drop(1).joinToString("") { getString(R.string.touch_above, it) }
        }
        return "${p.heading.text}. ${p.body.text} $ask"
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
                said.isEmpty() -> say(getString(if (storage.keys) R.string.heard_nothing_keys else R.string.heard_nothing, p.choices.last().label)) // it does not listen forever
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
                storage.height = Storage.USUAL_HEIGHT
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
                ear.stop()
                speaker?.stop()
                asked = System.currentTimeMillis()
                requestPermissions(names, 1)
                // Somebody who sees has answered by then. The question belongs to the phone, so this app cannot read it aloud.
                main.postDelayed({ if (asked > 0) say(getString(R.string.phone_asks)) }, 4000)
            },
        )
    }

    /** Since version 12, Android also asks how exact the position shall be. */
    private val wherefore get() = getString(R.string.place_text) + if (Build.VERSION.SDK_INT >= 31) " " + getString(R.string.place_precise) else ""

    private fun position(text: String = wherefore, then: () -> Unit = ::next) =
        permission(R.string.place, text, Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION, then = then)

    override fun onRequestPermissionsResult(code: Int, names: Array<String>, results: IntArray) {
        val given = results.firstOrNull() == PackageManager.PERMISSION_GRANTED
        val seconds = (System.currentTimeMillis() - asked) / 1000f
        asked = 0
        if (names.isEmpty()) return // another question came first, and this one is asked again
        // Android asks only twice. After that it says no at once, and only its settings can change that.
        if (!given && seconds < 0.4f && !shouldShowRequestPermissionRationale(names[0])) {
            page(getString(R.string.forbidden), getString(R.string.forbidden_text), listOf(
                Choice(getString(R.string.without), getString(R.string.without_words)) { then() },
                Choice(getString(R.string.open_settings), getString(R.string.settings_words), Choice.Color.MAIN) {
                    open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
                },
            ))
        } else if (!given && granted(Manifest.permission.ACCESS_COARSE_LOCATION) && names[0] == Manifest.permission.ACCESS_FINE_LOCATION) {
            position(getString(R.string.place_rough), then)
        } else {
            then()
        }
    }

    /** Looks for the map of the place where the phone is now. */
    private fun map() {
        if (!Place.allowed(this)) return position { if (Place.allowed(this)) map() else show(Step.HOME) }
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
        val whole = getString(if (storage.outdated) R.string.loading_new else R.string.loading_text) + "\n\n" + text
        if (p == null || p !== progress) {
            // After an update everything else works already.
            val not = Choice(getString(R.string.not_now), getString(R.string.not_now_words)) { later = true; show(Step.HOME) }
            page(getString(R.string.loading), whole, listOf(not).filter { storage.outdated })
            progress = page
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
        if (over) stayOn()
        home(quiet = !over || page?.heading?.text != getString(R.string.walking))
    }

    private val refresh: Runnable = object : Runnable {
        override fun run() {
            if (WalkService.now != null) walked() else if (mute.isNotEmpty() && speaker?.ready == false && ++silent % 3 == 0) {
                // Somebody may just have loaded a voice, and would not see that the page could be read now.
                mute = ""
                speaker?.close()
                speaker = null
                page?.let { p -> say(words(p)) { answer(p, 1) } }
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
                getString(when {
                    !storage.keys || reader && !Keys.always -> R.string.home_text
                    reader -> R.string.home_text_reader
                    else -> if (Keys.always) R.string.home_text_keys else R.string.home_text_keys_on
                }),
                if (storage.outdated) getString(R.string.home_later) else if (!sees) getString(R.string.home_no_camera) else if (storage.onlyNames) getString(R.string.camera_names) else null,
                if (storage.map.isEmpty()) getString(R.string.home_no_map) else if (!storage.districts) getString(R.string.home_old_map) else null,
            ).joinToString("\n\n")
            if (quiet && page?.body?.text?.toString() == text) return
            return page(getString(R.string.home), text, listOf(more, Choice(getString(R.string.start), getString(R.string.start_words), Choice.Color.MAIN) {
                ear.stop()
                speaker?.close() // from now on the walk speaks
                speaker = null
                main.removeCallbacks(sleep)
                sleep.run()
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
        fun switch(name: Int, words: Int, on: KMutableProperty0<Boolean>): Choice {
            fun label() = getString(if (on.get()) R.string.on else R.string.off, getString(name))
            lateinit var c: Choice
            c = Choice(label(), getString(words)) {
                ear.stop() // otherwise it could hear the new name and choose it again
                on.set(!on.get())
                c.label = label()
                page?.renew(c)
                // Without the volume buttons somebody has to hear how it goes on.
                if (name == R.string.keys) page?.let { speak(it, c.label + ". ") } else say(c.label)
            }
            return c
        }
        page(R.string.settings, getString(R.string.settings_text),
            Choice(getString(R.string.about), getString(R.string.about_words)) { about() },
            Choice(getString(R.string.again), getString(R.string.again_words)) { again() },
            switch(R.string.keys, R.string.keys_words, storage::keys),
            switch(R.string.no_steps, R.string.no_steps_words, storage::noSteps),
            switch(R.string.calm, R.string.calm_words, storage::calm),
            Choice(getString(R.string.new_map), getString(R.string.new_map_words)) { map() },
            Choice(getString(R.string.back), getString(R.string.back_words), Choice.Color.MAIN) { show(Step.HOME) },
        )
    }

    private fun about() {
        back = ::settings
        val version = packageManager.getPackageInfo(packageName, 0).versionName
        page(R.string.about, getString(R.string.about_text, version),
            Choice(getString(R.string.licenses), getString(R.string.licenses_words)) { licenses() },
            Choice(getString(R.string.numbers), getString(R.string.numbers_words)) { numbers() },
            Choice(getString(R.string.back), getString(R.string.back_words), Choice.Color.MAIN) { settings() },
        )
    }

    private fun numbers() {
        back = ::about
        val text = storage.numbers
        val send = Choice(getString(R.string.numbers_send), getString(R.string.numbers_send_words)) {
            say(getString(R.string.numbers_sends))
            open(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text), null))
        }
        val done = Choice(getString(R.string.back), getString(R.string.back_words), Choice.Color.MAIN) { about() }
        page(getString(R.string.numbers), getString(R.string.numbers_text, text.ifEmpty { getString(R.string.numbers_none) }), listOfNotNull(send.takeIf { text.isNotEmpty() }, done))
    }

    private fun licenses() {
        back = ::about
        val done = Choice(getString(R.string.back), getString(R.string.back_words), Choice.Color.MAIN) { about() }
        page(getString(R.string.licenses), getString(R.string.licenses_text), listOf(done), document = "licenses.html")
    }
}

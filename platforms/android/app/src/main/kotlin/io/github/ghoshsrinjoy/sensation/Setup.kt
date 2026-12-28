package io.github.ghoshsrinjoy.sensation

import android.content.Context
import android.os.Handler
import android.os.Looper
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Loads the models, measures the phone and makes the map, while somebody answers the questions of the first start. Every
 * part that is done stays done, so it goes on where it has stopped, also after the app was closed.
 */
object Setup {
    /** What happens now. [percent] is below zero if nobody can say how long it takes. */
    class State(val text: String, val percent: Int, val problem: Boolean = false)

    @Volatile var state: State? = null
        private set

    /** Gets a call on the main thread whenever [state] has changed. */
    var watcher: (() -> Unit)? = null

    /** Is it quiet now? A voice that speaks at the same time makes the phone look slower than it is. */
    @Volatile var quiet: () -> Boolean = { true }
    private val main = Handler(Looper.getMainLooper())

    @Volatile var works = false
        private set

    /** Does what is left to do: the models if the camera is wanted, and then the map that is written down in [Storage.wish]. */
    @Synchronized
    fun start(context: Context) {
        if (works) return
        works = true
        val app = context.applicationContext
        thread(name = "setup") {
            try {
                val s = Storage(app)
                if (s.camera && s.plan.isEmpty()) models(app, s)
                if (s.sees) main.post { Clips.makeAll(app) }
                while (true) map(app, s, next(s) ?: break)
                tell(null)
            } catch (e: Exception) {
                works = false // what did not work stays written down, for another attempt
                tell(State(Download.words(e).ifEmpty { app.getString(R.string.failed) }, -1, problem = true))
            }
        }
    }

    /** The next map. A wish that comes while nothing is left to do starts a new thread. */
    @Synchronized
    private fun next(s: Storage): Wish? = s.wish.also { if (it == null) works = false }

    /** How many megabytes have to be loaded for the camera? */
    fun megabytes(s: Storage): Long = needed(s).filterNot(s::there).sumOf { it.size } / 1_000_000

    /** The first model for names is the best one. A smaller one follows only if this phone is too slow for it. */
    private fun needed(s: Storage) = listOf(s.detectors.first().file)

    private fun models(app: Context, s: Storage) {
        load(app, s, needed(s))
        s.distances // so that the trial does not count the time for writing it
        while (true) {
            tell(State(app.getString(R.string.measuring), -1))
            Thread.sleep(500) // so that somebody hears that first
            while (s.camera && !quiet()) Thread.sleep(200)
            if (!s.camera) return
            val done = CountDownLatch(1)
            var plan: String? = null
            var problem: String? = null
            val trial = Trial(app) { p, e -> plan = p; problem = e; done.countDown() }
            main.post(trial::start)
            while (!done.await(200, TimeUnit.MILLISECONDS)) {
                if (s.camera) continue
                main.post(trial::cancel) // somebody does not want the camera after all
                return
            }
            val found = plan ?: throw IllegalStateException(problem)
            if (!found.startsWith("load ")) {
                s.plan = found
                return
            }
            load(app, s, s.detectors.filter { it.name == found.substring(5) }.map { it.file })
        }
    }

    private fun load(app: Context, s: Storage, files: List<Remote>) {
        val all = files.sumOf { it.size }
        var before = 0L
        for (f in files) {
            Download.fetch(f, File(s.folder, f.to)) { done -> loading(app, app.getString(R.string.loading_models), if (done < 0) done else before + done, all) }
            before += f.size
        }
    }

    private fun map(app: Context, s: Storage, w: Wish) {
        val text = app.getString(R.string.loading_map, w.region.name)
        Maps(s).load(w.region, w.lat, w.lon, { loading(app, text, it, w.region.bytes) }) { tell(State(app.getString(R.string.making_map), -1)) }
        if (s.wish?.region?.url == w.region.url) s.wish = null
        main.post { WalkService.now?.openMap() }
    }

    private fun loading(app: Context, text: String, done: Long, all: Long) {
        if (done < 0) return tell(State(app.getString(R.string.waits), -1))
        val percent = if (all > 0) (100 * done / all).toInt() else -1
        if (state?.text != text || state?.percent != percent) tell(State(text, percent))
    }

    private fun tell(new: State?) {
        state = new
        main.post { watcher?.invoke() }
    }
}

package io.github.ghoshsrinjoy.sensation

import android.content.Context
import android.content.Intent
import android.system.Os
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** What has to work on every phone, without the models, a camera, a network and anybody who answers. */
@RunWith(AndroidJUnit4::class)
class StartTest {
    private val tests = InstrumentationRegistry.getInstrumentation()
    private val context = tests.targetContext

    @Test
    fun theEngineAnswers() {
        val walk = Native.open(false, false, false)
        Native.battery(walk, 64, false, 1000)
        for ((question, answer) in listOf(
            "What time is it?" to "It is 09:05.",
            "Wie voll ist der Akku?" to "The battery has 64 percent left.",
            "Can I cross the street now?" to "I cannot tell",
            "Set an alarm for seven" to "I cannot do that on a walk.",
            "Where am I?" to "I have no map. You can load one in the settings of this app.",
        )) {
            Native.ask(walk, question, 9 * 3600 + 5 * 60, 1000)
            val said = generateSequence { Native.event(walk) }.map(Event::read).map { it.text }.toList()
            assertTrue("$question $said", said.single().startsWith(answer))
        }
        Native.close(walk)
        assertThrows(RuntimeException::class.java) { Native.ask(walk, "What time is it?", 0, 0) }
        assertTrue("Careful, person ahead!" in Native.warnings().lines())
    }

    @Test
    fun theModelsAreKnown() {
        Native.runtime()
        val s = Storage(context)
        assertEquals(listOf("small", "nano"), s.detectors.map { it.name })
        assertTrue(s.detectors.all { it.file.url.startsWith("https://") && it.file.sha256.length == 64 })
        // The trial opens the runtime. Without its files it says which one it needs first.
        val log = File(context.cacheDir, "trial.log").apply { delete() }
        assertEquals("load small", Native.plan(s.crossing(), "/nowhere", "small\tobjects365\t/nowhere\t512", log.path, 0.1f))
    }

    /** Version 2.1 has loaded 99 megabytes for another model, and what it has measured says nothing about the one of today. */
    @Test
    fun newModels() {
        val s = Storage(context)
        val (plan, ready, camera) = Triple(s.plan, s.ready, s.camera)
        s.camera = true
        val old = File(s.folder, "models/distance/old.pth").apply { parentFile!!.mkdirs() }.apply { writeText("numbers") }
        s.distances.delete()
        assertTrue(s.distances.length() > 1_000_000 && !old.exists())
        s.plan = "names=\nways=\ndistances=cpu:50.0\nthreads=4"
        s.ready = true
        assertTrue(s.sees && !s.outdated)
        context.getSharedPreferences("sensation", Context.MODE_PRIVATE).edit().putInt("models", 1).commit()
        assertTrue(!s.sees && s.outdated)
        s.plan = plan
        s.ready = ready
        s.camera = camera
    }

    /** The lower button goes on, the upper one goes back, and holding one of them chooses. */
    @Test
    fun theVolumeButtonsChoose() {
        val done = mutableListOf<String>()
        lateinit var keys: Keys
        fun press(direction: Int, milliseconds: Long) {
            tests.runOnMainSync { keys.press(direction) }
            Thread.sleep(milliseconds)
            tests.runOnMainSync { keys.release() }
        }
        tests.runOnMainSync { keys = Keys(context, true, { listOf("a", "b", "c").map { Item(it) { done += "took $it" } } }) { _, item -> done += item.label } }
        press(1, Keys.HOLD + 300)
        for (direction in listOf(1, 1, -1, -1)) press(direction, 50)
        press(-1, Keys.HOLD + 300)
        assertEquals(listOf("took a", "a", "b", "a", "c", "took c"), done)
        // Both together belong to the phone, for example to start the screen reader.
        tests.runOnMainSync { keys.press(1); keys.press(-1) }
        Thread.sleep(Keys.HOLD + 300)
        tests.runOnMainSync { keys.release() }
        assertEquals(6, done.size)
    }

    @Test
    fun nobodyIsToldHowItIsUsed() {
        Native.runtime()
        assertEquals("1", Os.getenv("ORT_DISABLE_TELEMETRY"))
        assertThrows(ClassNotFoundException::class.java) { Class.forName("ai.onnxruntime.TelemetryInitializer") }
    }

    @Test
    fun itStartsWithAWelcome() {
        Storage(context).run { step = 0; ready = false }
        val page = tests.startActivitySync(Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        fun texts(v: View): List<String> = if (v is ViewGroup) (0 until v.childCount).flatMap { texts(v.getChildAt(it)) } else listOfNotNull((v as? TextView)?.text?.toString())
        lateinit var all: List<String>
        tests.runOnMainSync { all = texts(page.window.decorView) }
        assertEquals(context.getString(R.string.welcome), all.first())
        assertEquals(context.getString(R.string.next), all.last())
        tests.runOnMainSync { page.finish() }
    }
}

package io.github.ghoshsrinjoy.sensation

import android.content.Intent
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class WalkTest {
    private val test = InstrumentationRegistry.getInstrumentation()
    private val app = test.targetContext
    private val with = InstrumentationRegistry.getArguments()

    /**
     * A whole walk with whatever the camera of a virtual phone plays, after somebody has finished the first start on it. The
     * arguments are how many seconds it takes, what the camera of the recording saw along the longer side, in degrees, and
     * questions with a line between them. The walk asks one of them every five seconds.
     */
    @Test
    fun walk() {
        assumeTrue("The first start is not over.", Storage(app).sees)
        Eye.known = with.getString("view")?.toFloat()
        val state = { test.run { var s = ""; runOnMainSync { s = WalkService.now?.run { state() + " " + numbers() }.orEmpty() }; s } }
        app.startActivity(Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        Thread.sleep(1500) // a service with a camera may only start while somebody sees the app
        app.startForegroundService(Intent(app, WalkService::class.java))
        val questions = with.getString("ask")?.split('|').orEmpty().iterator()
        for (second in 1..(with.getString("seconds") ?: "30").toInt()) {
            Thread.sleep(1000)
            if (second % 5 == 0 && second > 5 && questions.hasNext()) test.runOnMainSync {
                val question = questions.next()
                Log.i("sensation", "ASKED: $question")
                WalkService.now?.ask(question)
            }
            if (second % 10 == 0) Log.i("sensation", "after $second s: ${state()}")
        }
        val end = state()
        test.runOnMainSync { WalkService.now?.end() }
        Thread.sleep(4000)
        assertEquals("The walk goes on.", null, WalkService.now)
        assertTrue(end, end.contains("known") || end.contains("warn"))
    }
}

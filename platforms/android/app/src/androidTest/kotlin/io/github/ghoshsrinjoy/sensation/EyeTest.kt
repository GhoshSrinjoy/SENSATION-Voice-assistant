package io.github.ghoshsrinjoy.sensation

import android.Manifest
import android.graphics.Bitmap
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.util.Log
import android.util.SizeF
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class EyeTest : LifecycleOwner {
    override val lifecycle = LifecycleRegistry(this)

    /** The pictures of the camera come fast and are fresh. The last one stays in the files of the app, to look at it. */
    @Test
    fun pictures() {
        val test = InstrumentationRegistry.getInstrumentation()
        val context = test.targetContext
        // Android 8 has no function for this. The command is over as soon as it has nothing more to write.
        val command = "pm grant ${context.packageName} ${Manifest.permission.CAMERA}"
        ParcelFileDescriptor.AutoCloseInputStream(test.uiAutomation.executeShellCommand(command)).use { it.readBytes() }
        val thread = Executors.newSingleThreadExecutor()
        val enough = CountDownLatch(30)
        val ages = mutableListOf<Long>()
        val shapes = mutableListOf<String>()
        val camera = Eye(context, this, thread) { p, captured ->
            if (enough.count == 0L) return@Eye
            ages += SystemClock.elapsedRealtime() - captured
            val shape = "${p.width} x ${p.height}"
            if (shapes.lastOrNull() != shape) shapes += shape
            if (enough.count == 1L) {
                val (from, line) = p.planes[0].buffer to p.planes[0].rowStride
                val all = ByteBuffer.allocate(p.width * p.height * 4)
                for (y in 0 until p.height) for (x in 0 until p.width * 4) all.put(from.get(y * line + x))
                all.rewind()
                val picture = Bitmap.createBitmap(p.width, p.height, Bitmap.Config.ARGB_8888).apply { copyPixelsFromBuffer(all) }
                File(context.filesDir, "picture.png").outputStream().use { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
            enough.countDown()
        }
        test.runOnMainSync {
            lifecycle.currentState = Lifecycle.State.STARTED
            camera.start {}
        }
        val came = enough.await(20, TimeUnit.SECONDS)
        test.runOnMainSync {
            camera.stop()
            lifecycle.currentState = Lifecycle.State.DESTROYED
        }
        thread.shutdown()
        Log.i("sensation", "pictures of $shapes, ages $ages ms, lens ${camera.lens} mm, view ${camera.view} degrees ${camera.problem}")
        assertTrue("only ${ages.size} pictures. ${camera.problem}", came)
        assertTrue("old pictures: $ages", ages.sorted()[ages.size / 2] < 200)
        assertTrue("The pictures do not say which lens has made them.", camera.lens > 0)
    }

    /** A phone lists its lenses from wide to long, and the pictures come from one in the middle. */
    @Test
    fun lenses() {
        val chip = SizeF(5.6f, 4.2f)
        assertEquals(65.2f, Eye.angle(chip, 4.38f)!!, 0.1f)
        assertEquals(65.2f, Eye.usual(chip, floatArrayOf(2.2f, 4.38f, 9f))!!, 0.1f)
        assertEquals("a wide chip only gives its middle", 61.9f, Eye.angle(SizeF(6.4f, 3.6f), 4f)!!, 0.1f)
        assertEquals("no camera of a phone sees that", null, Eye.usual(chip, floatArrayOf(0f, 0.5f, 60f)))
    }
}

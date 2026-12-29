package io.github.ghoshsrinjoy.sensation

import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.nio.ByteBuffer
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class EngineTest {
    private val files = InstrumentationRegistry.getInstrumentation().targetContext.filesDir

    /** Recorded walks that somebody has copied to the phone, to compare every sentence with the ones of a computer. */
    @Test
    fun walks() {
        val walks = files.listFiles { f -> f.extension == "rgba" }.orEmpty()
        assumeTrue(walks.isNotEmpty())
        Native.runtime()
        for (file in walks) {
            val (width, height) = file.nameWithoutExtension.substringAfter('-').split('x').map(String::toInt)
            val walk = Native.open(true, false, false)
            val plan = "names=small\nsize=512\nways=cpu:100\ndistances=cpu:100\nthreads=3"
            Native.eyes(walk, plan, File(files, "small.onnx").path, "objects365", File(files, "distance.onnx").path, 65f, 1.3f)
            val picture = ByteBuffer.allocateDirect(width * height * 4)
            val out = StringBuilder()
            val times = mutableListOf<Long>()
            file.inputStream().channel.use { from ->
                var i = 0
                while (true) {
                    picture.clear()
                    while (picture.hasRemaining() && from.read(picture) > 0) continue
                    if (picture.hasRemaining()) break
                    val begin = System.nanoTime()
                    Native.watch(walk, 1000L + 250 * i)
                    Native.look(walk, picture, width, height, width * 4, 65f, 0f, 0f, 0f, 1000L + 250 * i, 1000L + 250 * i)
                    times += (System.nanoTime() - begin) / 1_000_000
                    generateSequence { Native.event(walk) }.forEach { out.appendLine("$i ${it.replace('\u001f', '|')}") }
                    generateSequence { Native.order(walk) }.count()
                    i++
                }
            }
            Native.close(walk)
            Log.i("sensation", "${file.name}: ${times.sorted()[times.size / 2]} ms for a picture\n$out")
        }
    }
}

package io.github.ghoshsrinjoy.sensation

import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** A problem in words for somebody who uses the app. The words of the system are for programmers. */
class Told(text: String, why: Exception? = null) : IOException(text, why)

/** Loads files and goes on where it has stopped, also after the app was closed. Tells nobody who asks for them. */
object Download {
    private const val TRIES = 6

    /**
     * Without a [size] and a checksum in [from], what the server says has to be enough. [progress] gets the bytes so far, or
     * -1 while it waits for the network.
     */
    fun fetch(from: Remote, to: File, progress: (Long) -> Unit) {
        if (to.isFile && (from.size == 0L || to.length() == from.size)) return
        to.parentFile?.mkdirs()
        val part = to.resolveSibling("${to.name}.part")
        val needed = from.size - part.length() + 50_000_000
        if (to.parentFile!!.usableSpace < needed) {
            throw Told("There is not enough room on this phone. I need ${needed / 1_000_000} megabytes.")
        }
        var tries = 0
        while (true) {
            val before = part.length()
            try {
                if (part(from, part, progress)) break
            } catch (e: IOException) {
                if (part.length() > before) tries = 0
                if (++tries >= TRIES) throw Told(words(e), e)
                progress(-1)
                Thread.sleep(1000L shl tries)
            }
        }
        if (from.sha256.isNotEmpty() && sha256(part) != from.sha256) {
            part.delete()
            throw Told("What has arrived is not the right file. Please try again.")
        }
        if (!part.renameTo(to)) throw Told("I cannot write ${to.name}.")
    }

    /** What somebody has to know about a problem. */
    fun words(e: Throwable): String = when {
        e is Told || e !is IOException -> e.message.orEmpty()
        "ENOSPC" in e.message.orEmpty() -> "There is no room left on this phone."
        else -> "The connection does not work. Is this phone online?"
    }

    /** Loads the rest. Returns true if everything is there. */
    private fun part(from: Remote, part: File, progress: (Long) -> Unit): Boolean {
        val have = part.length()
        if (from.size in 1..have) return if (have == from.size) true else part.delete() && false
        val c = URL(from.url).openConnection() as HttpURLConnection
        try {
            c.connectTimeout = 20_000
            c.readTimeout = 30_000
            c.setRequestProperty("User-Agent", "Mozilla/5.0")
            c.setRequestProperty("Accept-Encoding", "identity")
            if (have > 0) c.setRequestProperty("Range", "bytes=$have-")
            val code = c.responseCode
            if (code == 416 && have > 0) {
                part.delete()
                return false
            }
            if (code != 200 && code != 206) throw Told("The server answers with $code. Please try it later.")
            val goesOn = code == 206
            val total = c.contentLengthLong.let { if (it < 0) -1 else it + if (goesOn) have else 0 }
            RandomAccessFile(part, "rw").use { out ->
                if (goesOn) out.seek(have) else out.setLength(0)
                var done = if (goesOn) have else 0
                val room = ByteArray(1 shl 16)
                c.inputStream.use { stream ->
                    while (true) {
                        val n = stream.read(room)
                        if (n < 0) break
                        out.write(room, 0, n)
                        done += n
                        progress(done)
                    }
                }
                return done == if (from.size > 0) from.size else total.takeIf { it >= 0 } ?: done
            }
        } finally {
            c.disconnect()
        }
    }

    private fun sha256(file: File): String {
        val sum = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { from ->
            val room = ByteArray(1 shl 16)
            while (true) {
                val n = from.read(room)
                if (n < 0) break
                sum.update(room, 0, n)
            }
        }
        return sum.digest().joinToString("") { "%02x".format(it) }
    }
}

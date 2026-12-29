package io.github.ghoshsrinjoy.sensation

import android.content.ContentResolver
import android.content.Context
import android.os.Build
import java.io.File
import java.io.InputStream
import java.util.zip.InflaterInputStream
import org.json.JSONObject

/** A file that can be loaded, with its place in the folder of the app. */
class Remote(val url: String, val size: Long, val sha256: String, val to: String)

/** A model that knows names. [sizes] are how big the pictures for it can be, the best one first. */
class Detector(val name: String, val labels: String, val sizes: List<Int>, val file: Remote)

/** Everything that this app keeps, and where. It stays on this phone and is not part of a backup. */
class Storage(private val context: Context) {
    val folder: File = context.noBackupFilesDir
    val resolver: ContentResolver get() = context.contentResolver
    private val own = context.getSharedPreferences("sensation", Context.MODE_PRIVATE)
    private val models by lazy { JSONObject(asset("models.json").reader().use { it.readText() }) }

    /** The models for names, the best one for a phone first. The Python package has the same list and one more. */
    val detectors: List<Detector> by lazy {
        val all = models.getJSONArray("detectors")
        List(all.length()) { all.getJSONObject(it) }.filter { it.getString("name") != "medium" }.map { m ->
            val quality = m.getJSONObject("quality")
            val sizes = quality.keys().asSequence().sortedByDescending(quality::getDouble).map(String::toInt).toList()
            Detector(m.getString("name"), m.getString("labels"), sizes, remote(m))
        }
    }

    /** The model for distances. It is part of the app, but the engine wants a file. Every update of the app can bring a new one. */
    val distances: File
        get() {
            val here = File(folder, "models/distance-$updated.onnx")
            if (!here.isFile) {
                clean()
                write(here, asset("distance.onnx").use { it.readBytes() })
            }
            return here
        }

    /** Deletes the models for distances of older versions. The one of version 2.1 had 99 megabytes. */
    fun clean() {
        File(folder, "models").listFiles { f -> f.name.startsWith("distance") && f.name != "distance-$updated.onnx" }?.forEach(File::deleteRecursively)
    }

    /** When this version of the app came to the phone. */
    private val updated get() = context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime

    private fun remote(m: JSONObject) = Remote(m.getString("url"), m.getLong("size"), m.getString("sha256"), m.getString("to"))

    fun asset(name: String): InputStream = context.assets.open(name)

    fun there(file: Remote) = File(folder, file.to).length() == file.size

    /** The picture with which the phone is measured. */
    fun crossing(): ByteArray = InflaterInputStream(asset("crossing.bin")).use { it.readBytes() }

    /** What the trial has written down. An update of the phone or of the app can change everything, so it has a new one. */
    val log: File
        get() {
            val name = "trial-$updated-${Build.FINGERPRINT.hashCode()}.log"
            folder.listFiles { f -> f.name.startsWith("trial-") && f.name != name }?.forEach(File::delete)
            return File(folder, name)
        }

    private val setup get() = File(folder, "setup.txt")

    /** How this phone runs the models. Empty if nobody has measured it with these models yet, or if the camera is not wanted. */
    var plan: String
        get() = if (setup.isFile && measured) setup.readText() else ""
        set(value) {
            write(setup, value.toByteArray())
            own.edit().putInt("models", MODELS).apply()
        }

    private val measured get() = own.getInt("models", 1) == MODELS

    /** Was the phone measured with the models of an older version? */
    val outdated: Boolean get() = camera && ready && setup.isFile && !measured

    /** Has the trial found a way to use the camera? */
    val sees: Boolean get() = camera && (of("ways").isNotEmpty() || of("distances").isNotEmpty())

    /** Is this phone too slow for distances? Without them the camera cannot warn anybody. */
    val onlyNames: Boolean get() = of("distances").isEmpty()

    /** Is there while the models are opened and look at their first pictures. If it is still there later, they have crashed the app. */
    val opening: File get() = File(folder, "opening")

    /**
     * Leaves out the chips that need a driver, because one has crashed or does not answer. If there are none, only the plain
     * processor stays. False if that is so already.
     */
    fun careful(): Boolean {
        val before = plan
        for (out in listOf(setOf("nnapi"), setOf("nnapi", "xnnpack"))) {
            val new = before.lines().joinToString("\n") { line ->
                val (key, value) = line.split('=', limit = 2).takeIf { it.size == 2 } ?: return@joinToString line
                if (key != "ways" && key != "distances") line else "$key=" + value.split(' ').filter { it.substringBefore(':') !in out }.joinToString(" ")
            }
            if (new == before) continue
            plan = new
            return true
        }
        return false
    }

    fun of(key: String): String = plan.lineSequence().firstOrNull { it.startsWith("$key=") }?.substringAfter('=').orEmpty()

    /** Places that somebody has named, such as home: latitude, longitude and name in every line. */
    var places: String
        get() = File(folder, "places.txt").let { if (it.isFile) it.readText() else "" }
        set(value) = write(File(folder, "places.txt"), value.toByteArray())

    val maps: File get() = File(folder, "maps").apply { mkdirs() }

    private fun write(to: File, bytes: ByteArray) {
        to.parentFile?.mkdirs()
        val part = to.resolveSibling("${to.name}.part")
        part.writeBytes(bytes)
        check(part.renameTo(to)) { "I cannot write ${to.name}." }
    }

    /** The page of the first start on which somebody is, or the last one if it is over. */
    var step: Int
        get() = own.getInt("step", 0)
        set(value) = own.edit().putInt("step", value).apply()
    var camera: Boolean
        get() = own.getBoolean("camera", true)
        set(value) = own.edit().putBoolean("camera", value).apply()
    var calm: Boolean
        get() = own.getBoolean("calm", false)
        set(value) = own.edit().putBoolean("calm", value).apply()
    var noSteps: Boolean
        get() = own.getBoolean("noSteps", false)
        set(value) = own.edit().putBoolean("noSteps", value).apply()

    /** Do the volume buttons choose, see [Keys]? */
    var keys: Boolean
        get() = own.getBoolean("keys", true)
        set(value) = own.edit().putBoolean("keys", value).apply()

    /** About how many meters above the ground somebody carries the phone. Every walk learns it, and the next one begins with it. */
    var height: Float
        get() = own.getFloat("height", USUAL_HEIGHT)
        set(value) = own.edit().putFloat("height", value).apply()

    /** The last walk in numbers, for somebody who helps. */
    var numbers: String
        get() = own.getString("numbers", "").orEmpty()
        set(value) = own.edit().putString("numbers", value).apply()

    /** For which voice the sounds of [Clips] were made. */
    var voice: String
        get() = own.getString("voice", "").orEmpty()
        set(value) = own.edit().putString("voice", value).apply()

    /** Is the first start over? */
    var ready: Boolean
        get() = own.getBoolean("ready", false)
        set(value) = own.edit().putBoolean("ready", value).apply()

    /** The map that somebody wants and that is not there yet. */
    var wish: Wish?
        get() = own.getString("wish", null)?.split('\t')?.takeIf { it.size == 5 }?.let { (name, url, bytes, lat, lon) -> Wish(Region(name, url, bytes.toLong()), lat.toDouble(), lon.toDouble()) }
        set(value) = own.edit().putString("wish", value?.run { "${region.name}\t${region.url}\t${region.bytes}\t$lat\t$lon" }).apply()

    /** Does the map know districts and towns? The ones that version 2.1 has made do not. */
    var districts: Boolean
        get() = own.getBoolean("districts", false)
        set(value) = own.edit().putBoolean("districts", value).apply()

    /** The file name of the map that is used, empty without one. */
    var map: String
        get() = own.getString("map", "").orEmpty()
        set(value) = own.edit().putString("map", value).apply()

    companion object {
        /** Goes up with every change of the models, because then every phone has to be measured again. */
        private const val MODELS = 2
        const val USUAL_HEIGHT = 1.3f
    }
}

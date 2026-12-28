package io.github.ghoshsrinjoy.sensation

import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import kotlin.math.abs
import org.json.JSONArray
import org.json.JSONObject

/** A region with a file of OpenStreetMap that Geofabrik makes every day. */
class Region(val name: String, val url: String, val bytes: Long)

/** The map that somebody wants, and the place for which it is made. */
class Wish(val region: Region, val lat: Double, val lon: Double)

/** Offline maps. The one that somebody gets has everything within [KM] kilometres of where the phone was. */
class Maps(private val storage: Storage) {
    /** The smallest region around this place. Asks the server only for the list of all regions, and never tells it the place. */
    fun find(lat: Double, lon: Double): Region {
        val list = File(storage.maps, "regions.json")
        if (System.currentTimeMillis() - list.lastModified() > MONTH) {
            list.delete()
            Download.fetch(Remote(INDEX, 0, "", ""), list) {}
        }
        val all = JSONObject(list.readText()).getJSONArray("features")
        val names = HashMap<String, JSONObject>()
        for (i in 0 until all.length()) all.getJSONObject(i).getJSONObject("properties").let { names[it.getString("id")] = it }
        val best = (0 until all.length()).map(all::getJSONObject)
            .filter { it.getJSONObject("properties").optJSONObject("urls")?.has("pbf") == true }
            .mapNotNull { f -> area(f.getJSONObject("geometry"), lat, lon)?.let { it to f.getJSONObject("properties") } }
            .minByOrNull { it.first }?.second
            ?: throw Told("There is no map for this place.")
        val above = names[best.optString("parent")]?.optString("name").orEmpty()
        return newest(best.getString("name") + if (above.isEmpty()) "" else ", $above", best.getJSONObject("urls").getString("pbf"))
    }

    /** The server leads to a file with a date in its name. A download that goes on later must not mix two days. */
    private fun newest(name: String, url: String): Region {
        val c = URL(url).openConnection() as HttpURLConnection
        try {
            c.requestMethod = "HEAD"
            c.connectTimeout = 20_000
            c.readTimeout = 20_000
            c.setRequestProperty("User-Agent", "Mozilla/5.0")
            c.setRequestProperty("Accept-Encoding", "identity")
            if (c.responseCode != 200) throw Told("The server answers with ${c.responseCode}. Please try it later.")
            return Region(name, c.url.toString(), c.contentLengthLong)
        } finally {
            c.disconnect()
        }
    }

    /** Loads the region, makes the map and deletes what was loaded. Returns what is in the map. */
    fun load(region: Region, lat: Double, lon: Double, progress: (Long) -> Unit, makes: () -> Unit): String {
        val raw = File(storage.maps, region.url.substringAfterLast('/'))
        storage.maps.listFiles { f -> ".osm.pbf" in f.name && !f.name.startsWith(raw.name) }?.forEach(File::delete)
        Download.fetch(Remote(region.url, region.bytes, "", ""), raw, progress)
        makes()
        // Another name than the old one, because a walk may still read that.
        val name = "${raw.name.substringBefore(".osm.pbf")}-${System.currentTimeMillis() / 1000}.map"
        val new = File(storage.maps, "$name.new")
        try {
            val about = Native.import(raw.path, new.path, region.name, lat, lon, KM)
            if (!new.renameTo(File(storage.maps, name))) throw Told("I cannot write the map.")
            storage.map = name
            storage.districts = true
            storage.maps.listFiles { f -> f.extension == "map" && f.name != name }?.forEach(File::delete)
            return about
        } finally {
            raw.delete()
            new.delete()
        }
    }

    /** How big is the part of the world that belongs to this region, in square degrees? Null if the place is outside. */
    private fun area(geometry: JSONObject, lat: Double, lon: Double): Double? {
        val shapes = geometry.getJSONArray("coordinates")
        val rings = if (geometry.getString("type") == "Polygon") listOf(shapes.getJSONArray(0)) else List(shapes.length()) { shapes.getJSONArray(it).getJSONArray(0) }
        var size = 0.0
        var inside = false
        for (ring in rings) {
            size += abs(sum(ring) { x1, y1, x2, y2 ->
                if ((y1 > lat) != (y2 > lat) && lon < (x2 - x1) * (lat - y1) / (y2 - y1) + x1) inside = !inside
                (x1 * y2 - x2 * y1) / 2
            })
        }
        return if (inside) size else null
    }

    private fun sum(ring: JSONArray, part: (Double, Double, Double, Double) -> Double): Double {
        var all = 0.0
        var last = ring.getJSONArray(ring.length() - 1)
        for (i in 0 until ring.length()) {
            val here = ring.getJSONArray(i)
            all += part(last.getDouble(0), last.getDouble(1), here.getDouble(0), here.getDouble(1))
            last = here
        }
        return all
    }

    companion object {
        const val KM = 15.0
        private const val INDEX = "https://download.geofabrik.de/index-v1.json"
        private const val MONTH = 30L * 24 * 3600 * 1000
    }
}

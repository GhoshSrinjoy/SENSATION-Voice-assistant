package io.github.ghoshsrinjoy.sensation

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.hardware.GeomagneticField
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.location.LocationRequest
import android.os.Build
import android.os.Bundle
import android.os.Looper
import android.os.SystemClock
import android.view.Surface
import kotlin.math.abs
import kotlin.math.atan2

/**
 * The positions of this phone, once in every second. They stay on it. [rough] ones are enough to choose a map. Satellites do
 * not reach into a house, so the ones from Wi-Fi and masts count too, as long as nothing better is there.
 */
class Place(private val context: Context, private val rough: Boolean = false, private val found: (Location) -> Unit) : LocationListener {
    private val manager = context.getSystemService(LocationManager::class.java)
    private var fused = 0L
    private var satellites = 0L

    /** Why there is no position, or an empty text. */
    val problem: String
        get() = when {
            !allowed(context) -> context.getString(R.string.place_forbidden)
            !on -> context.getString(R.string.place_switched_off)
            else -> ""
        }

    private val on get() = if (Build.VERSION.SDK_INT >= 28) manager.isLocationEnabled else listOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER).any(manager::isProviderEnabled)

    fun start() {
        if (!allowed(context)) return
        val all = manager.allProviders
        for (provider in listOf(FUSED, LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER).filter { it in all }) {
            try {
                if (Build.VERSION.SDK_INT >= 31) {
                    // Without high accuracy a phone may leave the satellites out.
                    val wanted = LocationRequest.Builder(1000).setQuality(LocationRequest.QUALITY_HIGH_ACCURACY).build()
                    manager.requestLocationUpdates(provider, wanted, context.mainExecutor, this)
                } else {
                    manager.requestLocationUpdates(provider, 1000, 0f, this, Looper.getMainLooper())
                }
            } catch (_: SecurityException) {
                return // somebody has taken the permission away a moment ago, and problem says so
            }
        }
    }

    /** The place where the phone was in the last half hour. */
    fun last(): Location? = if (!allowed(context)) null else try {
        manager.allProviders.mapNotNull(manager::getLastKnownLocation).filter { it.hasAccuracy() && SystemClock.elapsedRealtimeNanos() - it.elapsedRealtimeNanos < 1_800_000_000_000 }.maxByOrNull { it.elapsedRealtimeNanos }
    } catch (_: SecurityException) {
        null
    }

    fun stop() = manager.removeUpdates(this)

    override fun onLocationChanged(location: Location) {
        if (!location.hasAccuracy()) return
        // Most phones put together what every part of them knows. While that works, a part alone would contradict it.
        val now = SystemClock.elapsedRealtime()
        when (location.provider) {
            FUSED -> fused = now
            LocationManager.GPS_PROVIDER -> if (!rough && now - fused < 5000) return else satellites = now
            else -> if (!rough && (now - fused < 5000 || now - satellites < 15_000)) return
        }
        found(location)
    }

    @Deprecated("Old versions of Android call it")
    override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) = Unit
    override fun onProviderEnabled(provider: String) = Unit
    override fun onProviderDisabled(provider: String) = Unit

    companion object {
        private const val FUSED = "fused" // LocationManager has this name since Android 12

        fun allowed(context: Context) = context.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
    }
}

/** Where the camera on the back of the phone points, in degrees from north. */
class Compass(context: Context, private val turned: (Float) -> Unit) : SensorEventListener {
    private val manager = context.getSystemService(SensorManager::class.java)
    private val matrix = FloatArray(9)

    /** Magnetic north and the north of the map are not the same. */
    private var difference = 0f

    fun start() {
        manager.getDefaultSensor(Sensor.TYPE_ROTATION_VECTOR)?.let { manager.registerListener(this, it, 200_000) }
    }

    fun stop() = manager.unregisterListener(this)

    fun at(l: Location) {
        difference = GeomagneticField(l.latitude.toFloat(), l.longitude.toFloat(), l.altitude.toFloat(), System.currentTimeMillis()).declination
    }

    override fun onSensorChanged(event: SensorEvent) {
        if (event.values.size > 4 && event.values[4] > 0.8f) return // the phone itself says that it can be wrong by 45 degrees
        SensorManager.getRotationMatrixFromVector(matrix, event.values)
        turned(((direction(matrix) + difference) % 360 + 360) % 360)
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    companion object {
        /** The columns of the matrix are the axes of the phone, and its rows are east, north and up. */
        fun direction(m: FloatArray): Float {
            // If the phone lies flat, its back points to the ground, and the upper edge says where somebody goes.
            val flat = abs(m[8]) > 0.8f
            val (east, north) = if (flat) m[1] to m[4] else -m[2] to -m[5]
            return Math.toDegrees(atan2(east, north).toDouble()).toFloat()
        }
    }
}

/**
 * Which way is up, as the phone feels it. So the engine knows where the floor is, also while furniture hides it. A picture
 * is some moments old when it arrives, and a phone on a chest swings with every step. So this keeps the last second.
 */
class Level(context: Context) : SensorEventListener {
    private val manager = context.getSystemService(SensorManager::class.java)
    private val past = ArrayDeque<Pair<Long, FloatArray>>()
    private var smooth: FloatArray? = null

    fun start() {
        // Phones without a gyroscope only feel every step as well.
        val sensor = manager.getDefaultSensor(Sensor.TYPE_GRAVITY) ?: manager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER) ?: return
        manager.registerListener(this, sensor, SensorManager.SENSOR_DELAY_GAME)
    }

    fun stop() = manager.unregisterListener(this)

    override fun onSensorChanged(event: SensorEvent) {
        val now = SystemClock.elapsedRealtime()
        val time = (event.timestamp / 1_000_000).takeIf { now - it in 0..500 } ?: now // some phones use another clock
        val new = event.values.copyOf(3)
        if (event.sensor.type == Sensor.TYPE_ACCELEROMETER) {
            smooth = smooth?.let { old -> FloatArray(3) { old[it] + 0.04f * (new[it] - old[it]) } } ?: new // the last half second
        }
        synchronized(past) {
            past.addLast(time to (smooth ?: new))
            while (time - past.first().first > 1500) past.removeFirst()
        }
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    /** Up at this [time] in a picture that was upright for this [rotation], or zeros if nobody knows. */
    fun at(time: Long, rotation: Int): FloatArray {
        val best = synchronized(past) { past.minByOrNull { abs(it.first - time) } }?.takeIf { abs(it.first - time) < 200 } ?: return FloatArray(3)
        return inPicture(best.second, rotation)
    }

    companion object {
        /** From the axes of the phone to those of a picture of the camera on its back: right, down and ahead. */
        fun inPicture(up: FloatArray, rotation: Int): FloatArray {
            val (x, y, z) = up
            return when (rotation) {
                Surface.ROTATION_90 -> floatArrayOf(-y, -x, -z)
                Surface.ROTATION_180 -> floatArrayOf(-x, y, -z)
                Surface.ROTATION_270 -> floatArrayOf(y, x, -z)
                else -> floatArrayOf(x, -y, -z)
            }
        }
    }
}

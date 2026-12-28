package io.github.ghoshsrinjoy.sensation

import android.content.Context
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Size
import android.view.OrientationEventListener
import android.view.Surface
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.CameraState
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.resolutionselector.AspectRatioStrategy
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.lifecycle.LifecycleOwner
import java.util.concurrent.Executor
import kotlin.math.atan
import kotlin.math.max

/**
 * The camera on the back. [seen] gets its pictures upright and one after the other on [thread]. While it works on one, the
 * others are left out, so the next one is always the newest.
 */
class Eye(private val context: Context, private val owner: LifecycleOwner, private val thread: Executor, private val seen: (ImageProxy, captured: Long) -> Unit) {
    /** Why there are no pictures, or an empty text. */
    @Volatile var problem = ""
        private set

    /** What it sees along the longer side of its pictures, in degrees. Most phones have about this. */
    @Volatile var view = 67f
        private set
    private var provider: ProcessCameraProvider? = null
    private var analysis: ImageAnalysis? = null
    private var rotation = Surface.ROTATION_0
    private var realtime = false

    /** Somebody may carry the phone on its side. Then the pictures have to be turned too, but not at every small movement. */
    private val turned = object : OrientationEventListener(context) {
        override fun onOrientationChanged(degrees: Int) {
            if (degrees == ORIENTATION_UNKNOWN) return // it lies flat
            val new = when (degrees) {
                in 60..120 -> Surface.ROTATION_270
                in 150..210 -> Surface.ROTATION_180
                in 240..300 -> Surface.ROTATION_90
                in 30..330 -> return
                else -> Surface.ROTATION_0
            }
            if (new == rotation) return
            rotation = new
            bind()
        }
    }

    fun start(ready: () -> Unit) {
        turned.enable()
        val coming = ProcessCameraProvider.getInstance(context)
        coming.addListener({
            try {
                provider = coming.get()
                measure()
                bind()?.cameraInfo?.cameraState?.observe(owner) { problem = it.error?.let(::words).orEmpty() }
                ready()
            } catch (e: Exception) {
                problem = context.getString(R.string.camera_missing)
            }
        }, Handler(Looper.getMainLooper())::post)
    }

    /**
     * Begins again whenever the phone is turned. The library can change the rotation while pictures come, but if that happens
     * before the first one, it puts them into a buffer of the wrong shape.
     */
    private fun bind(): Camera? {
        val p = provider ?: return null
        stopPictures()
        val new = ImageAnalysis.Builder()
            .setResolutionSelector(
                ResolutionSelector.Builder()
                    .setAspectRatioStrategy(AspectRatioStrategy.RATIO_4_3_FALLBACK_AUTO_STRATEGY)
                    .setResolutionStrategy(ResolutionStrategy(Size(640, 480), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER))
                    .build(),
            )
            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
            .setOutputImageFormat(ImageAnalysis.OUTPUT_IMAGE_FORMAT_RGBA_8888)
            .setOutputImageRotationEnabled(true)
            .setTargetRotation(rotation)
            .build()
        new.setAnalyzer(thread) { picture -> picture.use { seen(it, captured(it)) } }
        analysis = new
        return p.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, new)
    }

    private fun stopPictures() {
        analysis?.clearAnalyzer()
        analysis?.let { provider?.unbind(it) }
        analysis = null
    }

    fun stop() {
        turned.disable()
        stopPictures()
        provider = null
    }

    /** The first camera on the back is the one that gives the pictures. */
    private fun measure() {
        val all = context.getSystemService(CameraManager::class.java)
        val of = all.cameraIdList.map(all::getCameraCharacteristics).firstOrNull { it[CameraCharacteristics.LENS_FACING] == CameraCharacteristics.LENS_FACING_BACK } ?: return
        realtime = of[CameraCharacteristics.SENSOR_INFO_TIMESTAMP_SOURCE] == CameraCharacteristics.SENSOR_INFO_TIMESTAMP_SOURCE_REALTIME
        val chip = of[CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE] ?: return
        val lens = of[CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS]?.firstOrNull() ?: return
        known?.let { view = it; return }
        val degrees = Math.toDegrees(2.0 * atan(max(chip.width, chip.height) / (2.0 * lens))).toFloat()
        if (degrees in 30f..120f) view = degrees
    }

    /** When the picture was made, on the clock of the walk. */
    private fun captured(picture: ImageProxy): Long {
        val now = if (realtime) SystemClock.elapsedRealtimeNanos() else System.nanoTime()
        val age = (now - picture.imageInfo.timestamp) / 1_000_000
        return SystemClock.elapsedRealtime() - if (age in 0..5000) age else 0
    }

    companion object {
        /** Tests show pictures that another camera has made. */
        internal var known: Float? = null
    }

    private fun words(e: CameraState.StateError) = context.getString(
        when (e.code) {
            CameraState.ERROR_CAMERA_IN_USE, CameraState.ERROR_MAX_CAMERAS_IN_USE -> R.string.camera_in_use
            CameraState.ERROR_CAMERA_DISABLED -> R.string.camera_switched_off
            CameraState.ERROR_DO_NOT_DISTURB_MODE_ENABLED -> R.string.camera_not_disturbed
            CameraState.ERROR_OTHER_RECOVERABLE_ERROR -> R.string.camera_tries_again
            else -> R.string.camera_error
        },
    )
}

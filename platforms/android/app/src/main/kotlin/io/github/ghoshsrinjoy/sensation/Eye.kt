package io.github.ghoshsrinjoy.sensation

import android.content.Context
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.CaptureResult
import android.hardware.camera2.TotalCaptureResult
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Size
import android.util.SizeF
import android.view.OrientationEventListener
import android.view.Surface
import androidx.annotation.OptIn
import androidx.camera.camera2.interop.Camera2Interop
import androidx.camera.camera2.interop.ExperimentalCamera2Interop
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
import kotlin.math.abs
import kotlin.math.atan
import kotlin.math.max
import kotlin.math.min

/**
 * The camera on the back. [seen] gets its pictures upright and one after the other on [thread]. While it works on one, the
 * others are left out, so the next one is always the newest.
 */
class Eye(private val context: Context, private val owner: LifecycleOwner, private val thread: Executor, private val seen: (ImageProxy, captured: Long) -> Unit) {
    /** Why there are no pictures, or an empty text. */
    @Volatile var problem = ""
        private set

    /** What it sees along the longer side of its pictures, in degrees. */
    @Volatile var view = USUAL
        private set

    /** The lens that has made the last picture, in millimeters, or 0 if this phone does not tell it. */
    @Volatile var lens = 0f
        private set
    private var provider: ProcessCameraProvider? = null
    private var analysis: ImageAnalysis? = null
    private var rotation = Surface.ROTATION_0
    private var realtime = false
    @Volatile private var chip: SizeF? = null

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

    /**
     * Every picture says which lens has made it. The phone also has a list of its lenses, but it can begin with another one,
     * and it does not tell when they change.
     */
    private val made = object : CameraCaptureSession.CaptureCallback() {
        private var by = ""

        override fun onCaptureCompleted(session: CameraCaptureSession, request: CaptureRequest, result: TotalCaptureResult) {
            val now = result[CaptureResult.LENS_FOCAL_LENGTH] ?: return
            val camera = if (Build.VERSION.SDK_INT >= 29) result[CaptureResult.LOGICAL_MULTI_CAMERA_ACTIVE_PHYSICAL_ID] else null
            if (now == lens && by == camera.orEmpty()) return
            lens = now
            by = camera.orEmpty()
            val chip = (if (camera == null) null else chipOf(camera)) ?: chip ?: return
            angle(chip, now)?.let { view = known ?: it }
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
    @OptIn(ExperimentalCamera2Interop::class)
    @Suppress("DEPRECATION") // What replaces it belongs to a whole session, and here is only one use of the camera.
    private fun bind(): Camera? {
        val p = provider ?: return null
        stopPictures()
        val new = ImageAnalysis.Builder().also { Camera2Interop.Extender(it).setSessionCaptureCallback(made) }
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

    /** The first camera on the back is the one that gives the pictures. Until the first one has come, this has to be enough. */
    private fun measure() {
        val all = context.getSystemService(CameraManager::class.java)
        val of = all.cameraIdList.map(all::getCameraCharacteristics).firstOrNull { it[CameraCharacteristics.LENS_FACING] == CameraCharacteristics.LENS_FACING_BACK } ?: return
        realtime = of[CameraCharacteristics.SENSOR_INFO_TIMESTAMP_SOURCE] == CameraCharacteristics.SENSOR_INFO_TIMESTAMP_SOURCE_REALTIME
        chip = of[CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE]
        val lenses = of[CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS]
        view = known ?: chip?.let { usual(it, lenses ?: return@let null) } ?: USUAL
    }

    /** How big the chip of a camera is, in millimeters. A phone with several lenses has a camera with a chip for each of them. */
    private fun chipOf(camera: String) = try {
        context.getSystemService(CameraManager::class.java).getCameraCharacteristics(camera)[CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE]
    } catch (_: Exception) {
        null
    }

    /** When the picture was made, on the clock of the walk. */
    private fun captured(picture: ImageProxy): Long {
        val now = if (realtime) SystemClock.elapsedRealtimeNanos() else System.nanoTime()
        val age = (now - picture.imageInfo.timestamp) / 1_000_000
        return SystemClock.elapsedRealtime() - if (age in 0..5000) age else 0
    }

    companion object {
        /** Most phones have about this [view]. */
        const val USUAL = 67f

        /** Tests show pictures that another camera has made. */
        internal var known: Float? = null

        /** What a lens shows along the longer side of a picture. The picture is four to three, out of the middle of the chip. */
        internal fun angle(chip: SizeF, lens: Float): Float? {
            val long = min(max(chip.width, chip.height), min(chip.width, chip.height) * 4 / 3)
            return Math.toDegrees(2 * atan(long / 2.0 / lens)).toFloat().takeIf { it in 30f..120f }
        }

        /** The same for the lens in a list that somebody uses if nothing else is chosen: neither the wide nor the long one. */
        internal fun usual(chip: SizeF, lenses: FloatArray) = lenses.asList().mapNotNull { angle(chip, it) }.minByOrNull { abs(it - USUAL) }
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

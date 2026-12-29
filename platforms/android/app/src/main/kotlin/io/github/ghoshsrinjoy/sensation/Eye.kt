package io.github.ghoshsrinjoy.sensation

import android.content.Context
import android.graphics.Rect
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
import android.util.Log
import android.util.Size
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
import kotlin.math.tan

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

    /** The same in more words, for somebody who helps. */
    @Volatile var about = ""
        private set
    private var provider: ProcessCameraProvider? = null
    private var analysis: ImageAnalysis? = null

    /** How the phone is turned, as Android counts it. The pictures are upright for it. */
    @Volatile var rotation = Surface.ROTATION_0
        private set
    private var realtime = false
    @Volatile private var chip: Chip? = null

    /** What the usual lens of this camera shows without zoom, and if there is a wider one next to it. */
    @Volatile private var usual: Float? = null
    @Volatile private var wider = false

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
        private var last = emptyList<Any?>()

        override fun onCaptureCompleted(session: CameraCaptureSession, request: CaptureRequest, result: TotalCaptureResult) {
            val now = result[CaptureResult.LENS_FOCAL_LENGTH] ?: return
            val part = if (Build.VERSION.SDK_INT >= 29) result[CaptureResult.LOGICAL_MULTI_CAMERA_ACTIVE_PHYSICAL_ID] else null
            val zoom = if (Build.VERSION.SDK_INT >= 30) result[CaptureResult.CONTROL_ZOOM_RATIO] ?: 1f else 1f
            val cut = result[CaptureResult.SCALER_CROP_REGION]
            val steadied = result[CaptureResult.CONTROL_VIDEO_STABILIZATION_MODE] ?: 0
            val new = listOf(now, part, zoom, cut, steadied)
            if (new == last) return
            last = new
            lens = now
            val whole = chip ?: return
            val own = part?.let(::chipOf) ?: whole
            // For something near, a phone may take its wide lens. It cuts that picture, so it shows as much as before.
            val shows = own.view(now).takeUnless { v -> part != null && wider && usual?.let { v == null || v / it !in 0.85f..1.18f } == true } ?: usual ?: return
            view = known ?: smaller(shows, (cut?.let(whole::share) ?: 1f) / zoom)
            about = "lens $now mm of camera ${part ?: "one"}, zoom $zoom, ${cut?.toShortString()} of $whole, sees $view degrees${if (steadied == 0) "" else ", steadied"}"
            Log.i("sensation", about)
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
        val new = ImageAnalysis.Builder()
            .also {
                Camera2Interop.Extender(it).setSessionCaptureCallback(made)
                    // It would cut off the edges, and not every phone tells how much.
                    .setCaptureRequestOption(CaptureRequest.CONTROL_VIDEO_STABILIZATION_MODE, CaptureRequest.CONTROL_VIDEO_STABILIZATION_MODE_OFF)
            }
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
        chip = Chip.of(of)
        usual = chip?.usual(of[CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS] ?: floatArrayOf())
        wider = Build.VERSION.SDK_INT >= 30 && of[CameraCharacteristics.CONTROL_ZOOM_RATIO_RANGE]?.let { it.lower < 0.95f } == true
        view = known ?: usual ?: USUAL
    }

    /** A phone with several lenses has a camera with a chip for each of them. */
    private fun chipOf(camera: String) = try {
        Chip.of(context.getSystemService(CameraManager::class.java).getCameraCharacteristics(camera))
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

        /** What is left of a [view] if a picture only shows a [share] of its longer side. */
        internal fun smaller(view: Float, share: Float) = Math.toDegrees(2 * atan(share * tan(Math.toRadians(view / 2.0)))).toFloat()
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

/**
 * What makes the pictures of a camera: a chip with [wide] times [high] points, of which a millimeter has [dense]. Some makers
 * have measured how far in front of it the middle of the lens is, and tell it as [measured] points.
 */
internal data class Chip(val wide: Int, val high: Int, val dense: Float, val measured: Float? = null) {
    /** The longer side of a picture that is four to three, out of the middle of so many points. */
    private fun long(w: Int, h: Int) = min(max(w, h).toFloat(), min(w, h) * 4 / 3f)

    /** What a lens of so many millimeters shows along the longer side of a picture, in degrees. */
    fun view(lens: Float): Float? {
        val told = lens * dense
        val focal = measured?.takeIf { it / told in 0.85f..1.15f } ?: told // some tell it for another size of the picture
        return Math.toDegrees(2 * atan(long(wide, high) / 2.0 / focal)).toFloat().takeIf { it in 30f..120f }
    }

    /** The same for the lens in a list that somebody uses if nothing else is chosen: neither the wide nor the long one. */
    fun usual(lenses: FloatArray) = lenses.asList().mapNotNull(::view).minByOrNull { abs(it - Eye.USUAL) }

    /** How much of its longer side a picture keeps if the phone only uses this part of the chip. */
    fun share(cut: Rect) = (long(cut.width(), cut.height()) / long(wide, high)).takeIf { it in 0.1f..1f } ?: 1f

    companion object {
        fun of(camera: CameraCharacteristics): Chip? {
            val size = camera[CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE] ?: return null
            val all = camera[CameraCharacteristics.SENSOR_INFO_PIXEL_ARRAY_SIZE] ?: return null // this many are on that size,
            val used = camera[CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE] // but some at the edge see nothing
            if (size.width <= 0 || all.width <= 0) return null
            return Chip(used?.width() ?: all.width, used?.height() ?: all.height, all.width / size.width, camera[CameraCharacteristics.LENS_INTRINSIC_CALIBRATION]?.firstOrNull())
        }
    }
}

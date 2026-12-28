package io.github.ghoshsrinjoy.sensation

import android.system.Os
import java.nio.ByteBuffer

/** The functions of the engine, see native/src/lib.rs. Times are milliseconds of one clock, and every walk has a number. */
internal object Native {
    init {
        System.loadLibrary("sensation")
    }

    /**
     * Loads the runtime of the models. Only the camera needs it, and the trial is the first who calls this. So the map, the
     * voice and the questions also work on a phone on which the runtime crashes.
     */
    fun runtime() {
        Os.setenv("ORT_DISABLE_TELEMETRY", "1", true) // otherwise it wants to tell its makers how it is used
        System.loadLibrary("onnxruntime")
    }

    /** From now on a crash ends this process without the window in which Android tells about it. For the trial. */
    @JvmStatic external fun crashSilently()

    @JvmStatic external fun open(camera: Boolean, calm: Boolean, noSteps: Boolean): Long
    @JvmStatic external fun close(walk: Long)
    @JvmStatic external fun event(walk: Long): String?
    @JvmStatic external fun state(walk: Long, now: Long): String

    // The voice.
    @JvmStatic external fun tick(walk: Long, speaks: Boolean, listens: Boolean, now: Long)
    @JvmStatic external fun order(walk: Long): String?
    @JvmStatic external fun warnings(): String
    @JvmStatic external fun voice(walk: Long, problem: String)

    // The camera.
    @JvmStatic external fun plan(crossing: ByteArray, distances: String, models: String, log: String, seconds: Float): String
    @JvmStatic external fun eyes(walk: Long, plan: String, names: String, labels: String, distances: String, view: Float, height: Float)
    @JvmStatic external fun watch(walk: Long, now: Long)

    /** [right], [down] and [ahead] say which way is up in the picture, see [Level]. */
    @JvmStatic external fun look(
        walk: Long, pixels: ByteBuffer, width: Int, height: Int, stride: Int, view: Float, right: Float, down: Float, ahead: Float,
        captured: Long, now: Long,
    ): Int
    @JvmStatic external fun blind(walk: Long, problem: String, now: Long)

    // The battery, positions, maps and questions.
    @JvmStatic external fun battery(walk: Long, percent: Int, charging: Boolean, now: Long)
    @JvmStatic external fun map(walk: Long, file: String)
    @JvmStatic external fun received(
        walk: Long, there: Boolean, lat: Double, lon: Double, accuracy: Float, time: Double, problem: String, now: Long,
    )

    /** Where the phone was before the walk, [age] milliseconds ago. */
    @JvmStatic external fun wasAt(walk: Long, lat: Double, lon: Double, accuracy: Float, age: Long, now: Long)
    @JvmStatic external fun facing(walk: Long, degrees: Float)
    @JvmStatic external fun place(walk: Long, name: String, lat: Double, lon: Double)
    @JvmStatic external fun places(walk: Long): String
    @JvmStatic external fun changes(walk: Long): Int
    @JvmStatic external fun ask(walk: Long, text: String, local: Long, now: Long)
    @JvmStatic external fun unheard(walk: Long, why: String, now: Long)
    @JvmStatic external fun stopped(walk: Long, camera: Boolean, why: String, now: Long)
    @JvmStatic external fun `import`(from: String, to: String, region: String, lat: Double, lon: Double, km: Double): String
}

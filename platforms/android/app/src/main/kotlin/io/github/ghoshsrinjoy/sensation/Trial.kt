package io.github.ghoshsrinjoy.sensation

import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.Process
import android.os.SystemClock
import java.io.File
import kotlin.concurrent.thread

/** Measures how this phone runs the models. It is a process of its own, because the driver of a chip can crash. */
class TrialService : Service() {
    private val inbox = Messenger(Handler(Looper.getMainLooper()) { message ->
        if (message.replyTo != null) measure(message.replyTo) else Process.killProcess(Process.myPid())
        true
    })

    override fun onBind(intent: Intent): IBinder = inbox.binder

    override fun onDestroy() {
        super.onDestroy()
        Process.killProcess(Process.myPid()) // the models need a lot of memory, and Android would keep it for a while
    }

    private fun measure(to: Messenger) = thread(name = "trial") {
        val answer = Bundle()
        try {
            val s = Storage(this)
            thread(isDaemon = true) { watch(s.log) }
            Native.crashSilently()
            Native.runtime()
            val models = s.detectors.joinToString("\n") { d -> "${d.name}\t${d.labels}\t${s.folder}/${d.file.to}\t${d.sizes.joinToString(" ")}" }
            answer.putString("plan", Native.plan(s.crossing(), s.distances.path, models, s.log.path, 0.7f))
        } catch (e: Throwable) { // also if a library does not fit to this phone
            answer.putString("problem", e.message ?: e.toString())
        }
        runCatching { to.send(Message.obtain().apply { data = answer }) }
    }

    /** A driver can also stop to answer. Every step writes something down, so if that ends, this process does too. */
    private fun watch(log: File) {
        var (length, since) = log.length() to SystemClock.elapsedRealtime()
        while (true) {
            Thread.sleep(1000)
            if (log.length() != length) {
                length = log.length()
                since = SystemClock.elapsedRealtime()
            } else if (SystemClock.elapsedRealtime() - since > LONGEST) {
                Process.killProcess(Process.myPid())
            }
        }
    }

    private companion object {
        /** No step needs so many milliseconds, not even on a very slow phone. */
        const val LONGEST = 120_000
    }
}

/** Asks [TrialService] and starts it again after a crash. What has crashed it is left out then. */
class Trial(private val context: Context, private val done: (plan: String?, problem: String?) -> Unit) : ServiceConnection {
    private val main = Handler(Looper.getMainLooper())
    private var service: Messenger? = null
    private val log = Storage(context).log
    private var starts = 0
    private var written = -1L
    private var vain = 0
    private var over = false

    fun start() {
        starts++
        context.bindService(Intent(context, TrialService::class.java), this, Context.BIND_AUTO_CREATE)
    }

    override fun onServiceConnected(name: ComponentName, service: IBinder) {
        val inbox = Messenger(Handler(Looper.getMainLooper()) { m -> end(m.data.getString("plan"), m.data.getString("problem")); true })
        this.service = Messenger(service).also { runCatching { it.send(Message.obtain().apply { replyTo = inbox }) } }
    }

    /** Ends it without a result. */
    fun cancel() {
        val s = service
        end(null, null)
        runCatching { s?.send(Message.obtain()) } // otherwise it would go on until it is ready
    }

    override fun onServiceDisconnected(name: ComponentName) {
        if (over) return
        context.unbindService(this)
        // Every start leaves out what has stopped the one before. Without a new line in the log it did not get that far.
        vain = if (log.length() == written) vain + 1 else 0
        written = log.length()
        if (vain < 2 && starts < 12) main.postDelayed(::start, 300) else end(null, "The models stop on this phone again and again.")
    }

    private fun end(plan: String?, problem: String?) {
        if (over) return
        over = true
        runCatching { context.unbindService(this) }
        done(plan, problem)
    }
}

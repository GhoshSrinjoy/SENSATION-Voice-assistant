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
import kotlin.concurrent.thread

/** Measures how this phone runs the models. It is a process of its own, because the driver of a chip can crash. */
class TrialService : Service() {
    private val inbox = Messenger(Handler(Looper.getMainLooper()) { message -> measure(message.replyTo); true })

    override fun onBind(intent: Intent): IBinder = inbox.binder

    private fun measure(to: Messenger) = thread(name = "trial") {
        val answer = Bundle()
        try {
            val s = Storage(this)
            val models = s.detectors.joinToString("\n") { d -> "${d.name}\t${d.labels}\t${s.folder}/${d.file.to}\t${d.sizes.joinToString(" ")}" }
            answer.putString("plan", Native.plan(s.crossing(), s.distances.path, models, s.log.path, 0.7f))
        } catch (e: Exception) {
            answer.putString("problem", e.message ?: e.toString())
        }
        runCatching { to.send(Message.obtain().apply { data = answer }) }
    }
}

/** Asks [TrialService] and starts it again after a crash. What has crashed it is left out then. */
class Trial(private val context: Context, private val done: (plan: String?, problem: String?) -> Unit) : ServiceConnection {
    private val main = Handler(Looper.getMainLooper())
    private var starts = 0
    private var over = false

    fun start() {
        starts++
        context.bindService(Intent(context, TrialService::class.java), this, Context.BIND_AUTO_CREATE)
    }

    override fun onServiceConnected(name: ComponentName, service: IBinder) {
        val inbox = Messenger(Handler(Looper.getMainLooper()) { m -> end(m.data.getString("plan"), m.data.getString("problem")); true })
        runCatching { Messenger(service).send(Message.obtain().apply { replyTo = inbox }) }
    }

    override fun onServiceDisconnected(name: ComponentName) {
        if (over) return
        context.unbindService(this)
        if (starts < 12) main.postDelayed(::start, 300) else end(null, "The models stop on this phone again and again.")
    }

    private fun end(plan: String?, problem: String?) {
        if (over) return
        over = true
        runCatching { context.unbindService(this) }
        done(plan, problem)
    }
}

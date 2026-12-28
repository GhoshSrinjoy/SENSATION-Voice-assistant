package io.github.ghoshsrinjoy.sensation

import android.content.Context
import android.content.Intent
import android.os.Handler
import android.os.Looper
import android.speech.tts.TextToSpeech
import java.util.Locale

/**
 * Opens the voice of this phone: the one that somebody has chosen, or else any other that speaks English. Android itself only
 * falls back to a voice that came with the phone, so somebody who has just installed the first one would hear nothing.
 * [opened] gets a reason if there is none, or nothing.
 */
class Voice(private val context: Context, private val opened: (problem: Int?) -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private var others: MutableList<String>? = null
    private var foreign: String? = null
    private var name: String? = null
    private var closed = false

    var engine: TextToSpeech = open(null)
        private set

    private fun open(name: String?) = TextToSpeech(context, { status -> main.post { answered(status) } }, name)

    private fun answered(status: Int) {
        if (closed) return
        if (status == TextToSpeech.SUCCESS) {
            if (english()) return opened(null)
            foreign = foreign ?: name ?: engine.defaultEngine
        }
        val left = others ?: engine.engines.mapTo(mutableListOf()) { it.name }.also { others = it }
        name = left.removeFirstOrNull() ?: return opened(if (foreign != null) R.string.voice_language else R.string.voice_missing)
        engine.shutdown()
        engine = open(name)
    }

    /** Where somebody can load English for the voice that is there, or choose another one. */
    fun repair(): List<Intent> =
        listOfNotNull(foreign?.let { Intent(TextToSpeech.Engine.ACTION_INSTALL_TTS_DATA).setPackage(it) }, Intent("com.android.settings.TTS_SETTINGS"))

    /** The sentences are English. If the voice is that already, it stays the one that somebody has chosen. */
    private fun english() = engine.voice?.locale?.language == "en" || engine.setLanguage(Locale.US) >= TextToSpeech.LANG_AVAILABLE

    fun close() {
        closed = true
        engine.shutdown()
    }
}

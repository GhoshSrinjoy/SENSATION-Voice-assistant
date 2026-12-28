package io.github.ghoshsrinjoy.sensation

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognitionSupport
import android.speech.RecognitionSupportCallback
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import java.util.Locale

/**
 * The speech recognition of this phone. It listens for one sentence and only after somebody has asked for it. If the phone
 * can do that without the network, nothing leaves it, and then the network is never used instead.
 */
class Ear(private val context: Context) {
    /** Where does the phone understand speech? LOADS means here, but it still has to load the language. */
    enum class Where { HERE, LOADS, NETWORK, NOWHERE }

    private val audio = context.getSystemService(AudioManager::class.java)
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE).build()
    private var recognizer: SpeechRecognizer? = null
    val listens: Boolean get() = recognizer != null
    val allowed: Boolean get() = context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
    private val here: Boolean get() = Build.VERSION.SDK_INT >= 31 && SpeechRecognizer.isOnDeviceRecognitionAvailable(context)
    private val network: Boolean get() = SpeechRecognizer.isRecognitionAvailable(context)

    /** Can it listen? If not, [problem] says why. */
    val ready: Boolean get() = allowed && (here || network)
    val problem: String get() = context.getString(if (here || network) R.string.ear_forbidden else R.string.ear_missing)

    /** The engine understands English and German. */
    private val language = if (Locale.getDefault().language == "de") "de-DE" else "en-US"
    private val request = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
        .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
        .putExtra(RecognizerIntent.EXTRA_LANGUAGE, language)
        .putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
        .putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 5)

    /** Asks the phone, and lets it load the language if that is missing. */
    fun check(answer: (Where) -> Unit) {
        if (!here) return answer(if (network) Where.NETWORK else Where.NOWHERE)
        if (Build.VERSION.SDK_INT < 33) return answer(Where.HERE)
        val r = SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
        r.checkRecognitionSupport(request, context.mainExecutor, object : RecognitionSupportCallback {
            override fun onSupportResult(support: RecognitionSupport) {
                val there = support.installedOnDeviceLanguages.any { it.startsWith(language.take(2)) }
                if (!there) r.triggerModelDownload(request)
                r.destroy()
                answer(if (there) Where.HERE else Where.LOADS)
            }

            override fun onError(error: Int) { // it does not know
                r.destroy()
                answer(Where.HERE)
            }
        })
    }

    /**
     * [heard] gets the sentence and what it could be instead, the best one first, or nothing if nobody has said anything.
     * [failed] gets the reason if the phone cannot listen.
     */
    fun listen(failed: (String) -> Unit, heard: (List<String>) -> Unit) {
        stop()
        if (!ready) return failed(problem)
        audio.requestAudioFocus(focus) // otherwise it would hear the music
        val r = if (Build.VERSION.SDK_INT >= 31 && here) SpeechRecognizer.createOnDeviceSpeechRecognizer(context) else SpeechRecognizer.createSpeechRecognizer(context)
        recognizer = r
        fun end(then: () -> Unit) {
            if (recognizer !== r) return
            stop()
            then()
        }
        r.setRecognitionListener(object : RecognitionListener {
            override fun onResults(results: Bundle) = end {
                val all = results.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION).orEmpty().filter(String::isNotBlank)
                WalkService.note("hears: $all")
                heard(all)
            }
            override fun onError(error: Int) = end {
                when (error) {
                    SpeechRecognizer.ERROR_NO_MATCH, SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> heard(emptyList())
                    SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT -> failed(context.getString(R.string.ear_network))
                    SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED, SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE -> {
                        check {}
                        failed(context.getString(R.string.ear_language))
                    }
                    else -> failed(context.getString(R.string.ear_error, error))
                }
            }

            override fun onReadyForSpeech(params: Bundle?) = Unit
            override fun onBeginningOfSpeech() = Unit
            override fun onRmsChanged(rmsdB: Float) = Unit
            override fun onBufferReceived(buffer: ByteArray?) = Unit
            override fun onEndOfSpeech() = Unit
            override fun onPartialResults(partialResults: Bundle?) = Unit
            override fun onEvent(eventType: Int, params: Bundle?) = Unit
        })
        r.startListening(request)
    }

    fun stop() {
        val r = recognizer ?: return
        recognizer = null
        r.destroy()
        audio.abandonAudioFocusRequest(focus)
    }
}

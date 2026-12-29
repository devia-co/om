package co.devia.om

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import kotlin.concurrent.thread

/** Where the sound of a voice note comes from. The tests have one of their own. */
interface Microphone {
    /** Samples a second. */
    val sampleRate: Int

    /**
     * Starts listening, and hands over what is heard piece by piece, on a
     * thread of its own, until [stop]. False if it cannot listen.
     */
    fun listen(heard: (ShortArray) -> Unit): Boolean

    /** Stops listening. Nothing is handed over after this returns. */
    fun stop()
}

/** The phone's microphone: one channel, sixteen bits a sample (ADR 0029, ADR 0044). */
class PhoneMicrophone(private val context: Context) : Microphone {
    override val sampleRate = 48_000

    @Volatile private var listening = false
    private var listener: Thread? = null

    override fun listen(heard: (ShortArray) -> Unit): Boolean {
        if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            return false
        }
        val least = AudioRecord.getMinBufferSize(sampleRate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        if (least <= 0) return false
        val recorder =
            runCatching {
                AudioRecord(
                    MediaRecorder.AudioSource.MIC,
                    sampleRate,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    // Room for a second, so that a busy moment loses nothing.
                    maxOf(least, sampleRate * 2),
                )
            }.getOrNull() ?: return false
        if (recorder.state != AudioRecord.STATE_INITIALIZED) {
            recorder.release()
            return false
        }
        recorder.startRecording()
        listening = true
        listener =
            thread(name = "microphone") {
                // A fifth of a second at a time: how often the screen moves.
                val piece = ShortArray(sampleRate / 5)
                while (listening) {
                    val read = recorder.read(piece, 0, piece.size)
                    if (read < 0) break
                    if (read > 0) heard(piece.copyOf(read))
                }
                recorder.stop()
                recorder.release()
            }
        return true
    }

    override fun stop() {
        listening = false
        listener?.join(STOP_MILLISECONDS)
        listener = null
    }

    private companion object {
        const val STOP_MILLISECONDS = 1_000L
    }
}

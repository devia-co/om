package co.devia.om

import android.media.MediaPlayer
import java.io.File

/** What plays a voice note. The tests have one of their own. Used from the main thread. */
interface Player {
    /** Starts playing a recording, and says when it has played to its end. False if it cannot be played. */
    fun play(recording: File, ended: () -> Unit): Boolean

    /** Stops what is playing, if anything is. */
    fun stop()
}

/** The phone's own player, which reads FLAC. */
class PhonePlayer : Player {
    private var playing: MediaPlayer? = null

    override fun play(recording: File, ended: () -> Unit): Boolean {
        stop()
        val player = MediaPlayer()
        val started =
            runCatching {
                player.setDataSource(recording.path)
                player.setOnCompletionListener {
                    stop()
                    ended()
                }
                player.prepare()
                player.start()
            }.isSuccess
        if (started) playing = player else player.release()
        return started
    }

    override fun stop() {
        playing?.let { player ->
            runCatching { player.stop() }
            player.release()
        }
        playing = null
    }
}

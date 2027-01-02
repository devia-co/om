package co.devia.om

import android.annotation.SuppressLint
import android.os.Handler
import android.os.Looper
import android.webkit.JavascriptInterface
import android.view.ViewGroup
import android.webkit.WebView
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import co.devia.om.core.PlayerAsk
import co.devia.om.core.PlayerSaid
import co.devia.om.core.Span
import co.devia.om.core.Video
import co.devia.om.core.clock
import co.devia.om.core.playerAsk
import co.devia.om.core.playerOrigin
import co.devia.om.core.playerPage
import co.devia.om.core.playerSaid
import co.devia.om.core.standInPlayerPage

/** How long the stand-in video of the tests' build is. */
private const val STAND_IN_LENGTH_MS = 120_000u

/**
 * A video being played, as the screen sees it: how long it is, where it
 * is, and the stretch the person has marked. The page in the web view does
 * the playing; what it says and what it is asked are the shared core's.
 */
class Watching {
    var lengthMs by mutableStateOf<UInt?>(null)
        private set
    var atMs by mutableStateOf(0u)
        private set
    var playing by mutableStateOf(false)
        private set

    /** It will not play here. */
    var refused by mutableStateOf(false)
        private set

    /** Whether the video's captions are shown. They are not until asked. */
    var captions by mutableStateOf(false)
        private set

    /** Where the marked stretch starts and ends, once marked. */
    var fromMs by mutableStateOf<UInt?>(null)
        private set
    var toMs by mutableStateOf<UInt?>(null)
        private set

    internal var web: WebView? = null

    /** The marked stretch, for a note to be about. */
    val marked: Span?
        get() = fromMs?.let { Span(it, toMs) }

    fun ask(ask: PlayerAsk) {
        web?.evaluateJavascript(playerAsk(ask), null)
    }

    /** Shows the captions, or stops showing them. */
    fun toggleCaptions() {
        captions = !captions
        ask(PlayerAsk.Captions(captions))
    }

    /** A stretch starts here. An end before it no longer holds. */
    fun markStart() {
        fromMs = atMs
        if (toMs?.let { it <= atMs } == true) toMs = null
    }

    /** A stretch ends here, if it started earlier. */
    fun markEnd() {
        val from = fromMs ?: return
        if (atMs > from) toMs = atMs
    }

    fun clearMarks() {
        fromMs = null
        toMs = null
    }

    /** Goes to a stretch and plays it. */
    fun go(span: Span) {
        ask(PlayerAsk.Seek(span.fromMs))
        ask(PlayerAsk.Play)
    }

    internal fun heard(message: String) {
        when (val said = playerSaid(message)) {
            is PlayerSaid.Ready -> lengthMs = said.lengthMs
            is PlayerSaid.At -> {
                atMs = said.atMs
                playing = said.playing
            }
            is PlayerSaid.Refused -> refused = true
            null -> Unit
        }
    }
}

/** What the page calls to say something. It is called off the main thread. */
private class Host(private val watching: Watching) {
    private val main = Handler(Looper.getMainLooper())

    @JavascriptInterface
    fun tell(message: String) {
        main.post { watching.heard(message) }
    }
}

/** `1:23`, or `1:23 – 2:05` for a stretch with an end. */
fun stretch(span: Span): String = span.toMs?.let { "${clock(span.fromMs)} – ${clock(it)}" } ?: clock(span.fromMs)

/**
 * The video and om's own controls under it: play and pause, where it is,
 * and the two buttons that mark the stretch a note will be about.
 */
// The page is the shared core's own and loads nothing but the player.
@SuppressLint("SetJavaScriptEnabled")
@Composable
fun VideoPlayer(video: Video, watching: Watching, onOpenOutside: () -> Unit) {
    Column(Modifier.fillMaxWidth().testTag("player")) {
        AndroidView(
            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f),
            factory = { context ->
                WebView(context).apply {
                    // A web view is as large as the place it is given. Left to itself
                    // it takes the page to be of no height, and a page that fills
                    // "all the height" then draws nothing: sound, and no picture.
                    layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
                    settings.javaScriptEnabled = true
                    settings.mediaPlaybackRequiresUserGesture = false
                    addJavascriptInterface(Host(watching), "omHost")
                    val page =
                        if (BuildConfig.STAND_IN_PLAYER) standInPlayerPage(video, STAND_IN_LENGTH_MS) else playerPage(video)
                    loadDataWithBaseURL(playerOrigin(), page, "text/html", "utf-8", null)
                    watching.web = this
                }
            },
        )
        DisposableEffect(watching) {
            onDispose {
                watching.web?.destroy()
                watching.web = null
            }
        }
        val length = watching.lengthMs
        if (watching.refused) {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(stringResource(R.string.video_refused), modifier = Modifier.weight(1f).testTag("player.refused"))
                TextButton(onClick = onOpenOutside) { Text(stringResource(R.string.open_outside)) }
            }
        } else if (length != null) {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(
                    onClick = { watching.ask(if (watching.playing) PlayerAsk.Pause else PlayerAsk.Play) },
                    modifier = Modifier.testTag("player.toggle"),
                ) {
                    Text(stringResource(if (watching.playing) R.string.pause else R.string.play_video))
                }
                // Ten seconds back and ten on (issue 161).
                TextButton(
                    onClick = { watching.ask(PlayerAsk.Skip(-10_000)) },
                    modifier = Modifier.testTag("player.back"),
                ) { Text(stringResource(R.string.skip_back)) }
                TextButton(
                    onClick = { watching.ask(PlayerAsk.Skip(10_000)) },
                    modifier = Modifier.testTag("player.forward"),
                ) { Text(stringResource(R.string.skip_forward)) }
                Slider(
                    value = watching.atMs.toFloat(),
                    onValueChange = { watching.ask(PlayerAsk.Seek(it.toLong().toUInt())) },
                    valueRange = 0f..length.toFloat().coerceAtLeast(1f),
                    modifier = Modifier.weight(1f).testTag("player.where"),
                )
                Text(
                    "${clock(watching.atMs)} / ${clock(length)}",
                    style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.testTag("player.clock"),
                )
            }
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(onClick = watching::markStart, modifier = Modifier.testTag("player.start")) {
                    Text(stringResource(R.string.mark_start))
                }
                TextButton(
                    onClick = watching::markEnd,
                    enabled = watching.fromMs?.let { watching.atMs > it } == true,
                    modifier = Modifier.testTag("player.end"),
                ) {
                    Text(stringResource(R.string.mark_end))
                }
                watching.marked?.let {
                    Text(
                        stretch(it),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.weight(1f).testTag("player.marked"),
                    )
                    TextButton(onClick = watching::clearMarks, modifier = Modifier.testTag("player.clear")) {
                        Text(stringResource(R.string.mark_clear))
                    }
                } ?: Spacer(Modifier.weight(1f))
                // Said in full when on, so that the state is read and not guessed.
                TextButton(onClick = watching::toggleCaptions, modifier = Modifier.testTag("player.captions")) {
                    Text(stringResource(if (watching.captions) R.string.captions_on else R.string.captions_off))
                }
            }
        } else {
            Text(
                stringResource(R.string.video_loading),
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier.padding(16.dp),
            )
        }
    }
}

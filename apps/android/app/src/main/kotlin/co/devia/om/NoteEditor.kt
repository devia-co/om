package co.devia.om

import android.annotation.SuppressLint
import android.app.Activity
import android.content.ContextWrapper
import android.content.Context
import android.graphics.Color
import android.os.Handler
import android.os.Looper
import android.view.inputmethod.InputMethodManager
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import co.devia.om.core.EditorSaid
import co.devia.om.core.editorPage
import co.devia.om.core.editorSaid
import co.devia.om.core.playerOrigin
import kotlinx.coroutines.delay

/** How long the editor's page is given to start before the screen says it has not. */
private const val EDITOR_STARTS_WITHIN = 5_000L

/** What the editor's page calls to say something. It is called off the main thread. */
private class EditorHost(private val heard: (EditorSaid) -> Unit) {
    private val main = Handler(Looper.getMainLooper())

    @JavascriptInterface
    fun tell(message: String) {
        val said = editorSaid(message) ?: return
        main.post { heard(said) }
    }
}

/** A web view showing the shared core's page for a note: to be written in, or only read. */
// The page is the shared core's own and loads nothing from anywhere.
@SuppressLint("SetJavaScriptEnabled")
private fun page(
    context: Context,
    text: String,
    editable: Boolean,
    dark: Boolean,
    heard: (WebView, EditorSaid) -> Unit,
): WebView =
    WebView(context).apply {
        settings.javaScriptEnabled = true
        setBackgroundColor(Color.TRANSPARENT)
        isVerticalScrollBarEnabled = editable
        addJavascriptInterface(EditorHost { heard(this, it) }, "omHost")
        loadDataWithBaseURL(playerOrigin(), editorPage(text, editable, dark), "text/html", "utf-8", null)
    }

/** Brings the on-screen keyboard up for what is being typed in `view`. */
private fun keyboardFor(view: WebView) {
    view.requestFocus()
    view.context.getSystemService(InputMethodManager::class.java).showSoftInput(view, InputMethodManager.SHOW_IMPLICIT)
    // The window's own way of asking, which some phones heed when the other is not.
    generateSequence(view.context) { (it as? ContextWrapper)?.baseContext }
        .filterIsInstance<Activity>()
        .firstOrNull()
        ?.let { WindowCompat.getInsetsController(it.window, view).show(WindowInsetsCompat.Type.ime()) }
}

/**
 * A whole screen to write a note in: what is typed is Markdown, shown as it
 * will look. It is added when the person says so, and not before.
 */
@Composable
fun WriteNote(onAdd: (String) -> Unit, onCancel: () -> Unit, changing: String? = null) {
    // Kept when the phone is turned: the page starts again with it. A note
    // being changed starts with what it says.
    var text by rememberSaveable { mutableStateOf(changing.orEmpty()) }
    // Over everything else on the screen, and left by the back button too.
    // (A dialog of the whole screen showed nothing on the phone.)
    BackHandler(onBack = onCancel)
    run {
        Surface(modifier = Modifier.fillMaxSize()) {
            // Clear of the keyboard, so that what is being typed shows.
            Column(Modifier.fillMaxSize().safeDrawingPadding()) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TextButton(onClick = onCancel, modifier = Modifier.testTag("note.cancel")) {
                        Text(stringResource(R.string.cancel))
                    }
                    Text(
                        stringResource(if (changing == null) R.string.write_note else R.string.change_note),
                        style = MaterialTheme.typography.titleMedium,
                        modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
                    )
                    TextButton(
                        onClick = { onAdd(text) },
                        // A change is one only if something is different.
                        enabled = text.isNotBlank() && text.trim() != changing?.trim(),
                        modifier = Modifier.testTag("note.add"),
                    ) {
                        Text(stringResource(if (changing == null) R.string.add else R.string.save))
                    }
                }
                HorizontalDivider()
                val start = remember { text }
                // Said when the page has not started after a while, so that
                // a screen nothing can be typed in explains itself.
                var late by remember { mutableStateOf(false) }
                LaunchedEffect(Unit) {
                    delay(EDITOR_STARTS_WITHIN)
                    late = true
                }
                // The page is told what it is drawn on: it cannot see it.
                val dark = isSystemInDarkTheme()
                // Whether the page can be typed in yet, which a test waits for.
                var ready by remember { mutableStateOf(false) }
                if (late && !ready) {
                    Text(
                        stringResource(R.string.editor_did_not_start),
                        color = MaterialTheme.colorScheme.error,
                        modifier = Modifier.padding(16.dp).testTag("note.editor.late"),
                    )
                }
                AndroidView(
                    modifier = Modifier.fillMaxWidth().weight(1f).testTag(if (ready) "note.editor" else "note.editor.loading"),
                    factory = { context ->
                        page(context, start, editable = true, dark = dark) { view, said ->
                            when (said) {
                                is EditorSaid.Changed -> text = said.text
                                // Ready to be typed in at once, with the keyboard up.
                                is EditorSaid.Ready -> {
                                    ready = true
                                    view.requestFocus()
                                    // The keyboard is asked for once the page has put
                                    // the cursor in the text: asked before, a phone
                                    // may find nothing to type in and show none.
                                    view.evaluateJavascript("om.focus()") {
                                        view.post { keyboardFor(view) }
                                    }
                                }
                                is EditorSaid.Height -> Unit
                            }
                        }
                    },
                    onRelease = WebView::destroy,
                )
            }
        }
    }
}

/** A note that was written, shown as it looks and as tall as it is. */
@Composable
fun NoteShown(text: String, modifier: Modifier = Modifier) {
    var height by remember(text) { mutableIntStateOf(0) }
    val dark = isSystemInDarkTheme()
    AndroidView(
        modifier =
            modifier
                .fillMaxWidth()
                // One line's worth until the page has said how tall it is.
                .height(if (height > 0) height.dp else 24.dp)
                .semantics { contentDescription = text },
        factory = { context ->
            page(context, text, editable = false, dark = dark) { _, said ->
                if (said is EditorSaid.Height) height = said.px.toInt()
            }
        },
        onRelease = WebView::destroy,
    )
}

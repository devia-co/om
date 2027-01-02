package co.devia.om

import android.Manifest
import android.app.NotificationManager
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.view.inputmethod.InputMethodManager
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.performScrollToNode
import android.content.Intent
import android.view.KeyEvent
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.performTextReplacement
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.Lifecycle
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import co.devia.om.core.Client
import co.devia.om.core.NewEntry
import java.io.File
import java.nio.ByteBuffer
import java.util.Locale
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import kotlin.concurrent.thread
import kotlin.math.sin
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The app on a phone or an emulator, against the real server program with a
 * real database (ADR 0041). The app is built to talk to that server
 * (`-Pom.server`), and the secret of its authenticator comes in as the
 * argument `secret`.
 *
 * One journey, because the server takes each code once: a second sign-in
 * would have to wait half a minute for the next code.
 *
 * The phone's own picker and camera are not driven here: they are other
 * apps' screens. The picture comes in where they would hand it over.
 */
@RunWith(AndroidJUnit4::class)
class EndToEndTest {
    @get:Rule
    val screen = createAndroidComposeRule<MainActivity>()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val secret = InstrumentationRegistry.getArguments().getString("secret")!!
    private val sessions = KeystoreSessions(instrumentation.targetContext)

    @Test
    fun aPersonSignsInReadsSearchesAddsListensAnnotatesAndSignsOut() {
        // Signing in: nothing to send until there are six digits.
        waitFor("signin.code")
        screen.onNodeWithTag("signin.submit").assertIsNotEnabled()
        screen.onNodeWithTag("signin.code").performTextInput("12345")
        screen.onNodeWithTag("signin.submit").assertIsNotEnabled()
        look()

        // A wrong code is said to be wrong.
        val right = code(System.currentTimeMillis())
        screen.onNodeWithTag("signin.code").performTextReplacement(if (right == "000000") "111111" else "000000")
        screen.onNodeWithTag("signin.submit").performClick()
        waitFor("signin.problem")
        screen.onNodeWithText("That code is not right. Wait for the next one and try again.").assertIsDisplayed()
        look()

        // The right one opens the timeline, which is empty.
        screen.onNodeWithTag("signin.code").performTextReplacement(code(System.currentTimeMillis()))
        screen.onNodeWithTag("signin.submit").performClick()
        waitFor("timeline.empty")
        screen.onNodeWithText("Nothing here yet.").assertIsDisplayed()
        look()

        // Three notes arrive from elsewhere; refreshing shows them, newest first.
        val token = sessions.load()!!
        runBlocking {
            val server = Client(BuildConfig.SERVER)
            listOf("Comprar pão e leite", "Quadro da reunião de segunda", "The error shows after login").forEachIndexed { number, words ->
                server.createEntry(
                    NewEntry(
                        id = "019b0000-0000-7000-8000-00000000000${number + 1}",
                        kind = "text",
                        occurredAt = 1798556400000 + number * 60_000,
                        blobHash = null,
                        body = words,
                        parentId = null,
                    ),
                    token,
                )
            }
        }
        screen.onNodeWithTag("timeline.refresh").performClick()
        waitForEntries(3)
        screen.onNodeWithText("Comprar pão e leite").assertIsDisplayed()
        screen.onNodeWithText("The error shows after login").assertIsDisplayed()
        look()

        // Searching, without the accent the note was written with.
        screen.onNodeWithTag("timeline.search").performTextInput("reuniao")
        waitForEntries(1)
        screen.onNodeWithText("Quadro da reunião de segunda").assertIsDisplayed()
        look()
        screen.onNodeWithTag("timeline.search").performTextReplacement("nothing says this")
        waitFor("timeline.empty")
        screen.onNodeWithText("No entry mentions that.").assertIsDisplayed()
        look()
        screen.onNodeWithTag("timeline.search").performTextClearance()
        // The keyboard away: with it up the screen stays above it, and
        // fewer rows fit than this counts.
        keyboardAway()
        waitForEntries(3)

        // What can be added is behind one button, offered one under the
        // other. Writing a note: it goes to the head of the timeline.
        screen.onNodeWithTag("add").performClick()
        waitFor("add.note")
        for (offered in listOf("add.record", "add.pictures", "add.photograph", "add.note")) {
            screen.onNodeWithTag(offered).assertIsDisplayed()
        }
        look()
        screen.onNodeWithTag("add.note").performClick()
        // A whole screen to write in, which shows Markdown as it will look.
        // Nothing can be added until something is written.
        // The editor takes the keyboard by itself once its page is ready.
        waitFor("note.editor")
        screen.onNodeWithTag("note.add").assertIsNotEnabled()
        look()
        // Typed as a keyboard would: a heading, then a line under it.
        instrumentation.sendStringSync("# Escrita no telefone")
        instrumentation.sendKeyDownUpSync(KeyEvent.KEYCODE_ENTER)
        instrumentation.sendStringSync("com um titulo")
        screen.waitUntil(LONGEST_WAIT) {
            screen.onAllNodes(hasTestTag("note.add") and isEnabled()).fetchSemanticsNodes().isNotEmpty()
        }
        look()
        screen.onNodeWithTag("note.add").performClick()
        waitForEntries(4)
        // Its row reads on one line, without the sign of the heading.
        screen.onNodeWithText("Escrita no telefone com um titulo", substring = true).assertIsDisplayed()
        look()

        // A picture, as the gallery or the camera would hand it over: it is
        // shown first, and only added once the person has looked and said so.
        val picture = File(instrumentation.targetContext.cacheDir, "picture.png")
        picture.outputStream().use { file ->
            val drawn = Bitmap.createBitmap(640, 360, Bitmap.Config.ARGB_8888)
            drawn.eraseColor(Color.rgb(31, 122, 92))
            drawn.compress(Bitmap.CompressFormat.PNG, 100, file)
        }
        val om = (instrumentation.targetContext.applicationContext as OmApplication).om
        // Let go of: nothing is added.
        om.offer(listOf(Uri.fromFile(picture)), taken = false)
        waitFor("offered.picture")
        // The question says how many, as a number.
        screen.onNodeWithText("Add 1 picture?").assertIsDisplayed()
        look()
        screen.onNodeWithTag("offered.discard").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithTag("offered").fetchSemanticsNodes().isEmpty() }
        screen.onAllNodesWithTag("timeline.picture").assertCountEquals(0)
        screen.onAllNodesWithTag("timeline.unsent").assertCountEquals(0)
        // Added: it is sent, and shown in the timeline once fetched back.
        om.offer(listOf(Uri.fromFile(picture)), taken = false)
        waitFor("offered.picture")
        // Two ways to add it: as it is, or to be described as well.
        screen.onNodeWithTag("offered.adddescribed").assertIsDisplayed()
        screen.onNodeWithTag("offered.add").performClick()
        // Not by counting rows: the list only has the rows that fit on the
        // screen, and the picture takes the room of several.
        waitFor("timeline.picture")
        look()

        // The picture by itself. It was added without being described, so
        // nothing has read it; asked to, the server reads it, and what it
        // shows appears under it in words.
        screen.onAllNodesWithTag("timeline.entry").onFirst().performClick()
        waitFor("detail")
        waitFor("detail.describe")
        screen.onAllNodesWithTag("detail.description").assertCountEquals(0)
        look()
        screen.onNodeWithTag("detail.describe").performScrollTo().performClick()
        // The words are folded away until asked for.
        waitFor("detail.showdescription")
        screen.onAllNodesWithTag("detail.description").assertCountEquals(0)
        screen.onNodeWithTag("detail.showdescription").performScrollTo().performClick()
        waitFor("detail.description")
        screen.onNodeWithText("A sketch of making tea: the kettle fills the teapot.").assertExists()
        screen.onNodeWithText("Unsure: a word under the teapot").assertExists()
        // The diagram is drawn again only on request.
        screen.onAllNodesWithTag("detail.diagram").assertCountEquals(0)
        screen.onNodeWithTag("detail.compare").performScrollTo().performClick()
        waitFor("detail.diagram")
        look()
        screen.onNodeWithTag("detail.back").performClick()
        waitFor("timeline.list")

        // Something that is no picture is said to be none, and not kept.
        picture.writeText("a letter")
        (instrumentation.targetContext.applicationContext as OmApplication).om.addPictures(listOf(Uri.fromFile(picture)))
        waitFor("timeline.problem")
        screen.onNodeWithText("That is not a picture om can take: JPEG, PNG, WebP or HEIC.").assertIsDisplayed()
        screen.onAllNodesWithTag("timeline.unsent").assertCountEquals(0)
        look()

        // A voice note. The sound comes from the test, not from a microphone:
        // the screen says how long it has been, and stopping adds it.
        instrumentation.uiAutomation.grantRuntimePermission(
            instrumentation.targetContext.packageName,
            Manifest.permission.RECORD_AUDIO,
        )
        // Allowed beforehand too: showing that om is listening, which the
        // phone would otherwise ask about in the middle of the recording.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(
                instrumentation.targetContext.packageName,
                Manifest.permission.POST_NOTIFICATIONS,
            )
        }
        (instrumentation.targetContext.applicationContext as OmApplication).om.microphone = Tone()
        choose("add.record")
        waitFor("record.stop")
        // While it records, the phone shows that om is listening: that is
        // the service which keeps it going with om off the screen.
        screen.waitUntil(LONGEST_WAIT) { saysItIsListening() }
        // Off the screen for a while, and back: still recording, and the
        // time has gone on.
        screen.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        Thread.sleep(OFF_SCREEN_MILLISECONDS)
        assertEquals(true, saysItIsListening())
        screen.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitFor("record.stop")
        screen.waitUntil(LONGEST_WAIT) {
            (2..9).any { screen.onAllNodesWithText("0:0$it").fetchSemanticsNodes().isNotEmpty() }
        }
        look()
        screen.onNodeWithTag("record.stop").performClick()
        // Stopped, it is not in the log yet: it waits, to be listened to.
        waitFor("review.add")
        // No longer recording, the phone no longer says it is.
        screen.waitUntil(LONGEST_WAIT) { !saysItIsListening() }
        assertEquals(0 to 0, unsent() to voiceNotes())
        // The phone's own player has to accept what was recorded.
        screen.onNodeWithTag("review.play").performClick()
        screen.waitUntil(LONGEST_WAIT) {
            screen.onAllNodesWithText("Stop").fetchSemanticsNodes().isNotEmpty() ||
                screen.onAllNodesWithTag("review.problem").fetchSemanticsNodes().isNotEmpty()
        }
        screen.onNodeWithTag("review.problem").assertDoesNotExist()
        look()
        // Thrown away: nothing is added.
        screen.onNodeWithTag("review.discard").performClick()
        waitFor("add")
        screen.waitForIdle()
        assertEquals(0 to 0, unsent() to voiceNotes())
        // Recorded again, and added this time.
        choose("add.record")
        waitFor("record.stop")
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("0:01").fetchSemanticsNodes().isNotEmpty() }
        screen.onNodeWithTag("record.stop").performClick()
        waitFor("review.add")
        screen.onNodeWithTag("review.add").performClick()
        waitFor("add")
        // Sent, and at the head of the timeline, its text still to come.
        screen.waitUntil(LONGEST_WAIT) { unsent() == 0 && voiceNotes() == 1 }
        look()

        // One that is cancelled leaves nothing.
        choose("add.record")
        waitFor("record.cancel")
        screen.onNodeWithTag("record.cancel").performClick()
        waitFor("add")
        screen.waitForIdle()
        assertEquals(0 to 1, unsent() to voiceNotes())
        look()

        // The voice note by itself. Hearing it: the app fetches the recording
        // and hands it to what plays it, which in this test makes no sound.
        screen.onAllNodesWithTag("timeline.entry").onFirst().performClick()
        waitFor("detail")
        // First with the phone's own player: it has to accept the file the
        // core made. Either it starts, or the screen says it could not.
        screen.onNodeWithTag("listen").performClick()
        screen.waitUntil(LONGEST_WAIT) {
            screen.onAllNodesWithText("Stop").fetchSemanticsNodes().isNotEmpty() ||
                screen.onAllNodesWithTag("detail.problem").fetchSemanticsNodes().isNotEmpty()
        }
        screen.onNodeWithTag("detail.problem").assertDoesNotExist()
        look()
        screen.onNodeWithTag("listen").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("Play").fetchSemanticsNodes().size == 1 }
        // Then with one that makes no sound and says what it was handed.
        val player = Silent()
        (instrumentation.targetContext.applicationContext as OmApplication).om.player = player
        screen.onNodeWithTag("listen").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("Stop").fetchSemanticsNodes().size == 1 }
        assertEquals("fLaC", player.heard)
        look()
        screen.onNodeWithTag("listen").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("Play").fetchSemanticsNodes().size == 1 }

        // It is put in a scope, which the server then knows, and taken out.
        screen.onNodeWithTag("detail.scope.set").assertIsNotEnabled()
        screen.onNodeWithTag("detail.scope").performTextInput("horta")
        screen.onNodeWithTag("detail.scope.set").performClick()
        keyboardAway()
        screen.waitUntil(LONGEST_WAIT) { runBlocking { Client(BuildConfig.SERVER).scopes(token) } == listOf("horta") }
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("horta").fetchSemanticsNodes().isNotEmpty() }
        look()
        // Back in the timeline its scope can be the only one shown, and
        // then all of them again.
        screen.onNodeWithTag("detail.back").performClick()
        waitFor("timeline.list")
        val all = screen.onAllNodesWithTag("timeline.entry").fetchSemanticsNodes().size
        waitFor("timeline.scope.horta")
        screen.onNodeWithTag("timeline.scope.horta").performClick()
        waitForEntries(1)
        look()
        screen.onNodeWithTag("timeline.scope.all").performClick()
        waitForEntries(all)
        screen.onAllNodesWithTag("timeline.entry").onFirst().performClick()
        waitFor("detail")
        screen.onNodeWithTag("detail.scope").performTextClearance()
        screen.onNodeWithTag("detail.scope.set").performClick()
        keyboardAway()
        screen.waitUntil(LONGEST_WAIT) { runBlocking { Client(BuildConfig.SERVER).scopes(token) }.isEmpty() }

        // A note written about it, and one said about it.
        screen.onNodeWithTag("detail.add").assertIsNotEnabled()
        // A recording is not offered to be described: that is for pictures.
        screen.onAllNodesWithTag("detail.describe").assertCountEquals(0)
        screen.onNodeWithTag("detail.write").performTextInput("Sobre a gravação")
        screen.onNodeWithTag("detail.add").performClick()
        keyboardAway()
        screen.waitUntil(LONGEST_WAIT) { notesAbout() == 1 }
        screen.onNodeWithText("Sobre a gravação").assertIsDisplayed()
        look()
        screen.onNodeWithTag("add.record").performClick()
        waitFor("record.stop")
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("0:01").fetchSemanticsNodes().isNotEmpty() }
        screen.onNodeWithTag("record.stop").performClick()
        waitFor("review.add")
        screen.onNodeWithTag("review.add").performClick()
        screen.waitUntil(LONGEST_WAIT) { notesAbout() == 2 }
        look()
        screen.onNodeWithTag("detail.back").performClick()
        waitFor("timeline.list")
        // What is about an entry is with that entry, not in the timeline.
        screen.onAllNodesWithText("Sobre a gravação").assertCountEquals(0)
        look()

        // Another app shares something with om: the address in it is
        // offered, to keep or not. Not kept, this time.
        screen.runOnUiThread {
            screen.activity.startActivity(
                Intent(Intent.ACTION_SEND)
                    .setClass(screen.activity, MainActivity::class.java)
                    .setType("text/plain")
                    .putExtra(Intent.EXTRA_TEXT, "Olha isto https://youtu.be/aqz-KE-bpKQ?si=abc"),
            )
        }
        waitFor("link.address")
        screen.onNodeWithTag("link.address").assertTextContains("https://youtu.be/aqz-KE-bpKQ?si=abc")
        look()
        screen.onNodeWithText("Cancel").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithTag("link.address").fetchSemanticsNodes().isEmpty() }

        // A video worth keeping: added by its address, which is not taken
        // until it is one on the web.
        choose("add.link")
        waitFor("link.address")
        screen.onNodeWithTag("link.address").performTextInput("youtu.be/aqz-KE-bpKQ")
        screen.onNodeWithTag("link.add").assertIsNotEnabled()
        screen.onNodeWithTag("link.address").performTextReplacement("https://youtu.be/aqz-KE-bpKQ")
        screen.onNodeWithTag("link.words").performTextInput("Ver outra vez")
        look()
        screen.onNodeWithTag("link.add").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("Ver outra vez", substring = true).fetchSemanticsNodes().isNotEmpty() }
        look()

        // Opened, it plays inside the app, with om's own controls. In this
        // build a stand-in two minutes long plays, and nothing is asked of
        // YouTube.
        screen.onNodeWithText("Ver outra vez", substring = true).performClick()
        waitFor("player.clock")
        screen.onNodeWithText("0:00 / 2:00").assertIsDisplayed()
        screen.onNodeWithTag("player.end").assertIsNotEnabled()
        screen.onNodeWithTag("player.toggle").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("0:01 / 2:00").fetchSemanticsNodes().isNotEmpty() }

        // A stretch is marked with two buttons while it plays, and the note
        // written then is about that stretch.
        // Captions are off until asked for, and can be put away again.
        screen.onNodeWithTag("player.captions").performClick()
        look()
        screen.onNodeWithTag("player.captions").performClick()
        screen.onNodeWithTag("player.start").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("0:03 / 2:00").fetchSemanticsNodes().isNotEmpty() }
        screen.onNodeWithTag("player.end").performClick()
        waitFor("player.marked")
        screen.onNodeWithTag("player.toggle").performClick()
        look()
        // Ten seconds on, and ten back twice: the start is as far back as it goes.
        screen.onNodeWithTag("player.forward").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("0:1", substring = true).fetchSemanticsNodes().isNotEmpty() }
        screen.onNodeWithTag("player.back").performClick()
        screen.onNodeWithTag("player.back").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("0:00 / 2:00").fetchSemanticsNodes().isNotEmpty() }
        look()
        // The video stays at the top; what is under it is scrolled to.
        screen.onNodeWithTag("detail").performScrollToNode(hasTestTag("detail.write"))
        screen.onNodeWithTag("detail.write").performTextInput("Sobre este bocado")
        keyboardAway()
        screen.onNodeWithTag("detail.add").performClick()
        screen.waitUntil(LONGEST_WAIT) {
            runCatching { screen.onNodeWithTag("detail").performScrollToNode(hasTestTag("detail.note.span")) }.isSuccess
        }
        screen.onNodeWithText("Sobre este bocado").assertIsDisplayed()
        // The marks are gone once used.
        screen.onAllNodesWithTag("player.marked").assertCountEquals(0)
        // Touching the note's stretch plays the video from where it starts.
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("Play").fetchSemanticsNodes().isNotEmpty() }
        screen.onNodeWithTag("detail.note.span").performClick()
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithText("Pause").fetchSemanticsNodes().isNotEmpty() }
        look()
        screen.onNodeWithTag("detail.back").performClick()
        waitFor("timeline.list")

        // What the account keeps: asked of the server, and shown.
        screen.onNodeWithTag("timeline.menu").performClick()
        waitFor("timeline.usage")
        screen.onNodeWithTag("timeline.usage").performClick()
        waitFor("usage.counts")
        screen.onNodeWithTag("usage.kept").assertIsDisplayed()
        screen.onNodeWithTag("usage.tokens").assertIsDisplayed()
        look()
        screen.onNodeWithTag("usage.close").performClick()

        // A document: started from the same button, written where it is
        // shown with buttons for its form, and saved by itself.
        choose("add.document")
        waitFor("document.editor")
        look()
        screen.onNodeWithTag("format.heading2").performClick()
        instrumentation.sendStringSync("Plano do porto")
        // It is called by its first words as they are typed, then saved.
        screen.waitUntil(LONGEST_WAIT) {
            screen.onAllNodes(hasTestTag("document.title") and hasText("Plano do porto")).fetchSemanticsNodes().isNotEmpty()
        }
        waitFor("document.saved")
        look()
        screen.onNodeWithTag("document.done").performClick()
        waitFor("timeline.list")
        // Its row is called by its first words, and the server has the heading.
        screen.onNodeWithText("Plano do porto", substring = true).assertIsDisplayed()
        val kept = runBlocking { Client(BuildConfig.SERVER).entries(token, null, null) }
        assertEquals("## Plano do porto\n", kept.entries.first { it.kind == "document" }.body)
        look()

        // Signing out forgets the session, here and on the server.
        screen.onNodeWithTag("timeline.menu").performClick()
        waitFor("timeline.signout")
        screen.onNodeWithTag("timeline.signout").performClick()
        waitFor("signin.code")
        assertNull(sessions.load())
        val refused = runBlocking { runCatching { Client(BuildConfig.SERVER).entries(token, null, null) } }
        assertEquals("NotSignedIn", refused.exceptionOrNull()?.javaClass?.simpleName)
        look()
    }

    // Looked for among the parts of a row too: a row that can be touched
    // is one thing to the tests otherwise, and what is in it is not found.
    private fun waitFor(tag: String) {
        screen.waitUntil(LONGEST_WAIT) {
            screen.onAllNodesWithTag(tag, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
    }

    private fun notesAbout(): Int = screen.onAllNodesWithTag("detail.note").fetchSemanticsNodes().size

    private fun unsent(): Int = screen.onAllNodesWithTag("timeline.unsent").fetchSemanticsNodes().size

    /** Touches the button that adds, and then what to add. */
    private fun choose(what: String) {
        screen.onNodeWithTag("add").performClick()
        waitFor(what)
        screen.onNodeWithTag(what).performClick()
    }

    /** Whether the phone is showing that om is listening. */
    private fun saysItIsListening(): Boolean =
        instrumentation.targetContext
            .getSystemService(NotificationManager::class.java)
            .activeNotifications
            .any { it.id == RecordingService.NOTIFICATION }

    /** Recordings on screen whose text has not come: the server in the test produces none. */
    private fun voiceNotes(): Int =
        listOf("Transcribing…", "Voice note").sumOf { screen.onAllNodesWithText(it).fetchSemanticsNodes().size }

    private fun keyboardAway() {
        screen.runOnUiThread {
            val keyboard = screen.activity.getSystemService(InputMethodManager::class.java)
            keyboard.hideSoftInputFromWindow(screen.activity.window.decorView.windowToken, 0)
        }
        // Gone, and the screen back to its size, before anything is pressed:
        // a press aimed while the screen is still moving lands beside its mark.
        screen.waitUntil(LONGEST_WAIT) {
            val insets = ViewCompat.getRootWindowInsets(screen.activity.window.decorView)
            insets?.isVisible(WindowInsetsCompat.Type.ime()) != true
        }
        screen.waitForIdle()
    }

    private fun waitForEntries(count: Int) {
        screen.waitUntil(LONGEST_WAIT) { screen.onAllNodesWithTag("timeline.entry").fetchSemanticsNodes().size == count }
    }

    /** Holds the screen still for a moment, for whoever watches the video. */
    private fun look() {
        screen.waitForIdle()
        Thread.sleep(1_500)
    }

    /** What an authenticator app shows for the secret at a moment (RFC 6238). */
    private fun code(milliseconds: Long): String {
        val mac = Mac.getInstance("HmacSHA1")
        mac.init(SecretKeySpec(base32(secret), "HmacSHA1"))
        val sum = mac.doFinal(ByteBuffer.allocate(8).putLong(milliseconds / 30_000).array())
        val start = sum.last().toInt() and 0x0f
        val number = (ByteBuffer.wrap(sum, start, 4).int and 0x7fffffff) % 1_000_000
        return String.format(Locale.ROOT, "%06d", number)
    }

    private fun base32(text: String): ByteArray {
        val bytes = ArrayList<Byte>()
        var kept = 0
        var bits = 0
        for (letter in text.trimEnd('=')) {
            kept = (kept shl 5) or "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".indexOf(letter)
            bits += 5
            if (bits >= 8) {
                bits -= 8
                bytes.add((kept shr bits).toByte())
                kept = kept and ((1 shl bits) - 1)
            }
        }
        return bytes.toByteArray()
    }

    private companion object {
        const val LONGEST_WAIT = 30_000L
        const val OFF_SCREEN_MILLISECONDS = 2_000L
    }
}

/** A microphone that hears a steady tone, as fast as a real one would. */
private class Tone : Microphone {
    override val sampleRate = 16_000

    @Volatile private var listening = false
    private var listener: Thread? = null

    override fun listen(heard: (ShortArray) -> Unit): Boolean {
        listening = true
        listener =
            thread {
                while (listening) {
                    heard(ShortArray(sampleRate / 5) { (sin(it * 0.17) * 9_000).toInt().toShort() })
                    Thread.sleep(200)
                }
            }
        return true
    }

    override fun stop() {
        listening = false
        listener?.join()
        listener = null
    }
}

/** Plays nothing, and remembers how the recording it was given begins. */
private class Silent : Player {
    @Volatile var heard: String? = null

    override fun play(recording: File, ended: () -> Unit): Boolean {
        heard = recording.inputStream().use { String(it.readNBytes(4), Charsets.ISO_8859_1) }
        return true
    }

    override fun stop() = Unit
}

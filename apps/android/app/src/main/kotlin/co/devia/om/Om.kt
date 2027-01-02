package co.devia.om

import android.content.ContentValues
import android.content.Context
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import co.devia.om.core.App
import co.devia.om.core.sharedAddress
import co.devia.om.core.Entry
import co.devia.om.core.SessionStore
import co.devia.om.core.Span
import co.devia.om.core.State
import co.devia.om.core.Usage
import co.devia.om.core.Watcher
import co.devia.om.core.WebLink
import java.io.File
import java.nio.ByteBuffer
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/**
 * The shared core (ADR 0039), with what it says the screens should show as
 * something the screens can watch, and the phone's own part: reading a
 * picture the person chose, and making room in the gallery for a new
 * photograph. All the rules are in the core.
 *
 * The core works on threads of its own, which Android only lends to Kotlin
 * for the length of one call. So nothing of the app's runs on them: what the
 * core says is handed to the main thread, and what the screens ask for is
 * asked from a background thread of the app's.
 */
class Om(context: Context, server: String, sessions: SessionStore) {
    private val shown = Shown()
    private val resolver = context.contentResolver
    private val phone = context.applicationContext
    private val hearing = MutableStateFlow(false)
    private val looking = MutableStateFlow<Offered?>(null)
    private val cache = context.cacheDir
    private val sounding = MutableStateFlow<String?>(null)
    private val silent = MutableStateFlow<NotPlayed?>(null)
    private val app = App(server, File(context.filesDir, "unsent").path, sessions, shown)
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    init {
        // The tests' build asks its own server what a video is called, not YouTube.
        if (BuildConfig.STAND_IN_PLAYER) app.lookUpVideosAt(server)
    }
    private val main = Handler(Looper.getMainLooper())
    private val asked = HashSet<String>()
    private val decoded = MutableStateFlow<Map<String, ImageBitmap>>(emptyMap())

    /** Where a voice note's sound comes from. The tests put their own here. */
    @Volatile var microphone: Microphone = PhoneMicrophone(context.applicationContext)

    /** What plays a voice note. The tests put their own here. */
    @Volatile var player: Player = PhonePlayer()

    /** Whether a voice note is being recorded. While it is, a service keeps om listening off the screen. */
    val listening: StateFlow<Boolean> = hearing

    /** Pictures chosen or taken and not added yet: shown first, to be added or let go of. */
    val offered: StateFlow<Offered?> = looking

    /** The recording being played, by the hash of its file. */
    val playing: StateFlow<String?> = sounding

    /** What the account keeps and what was spent on it, as last asked. */
    val usage = MutableStateFlow<Usage?>(null)

    /** The server is being asked for it. */
    val askingUsage = MutableStateFlow(false)

    /** The scopes entries are in, as last asked. */
    val scopes = MutableStateFlow<List<String>>(emptyList())

    /** Why the last recording asked for was not played, if it was not. */
    val couldNotPlay: StateFlow<NotPlayed?> = silent

    /** What the screens should show. Empty until the core has said. */
    val state: StateFlow<State?> = shown.state

    /** The pictures fetched so far, small enough to show in a list, by the hash of their file. */
    val pictures: StateFlow<Map<String, ImageBitmap>> = decoded

    init {
        work.launch { app.start() }
    }

    fun signIn(code: String) {
        work.launch { app.signIn(code) }
    }

    fun refresh() {
        work.launch { app.refresh() }
    }

    fun search(words: String) {
        work.launch { app.search(words) }
    }

    fun loadMore() {
        work.launch { app.loadMore() }
    }

    fun signOut() {
        quiet()
        work.launch { app.signOut() }
    }

    /**
     * Starts a voice note: the core keeps what the microphone hears and says
     * how long it has been. False if the microphone cannot be used.
     * - `about`: the entry the note is said about, if it is about one.
     */
    fun startRecording(about: String? = null): Boolean {
        val microphone = microphone
        stopPlaying()
        app.startRecording(microphone.sampleRate.toUInt(), about)
        val listening = microphone.listen { app.heard(it.asList()) }
        if (listening) {
            hearing.value = true
            RecordingService.start(phone)
        } else {
            app.cancelRecording()
        }
        return listening
    }

    /**
     * Ends the voice note. It is not in the log yet: it waits, to be
     * listened to, and then added or thrown away (ADR 0053).
     */
    fun stopRecording() {
        microphone.stop()
        hearing.value = false
        app.finishRecording()
    }

    /** Plays the voice note that is waiting to be added. */
    fun playReviewed() {
        stopPlaying()
        work.launch {
            val recording =
                runCatching { app.reviewed()?.let { File(cache, "reviewing.flac").apply { writeBytes(it) } } }.getOrNull()
            main.post {
                val started = recording != null && player.play(recording) { sounding.value = null }
                sounding.value = if (started) REVIEWED else null
                silent.value = if (started) null else NotPlayed.NOT_ACCEPTED
            }
        }
    }

    /** Adds the voice note that is waiting to the log. */
    fun keepReviewed() {
        stopPlaying()
        work.launch { app.keepReviewed() }
    }

    /** Throws away the voice note that is waiting. */
    fun discardReviewed() {
        stopPlaying()
        app.discardReviewed()
    }

    /** Ends the voice note and throws it away. */
    fun cancelRecording() {
        microphone.stop()
        hearing.value = false
        app.cancelRecording()
    }

    /** Stops listening, whatever became of the recording: the microphone is never left on. */
    fun quiet() {
        microphone.stop()
        hearing.value = false
        stopPlaying()
    }

    /** - `about`: the entry the note is written about, if it is about one. */
    fun addNote(words: String, about: String? = null, span: Span? = null) {
        work.launch { app.addNoteAbout(words, about, span) }
    }

    /** Adds an address on the web, such as a video, with words about it if any. */
    /**
     * What the video at an address is called and who made it, to show before
     * it is kept: what another app shares is sometimes the advertisement.
     */
    suspend fun aboutLink(address: String): WebLink? = work.async { app.aboutLink(address) }.await()

    fun addLink(address: String, words: String) {
        work.launch { app.addLink(address, words) }
    }

    /**
     * The address another app shared, waiting for the person to say whether
     * to keep it. What was shared without an address in it is let go.
     */
    val shared = MutableStateFlow<String?>(null)

    fun share(text: String) {
        shared.value = sharedAddress(text)
    }

    // Both are asked of the core from this class's own work, as everything
    // else is, and only waited for by the screen: a screen that stops
    // waiting (the text changed again, or it was left) does not stop a
    // save half way, which the core's calls do not survive.

    /** Starts a document, and says which entry it is once the server has it. */
    suspend fun startDocument(): String? = work.async { app.startDocument() }.await()

    /** Makes a document say `text`, and says whether the server has it. */
    suspend fun saveDocument(id: String, text: String): Boolean = work.async { app.writeDocument(id, text) }.await()

    /** Saves a document on the way out of its screen, which does not wait. */
    fun saveDocumentLeaving(id: String, text: String) {
        work.launch { app.writeDocument(id, text) }
    }

    /** Puts an entry in a scope, or in none when no name is given. */
    fun putInScope(id: String, scope: String?) {
        work.launch {
            app.putInScope(id, scope)
            scopes.value = app.scopes()
        }
    }

    /** Asks the server which scopes entries are in. */
    fun askScopes() {
        work.launch { scopes.value = app.scopes() }
    }

    /** Shows only the entries in a scope, or all of them when none is named. */
    fun showScope(scope: String?) {
        work.launch { app.showScope(scope) }
    }

    /** Asks the server what the account keeps and what was spent on it. */
    fun askUsage() {
        usage.value = null
        askingUsage.value = true
        work.launch {
            usage.value = app.usage()
            askingUsage.value = false
        }
    }

    /** What the timeline lists: not the notes about another entry. */
    fun rows(): List<Entry> = app.rows()

    /** What has been written or said about an entry, oldest first. */
    fun notesAbout(id: String): List<Entry> = app.notesAbout(id)

    /** Plays a voice note, fetching it first. Call from the main thread. */
    fun play(hash: String) {
        stopPlaying()
        work.launch {
            val recording =
                runCatching { app.file(hash)?.let { File(cache, "playing.flac").apply { writeBytes(it) } } }.getOrNull()
            main.post {
                val started = recording != null && player.play(recording) { sounding.value = null }
                sounding.value = if (started) hash else null
                silent.value =
                    when {
                        recording == null -> NotPlayed.NOT_FETCHED
                        !started -> NotPlayed.NOT_ACCEPTED
                        else -> null
                    }
            }
        }
    }

    /** Stops the voice note being played. Call from the main thread. */
    fun stopPlaying() {
        player.stop()
        sounding.value = null
        silent.value = null
    }

    /**
     * Adds pictures the person chose, or the photograph just taken. One that
     * cannot be read is given to the core empty, which says it is no picture.
     */
    /**
     * Shows pictures before they are added: nothing goes into the log, which
     * keeps everything, until the person has looked and said so.
     * - `taken`: whether om's camera button took them just now. Let go of,
     *   such a photograph is removed from the gallery too.
     */
    fun offer(pictures: List<Uri>, taken: Boolean) {
        if (pictures.isEmpty()) return
        looking.value = Offered(pictures, taken, emptyMap())
        work.launch {
            for (picture in pictures) {
                val file = runCatching { resolver.openInputStream(picture)?.use { it.readBytes() } }.getOrNull()
                val look = file?.let(::small) ?: continue
                main.post { looking.value = looking.value?.takeIf { picture in it.pictures }?.with(picture, look) ?: looking.value }
            }
        }
    }

    /**
     * Adds the pictures that were shown. With [described], a reader is to
     * say what they show; otherwise they are shown to no reader until that
     * is asked for, picture by picture, with [describe].
     */
    fun addOffered(described: Boolean) {
        val offered = looking.value ?: return
        looking.value = null
        addPictures(offered.pictures, described)
    }

    /** Asks for a picture to be described, or described again. */
    fun describe(id: String) {
        work.launch { app.readAgain(id) }
    }

    /** Lets go of the pictures that were shown: none is added. */
    fun dropOffered() {
        val offered = looking.value ?: return
        looking.value = null
        if (offered.taken) offered.pictures.forEach(::forgetPhotograph)
    }

    fun addPictures(chosen: List<Uri>, described: Boolean = false) {
        work.launch {
            for (picture in chosen) {
                val file = runCatching { resolver.openInputStream(picture)?.use { it.readBytes() } }.getOrNull() ?: ByteArray(0)
                if (described) {
                    app.addPicture(file, takenAt(picture), null)
                } else {
                    app.addPictureUnread(file, takenAt(picture), null)
                }
            }
        }
    }

    fun send(id: String) {
        work.launch { app.send(id) }
    }

    fun discard(id: String) {
        work.launch { app.discard(id) }
    }

    /** Asks for a picture to show. It appears in [pictures] when it is here. Call from the main thread. */
    fun wantPicture(hash: String) {
        if (!asked.add(hash)) return
        work.launch {
            val picture = app.file(hash)?.let(::small)
            main.post {
                if (picture == null) asked.remove(hash) else decoded.value = decoded.value + (hash to picture)
            }
        }
    }

    /**
     * Room in the phone's gallery for a photograph the camera is about to
     * take: in the camera's own folder, named as the camera names its own,
     * so that it is a photograph like any other to the gallery and to
     * whatever backs the gallery up (ADR 0040).
     */
    fun newPhotograph(): Uri? {
        val name = SimpleDateFormat("yyyyMMdd_HHmmss", Locale.ROOT).format(Date())
        val values =
            ContentValues().apply {
                put(MediaStore.Images.Media.DISPLAY_NAME, "IMG_$name.jpg")
                put(MediaStore.Images.Media.MIME_TYPE, "image/jpeg")
                put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_DCIM + "/Camera")
            }
        return runCatching { resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) }.getOrNull()
    }

    /** The camera was closed without taking the photograph: the room made for it is given back. */
    fun forgetPhotograph(photograph: Uri) {
        work.launch { runCatching { resolver.delete(photograph, null, null) } }
    }

    /** When the phone says a picture was taken, in milliseconds since 1970. */
    private fun takenAt(picture: Uri): Long? =
        runCatching {
            resolver.query(picture, arrayOf(MediaStore.Images.Media.DATE_TAKEN), null, null, null)?.use { found ->
                if (found.moveToFirst() && !found.isNull(0)) found.getLong(0).takeIf { it > 0 } else null
            }
        }.getOrNull()

    /** A picture decoded no larger than a list needs, and the right way up. */
    private fun small(file: ByteArray): ImageBitmap? =
        runCatching {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(file))) { decoder, info, _ ->
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                val longest = maxOf(info.size.width, info.size.height)
                decoder.setTargetSampleSize(maxOf(1, longest / LONGEST_SIDE))
            }.asImageBitmap()
        }.getOrNull()

    private class Shown : Watcher {
        val state = MutableStateFlow<State?>(null)
        private val main = Handler(Looper.getMainLooper())

        override fun changed(state: State) {
            main.post { this.state.value = state }
        }
    }

    companion object {
        /** What [playing] says while the voice note that is waiting is played. */
        const val REVIEWED = "the voice note that is waiting"
        private const val LONGEST_SIDE = 1024
    }
}

/**
 * Pictures shown before they are added.
 * - `looks`: each one small enough to show, once it has been read.
 */
data class Offered(val pictures: List<Uri>, val taken: Boolean, val looks: Map<Uri, ImageBitmap>) {
    fun with(picture: Uri, look: ImageBitmap) = copy(looks = looks + (picture to look))
}

/** Why a recording was not played. */
enum class NotPlayed {
    /** The file could not be had from the server. */
    NOT_FETCHED,

    /** The phone's player would not play the file. */
    NOT_ACCEPTED,
}

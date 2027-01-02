package co.devia.om

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.text.format.Formatter
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.platform.LocalUriHandler
import co.devia.om.core.documentTitle
import co.devia.om.core.onOneLine
import co.devia.om.core.video
import co.devia.om.core.webAddress
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomAppBar
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import co.devia.om.core.Entry
import co.devia.om.core.Phase
import co.devia.om.core.Problem
import co.devia.om.core.State
import co.devia.om.core.Unsent
import co.devia.om.core.WebLink
import co.devia.om.core.isPlausible
import java.text.NumberFormat
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How often the timeline is read again while a transcript is awaited. */
private const val REFRESH_MILLISECONDS = 5_000L

/** How many pictures can be chosen from the gallery at once. */
private const val MOST_PICTURES = 20

@Composable
fun Root(om: Om) {
    val state by om.state.collectAsStateWithLifecycle()

    MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
        Surface(Modifier.fillMaxSize()) {
            val shown = state
            when (shown?.phase) {
                Phase.SIGNED_OUT -> SignIn(shown, om::signIn)
                Phase.SIGNED_IN -> Timeline(shown, om)
                // Not known yet whether there is a session: nothing to show.
                else -> Unit
            }
            // Signed out, by the person or by the server: the microphone goes off.
            if (shown != null && shown.phase != Phase.SIGNED_IN) {
                LaunchedEffect(shown.phase) { om.quiet() }
            }
            // Text on its way: ask again in a while, for as long as it is.
            if (shown?.waitingForTranscripts == true) {
                LaunchedEffect(Unit) {
                    while (true) {
                        delay(REFRESH_MILLISECONDS)
                        om.refresh()
                    }
                }
            }
        }
    }
}

@Composable
private fun SignIn(state: State, onCode: (String) -> Unit) {
    var code by rememberSaveable { mutableStateOf("") }
    val ready = isPlausible(code) && !state.busy

    Column(
        modifier = Modifier.fillMaxSize().safeDrawingPadding().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(stringResource(R.string.app_name), style = MaterialTheme.typography.displaySmall)
        Text(stringResource(R.string.sign_in_prompt), style = MaterialTheme.typography.bodyLarge)
        OutlinedTextField(
            value = code,
            onValueChange = { code = it },
            label = { Text(stringResource(R.string.sign_in_code)) },
            singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions(onGo = { if (ready) onCode(code) }),
            modifier = Modifier.fillMaxWidth().testTag("signin.code"),
        )
        Button(
            onClick = { onCode(code) },
            enabled = ready,
            modifier = Modifier.fillMaxWidth().testTag("signin.submit"),
        ) {
            Text(stringResource(R.string.sign_in))
        }
        state.signInProblem?.let {
            Text(
                words(it),
                color = MaterialTheme.colorScheme.error,
                modifier = Modifier.testTag("signin.problem"),
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Timeline(state: State, om: Om) {
    var typed by rememberSaveable { mutableStateOf("") }
    var writing by rememberSaveable { mutableStateOf(false) }
    var linking by rememberSaveable { mutableStateOf(false) }
    var discarding by rememberSaveable { mutableStateOf<String?>(null) }
    val pictures by om.pictures.collectAsStateWithLifecycle()
    var microphoneProblem by rememberSaveable { mutableStateOf<Int?>(null) }
    val context = LocalContext.current
    val playing by om.playing.collectAsStateWithLifecycle()
    val couldNotPlay by om.couldNotPlay.collectAsStateWithLifecycle()
    val scopes by om.scopes.collectAsStateWithLifecycle()
    // Asked once the timeline is there; putting an entry in a scope asks again.
    LaunchedEffect(Unit) { om.askScopes() }

    // The entry looked at by itself, with what is about it. None: the timeline.
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    val starting = rememberCoroutineScope()
    val opened = state.entries.firstOrNull { it.id == open }
    val notes = remember(state.entries, opened?.id) { opened?.let { om.notesAbout(it.id) }.orEmpty() }
    var menu by remember { mutableStateOf(false) }
    var showsUsage by rememberSaveable { mutableStateOf(false) }
    if (showsUsage) UsageShown(om, onClose = { showsUsage = false })
    // What the timeline lists, which is for the core to say.
    val rows = remember(state.entries, state.search) { om.rows() }
    BackHandler(enabled = opened != null) { open = null }

    // While recording, the phone shows that om is listening, with a way to
    // stop. It asks the person once whether om may show that; the recording
    // goes on whatever the answer.
    val mayNotify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    // Said about the entry that is open, if one is.
    val record = {
        val started = om.startRecording(opened?.id)
        microphoneProblem = if (started) null else R.string.problem_microphone
        if (
            started &&
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            mayNotify.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
    // The phone asks the person, the first time, whether om may listen.
    val mayListen =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
            if (allowed) record() else microphoneProblem = R.string.problem_microphone_refused
        }

    // From the gallery: the phone's own picker, which needs no permission.
    val gallery =
        rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MOST_PICTURES)) { chosen ->
            om.offer(chosen, taken = false)
        }
    // A new photograph: the phone's own camera takes it, into the gallery.
    var photograph by rememberSaveable { mutableStateOf<Uri?>(null) }
    val camera =
        rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { taken ->
            photograph?.let { if (taken) om.offer(listOf(it), taken = true) else om.forgetPhotograph(it) }
            photograph = null
        }

    // Whether what can be added is being offered.
    var adding by remember { mutableStateOf(false) }
    val addLabel = stringResource(R.string.add)
    // Records, once the phone has been asked whether om may listen.
    val listen = {
        if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
            record()
        } else {
            mayListen.launch(Manifest.permission.RECORD_AUDIO)
        }
    }

    Scaffold(
        // Above the keyboard when it is up, so that what is being typed shows.
        modifier = Modifier.imePadding(),
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.app_name)) },
                navigationIcon = {
                    if (opened != null) {
                        TextButton(onClick = { open = null }, modifier = Modifier.testTag("detail.back")) {
                            Text(stringResource(R.string.back))
                        }
                    }
                },
                actions = {
                    TextButton(onClick = om::refresh, modifier = Modifier.testTag("timeline.refresh")) {
                        Text(stringResource(R.string.refresh))
                    }
                    // What is seldom wanted is behind one button.
                    Box {
                        TextButton(onClick = { menu = true }, modifier = Modifier.testTag("timeline.menu")) {
                            Text(stringResource(R.string.more))
                        }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.usage)) },
                                onClick = {
                                    menu = false
                                    showsUsage = true
                                    om.askUsage()
                                },
                                modifier = Modifier.testTag("timeline.usage"),
                            )
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.sign_out)) },
                                onClick = {
                                    menu = false
                                    om.signOut()
                                },
                                modifier = Modifier.testTag("timeline.signout"),
                            )
                        }
                    }
                },
            )
        },
        bottomBar = {
            val recording = state.recording
            val review = state.review
            if (recording != null) {
                BottomAppBar {
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(length(recording.seconds.toInt()), modifier = Modifier.testTag("record.length"))
                        LinearProgressIndicator(
                            progress = { recording.level },
                            modifier = Modifier.weight(1f).testTag("record.level"),
                        )
                        TextButton(onClick = om::cancelRecording, modifier = Modifier.testTag("record.cancel")) {
                            Text(stringResource(R.string.cancel))
                        }
                        Button(onClick = om::stopRecording, modifier = Modifier.testTag("record.stop")) {
                            Text(stringResource(R.string.stop))
                        }
                    }
                }
            } else if (review != null) {
                // Stopped, a voice note waits: it can be listened to, and is
                // then added to the log, or thrown away.
                BottomAppBar {
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (couldNotPlay != null) {
                            Text(
                                stringResource(R.string.problem_play),
                                color = MaterialTheme.colorScheme.error,
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.weight(1f).testTag("review.problem"),
                            )
                        } else {
                            Text(length(review.seconds.toInt()), modifier = Modifier.testTag("review.length"))
                        }
                        TextButton(
                            onClick = { if (playing == Om.REVIEWED) om.stopPlaying() else om.playReviewed() },
                            modifier = Modifier.weight(1f).testTag("review.play"),
                        ) {
                            Text(stringResource(if (playing == Om.REVIEWED) R.string.stop else R.string.play))
                        }
                        TextButton(onClick = om::discardReviewed, modifier = Modifier.testTag("review.discard")) {
                            Text(stringResource(R.string.discard))
                        }
                        Button(onClick = om::keepReviewed, modifier = Modifier.testTag("review.add")) {
                            Text(stringResource(R.string.add))
                        }
                    }
                }
            } else if (opened != null) {
                // About the entry that is open there is one thing to add by
                // a button; its typed notes have a field of their own.
                BottomAppBar {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) {
                        TextButton(onClick = listen, modifier = Modifier.testTag("add.record")) {
                            Text(stringResource(R.string.record_about))
                        }
                    }
                }
            }
        },
        // On the timeline, one button: touched, it offers what can be added,
        // one under the other.
        floatingActionButton = {
            if (opened == null && state.recording == null && state.review == null) {
                Box {
                    FloatingActionButton(
                        onClick = { adding = true },
                        modifier = Modifier.testTag("add").semantics { contentDescription = addLabel },
                    ) {
                        Text("+", style = MaterialTheme.typography.headlineMedium)
                    }
                    DropdownMenu(expanded = adding, onDismissRequest = { adding = false }) {
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.record)) },
                            onClick = {
                                adding = false
                                listen()
                            },
                            modifier = Modifier.testTag("add.record"),
                        )
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.add_pictures)) },
                            onClick = {
                                adding = false
                                gallery.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                            },
                            modifier = Modifier.testTag("add.pictures"),
                        )
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.take_photograph)) },
                            onClick = {
                                adding = false
                                photograph = om.newPhotograph()
                                photograph?.let(camera::launch)
                            },
                            modifier = Modifier.testTag("add.photograph"),
                        )
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.add_link)) },
                            onClick = {
                                adding = false
                                linking = true
                            },
                            modifier = Modifier.testTag("add.link"),
                        )
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.write_note)) },
                            onClick = {
                                adding = false
                                writing = true
                            },
                            modifier = Modifier.testTag("add.note"),
                        )
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.new_document)) },
                            onClick = {
                                adding = false
                                // Shown once the server has it: a document is written there.
                                starting.launch { om.startDocument()?.let { open = it } }
                            },
                            modifier = Modifier.testTag("add.document"),
                        )
                    }
                }
            }
        },
    ) { inside ->
        if (opened != null) {
            val hash = opened.blob?.hash?.takeIf { opened.kind == "image" }
            if (hash != null) LaunchedEffect(hash) { om.wantPicture(hash) }
            Detail(
                entry = opened,
                notes = notes,
                picture = hash?.let(pictures::get),
                playing = playing,
                problem =
                    microphoneProblem ?: when (couldNotPlay) {
                        NotPlayed.NOT_FETCHED -> R.string.problem_fetch
                        NotPlayed.NOT_ACCEPTED -> R.string.problem_play
                        null -> null
                    },
                om = om,
                modifier = Modifier.fillMaxSize().padding(inside),
            )
        } else LazyColumn(modifier = Modifier.fillMaxSize().padding(inside).testTag("timeline.list")) {
            item {
                OutlinedTextField(
                    value = typed,
                    onValueChange = {
                        typed = it
                        om.search(it)
                    },
                    label = { Text(stringResource(R.string.search)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth().padding(16.dp).testTag("timeline.search"),
                )
            }
            // One scope at a time, or all of them. Nothing to choose from
            // while no entry is in a scope.
            if (scopes.isNotEmpty() || state.scope != null) {
                item {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp),
                    ) {
                        FilterChip(
                            selected = state.scope == null,
                            onClick = { om.showScope(null) },
                            label = { Text(stringResource(R.string.scope_all)) },
                            modifier = Modifier.testTag("timeline.scope.all"),
                        )
                        // The one shown stays to be seen, even when nothing is in it any more.
                        (scopes + listOfNotNull(state.scope)).distinct().forEach { name ->
                            FilterChip(
                                selected = state.scope == name,
                                onClick = { om.showScope(name) },
                                label = { Text(name) },
                                modifier = Modifier.testTag("timeline.scope.$name"),
                            )
                        }
                    }
                }
            }
            microphoneProblem?.let { problem ->
                item {
                    Text(
                        stringResource(problem),
                        color = MaterialTheme.colorScheme.error,
                        modifier = Modifier.padding(16.dp).testTag("record.problem"),
                    )
                }
            }
            (state.timelineProblem ?: state.addingProblem)?.let { problem ->
                item {
                    Text(
                        words(problem),
                        color = MaterialTheme.colorScheme.error,
                        modifier = Modifier.padding(16.dp).testTag("timeline.problem"),
                    )
                }
            }
            items(state.unsent, key = { "unsent ${it.id}" }) { unsent ->
                Waiting(unsent, onSend = { om.send(unsent.id) }, onDiscard = { discarding = unsent.id })
                HorizontalDivider()
            }
            if (rows.isEmpty() && state.unsent.isEmpty() && state.timelineProblem == null) {
                item {
                    Text(
                        stringResource(if (state.search.isEmpty()) R.string.nothing_yet else R.string.nothing_found),
                        modifier = Modifier.padding(16.dp).testTag("timeline.empty"),
                    )
                }
            }
            items(rows, key = { it.id }) { entry ->
                val hash = entry.blob?.hash?.takeIf { entry.kind == "image" }
                if (hash != null) LaunchedEffect(hash) { om.wantPicture(hash) }
                Row(entry, hash?.let(pictures::get), onOpen = { open = entry.id })
                HorizontalDivider()
            }
            if (state.canLoadMore) {
                item {
                    TextButton(
                        onClick = om::loadMore,
                        enabled = !state.busy,
                        modifier = Modifier.fillMaxWidth().testTag("timeline.more"),
                    ) {
                        Text(stringResource(R.string.load_older))
                    }
                }
            }
        }
    }

    // Chosen or taken, pictures are looked at before they are added: what
    // goes into the log stays there.
    val offered by om.offered.collectAsStateWithLifecycle()
    offered?.let { waiting ->
        AlertDialog(
            onDismissRequest = om::dropOffered,
            modifier = Modifier.testTag("offered"),
            title = { Text(pluralStringResource(R.plurals.offered_title, waiting.pictures.size, waiting.pictures.size)) },
            text = {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(waiting.pictures) { picture ->
                        val look = waiting.looks[picture]
                        if (look != null) {
                            Image(
                                bitmap = look,
                                contentDescription = stringResource(R.string.picture),
                                contentScale = ContentScale.Fit,
                                modifier = Modifier.fillMaxWidth().heightIn(max = 360.dp).testTag("offered.picture"),
                            )
                        }
                    }
                }
            },
            confirmButton = {
                // Shown to a reader only when that is asked for.
                Column(horizontalAlignment = Alignment.End) {
                    Button(onClick = { om.addOffered(described = false) }, modifier = Modifier.testTag("offered.add")) {
                        Text(stringResource(R.string.add))
                    }
                    TextButton(
                        onClick = { om.addOffered(described = true) },
                        modifier = Modifier.testTag("offered.adddescribed"),
                    ) {
                        Text(stringResource(R.string.add_and_describe))
                    }
                }
            },
            dismissButton = {
                TextButton(onClick = om::dropOffered, modifier = Modifier.testTag("offered.discard")) {
                    Text(stringResource(R.string.discard))
                }
            },
        )
    }
    // Asked for here, or shared by another app: the same question.
    val shared by om.shared.collectAsStateWithLifecycle()
    if (linking || shared != null) {
        // A new question for each thing shared.
        key(shared) {
            AddLink(
                start = shared.orEmpty(),
                about = om::aboutLink,
                onAdd = { address, words ->
                    typed = ""
                    om.addLink(address, words)
                    linking = false
                    om.shared.value = null
                },
                onCancel = {
                    linking = false
                    om.shared.value = null
                },
            )
        }
    }
    // A document is written where it is shown, over everything else.
    if (opened?.kind == "document") {
        WriteDocument(
            entry = opened,
            save = { om.saveDocument(opened.id, it) },
            leave = { om.saveDocumentLeaving(opened.id, it) },
            onDone = { open = null },
        )
    }
    if (writing) {
        WriteNote(
            onAdd = {
                // The search box would hide it: the core goes back to the whole timeline.
                typed = ""
                om.addNote(it)
                writing = false
            },
            onCancel = { writing = false },
        )
    }
    discarding?.let { id ->
        AlertDialog(
            onDismissRequest = { discarding = null },
            title = { Text(stringResource(R.string.discard_title)) },
            text = { Text(stringResource(R.string.discard_warning)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        om.discard(id)
                        discarding = null
                    },
                    modifier = Modifier.testTag("discard.confirm"),
                ) {
                    Text(stringResource(R.string.discard))
                }
            },
            dismissButton = { TextButton(onClick = { discarding = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

/** What the account keeps on the server and what was spent on it. */
@Composable
private fun UsageShown(om: Om, onClose: () -> Unit) {
    val usage by om.usage.collectAsStateWithLifecycle()
    val asking by om.askingUsage.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val count = remember { NumberFormat.getIntegerInstance() }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.usage)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.testTag("usage")) {
                val known = usage
                if (known == null) {
                    Text(
                        stringResource(if (asking) R.string.usage_asking else R.string.usage_unknown),
                        modifier = Modifier.testTag("usage.waiting"),
                    )
                } else {
                    Text(
                        stringResource(R.string.usage_kept, Formatter.formatShortFileSize(context, known.bytes)),
                        modifier = Modifier.testTag("usage.kept"),
                    )
                    Text(
                        stringResource(
                            R.string.usage_counts,
                            count.format(known.pictures),
                            count.format(known.recordings),
                            count.format(known.notes),
                        ),
                        modifier = Modifier.testTag("usage.counts"),
                    )
                    Text(
                        stringResource(
                            R.string.usage_tokens,
                            count.format(known.tokens),
                            count.format(known.tokensPerDay),
                        ),
                        modifier = Modifier.testTag("usage.tokens"),
                    )
                    known.since?.let {
                        Text(
                            stringResource(R.string.usage_since, moment(it)),
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    Text(stringResource(R.string.usage_tokens_note), style = MaterialTheme.typography.bodySmall)
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onClose, modifier = Modifier.testTag("usage.close")) {
                Text(stringResource(R.string.close))
            }
        },
    )
}

/** An address on the web to keep, such as a video, and words about it. */
@Composable
private fun AddLink(
    start: String,
    about: suspend (String) -> WebLink?,
    onAdd: (String, String) -> Unit,
    onCancel: () -> Unit,
) {
    var address by rememberSaveable { mutableStateOf(start) }
    var words by rememberSaveable { mutableStateOf("") }
    // What the video is called and who made it, asked a moment after the
    // address stops changing, so that what is kept is what was meant.
    var known by remember { mutableStateOf<WebLink?>(null) }
    LaunchedEffect(address) {
        known = null
        delay(400)
        known = about(address)
    }
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text(stringResource(R.string.add_link)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = address,
                    onValueChange = { address = it },
                    singleLine = true,
                    label = { Text(stringResource(R.string.link_address)) },
                    modifier = Modifier.fillMaxWidth().testTag("link.address"),
                )
                known?.let { video ->
                    Column(modifier = Modifier.testTag("link.known")) {
                        video.title?.let { Text(it, style = MaterialTheme.typography.bodyMedium) }
                        video.author?.let {
                            Text(
                                it,
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                OutlinedTextField(
                    value = words,
                    onValueChange = { words = it },
                    label = { Text(stringResource(R.string.link_words)) },
                    minLines = 2,
                    modifier = Modifier.fillMaxWidth().testTag("link.words"),
                )
            }
        },
        confirmButton = {
            TextButton(
                onClick = { onAdd(address, words) },
                // What the shared core takes for an address on the web.
                enabled = webAddress(address) != null,
                modifier = Modifier.testTag("link.add"),
            ) {
                Text(stringResource(R.string.add))
            }
        },
        dismissButton = { TextButton(onClick = onCancel) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Something that has not reached the server: what it is, why, and what to do about it. */
@Composable
private fun Waiting(unsent: Unsent, onSend: () -> Unit, onDiscard: () -> Unit) {
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp).testTag("timeline.unsent")) {
        Text(unsent.body ?: kind(unsent.kind), maxLines = 3, overflow = TextOverflow.Ellipsis)
        val problem = unsent.problem
        when {
            unsent.sending || problem == null ->
                Text(stringResource(R.string.sending), style = MaterialTheme.typography.labelMedium)
            else -> {
                Text(
                    stringResource(R.string.not_sent, words(problem)),
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.labelMedium,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TextButton(onClick = onSend, modifier = Modifier.testTag("unsent.send")) {
                        Text(stringResource(R.string.try_again))
                    }
                    TextButton(onClick = onDiscard, modifier = Modifier.testTag("unsent.discard")) {
                        Text(stringResource(R.string.discard))
                    }
                }
            }
        }
    }
}

/** One entry by itself: all of it, what is about it, and a way to add to that. */
@Composable
private fun Detail(
    entry: Entry,
    notes: List<Entry>,
    picture: ImageBitmap?,
    playing: String?,
    problem: Int?,
    om: Om,
    modifier: Modifier,
) {
    var words by rememberSaveable(entry.id) { mutableStateOf("") }
    // Follows the entry: what is typed is replaced once the server has it.
    var scope by rememberSaveable(entry.id, entry.scope) { mutableStateOf(entry.scope ?: "") }
    val link = entry.link
    // The video a link leads to, which the shared core tells from its address.
    val video = remember(link?.url) { link?.let { video(it.url) } }
    val watching = remember(entry.id) { Watching() }
    val outside = LocalUriHandler.current
    Column(modifier = modifier) {
    // The video stays put while what is about it scrolls under it.
    if (video != null && link != null) {
        VideoPlayer(video, watching, onOpenOutside = { outside.openUri(link.url) })
        HorizontalDivider()
    }
    LazyColumn(modifier = Modifier.weight(1f).testTag("detail")) {
        item {
            Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(moment(entry.occurredAt), style = MaterialTheme.typography.labelMedium)
                // A name puts the entry in that scope; no name takes it out.
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    OutlinedTextField(
                        value = scope,
                        onValueChange = { scope = it },
                        singleLine = true,
                        label = { Text(stringResource(R.string.scope)) },
                        modifier = Modifier.weight(1f).testTag("detail.scope"),
                    )
                    TextButton(
                        onClick = { om.putInScope(entry.id, scope) },
                        enabled = scope.trim() != (entry.scope ?: ""),
                        modifier = Modifier.testTag("detail.scope.set"),
                    ) {
                        Text(stringResource(R.string.scope_set))
                    }
                }
                if (picture != null) {
                    Image(
                        bitmap = picture,
                        contentDescription = entry.body ?: stringResource(R.string.picture),
                        contentScale = ContentScale.Fit,
                        modifier = Modifier.fillMaxWidth().testTag("detail.picture"),
                    )
                }
                if (link != null) {
                    link.title?.let {
                        Text(it, style = MaterialTheme.typography.titleMedium, modifier = Modifier.testTag("detail.title"))
                    }
                    link.author?.let { Text(it, style = MaterialTheme.typography.labelMedium) }
                    TextButton(onClick = { outside.openUri(link.url) }, modifier = Modifier.testTag("detail.address")) {
                        Text(link.url, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                    entry.body?.let { Text(it, modifier = Modifier.testTag("detail.words")) }
                } else if (entry.kind == "text" && entry.body != null) {
                    // A written note is Markdown: shown as it looks.
                    NoteShown(entry.body.orEmpty(), modifier = Modifier.testTag("detail.words"))
                } else {
                    said(entry)?.let { Text(it, modifier = Modifier.testTag("detail.words")) }
                }
                Listen(entry, playing, om)
                entry.transcript?.let { Text(it.model, style = MaterialTheme.typography.labelSmall) }
                // Only a picture is described; a recording is transcribed.
                if (entry.kind == "image") Shown(entry, om)
                problem?.let {
                    Text(
                        stringResource(it),
                        color = MaterialTheme.colorScheme.error,
                        modifier = Modifier.testTag("detail.problem"),
                    )
                }
            }
            HorizontalDivider()
        }
        item {
            Text(
                stringResource(R.string.notes_about),
                style = MaterialTheme.typography.titleSmall,
                modifier = Modifier.padding(start = 16.dp, top = 16.dp, end = 16.dp),
            )
        }
        items(notes, key = { it.id }) { note ->
            Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).testTag("detail.note")) {
                Text(moment(note.occurredAt), style = MaterialTheme.typography.labelMedium)
                // The stretch of the video it is about: touched, it plays from there.
                note.span?.let { span ->
                    TextButton(onClick = { watching.go(span) }, modifier = Modifier.testTag("detail.note.span")) {
                        Text(stretch(span))
                    }
                }
                said(note)?.let { Text(it) }
                Listen(note, playing, om)
            }
        }
        item {
            Row(
                Modifier.fillMaxWidth().padding(16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedTextField(
                    value = words,
                    onValueChange = { words = it },
                    label = {
                        Text(
                            watching.marked?.let { stringResource(R.string.note_about_stretch, stretch(it)) }
                                ?: stringResource(R.string.note_about),
                        )
                    },
                    modifier = Modifier.weight(1f).testTag("detail.write"),
                )
                TextButton(
                    onClick = {
                        // About the marked stretch of the video, when one is marked.
                        om.addNote(words, entry.id, watching.marked)
                        watching.clearMarks()
                        words = ""
                    },
                    enabled = words.isNotBlank(),
                    modifier = Modifier.testTag("detail.add"),
                ) {
                    Text(stringResource(R.string.add))
                }
            }
        }
    }
    }
}

/** For a picture: what a reader saw in it, or that this is still to come. */
@Composable
private fun Shown(entry: Entry, om: Om) {
    val description = entry.description
    if (description == null && entry.reading == null) {
        // Added without being described: shown to no reader until asked.
        TextButton(onClick = { om.describe(entry.id) }, modifier = Modifier.testTag("detail.describe")) {
            Text(stringResource(R.string.describe))
        }
        return
    }
    if (description == null) {
        // "Waiting" is true for as long as it takes, and for good on a
        // server that has no reader.
        val standing =
            when (entry.reading) {
                "waiting", "running" -> R.string.reading
                "failed" -> R.string.reading_failed
                else -> null
            }
        standing?.let {
            Text(
                stringResource(it),
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier.testTag("detail.reading"),
            )
        }
        return
    }
    // The diagram drawn from the description was compared with the picture
    // by a reader, on the Mac that had it read (ADR 0063).
    description.check?.let { check ->
        Text(
            stringResource(if (check.matches) R.string.check_matches else R.string.check_differs),
            style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.testTag("detail.check"),
        )
        check.differences.forEach {
            Text(
                stringResource(R.string.differs, it),
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.testTag("detail.difference"),
            )
        }
    }
    // The words are kept and searched, and seldom read: folded away until
    // asked for.
    var open by rememberSaveable(entry.id) { mutableStateOf(false) }
    TextButton(onClick = { open = !open }, modifier = Modifier.testTag("detail.showdescription")) {
        Text((if (open) "▾ " else "▸ ") + stringResource(R.string.what_it_shows))
    }
    if (open) {
        Text(description.text, modifier = Modifier.testTag("detail.description"))
        description.doubts.forEach {
            Text(
                stringResource(R.string.unsure_of, it),
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.testTag("detail.doubt"),
            )
        }
        Text(description.model, style = MaterialTheme.typography.labelSmall)
        // The picture is what is looked at. The diagram drawn again from the
        // description is shown only on request, to check one against the other.
        description.diagram?.let { diagram ->
            var drawn by rememberSaveable(entry.id) { mutableStateOf(false) }
            TextButton(onClick = { drawn = !drawn }, modifier = Modifier.testTag("detail.compare")) {
                Text(stringResource(if (drawn) R.string.hide_the_drawing else R.string.draw_from_description))
            }
            if (drawn) DiagramView(diagram, Modifier.testTag("detail.diagram"))
        }
    }
}

/** For a recording: a way to hear it, and to stop hearing it. */
@Composable
private fun Listen(entry: Entry, playing: String?, om: Om) {
    val hash = entry.blob?.hash?.takeIf { entry.kind == "voice" } ?: return
    TextButton(
        onClick = { if (playing == hash) om.stopPlaying() else om.play(hash) },
        modifier = Modifier.testTag("listen"),
    ) {
        Text(stringResource(if (playing == hash) R.string.stop else R.string.play))
    }
}

/** What an entry says: what was typed, or what was heard in it, or that this is still to come. */
@Composable
private fun said(entry: Entry): String? {
    val transcript = entry.transcript
    val link = entry.link
    return when {
        // A link is what it is called, then what was written about it.
        link != null -> listOfNotNull(link.title ?: link.url, entry.body).joinToString("\n")
        entry.body != null -> entry.body
        transcript != null -> transcript.text
        entry.transcription == "waiting" || entry.transcription == "running" -> stringResource(R.string.transcribing)
        entry.kind == "image" -> null
        else -> stringResource(R.string.voice_note)
    }
}

/**
 * One entry in the timeline: what it is at a glance, what it says, and
 * when, in that order of weight.
 */
@Composable
private fun Row(entry: Entry, picture: ImageBitmap?, onOpen: () -> Unit) {
    // A note is read on one line, so that one of many short lines is no
    // taller than any other row.
    val words =
        entry.body?.takeIf { entry.kind == "text" }?.let(::onOneLine)
            // A document is called by its first words.
            ?: entry.body?.takeIf { entry.kind == "document" }?.let { documentTitle(it) ?: stringResource(R.string.untitled) }
            ?: said(entry)
            ?: stringResource(R.string.picture)
    Row(
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
        modifier =
            Modifier.fillMaxWidth()
                .clickable(onClick = onOpen)
                .padding(horizontal = 16.dp, vertical = 10.dp)
                .testTag("timeline.entry"),
    ) {
        Glance(entry, picture)
        Column(modifier = Modifier.weight(1f)) {
            Text(words, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val quiet = MaterialTheme.colorScheme.onSurfaceVariant
                Text(moment(entry.occurredAt), style = MaterialTheme.typography.labelSmall, color = quiet)
                entry.blob?.durationMs?.let {
                    Text(length((it / 1000).toInt()), style = MaterialTheme.typography.labelSmall, color = quiet)
                }
                // Only among search results: a note about another entry.
                if (entry.parentId != null) {
                    Text(stringResource(R.string.about_another), style = MaterialTheme.typography.labelSmall, color = quiet)
                }
                entry.scope?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.testTag("timeline.scope"),
                    )
                }
            }
        }
    }
}

/**
 * What kind of entry a row is, seen before it is read: the picture itself,
 * small, or a drawn mark for something said or written.
 */
@Composable
private fun Glance(entry: Entry, picture: ImageBitmap?) {
    val shape = RoundedCornerShape(8.dp)
    val frame = Modifier.size(56.dp).clip(shape)
    if (picture != null) {
        Image(
            bitmap = picture,
            contentDescription = stringResource(R.string.picture),
            contentScale = ContentScale.Crop,
            modifier = frame.testTag("timeline.picture"),
        )
        return
    }
    val ink = MaterialTheme.colorScheme.onSurfaceVariant
    val voice = entry.kind == "voice"
    val link = entry.kind == "link"
    Canvas(modifier = frame.background(MaterialTheme.colorScheme.surfaceVariant).testTag("timeline.mark")) {
        val unit = size.width / 14f
        val pen = unit * 1.2f
        if (link) {
            // Something to play: a triangle pointing right.
            val play =
                Path().apply {
                    moveTo(unit * 5.5f, unit * 4f)
                    lineTo(unit * 10f, unit * 7f)
                    lineTo(unit * 5.5f, unit * 10f)
                    close()
                }
            drawPath(play, ink)
        } else if (voice) {
            // Sound: upright bars of uneven height.
            listOf(2f, 4.5f, 7f, 3.5f, 5.5f, 2.5f).forEachIndexed { at, tall ->
                val x = unit * (3.25f + at * 1.5f)
                drawLine(ink, Offset(x, center.y - unit * tall / 2), Offset(x, center.y + unit * tall / 2), pen, StrokeCap.Round)
            }
        } else {
            // Writing, and a picture not fetched yet: lines of text.
            listOf(8f, 8f, 5f).forEachIndexed { at, wide ->
                val y = unit * (5f + at * 2f)
                drawLine(ink, Offset(unit * 3, y), Offset(unit * (3 + wide), y), pen, StrokeCap.Round)
            }
        }
    }
}

@Composable
private fun kind(kind: String): String =
    stringResource(
        when (kind) {
            "image" -> R.string.picture
            "voice" -> R.string.voice_note
            "link" -> R.string.link
            else -> R.string.note
        },
    )

@Composable
private fun words(problem: Problem): String =
    when (problem) {
        is Problem.WrongCode -> stringResource(R.string.problem_wrong_code)
        is Problem.Locked ->
            pluralStringResource(R.plurals.problem_locked, problem.minutes.toInt(), problem.minutes.toInt())
        is Problem.Unreachable -> stringResource(R.string.problem_unreachable)
        is Problem.Unexpected -> stringResource(R.string.problem_unexpected)
        is Problem.TooLarge -> stringResource(R.string.problem_too_large, problem.megabytes.toInt())
        is Problem.NotAPicture -> stringResource(R.string.problem_not_a_picture)
        is Problem.NotARecording -> stringResource(R.string.problem_not_a_recording)
        is Problem.Refused -> stringResource(R.string.problem_refused, problem.status.toInt())
        is Problem.CouldNotKeep -> stringResource(R.string.problem_could_not_keep)
        is Problem.Missing -> stringResource(R.string.problem_missing)
    }

/** How long a recording has been going, as minutes and seconds. */
private fun length(seconds: Int): String = "%d:%02d".format(Locale.ROOT, seconds / 60, seconds % 60)

/** A moment in the phone's own time zone and manner of writing dates. */
private fun moment(milliseconds: Long): String =
    DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT)
        .withZone(ZoneId.systemDefault())
        .format(Instant.ofEpochMilli(milliseconds))

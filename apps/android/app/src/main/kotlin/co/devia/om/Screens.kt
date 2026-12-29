package co.devia.om

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import co.devia.om.core.Entry
import co.devia.om.core.Phase
import co.devia.om.core.Problem
import co.devia.om.core.State
import co.devia.om.core.isPlausible
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How often the timeline is read again while a transcript is awaited. */
private const val REFRESH_MILLISECONDS = 5_000L

@Composable
fun Root(om: Om) {
    val state by om.state.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    LaunchedEffect(om) { om.app.start() }

    MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
        Surface(Modifier.fillMaxSize()) {
            val shown = state
            when (shown?.phase) {
                Phase.SIGNED_OUT -> SignIn(shown) { code -> scope.launch { om.app.signIn(code) } }
                Phase.SIGNED_IN ->
                    Timeline(
                        state = shown,
                        onRefresh = { scope.launch { om.app.refresh() } },
                        onSearch = { words -> scope.launch { om.app.search(words) } },
                        onLoadMore = { scope.launch { om.app.loadMore() } },
                        onSignOut = { scope.launch { om.app.signOut() } },
                    )
                // Not known yet whether there is a session: nothing to show.
                else -> Unit
            }
            // Text on its way: ask again in a while, for as long as it is.
            if (shown?.waitingForTranscripts == true) {
                LaunchedEffect(Unit) {
                    while (true) {
                        delay(REFRESH_MILLISECONDS)
                        om.app.refresh()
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
private fun Timeline(
    state: State,
    onRefresh: () -> Unit,
    onSearch: (String) -> Unit,
    onLoadMore: () -> Unit,
    onSignOut: () -> Unit,
) {
    var typed by rememberSaveable { mutableStateOf("") }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.app_name)) },
                actions = {
                    TextButton(onClick = onRefresh, modifier = Modifier.testTag("timeline.refresh")) {
                        Text(stringResource(R.string.refresh))
                    }
                    TextButton(onClick = onSignOut, modifier = Modifier.testTag("timeline.signout")) {
                        Text(stringResource(R.string.sign_out))
                    }
                },
            )
        },
    ) { inside ->
        LazyColumn(modifier = Modifier.fillMaxSize().padding(inside).testTag("timeline.list")) {
            item {
                OutlinedTextField(
                    value = typed,
                    onValueChange = {
                        typed = it
                        onSearch(it)
                    },
                    label = { Text(stringResource(R.string.search)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth().padding(16.dp).testTag("timeline.search"),
                )
            }
            state.timelineProblem?.let { problem ->
                item {
                    Text(
                        words(problem),
                        color = MaterialTheme.colorScheme.error,
                        modifier = Modifier.padding(16.dp).testTag("timeline.problem"),
                    )
                }
            }
            if (state.entries.isEmpty() && state.timelineProblem == null) {
                item {
                    Text(
                        stringResource(if (state.search.isEmpty()) R.string.nothing_yet else R.string.nothing_found),
                        modifier = Modifier.padding(16.dp).testTag("timeline.empty"),
                    )
                }
            }
            items(state.entries, key = { it.id }) { entry ->
                Row(entry)
                HorizontalDivider()
            }
            if (state.canLoadMore) {
                item {
                    TextButton(
                        onClick = onLoadMore,
                        enabled = !state.busy,
                        modifier = Modifier.fillMaxWidth().testTag("timeline.more"),
                    ) {
                        Text(stringResource(R.string.load_older))
                    }
                }
            }
        }
    }
}

@Composable
private fun Row(entry: Entry) {
    val transcript = entry.transcript
    val words =
        when {
            entry.body != null -> entry.body
            transcript != null -> transcript.text
            entry.transcription == "waiting" || entry.transcription == "running" ->
                stringResource(R.string.transcribing)
            entry.kind == "image" -> stringResource(R.string.picture)
            else -> stringResource(R.string.voice_note)
        }
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp).testTag("timeline.entry")) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(moment(entry.occurredAt), style = MaterialTheme.typography.labelMedium)
            if (entry.kind == "image" && entry.body != null) {
                Text(stringResource(R.string.picture), style = MaterialTheme.typography.labelMedium)
            }
            if (entry.parentId != null) {
                Text(stringResource(R.string.about_another), style = MaterialTheme.typography.labelMedium)
            }
        }
        Text(words.orEmpty(), maxLines = 6, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun words(problem: Problem): String =
    when (problem) {
        is Problem.WrongCode -> stringResource(R.string.problem_wrong_code)
        is Problem.Locked ->
            pluralStringResource(R.plurals.problem_locked, problem.minutes.toInt(), problem.minutes.toInt())
        is Problem.Unreachable -> stringResource(R.string.problem_unreachable)
        is Problem.Unexpected -> stringResource(R.string.problem_unexpected)
    }

/** A moment in the phone's own time zone and manner of writing dates. */
private fun moment(milliseconds: Long): String =
    DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT)
        .withZone(ZoneId.systemDefault())
        .format(Instant.ofEpochMilli(milliseconds))

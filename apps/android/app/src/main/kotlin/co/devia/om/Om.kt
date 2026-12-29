package co.devia.om

import android.os.Handler
import android.os.Looper
import co.devia.om.core.App
import co.devia.om.core.SessionStore
import co.devia.om.core.State
import co.devia.om.core.Watcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/**
 * The shared core (ADR 0039), with what it says the screens should show as
 * something the screens can watch. All the rules are in the core.
 *
 * The core works on threads of its own, which Android only lends to Kotlin
 * for the length of one call. So nothing of the app's runs on them: what the
 * core says is handed to the main thread, and what the screens ask for is
 * asked from a background thread of the app's.
 */
class Om(server: String, sessions: SessionStore) {
    private val shown = Shown()
    private val app = App(server, sessions, shown)
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** What the screens should show. Empty until the core has said. */
    val state: StateFlow<State?> = shown.state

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
        work.launch { app.signOut() }
    }

    private class Shown : Watcher {
        val state = MutableStateFlow<State?>(null)
        private val main = Handler(Looper.getMainLooper())

        override fun changed(state: State) {
            main.post { this.state.value = state }
        }
    }
}

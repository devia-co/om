package co.devia.om

import co.devia.om.core.App
import co.devia.om.core.SessionStore
import co.devia.om.core.State
import co.devia.om.core.Watcher
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * The shared core (ADR 0039), with what it says the screens should show as
 * something the screens can watch. All the rules are in the core.
 */
class Om(server: String, sessions: SessionStore) {
    private val shown = Shown()

    val app = App(server, sessions, shown)

    /** What the screens should show. Empty until the core has said. */
    val state: StateFlow<State?> = shown.state

    init {
        shown.state.compareAndSet(null, app.state())
    }

    private class Shown : Watcher {
        val state = MutableStateFlow<State?>(null)

        override fun changed(state: State) {
            this.state.value = state
        }
    }
}

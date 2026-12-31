package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.settings.SettingsStore
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.TestDispatcher

class FakeNetwork(start: Long? = 1) : HomeNetwork {
    override val current = MutableStateFlow(start)
}

/** A [ReceiverConnection] whose clock is the one of [dispatcher], which has to be the main dispatcher. */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectionBench(
    val link: FakeReceiverLink,
    directory: File,
    private val dispatcher: TestDispatcher,
    val network: FakeNetwork = FakeNetwork()
) {
    val settings = SettingsStore(directory)
    val cache = ViewCache(directory, appVersion = 1)
    val model = ReceiverConnection(link, settings, cache, network, CoroutineScope(dispatcher), dispatcher) {
        dispatcher.scheduler.currentTime
    }
    val state get() = model.state.value
    val connection get() = state.connection
    val volume get() = state.volume

    /** Carries out what is due now, without moving the clock. */
    fun settle() = dispatcher.scheduler.runCurrent()

    fun pass(milliseconds: Long) {
        dispatcher.scheduler.advanceTimeBy(milliseconds)
        settle()
    }

    fun enter(access: LocalNetworkAccess = LocalNetworkAccess.Allowed, user: ConnectionUser = ConnectionUser.Screen) {
        model.enter(access, user)
        settle()
    }

    /** Enters and lets the first saved receiver answer. */
    fun enterOnline() {
        enter()
        link.goOnline()
        settle()
    }
}

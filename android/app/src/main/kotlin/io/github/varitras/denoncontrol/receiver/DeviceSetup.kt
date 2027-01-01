package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.Device
import io.github.varitras.denoncontrol.core.DeviceException
import io.github.varitras.denoncontrol.core.FoundDevice
import io.github.varitras.denoncontrol.core.FoundStatus
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

sealed interface SetupProblem {
    data class NoReceiverAt(val address: String) : SetupProblem

    data class NotSaved(val problem: DeviceException) : SetupProblem
}

data class SetupState(
    val isSearching: Boolean = false,
    /** `null` before the first search. */
    val found: List<FoundDevice>? = null,
    val isChecking: Boolean = false,
    val problem: SetupProblem? = null
)

/** Finds receivers and saves the one chosen; [added] is told of it. */
class DeviceSetup(
    private val link: ReceiverLink,
    private val scope: CoroutineScope,
    private val changed: () -> Unit,
    private val added: (Device) -> Unit
) {
    var state = SetupState()
        private set(value) {
            field = value
            changed()
        }

    private var searching: Job? = null
    private var checking: Job? = null

    fun search() {
        if (state.isSearching) return
        state = state.copy(isSearching = true, problem = null)
        searching = scope.launch {
            val found = link.search()
            state = state.copy(isSearching = false, found = found)
        }
    }

    /** Asks whether a receiver answers at [address], and saves it; one that would change a saved one is only shown. */
    fun check(address: String) {
        val host = address.trim()
        if (host.isEmpty() || state.isChecking) return
        state = state.copy(isChecking = true, problem = null)
        checking = scope.launch {
            val found = link.checkAddress(host)
            state = state.copy(isChecking = false, problem = SetupProblem.NoReceiverAt(host).takeIf { found == null })
            when (found?.status) {
                null -> Unit
                is FoundStatus.Moved -> showFound(found)
                FoundStatus.New, FoundStatus.Saved -> add(found)
            }
        }
    }

    private fun showFound(found: FoundDevice) {
        val others = state.found.orEmpty().filter { it.host != found.host }
        state = state.copy(found = others + found)
    }

    fun add(found: FoundDevice) {
        scope.launch {
            try {
                added(link.addDevice(found))
            } catch (problem: DeviceException) {
                state = state.copy(problem = SetupProblem.NotSaved(problem))
            }
        }
    }

    /** Begins anew the next time. An address still being checked adds no receiver any more. */
    fun clear() {
        searching?.cancel()
        checking?.cancel()
        state = SetupState()
    }
}

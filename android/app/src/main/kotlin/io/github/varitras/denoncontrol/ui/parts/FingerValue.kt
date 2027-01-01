package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.coroutines.delay

/** Milliseconds a value the receiver took stays before its own one is shown again. */
private const val REPORT_TIME = 3_000L

/** What a finger asks for; it is sent when the finger lets go, and shown until the receiver tells its own. */
@Stable
class FingerValue<T : Any> {
    /** `null` while the receiver's own value is the one to show. */
    var wanted by mutableStateOf<T?>(null)
        private set
    private var isHeld = false

    /** On its way to the receiver, or taken and not told yet. */
    private var sent: T? = null

    /** Counts what was sent, so that only the answer to the newest matters. */
    internal var request by mutableIntStateOf(0)
        private set

    /** The last [request] the receiver has taken. */
    internal var taken by mutableIntStateOf(0)
        private set

    fun hold(value: T) {
        isHeld = true
        wanted = value
    }

    /** [send] gets what the finger asked for, unless [told] says so already, and then tells whether it was taken. */
    fun letGo(told: T?, send: (T, answered: (Boolean) -> Unit) -> Unit) {
        isHeld = false
        val value = wanted ?: return
        // What is still on its way counts more than what was told before it.
        if (value == (sent ?: told)) {
            if (sent == null) wanted = null
            return
        }
        sent = value
        val mine = ++request
        send(value) { isTaken ->
            when {
                mine != request -> Unit
                isTaken -> taken = mine
                else -> forget()
            }
        }
    }

    /** Something else took the finger over, which then asks for nothing. */
    fun drop() {
        isHeld = false
        wanted = sent
    }

    /** At once, without a way to hold it. */
    fun ask(value: T, told: T?, send: (T, answered: (Boolean) -> Unit) -> Unit) {
        hold(value)
        letGo(told, send)
    }

    internal suspend fun settle(told: T?) {
        if (sent == null || taken != request) return
        if (sent != told) delay(REPORT_TIME)
        forget()
    }

    private fun forget() {
        sent = null
        if (!isHeld) wanted = null
    }
}

/** For the value the receiver [told]. Another one of the [keys] drops what the finger asked for. */
@Composable
fun <T : Any> rememberFingerValue(told: T?, vararg keys: Any?): FingerValue<T> {
    val finger = remember(*keys) { FingerValue<T>() }
    LaunchedEffect(finger, told, finger.request, finger.taken) { finger.settle(told) }
    return finger
}

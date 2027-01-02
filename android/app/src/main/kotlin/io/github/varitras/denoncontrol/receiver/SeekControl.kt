package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.SessionInterface
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** A place in the title that the receiver calls [titleNumber]. */
data class Jump(val titleNumber: ULong, val positionMs: Long)

/**
 * Jumps within the title that plays. Call it on the main thread. [changed] is called when a [jump]
 * begins or fails, and [report] takes what became of it.
 */
class SeekControl(
    private val link: SessionInterface,
    private val scope: CoroutineScope,
    private val clock: () -> Long,
    private val report: (CommandOutcome) -> Unit,
    private val changed: () -> Unit
) {
    /** The newest one, until the receiver tells that it plays there, or has not taken it. */
    var jump: Jump? = null
        private set

    /** Sends one jump after the other: each is heard, so only the newest of several follows. */
    private var sending: Job? = null

    /** The one that waits for its answer. */
    private var underWay: Jump? = null
    private var sentAt = 0L
    private var ending: Job? = null

    fun seek(titleNumber: ULong, positionMs: Long) {
        // The receiver takes no smaller parts, and would be told to stand a little before the target.
        val asked = Jump(titleNumber, positionMs / SECOND * SECOND)
        if (asked == jump) return
        ending?.cancel()
        jump = asked
        changed()
        if (sending?.isActive != true) sending = scope.launch { sendNewest() }
    }

    private suspend fun sendNewest() {
        var next = jump
        while (next != null) {
            val asked = next
            underWay = asked
            sentAt = clock()
            val outcome = link.seek(asked.titleNumber, asked.positionMs.toULong())
            underWay = null
            next = jump?.takeIf { it != asked }
            if (next == null) answered(outcome)
        }
    }

    private fun answered(outcome: CommandOutcome) {
        report(outcome)
        if (outcome != CommandOutcome.Confirmed) return end()
        ending = scope.launch {
            delay(REPORT_TIME)
            end()
        }
    }

    private fun end() {
        if (jump == null) return
        jump = null
        changed()
    }

    /** [playing] has just been told. The report of a jump may come before the answer to it, and older ones after it. */
    fun follow(playing: PlayingView?) {
        val asked = jump ?: return
        val isOver = playing?.titleNumber != asked.titleNumber
        val isSent = underWay == null || underWay == asked
        if (isOver || (isSent && playing.isAt(asked))) jump = null
    }

    private fun PlayingView.isAt(asked: Jump): Boolean {
        val position = positionMs?.toLong() ?: return false
        val played = clock() - sentAt
        return position in asked.positionMs - SECOND..asked.positionMs + played + SECOND
    }

    fun drop() {
        jump = null
    }

    private companion object {
        /** Milliseconds. */
        const val SECOND = 1_000L

        /** Milliseconds after which a jump that was taken counts as told. */
        const val REPORT_TIME = 3_000L
    }
}

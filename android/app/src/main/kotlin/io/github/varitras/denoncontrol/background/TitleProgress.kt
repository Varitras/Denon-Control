package io.github.varitras.denoncontrol.background

import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.heading

/** Where a title stood when the receiver told it. All in milliseconds. */
data class TitleProgress(
    val position: Long,
    val duration: Long,
    /** When that was, on the clock of [AppState.viewAt]. */
    val at: Long,
    val isRunning: Boolean
) {
    companion object {
        /** `null` where nothing plays or the source does not tell how long and how far, as with a station. */
        fun of(state: AppState): TitleProgress? {
            val view = state.view ?: return null
            val isOfNow = state.connection == ConnectionState.Connected && !state.isPlayingOld
            val playing = view.playing?.takeIf { isOfNow && view.main.power != false && it.heading != null }
            val duration = playing?.durationMs?.toLong()?.takeIf { it > 0 } ?: return null
            val position = playing.positionMs?.toLong() ?: return null
            return TitleProgress(position, duration, state.viewAt, playing.state == PlayingState.PLAYING)
        }
    }
}

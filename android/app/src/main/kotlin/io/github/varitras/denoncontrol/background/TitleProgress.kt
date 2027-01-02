package io.github.varitras.denoncontrol.background

import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.heading

/** Where a title stood when the receiver told it, or where it is asked to go on. All in milliseconds. */
data class TitleProgress(
    val position: Long,
    val duration: Long,
    /** When that was, on the clock of [AppState.viewAt]. */
    val at: Long,
    val isRunning: Boolean,
    /** By which the receiver knows the title, where it takes jumps within it; else `null`. */
    val titleNumber: ULong? = null
) {
    companion object {
        /** `null` where nothing plays or the source does not tell how long and how far, as with a station. */
        fun of(state: AppState): TitleProgress? {
            val view = state.now ?: return null
            val playing = view.playing?.takeIf { view.main.power != false && it.heading != null }
            val duration = playing?.durationMs?.toLong()?.takeIf { it > 0 } ?: return null
            val position = playing.positionMs?.toLong() ?: return null
            val jump = state.jump?.takeIf { it.titleNumber == playing.titleNumber }
            return TitleProgress(
                jump?.positionMs ?: position,
                duration,
                state.viewAt,
                isRunning = jump == null && playing.state == PlayingState.PLAYING,
                titleNumber = playing.titleNumber.takeIf { playing.canSeek }
            )
        }
    }
}

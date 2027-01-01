package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.SourceView

enum class Freshness { Now, Updating, Unreachable, Earlier }

/** What the widget and the quick setting show of the receiver, whether it is connected or not. */
data class Overview(
    /** Its name, `null` when none is set up. */
    val receiver: String?,
    val freshness: Freshness = Freshness.Earlier,
    /** Until when the values were those of now, in milliseconds since 1970; `null` without values. */
    val at: Long? = null,
    /** This and the following are `null` while unknown. */
    val isOn: Boolean? = null,
    val source: SourceView? = null,
    val isMuted: Boolean? = null,
    val volume: VolumeState? = null,
    val signal: SignalView? = null,
    /** HDR is that of now. */
    val hasLiveHdmi: Boolean = false,
    val playing: PlayingView? = null,
    /** All the receiver has; empty while unknown. */
    val sources: List<SourceView> = emptyList()
) {
    /** What a tap on the power button asks for: the opposite of what is shown, `null` while that is unknown. */
    val powerOrder: Order? get() = isOn?.let { if (it) Order.SwitchOff else Order.SwitchOn }

    companion object {
        /** `null` while the app does not know its receivers yet. */
        fun of(state: AppState, now: Long): Overview? {
            if (state.connection == ConnectionState.NoReceiver) return Overview(receiver = null)
            val receiver = state.receiver ?: return null
            val freshness = freshness(state)
            val isNow = freshness == Freshness.Now
            val shown = state.now ?: state.view
            val main = shown?.main
            return Overview(
                receiver,
                freshness,
                at = if (isNow) now else state.valuesAt,
                isOn = main?.power,
                source = main?.source,
                isMuted = main?.muted,
                volume = (if (isNow) state.volumeNow else state.volume).takeIf { it.decibels != null },
                signal = shown?.signal,
                hasLiveHdmi = state.hasLiveHdmi,
                playing = shown?.playing,
                // What there is to choose from stays the same.
                sources = state.view?.sources.orEmpty()
            )
        }

        private fun freshness(state: AppState): Freshness {
            val isOutOfReach =
                state.connection is ConnectionState.Waiting ||
                    state.connection == ConnectionState.NoWifi ||
                    state.connection is ConnectionState.PermissionMissing
            return when {
                state.now != null -> Freshness.Now
                state.isWanted -> if (isOutOfReach) Freshness.Unreachable else Freshness.Updating
                state.isUnreachable -> Freshness.Unreachable
                else -> Freshness.Earlier
            }
        }
    }
}

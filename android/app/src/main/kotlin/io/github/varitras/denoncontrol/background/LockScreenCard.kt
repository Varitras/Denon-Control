package io.github.varitras.denoncontrol.background

import android.content.res.Resources
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.VideoValue
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.heading
import io.github.varitras.denoncontrol.receiver.shortFormatName
import io.github.varitras.denoncontrol.receiver.sourceName

enum class CardButton(@param:DrawableRes val icon: Int, @param:StringRes val label: Int) {
    Previous(R.drawable.action_previous, R.string.previous),
    Play(R.drawable.action_play, R.string.play),
    Pause(R.drawable.action_pause, R.string.pause),
    Next(R.drawable.action_next, R.string.next),
    Softer(R.drawable.action_softer, R.string.softer),
    Louder(R.drawable.action_louder, R.string.louder),
    Mute(R.drawable.action_mute, R.string.mute),
    Unmute(R.drawable.action_unmute, R.string.unmute),
    End(R.drawable.action_end, R.string.controls_end)
}

/** Where a title stands, for Android to count on from. */
data class CardProgress(
    val position: Long,
    /** `null` for a station. */
    val duration: Long?,
    /** When it stood there, on the phone's running time. */
    val at: Long
) {
    companion object {
        fun of(state: AppState): CardProgress? {
            val playing = state.view?.playing ?: return null
            val position = playing.positionMs ?: return null
            return CardProgress(position.toLong(), playing.durationMs?.toLong(), state.viewAt)
        }
    }
}

/** What the controls on the lock screen show and offer. This is the only place that decides it. */
data class LockScreenCard(
    val title: String,
    val detail: String,
    val coverUrl: String? = null,
    /** Whether it is a title, which has a place to stand at. */
    val isMusic: Boolean = false,
    /** Whether something is on, be it music or a film. */
    val isPlaying: Boolean = false,
    /** In the order Android gives them their places. */
    val buttons: List<CardButton> = listOf(CardButton.End)
) {
    companion object {
        /** [isScreenOn]: whether values can be named that the receiver tells only when asked. */
        fun of(state: AppState, isScreenOn: Boolean, resources: Resources): LockScreenCard {
            val receiver = state.receiver.orEmpty()
            val view = state.view.takeIf { state.connection == ConnectionState.Connected }
            if (view == null) return LockScreenCard(resources.getString(missing(state)), receiver)
            if (view.main.power == false) return LockScreenCard(resources.getString(R.string.standby), receiver)
            val playing = view.playing
            val heading = playing?.heading ?: return ofSignal(view, receiver, isScreenOn, resources)
            return LockScreenCard(
                title = heading,
                detail = joined(playing.artist ?: playing.station.takeIf { it != heading }, receiver),
                coverUrl = playing.coverUrl,
                isMusic = true,
                isPlaying = playing.state == PlayingState.PLAYING,
                buttons = musicButtons(playing) + mute(view) + CardButton.End
            )
        }
    }
}

/** Why there are no values of now. */
private fun missing(state: AppState): Int = when {
    state.connection == ConnectionState.NoWifi -> R.string.wifi_missing

    // Also while it is tried again, or the words would change every few seconds.
    state.isUnreachable -> R.string.unreachable

    else -> R.string.updating
}

private fun musicButtons(playing: PlayingView): List<CardButton> {
    val play = if (playing.state == PlayingState.PLAYING) CardButton.Pause else CardButton.Play
    return if (playing.canSkip) listOf(CardButton.Previous, play, CardButton.Next) else listOf(play)
}

private fun mute(view: ReceiverView) = if (view.main.muted == true) CardButton.Unmute else CardButton.Mute

/** An HDMI source tells no title, so what arrives takes its place. */
private fun ofSignal(view: ReceiverView, receiver: String, isScreenOn: Boolean, resources: Resources): LockScreenCard {
    val source = view.main.source?.let { sourceName(it, resources) }
    val sound = soundLine(view.signal, resources)
    val picture = pictureText(view.signal, isScreenOn)
    return LockScreenCard(
        title = sound ?: source ?: receiver,
        detail = joined(source.takeIf { sound != null }, picture, receiver),
        isPlaying = true,
        buttons = listOf(CardButton.Softer, CardButton.Louder, mute(view), CardButton.End)
    )
}

/** `Dolby Atmos · 7.1 → 7.1.4`. */
private fun soundLine(signal: SignalView, resources: Resources): String? {
    if (signal.format == Reading.NoSignal) return resources.getString(R.string.value_no_signal)
    val format = signal.format.text?.let(::shortFormatName) ?: return null
    val arriving = signal.channelsIn.text
    val leaving = signal.channelsOut.text
    val isChanged = arriving != null && leaving != null && arriving != leaving
    val channels =
        if (isChanged) resources.getString(R.string.value_converted, arriving, leaving) else arriving ?: leaving
    return joined(format, channels)
}

/** `4K24 HDR10`. HDR may have changed unnoticed while nobody looked. */
private fun pictureText(signal: SignalView, isScreenOn: Boolean): String? {
    if (signal.kind == SignalKind.NOTHING || signal.kind == SignalKind.SOUND_ONLY) return null
    val resolution = shownSide(signal.resolution) ?: return null
    return listOfNotNull(resolution, shownSide(signal.hdr).takeIf { isScreenOn }).joinToString(" ")
}

private fun shownSide(value: VideoValue): String? = value.output.text ?: value.input.text

private val Reading.text: String? get() = (this as? Reading.Value)?.text

private const val BETWEEN = " · "

private fun joined(vararg parts: String?) = parts.filterNot(String?::isNullOrEmpty).joinToString(BETWEEN)

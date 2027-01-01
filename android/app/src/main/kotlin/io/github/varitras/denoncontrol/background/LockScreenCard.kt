package io.github.varitras.denoncontrol.background

import android.content.res.Resources
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.receiver.channelsText
import io.github.varitras.denoncontrol.receiver.formatText
import io.github.varitras.denoncontrol.receiver.heading
import io.github.varitras.denoncontrol.receiver.pictureText
import io.github.varitras.denoncontrol.receiver.sourceName
import io.github.varitras.denoncontrol.ui.volumeText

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

/** What the controls on the lock screen show and offer. This is the only place that decides it. */
data class LockScreenCard(
    val title: String,
    val detail: String,
    val coverUrl: String? = null,
    /** Whether something is on, be it music or a film. */
    val isPlaying: Boolean = false,
    /** In the order Android gives them their places. */
    val buttons: List<CardButton> = listOf(CardButton.End),
    /** In words, or that it is muted; `null` while there is none of now. */
    val volume: String? = null
) {
    /** What stands below the title. */
    val line: String get() = joined(volume, detail)

    companion object {
        /** [isScreenOn]: whether values can be named that the receiver tells only when asked. */
        fun of(state: AppState, isScreenOn: Boolean, resources: Resources): LockScreenCard {
            val receiver = state.receiver.orEmpty()
            val view = state.now ?: return LockScreenCard(resources.getString(missing(state)), receiver)
            if (view.main.power == false) return LockScreenCard(resources.getString(R.string.standby), receiver)
            val playing = view.playing
            val heading = playing?.heading
            val card = if (heading == null) {
                ofSignal(view, receiver, isScreenOn, resources).copy(buttons = signalButtons(view, state.connection))
            } else {
                ofMusic(view, playing, heading, receiver)
            }
            return card.copy(volume = volumeWords(state.volumeNow, resources))
        }
    }
}

private fun volumeWords(volume: VolumeState, resources: Resources): String? {
    if (volume.isMuted == true) return resources.getString(R.string.muted)
    return volumeText(volume, resources)?.let { resources.getString(R.string.volume_at, it.main) }
}

private fun ofMusic(view: ReceiverView, playing: PlayingView, heading: String, receiver: String) = LockScreenCard(
    title = heading,
    detail = joined(playing.artist ?: playing.station.takeIf { it != heading }, receiver),
    coverUrl = playing.coverUrl,
    isPlaying = playing.state == PlayingState.PLAYING,
    buttons = musicButtons(playing) + mute(view) + CardButton.End
)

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
    val sound = formatText(view.signal, resources)?.let { joined(it, channelsText(view.signal, resources)) }
    val picture = pictureText(view.signal, hasLiveHdmi = isScreenOn)
    return LockScreenCard(
        title = sound ?: source ?: receiver,
        detail = joined(source.takeIf { sound != null }, picture, receiver),
        isPlaying = true
    )
}

/**
 * The player's buttons come with its title, a moment after the source. Until then others would only
 * change under the finger.
 */
private fun signalButtons(view: ReceiverView, connection: ConnectionState): List<CardButton> {
    val isStreaming = view.main.source?.kind == SourceKind.STREAMING
    val isTitleToCome = isStreaming && view.playing == null && connection == ConnectionState.Reading
    val volume = if (isTitleToCome) emptyList() else listOf(CardButton.Softer, CardButton.Louder)
    return volume + mute(view) + CardButton.End
}

private const val BETWEEN = " · "

private fun joined(vararg parts: String?) = parts.filterNot(String?::isNullOrEmpty).joinToString(BETWEEN)

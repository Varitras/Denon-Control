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
    /** What plays: a title, or the source of a film. */
    val title: String,
    /** More about it. */
    val detail: String = "",
    /** The name of the receiver; empty when it stands in the title. */
    val receiver: String = "",
    val coverUrl: String? = null,
    /** Whether something is on, be it music or a film. */
    val isPlaying: Boolean = false,
    /** In the order Android gives them their places. */
    val buttons: List<CardButton> = listOf(CardButton.End),
    /** In words, or that it is muted; `null` while there is none of now. */
    val volume: String? = null,
    /** Whether the source tells no title, so that [detail] is what arrives. */
    val isFilm: Boolean = false
) {
    /** The first line of the card. */
    val headline: String get() = if (isFilm) joined(title, volume) else title

    /** The second line of the card. For a film there is no room for the receiver beside what arrives. */
    val line: String get() = if (isFilm) detail.ifEmpty { receiver } else joined(volume, detail, receiver)

    /** What stands below the title where the volume has a place of its own. */
    val about: String get() = joined(detail, receiver)

    companion object {
        /** [isScreenOn]: whether values can be named that the receiver tells only when asked. */
        fun of(state: AppState, isScreenOn: Boolean, resources: Resources): LockScreenCard {
            val receiver = state.receiver.orEmpty()
            val view = state.now ?: return LockScreenCard(resources.getString(missing(state)), receiver = receiver)
            if (view.main.power ==
                false
            ) {
                return LockScreenCard(resources.getString(R.string.standby), receiver = receiver)
            }
            val playing = view.playing
            val heading = playing?.heading
            val card = if (heading == null) {
                ofSignal(view, receiver, isScreenOn, resources).copy(buttons = signalButtons(view, state.connection))
            } else {
                ofMusic(view, playing, heading, receiver)
            }
            return card.copy(volume = volumeWords(state.volumeNow, isNamed = heading != null, resources))
        }
    }
}

/** [isNamed]: whether the word stands before the number. */
private fun volumeWords(volume: VolumeState, isNamed: Boolean, resources: Resources): String? {
    if (volume.isMuted == true) return resources.getString(R.string.muted)
    val number = volumeText(volume, resources)?.main ?: return null
    return if (isNamed) resources.getString(R.string.volume_at, number) else number
}

private fun ofMusic(view: ReceiverView, playing: PlayingView, heading: String, receiver: String) = LockScreenCard(
    title = heading,
    detail = joined(playing.artist ?: playing.station.takeIf { it != heading }),
    receiver = receiver,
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

/** An HDMI source tells no title, so it stands there itself. */
private fun ofSignal(view: ReceiverView, receiver: String, isScreenOn: Boolean, resources: Resources): LockScreenCard {
    val source = view.main.source?.let { sourceName(it, resources) }
    val sound = formatText(view.signal, resources)?.let { joined(it, channelsText(view.signal, resources)) }
    val picture = pictureText(view.signal, hasLiveHdmi = isScreenOn)
    return LockScreenCard(
        title = source ?: receiver,
        detail = joined(sound, picture),
        receiver = if (source == null) "" else receiver,
        isPlaying = true,
        isFilm = true
    )
}

/**
 * The player's buttons come with its title, a moment after the source. Until then others would only
 * change under the finger.
 */
private fun signalButtons(view: ReceiverView, connection: ConnectionState): List<CardButton> {
    val isStreaming = view.main.source?.kind == SourceKind.STREAMING
    val isTitleToCome = isStreaming && view.playing == null && connection == ConnectionState.Reading
    if (isTitleToCome) return listOf(mute(view), CardButton.End)
    // Android sets the first apart from the others, which then stand side by side.
    return listOf(CardButton.End, CardButton.Softer, CardButton.Louder, mute(view))
}

private const val BETWEEN = " · "

private fun joined(vararg parts: String?) = parts.filterNot(String?::isNullOrEmpty).joinToString(BETWEEN)

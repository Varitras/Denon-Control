package io.github.varitras.denoncontrol.widget

import android.content.Context
import android.content.res.Resources
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.receiver.Order
import io.github.varitras.denoncontrol.receiver.Overview
import io.github.varitras.denoncontrol.receiver.channelsText
import io.github.varitras.denoncontrol.receiver.formatText
import io.github.varitras.denoncontrol.receiver.heading
import io.github.varitras.denoncontrol.receiver.pictureText
import io.github.varitras.denoncontrol.receiver.sourceName
import io.github.varitras.denoncontrol.tiles.recentSources
import io.github.varitras.denoncontrol.tiles.withUsedSource
import io.github.varitras.denoncontrol.ui.freshnessText
import io.github.varitras.denoncontrol.ui.timeText
import io.github.varitras.denoncontrol.ui.volumeText

/** One of the sources to choose from. */
data class SourceButton(val name: String, val order: Order, val isChosen: Boolean)

/** The words and buttons of the widget. */
data class WidgetContent(
    val name: String,
    /** Source and time in little room, or in place of the source, on a line of its own, what is wrong. */
    val brief: String,
    /** With more room: what plays or arrives, more about it, and which receiver says so since when. */
    val headline: String,
    val facts: String,
    val origin: String,
    /** The volume, or that there is none because the receiver is off. */
    val volume: String,
    /** The volume alone. */
    val level: String,
    val sources: List<SourceButton>,
    val isOn: Boolean?,
    val isMuted: Boolean,
    /** Whom the buttons are for; without one they lead to the app. */
    val receiver: String?,
    /** `null` asks how things are before anything is switched. */
    val power: Order?,
    val mute: Order?,
    /** Whether volume and mute can be asked for; a receiver that is off takes neither. */
    val takesVolume: Boolean,
    /** `false` while the app does not know its receivers yet. */
    val isKnown: Boolean
) {
    /** A source would switch the receiver on, so it has to be known to be on. */
    val takesSource: Boolean get() = receiver != null && isOn == true

    companion object {
        /** [recent] are the tokens of the sources used last, the newest first. */
        fun of(overview: Overview?, recent: List<String>, context: Context): WidgetContent {
            val resources = context.resources
            val unknown = context.getString(R.string.value_unknown)
            val source = overview?.source?.let { sourceName(it, resources) } ?: unknown
            val word = overview?.let { freshnessText(it, context) }
            val time = overview?.let { timeText(it, context) }
            val noReceiver = if (overview == null) R.string.app_name else R.string.widget_no_receiver
            val name = overview?.receiver ?: context.getString(noReceiver)
            val standby = context.getString(R.string.standby).takeIf { overview?.isOn == false }
            val level = overview?.volume?.let { volumeText(it, resources) }?.main.takeIf { standby == null } ?: unknown
            val (headline, facts) = when {
                overview?.receiver == null -> name to ""
                standby != null -> standby to ""
                else -> titleOf(overview, resources) ?: (source to "")
            }
            return WidgetContent(
                name = name,
                brief = when {
                    overview?.receiver == null -> ""
                    word == null -> joined(source, time)
                    else -> listOfNotNull(word, time).joinToString("\n")
                },
                headline = headline,
                facts = facts,
                origin = if (overview?.receiver == null) "" else joined(name, word, time),
                volume = standby ?: level,
                level = level,
                sources = overview?.let { sourceButtons(it, recent, resources) }.orEmpty(),
                isOn = overview?.isOn,
                isMuted = overview?.isMuted == true,
                receiver = overview?.receiver,
                power = overview?.powerOrder,
                mute = overview?.isMuted?.let { if (it) Order.Unmute else Order.Mute },
                takesVolume = overview?.receiver != null && overview.isOn != false,
                isKnown = overview != null
            )
        }

        /** Title and artist, else sound and picture; `null` until either was read. */
        private fun titleOf(overview: Overview, resources: Resources): Pair<String, String>? {
            val playing = overview.playing
            val heading = playing?.heading
            if (heading !=
                null
            ) {
                return heading to (playing.artist ?: playing.station.takeIf { it != heading }).orEmpty()
            }
            val signal = overview.signal ?: return null
            val format = formatText(signal, resources) ?: return null
            return format to joined(channelsText(signal, resources), pictureText(signal, overview.hasLiveHdmi))
        }

        /** The same ones the app offers on its start page. */
        private fun sourceButtons(overview: Overview, recent: List<String>, resources: Resources): List<SourceButton> {
            val current = overview.source?.token
            val usedLast = if (current == null) recent else withUsedSource(recent, current)
            return recentSources(overview.sources, usedLast).map {
                SourceButton(sourceName(it, resources), Order.ChooseSource(it.token), it.token == current)
            }
        }
    }
}

private fun joined(vararg parts: String?) = listOfNotNull(*parts).joinToString(" · ")

package io.github.varitras.denoncontrol.widget

import android.content.Context
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.receiver.Order
import io.github.varitras.denoncontrol.receiver.Overview
import io.github.varitras.denoncontrol.receiver.sourceName
import io.github.varitras.denoncontrol.ui.freshnessText
import io.github.varitras.denoncontrol.ui.timeText
import io.github.varitras.denoncontrol.ui.volumeText

/** The words and buttons of the widget. */
data class WidgetContent(
    val name: String,
    /** When the values were those of now, and why they may not be any more. */
    val status: String,
    /** Source and time in little room, or in place of the source, on a line of its own, what is wrong. */
    val brief: String,
    val source: String,
    val volume: String,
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
    companion object {
        fun of(overview: Overview?, context: Context): WidgetContent {
            val unknown = context.getString(R.string.value_unknown)
            val source = overview?.source?.let { sourceName(it, context.resources) } ?: unknown
            val word = overview?.let { freshnessText(it, context) }
            val time = overview?.let { timeText(it, context) }
            val noReceiver = if (overview == null) R.string.app_name else R.string.widget_no_receiver
            return WidgetContent(
                name = overview?.receiver ?: context.getString(noReceiver),
                status = joined(word, time),
                brief = when {
                    overview?.receiver == null -> ""
                    word == null -> joined(source, time)
                    else -> listOfNotNull(word, time).joinToString("\n")
                },
                source = source,
                volume = overview?.let { volumeOf(it, context) } ?: unknown,
                isOn = overview?.isOn,
                isMuted = overview?.isMuted == true,
                receiver = overview?.receiver,
                power = overview?.powerOrder,
                mute = overview?.isMuted?.let { if (it) Order.Unmute else Order.Mute },
                takesVolume = overview?.receiver != null && overview.isOn != false,
                isKnown = overview != null
            )
        }

        private fun volumeOf(overview: Overview, context: Context): String? {
            if (overview.isOn == false) return context.getString(R.string.standby)
            return overview.volume?.let { volumeText(it, context.resources) }?.main
        }
    }
}

private fun joined(vararg parts: String?) = listOfNotNull(*parts).joinToString(" · ")

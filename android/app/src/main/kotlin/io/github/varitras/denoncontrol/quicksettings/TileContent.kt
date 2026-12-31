package io.github.varitras.denoncontrol.quicksettings

import android.content.Context
import android.service.quicksettings.Tile
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.receiver.Freshness
import io.github.varitras.denoncontrol.receiver.Overview
import io.github.varitras.denoncontrol.ui.freshnessText
import io.github.varitras.denoncontrol.ui.timeText
import io.github.varitras.denoncontrol.ui.volumeText

/** What the quick setting says; [state] is one of [Tile]'s. */
data class TileContent(val label: String, val subtitle: String, val state: Int) {
    companion object {
        /** [overview] is `null` while the app does not know its receivers yet. */
        fun of(overview: Overview?, context: Context): TileContent {
            val name = overview?.receiver
            if (name == null) {
                val reason = if (overview == null) "" else context.getString(R.string.widget_no_receiver)
                return TileContent(context.getString(R.string.app_name), reason, Tile.STATE_UNAVAILABLE)
            }
            val state = if (overview.isOn == true) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            return TileContent(name, freshnessText(overview, context) ?: powerText(overview, context), state)
        }

        private fun powerText(overview: Overview, context: Context): String {
            val power = when (overview.isOn) {
                true -> R.string.on
                false -> R.string.off
                null -> R.string.value_unknown
            }
            val detail = when {
                overview.freshness != Freshness.Now -> timeText(overview, context)
                overview.isOn == true -> overview.volume?.let { volumeText(it, context.resources) }?.main
                else -> null
            }
            return listOfNotNull(context.getString(power), detail).joinToString(" · ")
        }
    }
}

package io.github.varitras.denoncontrol.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Bluetooth
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.Headphones
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.RoomPlan
import io.github.varitras.denoncontrol.ui.parts.Shown
import io.github.varitras.denoncontrol.ui.parts.placedSpeakers
import io.github.varitras.denoncontrol.ui.theme.TileType

@Composable
fun SpeakersTile(view: ReceiverView, isLarge: Boolean) {
    if (view.headphones != Headphones.NONE) return HeadphonesInstead(view.headphones)
    val present = view.signal.speakers.filter { it.present }
    val placed = placedSpeakers(view.signal.speakers)
    if (placed.isEmpty()) {
        val unknown = Shown(stringResource(R.string.value_unknown))
        return SingleValue(stringResource(R.string.tile_speakers), unknown, isNarrow = false)
    }
    val name = stringResource(R.string.tile_speakers)
    val playing = stringResource(
        R.string.speakers_playing,
        present.filter { it.plays }.joinToString { it.label }
    )
    val unplaced = view.signal.skippedSpeakers.toInt() + present.size - placed.size
    Column(Modifier.fillMaxSize().padding(8.dp)) {
        RoomPlan(
            placed,
            isLarge,
            Modifier.weight(1f).clearAndSetSemantics { contentDescription = "$name. $playing" }
        )
        if (unplaced > 0) {
            FittingText(
                stringResource(R.string.speakers_unplaced, unplaced),
                TileType.narrowName,
                Modifier.align(Alignment.CenterHorizontally),
                MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
    }
}

/** What plays instead of the speakers; not for [Headphones.NONE]. */
@Composable
fun HeadphonesInstead(headphones: Headphones, modifier: Modifier = Modifier) = Column(
    modifier.fillMaxSize().padding(14.dp),
    Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
    Alignment.CenterHorizontally
) {
    val isBluetooth = headphones == Headphones.BLUETOOTH
    val icon = if (isBluetooth) Icons.Rounded.Bluetooth else Icons.Rounded.Headphones
    Icon(icon, null, Modifier.size(40.dp), tint = MaterialTheme.colorScheme.primary)
    FittingText(
        stringResource(if (isBluetooth) R.string.headphones_bluetooth else R.string.headphones_plugged_in),
        MaterialTheme.typography.titleMedium,
        maxLines = 3,
        textAlign = TextAlign.Center
    )
}

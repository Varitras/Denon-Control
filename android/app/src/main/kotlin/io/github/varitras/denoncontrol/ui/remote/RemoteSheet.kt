package io.github.varitras.denoncontrol.ui.remote

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.ui.FrameShape
import io.github.varitras.denoncontrol.ui.LoudOffer
import io.github.varitras.denoncontrol.ui.VolumeActions
import io.github.varitras.denoncontrol.ui.VolumeBar
import io.github.varitras.denoncontrol.ui.VolumeColumn
import io.github.varitras.denoncontrol.ui.frameShape
import io.github.varitras.denoncontrol.ui.parts.Sheet
import io.github.varitras.denoncontrol.ui.parts.SheetTitle
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** What the sheet needs besides its keys: status bar, handle, title, volume and navigation bar. */
private val BESIDES_KEYS = 270.dp

/** On a turned phone, where volume and keys stand side by side. */
private val BESIDES_LOW_KEYS = 100.dp
private val LOW_ROW = 52.dp

/** On a tablet still within reach of a thumb. */
private val HIGHEST_ROW = 120.dp
private const val BLOCKED_ALPHA = 0.5f

/** The whole remote control over any start page, with the volume, whose own bar it covers. */
@Composable
fun RemoteSheet(remote: Remote, volume: VolumeState, actions: VolumeActions, allowLoud: () -> Unit, close: () -> Unit) =
    Sheet(close) {
        val window = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.toSize().toDpSize() }
        val isLow = frameShape(window.width, window.height) == FrameShape.Low
        val room = window.height - if (isLow) BESIDES_LOW_KEYS else BESIDES_KEYS
        val row = (room / REMOTE_ROWS).coerceIn(if (isLow) LOW_ROW else Sizes.control, HIGHEST_ROW)
        val keys = Modifier.height(row * REMOTE_ROWS).alpha(if (remote.block == null) 1f else BLOCKED_ALPHA)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = Spacing.page)) {
            if (!isLow) SheetTitle(stringResource(R.string.remote))
            remote.block?.let {
                Text(
                    stringResource(it.reason),
                    Modifier
                        .padding(horizontal = Spacing.section)
                        .padding(bottom = Spacing.gap)
                        .semantics { liveRegion = LiveRegionMode.Polite },
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
            if (isLow) {
                val sides = Modifier.padding(start = Spacing.page - KEYS_EDGE, end = Spacing.page)
                Row(sides, Arrangement.spacedBy(Spacing.gap)) {
                    RemoteKeys(remote, KeySize.Sheet, keys.weight(1f))
                    VolumeColumn(volume, actions, Modifier.height(row * REMOTE_ROWS).padding(vertical = KEYS_EDGE))
                }
                LoudOffer(volume, allowLoud)
            } else {
                // The keys keep some distance to the edge themselves.
                RemoteKeys(remote, KeySize.Sheet, keys.padding(horizontal = Spacing.page - KEYS_EDGE))
                LoudOffer(volume, allowLoud)
                VolumeBar(volume, actions, Modifier.fillMaxWidth().padding(Spacing.page, Spacing.gap))
            }
        }
    }

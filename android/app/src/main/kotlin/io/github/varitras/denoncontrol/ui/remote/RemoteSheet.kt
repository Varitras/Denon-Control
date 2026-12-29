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

/** On a turned phone all rows have to fit into its height. */
private val LOW_ROW = 52.dp
private const val BLOCKED_ALPHA = 0.5f

/** The whole remote control over any start page, with the volume, whose own bar it covers. */
@Composable
fun RemoteSheet(remote: Remote, volume: VolumeState, actions: VolumeActions, allowLoud: () -> Unit, close: () -> Unit) =
    Sheet(close) {
        val window = LocalWindowInfo.current.containerSize
        val isLow =
            with(LocalDensity.current) { frameShape(window.width.toDp(), window.height.toDp()) } == FrameShape.Low
        val row = if (isLow) LOW_ROW else Sizes.control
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
                    RemoteKeys(remote, isWhole = true, keys.weight(1f))
                    VolumeColumn(volume, actions, Modifier.height(row * REMOTE_ROWS).padding(vertical = KEYS_EDGE))
                }
                LoudOffer(volume, allowLoud)
            } else {
                // The keys keep some distance to the edge themselves.
                RemoteKeys(remote, isWhole = true, keys.padding(horizontal = Spacing.page - KEYS_EDGE))
                LoudOffer(volume, allowLoud)
                VolumeBar(volume, actions, Modifier.fillMaxWidth().padding(Spacing.page, Spacing.gap))
            }
        }
    }

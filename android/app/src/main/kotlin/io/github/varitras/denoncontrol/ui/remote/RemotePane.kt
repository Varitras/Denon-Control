package io.github.varitras.denoncontrol.ui.remote

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import io.github.varitras.denoncontrol.ui.theme.Shapes

/** The whole remote control on a page that says itself where the connection stands. */
@Composable
fun RemotePane(remote: Remote, modifier: Modifier = Modifier) =
    Box(modifier.clip(Shapes.tile).background(MaterialTheme.colorScheme.surfaceContainer)) {
        RemoteKeys(remote, KeySize.Sheet, Modifier.alpha(if (remote.block == null) 1f else BLOCKED_ALPHA))
    }

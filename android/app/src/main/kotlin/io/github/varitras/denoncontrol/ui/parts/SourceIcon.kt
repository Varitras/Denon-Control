package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Input
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Bluetooth
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.SportsEsports
import androidx.compose.material.icons.rounded.Theaters
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.ui.graphics.vector.ImageVector
import io.github.varitras.denoncontrol.core.SourceKind

fun sourceIcon(kind: SourceKind?): ImageVector = when (kind) {
    SourceKind.TELEVISION -> Icons.Rounded.Tv
    SourceKind.PLAYER -> Icons.Rounded.Movie
    SourceKind.DISC -> Icons.Rounded.Theaters
    SourceKind.GAME -> Icons.Rounded.SportsEsports
    SourceKind.STREAMING -> Icons.Rounded.MusicNote
    SourceKind.CD, SourceKind.TURNTABLE -> Icons.Rounded.Album
    SourceKind.RADIO -> Icons.Rounded.Radio
    SourceKind.BLUETOOTH -> Icons.Rounded.Bluetooth
    SourceKind.OTHER, null -> Icons.AutoMirrored.Rounded.Input
}

package io.github.varitras.denoncontrol.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Input
import androidx.compose.material.icons.automirrored.rounded.ShowChart
import androidx.compose.material.icons.rounded.AspectRatio
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Hd
import androidx.compose.material.icons.rounded.HdrOn
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.MeetingRoom
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material.icons.rounded.SettingsRemote
import androidx.compose.material.icons.rounded.SurroundSound
import androidx.compose.material.icons.rounded.SwapHoriz
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.receiver.heading
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.Tile
import io.github.varitras.denoncontrol.tiles.TileKind
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.Shown
import io.github.varitras.denoncontrol.ui.parts.readingText
import io.github.varitras.denoncontrol.ui.parts.shown
import io.github.varitras.denoncontrol.ui.parts.shownPicture
import io.github.varitras.denoncontrol.ui.parts.toldSampleRate
import io.github.varitras.denoncontrol.ui.remote.KeySize
import io.github.varitras.denoncontrol.ui.remote.RemoteKeys
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.TileType

/** For values that may be those of an earlier connection. */
private const val OUTDATED_ALPHA = 0.5f

/** While arranging, what a tile shows steps back behind the buttons on it. */
private const val ARRANGED_ALPHA = 0.55f

fun tileIcon(kind: TileKind): ImageVector = when (kind) {
    TileKind.NowPlaying -> Icons.Rounded.PlayCircle
    TileKind.Sound -> Icons.Rounded.GraphicEq
    TileKind.Picture -> Icons.Rounded.Hd
    TileKind.InAndOut -> Icons.Rounded.SwapHoriz
    TileKind.Remote -> Icons.Rounded.SettingsRemote
    TileKind.Sources -> Icons.AutoMirrored.Rounded.Input
    TileKind.SoundMode -> Icons.Rounded.Tune
    TileKind.RoomCorrection -> Icons.Rounded.Home
    TileKind.Zone2 -> Icons.Rounded.MeetingRoom
    TileKind.History -> Icons.Rounded.History
    TileKind.QuickSelect -> Icons.Rounded.Bolt
    TileKind.Resolution -> Icons.Rounded.AspectRatio
    TileKind.Hdr -> Icons.Rounded.HdrOn
    TileKind.SampleRate -> Icons.AutoMirrored.Rounded.ShowChart
    TileKind.Channels -> Icons.Rounded.SurroundSound
    TileKind.ColourDepth -> Icons.Rounded.Palette
    TileKind.Sleep -> Icons.Rounded.Bedtime
}

@Composable
fun tileName(kind: TileKind): String = stringResource(
    when (kind) {
        TileKind.NowPlaying -> R.string.tile_now_playing
        TileKind.Sound -> R.string.signal_sound
        TileKind.Picture -> R.string.signal_picture
        TileKind.InAndOut -> R.string.tile_in_and_out
        TileKind.Remote -> R.string.remote
        TileKind.Sources -> R.string.tile_sources
        TileKind.SoundMode -> R.string.sound_mode
        TileKind.RoomCorrection -> R.string.tile_room_correction
        TileKind.Zone2 -> R.string.tile_zone2
        TileKind.History -> R.string.tile_history
        TileKind.QuickSelect -> R.string.tile_quick_select
        TileKind.Resolution -> R.string.picture_resolution
        TileKind.Hdr -> R.string.picture_hdr
        TileKind.SampleRate -> R.string.sound_sample_rate
        TileKind.Channels -> R.string.sound_channels
        TileKind.ColourDepth -> R.string.picture_colour_depth
        TileKind.Sleep -> R.string.sleep_timer
    }
)

/** The receiver tells HDR, colour depth and colour space only when asked, so while one is on the screen. */
val TileKind.showsHdmiValues: Boolean
    get() = this in setOf(TileKind.Picture, TileKind.InAndOut, TileKind.Hdr, TileKind.ColourDepth, TileKind.NowPlaying)

/** What a tap on the whole tile does; `null` for a tile that only shows or has buttons of its own. */
private fun tapOf(tile: Tile, content: HomeContent): (() -> Unit)? {
    val view = content.view
    val isWide = tile.size.width == 4
    fun open(sheet: HomeSheet) = { content.open(sheet) }.takeIf { content.isCurrent }
    return when (tile.kind) {
        TileKind.NowPlaying -> when {
            view.playing?.heading != null -> content.navigation.openPlayer
            content.isWaitingForMusic -> content.navigation.openLibrary
            else -> content.navigation.openSignal
        }

        TileKind.Sources -> open(HomeSheet.Sources(ZoneId.MAIN)).takeUnless { isWide }

        TileKind.SoundMode -> open(HomeSheet.SoundModes).takeUnless { isWide }

        TileKind.RoomCorrection ->
            open(HomeSheet.DiracSlots).takeIf { !isWide && view.sound.room is RoomCorrection.Dirac }

        TileKind.Zone2 -> open(HomeSheet.Zone2)

        TileKind.Sleep -> open(HomeSheet.Sleep(ZoneId.MAIN))

        TileKind.QuickSelect, TileKind.Remote -> null

        else -> content.navigation.openSignal
    }
}

/** Set apart by its background, like a chosen button. */
private fun isRunning(kind: TileKind, content: HomeContent) = when (kind) {
    TileKind.Zone2 -> content.view.zone2?.power == true
    TileKind.Sleep -> content.view.main.sleep is SleepView.Minutes
    else -> false
}

/** Whether the tile is nothing but buttons, which say what they choose but not of what. */
private fun hasOwnButtons(tile: Tile, content: HomeContent): Boolean {
    val isWide = tile.size.width == 4
    val room = content.view.sound.room
    return when (tile.kind) {
        TileKind.QuickSelect, TileKind.Remote -> true
        TileKind.Sources, TileKind.SoundMode -> isWide
        TileKind.RoomCorrection -> isWide && room is RoomCorrection.Dirac && room.slots.isNotEmpty()
        else -> false
    }
}

/** Text on the background of what runs. */
private fun ColorScheme.onItsBackground() =
    copy(onSurface = onSecondaryContainer, onSurfaceVariant = onSecondaryContainer)

/** Only what the receiver told on this connection may look like it. */
internal fun isCurrent(kind: TileKind, content: HomeContent) = when (kind) {
    TileKind.NowPlaying -> content.isPlayingCurrent
    TileKind.Sources -> content.isCurrent || (content.takesSource && content.knowsSource)
    TileKind.Remote -> content.remote.block == null
    else -> content.isCurrent
}

/** While the page is arranged ([isArranging]) nothing on the tile can be tapped. */
@Composable
fun HomeTile(tile: Tile, content: HomeContent, isArranging: Boolean, modifier: Modifier = Modifier) {
    val colours = MaterialTheme.colorScheme
    val isOffered = tile.kind in content.offered
    val tap = tapOf(tile, content).takeIf { isOffered && !isArranging }
    val alpha = when {
        isArranging -> ARRANGED_ALPHA
        isCurrent(tile.kind, content) -> 1f
        else -> OUTDATED_ALPHA
    }
    val name = tileName(tile.kind).takeIf { isOffered && hasOwnButtons(tile, content) }
    val isRunning = isRunning(tile.kind, content)
    val behind = if (isRunning) colours.secondaryContainer else colours.surfaceContainer
    Box(
        modifier
            .clip(Shapes.tile)
            .background(behind)
            .then(if (tap == null) Modifier else Modifier.clickable(role = Role.Button, onClick = tap))
            // One sentence for the whole tile; buttons on it stay on their own.
            .semantics(mergeDescendants = true) { name?.let { contentDescription = it } }
    ) {
        // With this on the tile itself Android 16 no longer drew the background once the alpha was 1 again.
        Box(Modifier.fillMaxSize().alpha(alpha)) {
            MaterialTheme(if (isRunning) colours.onItsBackground() else colours) {
                if (isOffered) TileContent(tile, content) else NotOffered(tile)
            }
        }
    }
}

@Composable
private fun NotOffered(tile: Tile) = Column(Modifier.fillMaxSize().padding(10.dp).alpha(OUTDATED_ALPHA)) {
    FittingText(tileName(tile.kind), TileType.name)
    FittingText(
        listOf(stringResource(R.string.blocked_not_offered), stringResource(R.string.value_unknown)),
        TileType.narrowName,
        maxLines = 4
    )
}

@Composable
private fun TileContent(tile: Tile, content: HomeContent) {
    val view = content.view
    val signal = view.signal
    val isNarrow = tile.size.width == 1
    val isHalf = tile.size.width == 2
    val isLow = tile.size.height == 1
    when (tile.kind) {
        TileKind.NowPlaying -> NowPlayingTile(content, tile.size)

        TileKind.Sound -> SoundTile(view, isLow)

        TileKind.Picture -> PictureTile(signal, isLow)

        TileKind.InAndOut -> InAndOutTile(view, tile.size.height)

        TileKind.Remote -> RemoteKeys(content.remote, if (isHalf) KeySize.SmallTile else KeySize.LargeTile)

        TileKind.Sources -> SourcesTile(content, isHalf)

        TileKind.SoundMode -> SoundModeTile(content, isHalf)

        TileKind.RoomCorrection -> RoomCorrectionTile(content, isHalf)

        TileKind.Zone2 -> Zone2Tile(content, isNarrow)

        TileKind.History -> HistoryTile(view.history, isWide = !isHalf)

        TileKind.QuickSelect -> QuickSelectTile(content, tile.size)

        TileKind.Resolution ->
            SingleValue(
                listOf(tileName(tile.kind), stringResource(R.string.signal_picture)),
                shownPicture(signal).inTile(isNarrow),
                isNarrow
            )

        TileKind.Hdr -> SingleValue(tileName(tile.kind), shown(signal.hdr).inTile(isNarrow), isNarrow)

        TileKind.ColourDepth -> SingleValue(
            listOf(tileName(tile.kind), stringResource(R.string.colour_depth_short)),
            shown(signal.colourDepth).inTile(isNarrow),
            isNarrow
        )

        TileKind.SampleRate -> SingleValue(
            listOf(tileName(tile.kind), stringResource(R.string.sample_rate_short)),
            Shown(readingText(signal.toldSampleRate)),
            isNarrow
        )

        TileKind.Channels ->
            SingleValue(
                listOf(tileName(tile.kind), stringResource(R.string.channels_short)),
                shown(signal.channelsIn, signal.channelsOut).inTile(isNarrow),
                isNarrow
            )

        TileKind.Sleep -> SleepTile(view.main.sleep, isNarrow)
    }
}

/** One column has room for one side only; its arrow says that there is another. */
private fun Shown.inTile(isNarrow: Boolean) = if (isNarrow) Shown(texts.takeLast(1), isConverted, spoken) else this

private val ZONE_TILE_HEIGHT = 84.dp

/** Zone 2 plays on by itself while the main zone is off. */
@Composable
fun RunningZone2(content: HomeContent) = HomeTile(
    Tile(TileKind.Zone2),
    content,
    isArranging = false,
    Modifier.widthIn(max = Spacing.pageWidth / 2).fillMaxWidth().height(ZONE_TILE_HEIGHT)
)

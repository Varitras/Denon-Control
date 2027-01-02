package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp

/** Where the remote control stands while it is on the page; else it opens above it. */
enum class RemotePlace { Beside, BelowTiles }

/** The columns of a page and how wide it is, of which the signal has 1. */
enum class Columns(val page: Float, val hasSignal: Boolean = true, val remote: RemotePlace? = null) {
    Single(1f, hasSignal = false),
    TilesSignalRemote(1.25f, remote = RemotePlace.Beside),
    TilesSignal(1.15f),
    TilesAboveRemoteSignal(1.15f, remote = RemotePlace.BelowTiles),
    SoundSignal(1f)
}

/** What the columns depend on besides the size of the window. */
data class ColumnConditions(
    val page: Page,
    /** Else the page says why there are none. */
    val showsValues: Boolean = true,
    val isArranging: Boolean = false,
    val isEqualizerOpen: Boolean = false
)

private val LEAST_HEIGHT = 480.dp
private val TWO_COLUMNS = 700.dp
private val THREE_COLUMNS = 1040.dp
private val REMOTE_BELOW_TILES = 1_000.dp

/** The one place that decides which columns there are in a [window]. */
fun columnsFor(window: DpSize, now: ColumnConditions): Columns {
    val isAtSide = frameShape(window.width, window.height) != FrameShape.Upright
    val width = if (isAtSide) window.width - RAIL_WIDTH else window.width
    if (window.height < LEAST_HEIGHT || width < TWO_COLUMNS || !now.showsValues) return Columns.Single
    return when (now.page) {
        Page.Start -> if (now.isArranging) Columns.Single else startColumns(width, window.height)
        Page.Sound -> if (now.isEqualizerOpen) Columns.Single else Columns.SoundSignal
        Page.Library, Page.More -> Columns.Single
    }
}

private fun startColumns(width: Dp, height: Dp): Columns = when {
    width >= THREE_COLUMNS -> Columns.TilesSignalRemote
    height >= REMOTE_BELOW_TILES -> Columns.TilesAboveRemoteSignal
    else -> Columns.TilesSignal
}

/** The signal has its place beside the tiles whenever the receiver told values. */
fun hasSignalBesideTiles(window: DpSize): Boolean = columnsFor(window, ColumnConditions(Page.Start)).hasSignal

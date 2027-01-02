package io.github.varitras.denoncontrol.ui.home

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.OpenInFull
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.tiles.HomePage
import io.github.varitras.denoncontrol.tiles.PlacedTile
import io.github.varitras.denoncontrol.tiles.Tile
import io.github.varitras.denoncontrol.tiles.TileGrid
import io.github.varitras.denoncontrol.tiles.TileKind
import io.github.varitras.denoncontrol.ui.parts.HeldKeys
import io.github.varitras.denoncontrol.ui.parts.LocalHeldKeys
import io.github.varitras.denoncontrol.ui.parts.staysDown
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlinx.coroutines.delay

private val LOWEST_ROW = 86.dp
private val HIGHEST_ROW = 104.dp

/** Rows grow by this part of what the text grows by; the rest is what they have to spare. */
private const val ROW_GROWTH = 0.5f
private const val MOVE_MILLISECONDS = 200
private const val ARRANGED_SCALE = 0.95f
private const val HELD_SCALE = 1.03f

/** Milliseconds. Shorter than usual while arranging, where a finger is there to move tiles. */
private const val HOLD_TO_MOVE = 180L

/** At the upper and lower edge a held tile scrolls the page, at its fastest this far in a second. */
private val SCROLL_EDGE = 72.dp
private val SCROLL_SPEED = 720.dp
private const val NANOSECONDS_PER_SECOND = 1e9f

/** What can be done to the tiles of a page. */
class ArrangeActions(
    val start: () -> Unit,
    val remove: (TileKind) -> Unit,
    val resize: (TileKind) -> Unit,
    /** To this place in the page's order. */
    val move: (TileKind, Int) -> Unit
)

/** Pixels of one column and one row, the gap included. */
private class Cells(val width: Float, val height: Float) {
    fun corner(place: PlacedTile) = Offset(place.column * width, place.row * height)

    fun size(tile: Tile) = Size(tile.size.width * width, tile.size.height * height)

    fun tileAt(point: Offset, placed: List<PlacedTile>): PlacedTile? =
        placed.find { it.covers((point.x / width).toInt(), (point.y / height).toInt()) }
}

/** Milliseconds; while a page appears or the screen turns, other heights than its own pass by. */
private const val LASTING = 500L

/** The greatest height the page has had for a while, or the one [now]. */
@Composable
private fun tallestRoom(now: Dp, isArranging: Boolean): Dp {
    var lasting by remember(LocalWindowInfo.current.containerSize, isArranging) { mutableStateOf(0.dp) }
    val isTallest = now > lasting
    LaunchedEffect(now, isTallest) {
        delay(LASTING)
        if (isTallest) lasting = now
    }
    return maxOf(now, lasting)
}

/** A tile on its way. [order] is what the page becomes when it is let go. */
private data class Held(
    val kind: TileKind,
    /** From the tile's corner to the finger. */
    val grip: Offset,
    /** The finger on the screen part the page scrolls in. */
    val finger: Offset,
    val order: List<Tile>
)

@Composable
internal fun rowHeight(viewport: Dp, rows: Int): Dp {
    val growth = 1 + (LocalDensity.current.fontScale - 1).coerceAtLeast(0f) * ROW_GROWTH
    val fitting = (viewport - Spacing.gap) / rows.coerceAtLeast(1)
    return fitting.coerceIn(LOWEST_ROW * growth, HIGHEST_ROW * growth)
}

/** The tiles of a page, below [header], as large as the page allows, else it scrolls. */
@Composable
fun TileGridView(
    page: HomePage,
    isArranging: Boolean,
    actions: ArrangeActions,
    modifier: Modifier = Modifier,
    header: @Composable () -> Unit = {},
    content: @Composable (Tile, Modifier) -> Unit
) = BoxWithConstraints(modifier.fillMaxSize()) {
    val density = LocalDensity.current
    // A line that comes and goes below the page takes from what is seen, not from the tiles' size.
    val room = tallestRoom(maxHeight, isArranging)
    val rowHeight = rowHeight(room, TileGrid.rows(remember(page.tiles) { TileGrid.place(page.tiles) }))
    val columnWidth = (maxWidth - Spacing.page * 2 + Spacing.gap) / TileGrid.COLUMNS
    val cells = with(density) { Cells(columnWidth.toPx(), rowHeight.toPx()) }
    val viewport = with(density) { maxHeight.toPx() }
    val scroll = rememberScrollState()

    // Until the page has the new order, a tile let go stays where it was put.
    var held by remember { mutableStateOf<Held?>(null) }
    var putDown by remember(page.tiles) { mutableStateOf<List<Tile>?>(null) }
    // One picked up where not all tiles were shown counts from when they are.
    val tiles = held?.order?.takeIf { it.size == page.tiles.size } ?: putDown ?: page.tiles
    val placed = remember(tiles) { TileGrid.place(tiles) }

    val haptics = LocalHapticFeedback.current
    val keys = remember { HeldKeys() }
    fun drag(now: Held, finger: Offset): Held {
        val middle = Offset(finger.x, finger.y + scroll.value) - now.grip +
            cells.size(tiles.first { it.kind == now.kind }).center
        val order = TileGrid.orderNearest(page.tiles, now.kind, middle.x / cells.width, middle.y / cells.height)
        if (order != now.order) haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
        return now.copy(finger = finger, order = order)
    }

    val hold = rememberUpdatedState(
        HoldActions(
            holdTime = if (isArranging) HOLD_TO_MOVE else null,
            pickUp = { point ->
                val tile = cells.tileAt(point, placed)?.takeIf { isArranging || keys.isEmpty }
                if (tile != null) {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    val finger = point - Offset(0f, scroll.value.toFloat())
                    held = Held(tile.tile.kind, point - cells.corner(tile), finger, page.tiles)
                    actions.start()
                }
                tile != null
            },
            drag = { point -> held = held?.let { drag(it, point - Offset(0f, scroll.value.toFloat())) } },
            letGo = { isDone ->
                val last = held
                held = null
                val isMoved = last != null && last.order.size == page.tiles.size && last.order != page.tiles
                if (isDone && isMoved) {
                    putDown = last.order
                    actions.move(last.kind, last.order.indexOfFirst { it.kind == last.kind })
                }
            }
        )
    )

    ScrollAtEdges(scroll, held?.finger?.y, viewport) {
        held = held?.let { drag(it, it.finger) }
    }
    ShowNewTile(page, isArranging, scroll)

    Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(horizontal = Spacing.page)) {
        if (!isArranging) header()
        Box(
            Modifier
                .fillMaxWidth()
                .height(rowHeight * TileGrid.rows(placed) + Spacing.gap)
                .pointerInput(Unit) { detectHold(hold::value) }
        ) {
            placed.forEach { place ->
                key(place.tile.kind) {
                    val mine = held?.takeIf { it.kind == place.tile.kind }
                    ArrangedTile(
                        place,
                        columnWidth,
                        rowHeight,
                        lifted = mine?.let { { it.finger + Offset(0f, scroll.value.toFloat()) - it.grip } },
                        isArranging,
                        actions,
                        places = placed.size,
                        index = placed.indexOf(place)
                    ) { modifier ->
                        CompositionLocalProvider(LocalHeldKeys provides keys) {
                            content(place.tile, modifier.fillMaxSize())
                        }
                    }
                }
            }
        }
    }
}

/** A tile just added is at the end, which may be below the screen. */
@Composable
private fun ShowNewTile(page: HomePage, isArranging: Boolean, scroll: ScrollState) {
    // Arranging may begin with a tile more than were shown.
    val count = remember(page.id, isArranging) { intArrayOf(page.tiles.size) }
    LaunchedEffect(page.tiles.size) {
        val isAdded = page.tiles.size == count[0] + 1
        count[0] = page.tiles.size
        if (!isArranging || !isAdded) return@LaunchedEffect
        // The page is longer from the next frame on.
        withFrameNanos {}
        scroll.animateScrollTo(scroll.maxValue)
    }
}

/** [finger] is the height of the finger that holds a tile, [scrolled] hears that the page moved under it. */
@Composable
private fun ScrollAtEdges(scroll: ScrollState, finger: Float?, viewport: Float, scrolled: () -> Unit) {
    val density = LocalDensity.current
    val speed = finger?.let { density.edgeSpeed(it, viewport) } ?: 0f
    val speedNow by rememberUpdatedState(speed)
    val scrolledNow by rememberUpdatedState(scrolled)
    LaunchedEffect(sign(speed)) {
        if (speed == 0f) return@LaunchedEffect
        var last = withFrameNanos { it }
        do {
            val frame = withFrameNanos { it }
            val seconds = (frame - last) / NANOSECONDS_PER_SECOND
            last = frame
            val way = scroll.scrollBy(speedNow * seconds)
            scrolledNow()
        } while (way != 0f || seconds == 0f)
    }
}

/** Pixels in a second, upwards below 0; the closer to the edge the faster. */
private fun Density.edgeSpeed(finger: Float, viewport: Float): Float {
    val edge = SCROLL_EDGE.toPx()
    val part = when {
        finger < edge -> (finger - edge) / edge
        finger > viewport - edge -> (finger - viewport + edge) / edge
        else -> 0f
    }
    return part.coerceIn(-1f, 1f) * SCROLL_SPEED.toPx()
}

private class HoldActions(
    /** Milliseconds; `null` for the phone's own long press. */
    val holdTime: Long?,
    /** Whether there is something to pick up. */
    val pickUp: (Offset) -> Boolean,
    val drag: (Offset) -> Unit,
    /** `false` when the gesture was taken away. */
    val letGo: (Boolean) -> Unit
)

/**
 * Holding picks a tile up, and the same finger moves it on. Looks at every touch before the tiles
 * do and keeps it once something is held, so that letting go is no tap on a button there.
 */
private suspend fun PointerInputScope.detectHold(actions: () -> HoldActions) = awaitEachGesture {
    val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
    val holdTime = actions().holdTime ?: viewConfiguration.longPressTimeoutMillis
    if (!staysDown(down, holdTime) || !actions().pickUp(down.position)) return@awaitEachGesture
    var isDone = false
    try {
        while (!isDone) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            event.changes.forEach { it.consume() }
            val change = event.changes.find { it.id == down.id } ?: break
            if (change.pressed) actions().drag(change.position) else isDone = true
        }
    } finally {
        actions().letGo(isDone)
    }
}

@Composable
private fun ArrangedTile(
    place: PlacedTile,
    columnWidth: Dp,
    rowHeight: Dp,
    /** The corner of a tile that is held. */
    lifted: (() -> Offset)?,
    isArranging: Boolean,
    actions: ArrangeActions,
    places: Int,
    index: Int,
    content: @Composable (Modifier) -> Unit
) {
    val tile = place.tile
    val move = tween<Dp>(MOVE_MILLISECONDS)
    val x by animateDpAsState(columnWidth * place.column, move)
    val y by animateDpAsState(rowHeight * place.row, move)
    val width by animateDpAsState(columnWidth * tile.size.width - Spacing.gap, move)
    val height by animateDpAsState(rowHeight * tile.size.height - Spacing.gap, move)
    val target = when {
        lifted != null -> HELD_SCALE
        isArranging -> ARRANGED_SCALE
        else -> 1f
    }
    val scale by animateFloatAsState(target, tween(MOVE_MILLISECONDS))
    Box(
        Modifier
            .zIndex(if (lifted == null) 0f else 1f)
            .offset { lifted?.invoke()?.rounded() ?: IntOffset(x.roundToPx(), y.roundToPx()) }
            .size(width, height)
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
    ) {
        val start = CustomAccessibilityAction(stringResource(R.string.arrange_home)) {
            actions.start()
            true
        }
        Box(if (isArranging) Modifier.arrangeSemantics(tile, places, index, actions) else Modifier) {
            // On the tile itself, since a screen reader stops nowhere else.
            content(Modifier.semantics { customActions = listOf(start) })
        }
        if (isArranging) {
            // Takes every touch, so that nothing on the tile reacts to it.
            Box(Modifier.matchParentSize().pointerInput(Unit) {})
            ArrangeButtons(tile, actions)
        }
    }
}

private fun Offset.rounded() = IntOffset(x.roundToInt(), y.roundToInt())

/** The same steps as by finger, for a screen reader. */
@Composable
private fun Modifier.arrangeSemantics(tile: Tile, places: Int, index: Int, actions: ArrangeActions): Modifier {
    val name = tileName(tile.kind)
    val size = stringResource(R.string.tile_size, tile.size.width, tile.size.height)
    fun action(label: String, act: () -> Unit) = CustomAccessibilityAction(label) {
        act()
        true
    }
    val steps = listOfNotNull(
        action(stringResource(R.string.action_forward)) { actions.move(tile.kind, index - 1) }.takeIf { index > 0 },
        action(stringResource(R.string.action_back)) { actions.move(tile.kind, index + 1) }
            .takeIf { index < places - 1 },
        action(stringResource(R.string.action_resize)) { actions.resize(tile.kind) },
        action(stringResource(R.string.action_remove)) { actions.remove(tile.kind) }
    )
    return clearAndSetSemantics {
        contentDescription = name
        stateDescription = size
        customActions = steps
    }
}

private val BUTTON_OUTSIDE = 8.dp
private val BUTTON_SIZE = 26.dp

@Composable
private fun BoxScope.ArrangeButtons(tile: Tile, actions: ArrangeActions) {
    val colours = MaterialTheme.colorScheme
    val name = tileName(tile.kind)
    val button = Modifier.size(Sizes.touch).clip(CircleShape)
    Box(
        Modifier
            .align(Alignment.TopEnd)
            .offset(BUTTON_OUTSIDE, -BUTTON_OUTSIDE)
            .then(button)
            .clickable(role = Role.Button) { actions.remove(tile.kind) },
        Alignment.Center
    ) {
        Icon(
            Icons.Rounded.Close,
            stringResource(R.string.tile_remove, name),
            Modifier.size(BUTTON_SIZE).background(colours.inverseSurface, CircleShape).padding(5.dp),
            tint = colours.inverseOnSurface
        )
    }
    Box(
        Modifier
            .align(Alignment.BottomEnd)
            .offset(BUTTON_OUTSIDE, BUTTON_OUTSIDE)
            .then(button)
            .clickable(role = Role.Button) { actions.resize(tile.kind) },
        Alignment.Center
    ) {
        Icon(
            Icons.Rounded.OpenInFull,
            stringResource(R.string.tile_resize, name),
            // The arrows point to the corner the tile grows from.
            Modifier
                .size(BUTTON_SIZE)
                .background(colours.primary, CircleShape)
                .padding(6.dp)
                .graphicsLayer { rotationZ = 90f },
            tint = colours.onPrimary
        )
    }
}

package io.github.varitras.denoncontrol.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.ui.parts.Centred
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** Where the way to the other pages and the volume have room. */
enum class FrameShape {
    /** Both below the page. */
    Upright,

    /** The pages at the side, the volume below. */
    Wide,

    /** Both at the sides: a turned phone has no height to give away. */
    Low
}

private val LEAST_WIDE = 600.dp
private val LEAST_HIGH = 480.dp

internal fun frameShape(width: Dp, height: Dp): FrameShape = when {
    width < LEAST_WIDE || width <= height -> FrameShape.Upright
    height < LEAST_HIGH -> FrameShape.Low
    else -> FrameShape.Wide
}

/** What stands around a page; each is told how it is laid out. */
class Surroundings(
    /** The way to the other pages; `null` while there is none. */
    val pages: (@Composable (FrameShape) -> Unit)?,
    /** Below the page, or beside it in a [FrameShape.Low] frame. */
    val controls: @Composable (FrameShape) -> Unit,
    /** Right below the page in any frame. */
    val offer: @Composable () -> Unit
)

/** The page keeps its place in the composition in every shape, and with it what it remembers. */
@Composable
fun Frame(around: Surroundings, page: @Composable (FrameShape) -> Unit) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val shape = frameShape(maxWidth, maxHeight)
    val isUpright = shape == FrameShape.Upright
    val isLow = shape == FrameShape.Low
    Row {
        if (!isUpright) around.pages?.invoke(shape)
        Column(Modifier.weight(1f)) {
            // What stands at a side takes the room for the system's bars there upon itself.
            val atStart = if (isUpright || around.pages == null) WindowInsetsSides.Start else null
            val atEnd = if (isLow) null else WindowInsetsSides.End
            val atBottom = if (isLow) WindowInsetsSides.Bottom else null
            val sides = listOfNotNull(atStart, atEnd, atBottom).fold(WindowInsetsSides.Top) { all, one -> all + one }
            Box(
                Modifier.weight(1f).windowInsetsPadding(WindowInsets.safeDrawing.only(sides)),
                Alignment.TopCenter
            ) { page(shape) }
            around.offer()
            if (!isLow) around.controls(shape)
            if (isUpright) around.pages?.invoke(shape)
        }
        if (isLow) around.controls(shape)
    }
}

@Composable
fun PageBar(current: Page, choose: (Page) -> Unit) = NavigationBar(
    containerColor = MaterialTheme.colorScheme.surfaceContainer
) {
    Page.entries.forEach { page ->
        NavigationBarItem(
            page == current,
            { choose(page) },
            { Icon(page.icon, null) },
            label = { Text(stringResource(page.label)) }
        )
    }
}

private val RAIL_WIDTH = 80.dp

/** The same at the side; in large type it scrolls. */
@Composable
fun PageRail(current: Page, choose: (Page) -> Unit) = Column(
    Modifier
        .fillMaxHeight()
        .background(MaterialTheme.colorScheme.surfaceContainer)
        .windowInsetsPadding(
            WindowInsets.safeDrawing.only(WindowInsetsSides.Start + WindowInsetsSides.Vertical)
        )
        .width(RAIL_WIDTH)
        .verticalScroll(rememberScrollState())
        .selectableGroup(),
    Arrangement.spacedBy(Spacing.gap, Alignment.CenterVertically),
    Alignment.CenterHorizontally
) {
    Page.entries.forEach { page ->
        NavigationRailItem(
            page == current,
            { choose(page) },
            { Icon(page.icon, null) },
            label = { Text(stringResource(page.label), maxLines = 1) }
        )
    }
}

/** The volume for this [shape] of frame. */
@Composable
fun VolumeFor(shape: FrameShape, bar: @Composable (Modifier) -> Unit, column: @Composable (Modifier) -> Unit) {
    if (shape == FrameShape.Low) {
        val sides = WindowInsetsSides.End + WindowInsetsSides.Vertical
        return Box(
            Modifier
                .windowInsetsPadding(WindowInsets.safeDrawing.only(sides))
                .padding(top = Spacing.gap, end = Spacing.page, bottom = Spacing.gap)
        ) { column(Modifier.fillMaxHeight()) }
    }
    // The pages have the start of a wide frame and the bottom of an upright one.
    val free = if (shape == FrameShape.Wide) WindowInsetsSides.Bottom else WindowInsetsSides.Start
    Centred(Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.End + free))) {
        bar(Modifier.fillMaxWidth().padding(Spacing.page, Spacing.gap))
    }
}

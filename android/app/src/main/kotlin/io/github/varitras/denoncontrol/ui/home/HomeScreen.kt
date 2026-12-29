package io.github.varitras.denoncontrol.ui.home

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.tiles.HomePage
import io.github.varitras.denoncontrol.tiles.HomeState
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.shown
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import kotlinx.coroutines.flow.drop

private const val TURN_MILLISECONDS = 320

@Composable
fun pageName(page: HomePage): String = page.name ?: usualPageName(page.id)

@Composable
fun usualPageName(id: PageId): String = stringResource(
    when (id) {
        PageId.Cinema -> R.string.page_cinema
        PageId.Music -> R.string.page_music
        PageId.Engineering -> R.string.page_engineering
    }
)

/** The start pages beside one another, [header] above the tiles of each. */
@Composable
fun HomeScreen(state: HomeState, model: HomeModel, content: HomeContent, header: @Composable () -> Unit) =
    Column(Modifier.fillMaxSize()) {
        val pages = state.pages.shown
        val current = pages.indexOfFirst { it.id == state.page.id }
        val pager = rememberPagerState(current) { pages.size }
        val shown by rememberUpdatedState(state)
        LaunchedEffect(current, pages.size) {
            if (pager.settledPage != current || pager.targetPage != current) {
                pager.animateScrollToPage(current, animationSpec = tween(TURN_MILLISECONDS))
            }
        }
        LaunchedEffect(pager) {
            snapshotFlow { pager.settledPage }.drop(1).collect { settled ->
                // While a page is arranged nobody swipes; the pager moves when one is hidden or shown.
                if (shown.isArranging) return@collect
                val page = shown.pages.shown.getOrNull(settled)
                if (page != null && page.id != shown.page.id) model.turnTo(page.id)
            }
        }
        val actions = remember(model) {
            ArrangeActions(model::startArranging, model::remove, model::resize, model::move)
        }
        HorizontalPager(
            pager,
            Modifier.weight(1f).padding(top = Spacing.gap),
            userScrollEnabled = !state.isArranging
        ) { index ->
            val page = pages.getOrNull(index) ?: return@HorizontalPager
            // While two pages are to be seen, only the cover of one can lead to the player.
            val motion = LocalCoverMotion.current.takeIf { page.id == state.page.id } ?: { Modifier }
            CompositionLocalProvider(LocalCoverMotion provides motion) {
                if (page.tiles.isEmpty()) {
                    EmptyPage(state.isArranging, model::startArranging, header)
                } else {
                    TileGridView(page, state.isArranging, actions, header = header) { tile, modifier ->
                        HomeTile(tile, content, state.isArranging, modifier)
                    }
                }
            }
        }
    }

@Composable
private fun EmptyPage(isArranging: Boolean, arrange: () -> Unit, header: @Composable () -> Unit) = Column(
    Modifier.fillMaxSize().padding(horizontal = Spacing.page),
    horizontalAlignment = Alignment.CenterHorizontally
) {
    if (!isArranging) header()
    Column(
        Modifier.weight(1f),
        Arrangement.spacedBy(Spacing.page, Alignment.CenterVertically),
        Alignment.CenterHorizontally
    ) {
        Text(stringResource(R.string.page_empty), color = MaterialTheme.colorScheme.onSurfaceVariant)
        if (!isArranging) OutlinedButton(arrange) { Text(stringResource(R.string.arrange_home)) }
    }
}

/** The names of the start pages; nothing while one is arranged or where there is only one. */
@Composable
fun PageSwitcher(state: HomeState, model: HomeModel, modifier: Modifier = Modifier) {
    val pages = state.pages.shown
    if (state.isArranging || pages.size < 2) return
    val current = pages.indexOfFirst { it.id == state.page.id }
    PageNames(pages.map { pageName(it) }, current, modifier) { model.turnTo(pages[it].id) }
}

@Composable
private fun PageNames(names: List<String>, current: Int, modifier: Modifier, choose: (Int) -> Unit) {
    val colours = MaterialTheme.colorScheme
    Row(
        modifier
            .fillMaxWidth()
            .clip(Shapes.tile)
            .background(colours.surfaceContainer)
            .padding(4.dp)
            .selectableGroup(),
        Arrangement.spacedBy(4.dp)
    ) {
        names.forEachIndexed { index, name ->
            val isChosen = index == current
            val behind by animateColorAsState(if (isChosen) colours.secondaryContainer else Color.Transparent)
            Box(
                Modifier
                    .weight(1f)
                    .heightIn(min = Sizes.touch)
                    .clip(Shapes.choice)
                    .background(behind)
                    .selectable(isChosen, role = Role.Tab) { choose(index) }
                    .padding(horizontal = Spacing.gap / 2),
                Alignment.Center
            ) {
                FittingText(
                    name,
                    MaterialTheme.typography.labelLarge,
                    colour = if (isChosen) colours.onSecondaryContainer else colours.onSurfaceVariant,
                    textAlign = TextAlign.Center
                )
            }
        }
    }
}

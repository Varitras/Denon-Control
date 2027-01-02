package io.github.varitras.denoncontrol.ui.home

import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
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
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.tiles.HomePage
import io.github.varitras.denoncontrol.tiles.HomeState
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.tiles.TileKind
import io.github.varitras.denoncontrol.ui.parts.Tabs
import io.github.varitras.denoncontrol.ui.parts.shown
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
        PageId.Signal -> R.string.signal
    }
)

/**
 * The start pages beside one another: [header] above the tiles of each, and [signal] as the page of
 * that name. With [hasRemoteBeside] the remote control needs no tile.
 */
@Composable
fun HomeScreen(
    state: HomeState,
    model: HomeModel,
    content: HomeContent,
    hasRemoteBeside: Boolean,
    signal: @Composable () -> Unit,
    header: @Composable () -> Unit
) = Column(Modifier.fillMaxSize()) {
    val pages = state.shown
    val current = pages.indexOfFirst { it.id == state.page.id }
    val count by rememberUpdatedState(pages.size)
    // Saved by the model only: a pager that came back with a page less would turn to another one.
    val pager = remember(state.isSignalBeside) { PagerState(current) { count } }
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
            val page = shown.shown.getOrNull(settled)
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
            when {
                !page.id.hasTiles -> signal()

                page.tiles.isEmpty() -> EmptyPage(state.isArranging, model::startArranging, header)

                else -> {
                    val needsNoRemote = hasRemoteBeside && !state.isArranging
                    val tiles = if (needsNoRemote) page.without(TileKind.Remote) else page
                    TileGridView(tiles, state.isArranging, actions, header = header) { tile, modifier ->
                        HomeTile(tile, content, state.isArranging, modifier)
                    }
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

/** The names of the start pages; nothing while one is arranged. */
@Composable
fun PageSwitcher(state: HomeState, model: HomeModel, modifier: Modifier = Modifier) {
    val pages = state.shown
    if (state.isArranging) return
    val current = pages.indexOfFirst { it.id == state.page.id }
    Tabs(pages.map { pageName(it) }, current, modifier) { model.turnTo(pages[it].id) }
}

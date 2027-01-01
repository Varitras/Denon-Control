package io.github.varitras.denoncontrol.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.tiles.HomePage
import io.github.varitras.denoncontrol.tiles.HomeState
import io.github.varitras.denoncontrol.tiles.Template
import io.github.varitras.denoncontrol.tiles.TileKind
import io.github.varitras.denoncontrol.ui.FrameShape
import io.github.varitras.denoncontrol.ui.NameDialog
import io.github.varitras.denoncontrol.ui.NameEntry
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.asHeading
import io.github.varitras.denoncontrol.ui.parts.shown
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** The longest name that still can be read beside two others. */
private const val LONGEST_PAGE_NAME = 24

@Composable
private fun templateName(template: Template): String = when (template) {
    Template.CoverAndData -> stringResource(R.string.template_cover_and_data)
    Template.LargeCover -> stringResource(R.string.template_large_cover)
    Template.DataSheet -> stringResource(R.string.template_data_sheet)
    Template.Cinema -> stringResource(R.string.page_cinema)
    Template.Music -> stringResource(R.string.page_music)
    Template.Engineering -> stringResource(R.string.template_engineering)
}

/** Above the page while it is arranged. */
@Composable
fun ArrangeBar(state: HomeState, model: HomeModel, modifier: Modifier = Modifier) = Row(
    modifier.fillMaxWidth().padding(start = 20.dp, end = Spacing.page, top = Spacing.gap, bottom = Spacing.gap),
    verticalAlignment = Alignment.CenterVertically
) {
    val style = MaterialTheme.typography
    Column(Modifier.weight(1f)) {
        FittingText(
            listOf(stringResource(R.string.arrange_page, pageName(state.page)), pageName(state.page)),
            style.titleLarge,
            Modifier.asHeading()
        )
        FittingText(
            listOf(stringResource(R.string.arrange_hint), stringResource(R.string.arrange_hint_short)),
            style.bodyMedium,
            colour = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 2
        )
    }
    IconButton(model::undo, enabled = state.pages.canUndo) {
        Icon(Icons.AutoMirrored.Rounded.Undo, stringResource(R.string.undo))
    }
    PageMenu(state, model)
    Button(model::endArranging) { Text(stringResource(R.string.done)) }
}

@Composable
private fun PageMenu(state: HomeState, model: HomeModel) {
    var isOpen by remember { mutableStateOf(false) }
    var isRenaming by rememberSaveable { mutableStateOf(false) }
    Box {
        IconButton({ isOpen = true }) { Icon(Icons.Rounded.MoreVert, stringResource(R.string.page_menu)) }
        DropdownMenu(isOpen, { isOpen = false }, shape = Shapes.button) {
            @Composable
            fun Entry(text: String, act: () -> Unit) = DropdownMenuItem(
                { Text(text) },
                {
                    isOpen = false
                    act()
                }
            )
            Entry(stringResource(R.string.page_rename)) { isRenaming = true }
            if (state.pages.canHide(state.page.id)) Entry(stringResource(R.string.page_hide), model::hidePage)
            state.pages.pages.filter(HomePage::isHidden).forEach { page ->
                Entry(stringResource(R.string.page_show, pageName(page))) { model.showPage(page.id) }
            }
        }
    }
    if (isRenaming) RenamePage(state.page, model::rename) { isRenaming = false }
}

@Composable
private fun RenamePage(page: HomePage, rename: (String) -> Unit, close: () -> Unit) {
    val usual = usualPageName(page.id)
    val entry = remember(page.id) { pageNameEntry(page.name, usual, rename, close) }
    NameDialog(entry, stringResource(R.string.page_rename), stringResource(R.string.page_name), usual)
}

/** Any name is taken; the [usual] one is saved as none, so that it follows the phone's language. */
internal fun pageNameEntry(name: String?, usual: String, rename: (String) -> Unit, close: () -> Unit) = NameEntry(
    name ?: usual,
    LONGEST_PAGE_NAME,
    save = { new, answer ->
        rename(new.takeUnless { it.trim() == usual }.orEmpty())
        answer(null)
    },
    close
)

private val STORE_WIDTH = 232.dp

/** Below the page while it is arranged, or beside it in a low frame: what can be put on it. */
@Composable
fun TileStore(state: HomeState, model: HomeModel, frame: FrameShape) {
    val isBeside = frame == FrameShape.Low
    val end = WindowInsetsSides.End + WindowInsetsSides.Bottom
    val place = if (isBeside) {
        Modifier
            .fillMaxHeight()
            .clip(Shapes.sidePanel)
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(end + WindowInsetsSides.Top))
            .width(STORE_WIDTH)
            .verticalScroll(rememberScrollState())
    } else {
        Modifier
            .fillMaxWidth()
            .clip(Shapes.panel)
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(end + WindowInsetsSides.Start))
    }
    Column(place.padding(vertical = 14.dp)) { StoreContent(state, model, isBeside) }
}

@Composable
private fun StoreContent(state: HomeState, model: HomeModel, isBeside: Boolean) {
    val left = TileKind.entries.filter { kind -> kind in state.offered && state.page.tiles.none { it.kind == kind } }
    StoreHeading(stringResource(R.string.tile_add))
    if (left.isEmpty()) {
        Text(
            stringResource(R.string.tile_none_left),
            Modifier.padding(horizontal = 20.dp, vertical = 14.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
    }
    StoreChips(isBeside) {
        left.forEach { kind ->
            AssistChip(
                { model.add(kind) },
                { Text(tileName(kind)) },
                leadingIcon = { Icon(tileIcon(kind), null, Modifier.size(18.dp)) }
            )
        }
    }
    StoreHeading(stringResource(R.string.template_load), Modifier.padding(top = Spacing.gap))
    StoreChips(isBeside) {
        Template.entries.forEach { template ->
            SuggestionChip({ model.load(template) }, { Text(templateName(template)) })
        }
    }
}

@Composable
private fun StoreHeading(text: String, modifier: Modifier = Modifier) = Text(
    text,
    modifier.padding(horizontal = 20.dp).semantics { heading() },
    style = MaterialTheme.typography.titleMedium
)

/** One line to scroll below the page, as many as needed beside it. */
@Composable
private fun StoreChips(isBeside: Boolean, chips: @Composable () -> Unit) {
    val apart = Arrangement.spacedBy(Spacing.gap)
    val sides = Modifier.fillMaxWidth().padding(horizontal = Spacing.page)
    if (isBeside) return FlowRow(sides, horizontalArrangement = apart) { chips() }
    Row(Modifier.horizontalScroll(rememberScrollState()).then(sides), apart) { chips() }
}

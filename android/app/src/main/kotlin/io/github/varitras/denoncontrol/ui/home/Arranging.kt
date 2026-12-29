package io.github.varitras.denoncontrol.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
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
import io.github.varitras.denoncontrol.ui.VolumeKeysReachActivity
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
    Template.Engineering -> stringResource(R.string.page_engineering)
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
            Modifier.semantics { heading() }
        )
        FittingText(
            stringResource(R.string.arrange_hint),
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
    var isRenaming by remember { mutableStateOf(false) }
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
            if (state.pages.shown.size > 1) Entry(stringResource(R.string.page_hide), model::hidePage)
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
    var name by remember { mutableStateOf(page.name ?: usual) }
    AlertDialog(
        close,
        confirmButton = {
            TextButton(
                {
                    // The usual name follows the language of the phone.
                    rename(name.takeUnless { it.trim() == usual }.orEmpty())
                    close()
                }
            ) { Text(stringResource(R.string.receiver_rename)) }
        },
        dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
        title = { Text(stringResource(R.string.page_rename)) },
        text = {
            VolumeKeysReachActivity()
            OutlinedTextField(
                name,
                { name = it.take(LONGEST_PAGE_NAME) },
                label = { Text(stringResource(R.string.page_name)) },
                placeholder = { Text(usual) },
                singleLine = true,
                shape = Shapes.button
            )
        },
        shape = Shapes.tile
    )
}

/** Below the page while it is arranged: what can be put on it. */
@Composable
fun TileStore(state: HomeState, model: HomeModel, modifier: Modifier = Modifier) = Column(
    Modifier
        .fillMaxWidth()
        .clip(Shapes.panel)
        .background(MaterialTheme.colorScheme.surfaceContainer)
        .then(modifier)
        .padding(vertical = 14.dp)
) {
    val left = TileKind.entries.filter { kind -> kind in state.offered && state.page.tiles.none { it.kind == kind } }
    StoreHeading(stringResource(R.string.tile_add))
    if (left.isEmpty()) {
        Text(
            stringResource(R.string.tile_none_left),
            Modifier.padding(horizontal = 20.dp, vertical = 14.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
    }
    StoreRow {
        left.forEach { kind ->
            AssistChip(
                { model.add(kind) },
                { Text(tileName(kind)) },
                leadingIcon = { Icon(tileIcon(kind), null, Modifier.size(18.dp)) }
            )
        }
    }
    StoreHeading(stringResource(R.string.template_load), Modifier.padding(top = Spacing.gap))
    StoreRow {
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

@Composable
private fun StoreRow(chips: @Composable () -> Unit) = Row(
    Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = Spacing.page),
    Arrangement.spacedBy(Spacing.gap)
) { chips() }

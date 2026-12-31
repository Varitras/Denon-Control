package io.github.varitras.denoncontrol.ui.more

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Dashboard
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Router
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.tiles.HomePage
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.home.pageName
import io.github.varitras.denoncontrol.ui.parts.DetailRow
import io.github.varitras.denoncontrol.ui.parts.PageTitle
import io.github.varitras.denoncontrol.ui.parts.RowGroup
import io.github.varitras.denoncontrol.ui.parts.ScrollingPage
import io.github.varitras.denoncontrol.ui.parts.Sheet
import io.github.varitras.denoncontrol.ui.parts.SwitchRow
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** Where the entries of the page lead. */
class MoreActions(
    /** `null` while there is no receiver to play it. */
    val openMusic: (() -> Unit)?,
    /** `null` while there is no receiver whose tiles could be shown. */
    val arrange: ((PageId) -> Unit)?,
    val openAppearance: () -> Unit,
    val openReceivers: () -> Unit,
    val setOnLockScreen: (Boolean) -> Unit,
    val openAbout: () -> Unit
)

@Composable
fun MorePage(pages: List<HomePage>, isOnLockScreen: Boolean, actions: MoreActions) {
    var isChoosingPage by remember { mutableStateOf(false) }
    ScrollingPage(header = { PageTitle(stringResource(R.string.nav_more)) }) {
        RowGroup(
            listOf(
                { shape ->
                    val open = actions.openMusic
                    val about = if (open == null) R.string.not_connected else R.string.music_about
                    Entry(Icons.Rounded.LibraryMusic, R.string.music, about, shape, open)
                },
                { shape ->
                    val open = { isChoosingPage = true }.takeIf { actions.arrange != null }
                    val about = if (open == null) R.string.not_connected else R.string.arrange_home_about
                    Entry(Icons.Rounded.Dashboard, R.string.arrange_home, about, shape, open)
                },
                { shape ->
                    val open = actions.openAppearance
                    Entry(Icons.Rounded.Palette, R.string.appearance, R.string.appearance_about, shape, open)
                }
            )
        )
        RowGroup(
            listOf(
                { shape ->
                    val open = actions.openReceivers
                    Entry(Icons.Rounded.Router, R.string.receivers, R.string.receivers_about, shape, open)
                },
                { shape ->
                    SwitchRow(
                        stringResource(R.string.lock_screen),
                        stringResource(R.string.lock_screen_about),
                        isOnLockScreen,
                        shape,
                        actions.setOnLockScreen,
                        start = { EntryIcon(Icons.Rounded.Lock) }
                    )
                },
                { shape -> Entry(Icons.Rounded.Info, R.string.about, R.string.about_about, shape, actions.openAbout) }
            ),
            Modifier.padding(top = Spacing.gap)
        )
    }
    if (!isChoosingPage) return
    PageChoice(pages, close = { isChoosingPage = false }) {
        isChoosingPage = false
        actions.arrange?.invoke(it)
    }
}

@Composable
private fun Entry(icon: ImageVector, name: Int, about: Int, modifier: Modifier, open: (() -> Unit)?) = DetailRow(
    stringResource(name),
    modifier,
    stringResource(about),
    open,
    start = { EntryIcon(icon) }
)

@Composable
private fun EntryIcon(icon: ImageVector) {
    val colours = MaterialTheme.colorScheme
    Box(Modifier.size(42.dp).background(colours.secondaryContainer, CircleShape), Alignment.Center) {
        Icon(icon, null, Modifier.size(22.dp), tint = colours.onSecondaryContainer)
    }
}

/** Which of the start pages to arrange; a hidden one comes back that way. */
@Composable
private fun PageChoice(pages: List<HomePage>, close: () -> Unit, choose: (PageId) -> Unit) = Sheet(close) {
    Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = Spacing.page)) {
        Text(
            stringResource(R.string.arrange_home),
            Modifier.padding(horizontal = Spacing.section, vertical = Spacing.gap).semantics { heading() },
            style = MaterialTheme.typography.titleLarge
        )
        pages.forEach { page ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { choose(page.id) }
                    .heightIn(min = Sizes.option)
                    .padding(horizontal = Spacing.section, vertical = Spacing.gap),
                Arrangement.spacedBy(Spacing.page),
                Alignment.CenterVertically
            ) {
                Text(pageName(page), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                if (page.isHidden) {
                    Text(stringResource(R.string.page_hidden), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

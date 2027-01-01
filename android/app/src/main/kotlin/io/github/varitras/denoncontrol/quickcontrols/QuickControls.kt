package io.github.varitras.denoncontrol.quickcontrols

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.background.LockScreenCard
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.tiles.recentSources
import io.github.varitras.denoncontrol.tiles.withUsedSource
import io.github.varitras.denoncontrol.ui.VolumeActions
import io.github.varitras.denoncontrol.ui.VolumeBar
import io.github.varitras.denoncontrol.ui.parts.Choice
import io.github.varitras.denoncontrol.ui.parts.ChoiceStrip
import io.github.varitras.denoncontrol.ui.parts.sourceIcon
import io.github.varitras.denoncontrol.ui.parts.sourceName
import io.github.varitras.denoncontrol.ui.theme.Spacing

private val CORNER = 28.dp
private const val SCRIM_ALPHA = 0.6f

/** What can be asked for over the lock screen. */
class QuickActions(
    val volume: VolumeActions,
    val selectSource: (token: String) -> Unit,
    val openApp: () -> Unit,
    val close: () -> Unit
)

/** The volume and the sources used last ([recent], the newest first) at the lower edge; a tap beside them closes. */
@Composable
fun QuickControls(state: AppState, recent: List<String>, actions: QuickActions) = Box(
    Modifier
        .fillMaxSize()
        .background(MaterialTheme.colorScheme.scrim.copy(alpha = SCRIM_ALPHA)),
    Alignment.BottomCenter
) {
    // A screen reader closes with its own gesture for going back.
    Box(Modifier.fillMaxSize().clickable(null, null, onClick = actions.close).clearAndSetSemantics {})
    Surface(
        Modifier.statusBarsPadding().widthIn(max = Spacing.pageWidth).fillMaxWidth(),
        RoundedCornerShape(topStart = CORNER, topEnd = CORNER)
    ) {
        Column(
            Modifier
                .windowInsetsPadding(
                    WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom)
                )
                .verticalScroll(rememberScrollState())
                .padding(start = Spacing.page, top = Spacing.section, end = Spacing.page, bottom = Spacing.gap),
            Arrangement.spacedBy(Spacing.page)
        ) {
            Heading(state)
            VolumeBar(state.volume, actions.volume, Modifier.fillMaxWidth())
            sourceChoices(state, recent, actions.selectSource).takeIf { it.isNotEmpty() }?.let { ChoiceStrip(it) }
            TextButton(actions.openApp, Modifier.align(Alignment.End)) { Text(stringResource(R.string.open_app)) }
        }
    }
}

@Composable
private fun Heading(state: AppState) {
    val card = LockScreenCard.of(state, isScreenOn = true, LocalResources.current)
    Column(Modifier.padding(horizontal = Spacing.gap).semantics(mergeDescendants = true) { heading() }) {
        val type = MaterialTheme.typography
        Text(card.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = type.titleLarge)
        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
        Text(card.detail, color = quiet, maxLines = 1, overflow = TextOverflow.Ellipsis, style = type.bodyMedium)
    }
}

@Composable
private fun sourceChoices(state: AppState, recent: List<String>, select: (String) -> Unit): List<Choice> {
    val view = state.view ?: return emptyList()
    val current = view.main.source?.token
    // A source would switch on a receiver that is off.
    val takesSource = state.connection == ConnectionState.Connected && view.main.power == true
    val usedLast = if (current == null) recent else withUsedSource(recent, current)
    return recentSources(view.sources, usedLast).map {
        Choice(
            listOf(sourceName(it)),
            isChosen = it.token == current,
            isEnabled = takesSource,
            isAvailable = takesSource,
            icon = sourceIcon(it.kind)
        ) { select(it.token) }
    }
}

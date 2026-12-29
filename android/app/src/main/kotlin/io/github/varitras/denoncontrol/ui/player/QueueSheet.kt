package io.github.varitras.denoncontrol.ui.player

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.QueueItem
import io.github.varitras.denoncontrol.ui.VolumeKeysReachActivity
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits

/** Entries before the end at which the next ones are read. */
private const val READS_AHEAD = 5
private const val NEVER = -1

/** The queue, only to look at; it is read on while it is scrolled. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(content: HomeContent, playing: PlayingView, close: () -> Unit) {
    val whole = rememberBottomSheetState(SheetValue.Hidden, setOf(SheetValue.Hidden, SheetValue.Expanded))
    ModalBottomSheet(close, sheetState = whole, containerColor = MaterialTheme.colorScheme.surfaceContainerLow) {
        VolumeKeysReachActivity()
        QueueHeading(playing)
        QueueList(content, playing)
    }
}

@Composable
private fun QueueHeading(playing: PlayingView) = Column(
    Modifier.padding(horizontal = Spacing.section, vertical = Spacing.gap)
) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Text(
        stringResource(R.string.queue),
        Modifier.semantics { heading() },
        style = MaterialTheme.typography.titleLarge
    )
    val known = playing.queue.size
    val total = playing.queueTotal.toInt()
    val count = if (playing.queueComplete) {
        stringResource(R.string.queue_count, known)
    } else {
        stringResource(R.string.queue_part, known, total)
    }
    Text(count, color = quiet)
    if (playing.queueStale) Text(stringResource(R.string.queue_stale), color = MaterialTheme.colorScheme.tertiary)
}

@Composable
private fun QueueList(content: HomeContent, playing: PlayingView) {
    val hasMore = !playing.queueComplete || playing.queueStale
    val current = playing.queue.indexOfFirst(QueueItem::isCurrent).coerceAtLeast(0)
    val list = rememberLazyListState(current)
    val isNearEnd by remember(playing.queue.size) {
        derivedStateOf {
            val last = list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
            last >= playing.queue.size - READS_AHEAD
        }
    }
    // Once for every length: when nothing came, the button asks again.
    var askedAt by remember(playing.queue.firstOrNull()?.id) { mutableIntStateOf(NEVER) }
    val isWanted = isNearEnd && !playing.queueComplete && content.isCurrent && askedAt != playing.queue.size
    LaunchedEffect(isWanted) {
        if (!isWanted) return@LaunchedEffect
        askedAt = playing.queue.size
        content.controls.loadMoreQueue()
    }
    LazyColumn(state = list) {
        itemsIndexed(playing.queue) { index, item -> QueueRow(index + 1, item) }
        if (hasMore) {
            item {
                TextButton(
                    content.controls::loadMoreQueue,
                    Modifier.padding(horizontal = Spacing.page),
                    enabled = content.isCurrent
                ) { Text(stringResource(if (playing.queueStale) R.string.queue_read_again else R.string.queue_more)) }
            }
        }
    }
}

@Composable
private fun QueueRow(number: Int, item: QueueItem) = Row(
    Modifier
        .fillMaxWidth()
        .heightIn(min = Sizes.option)
        .semantics(mergeDescendants = true) { selected = item.isCurrent }
        .padding(horizontal = Spacing.section, vertical = Spacing.gap),
    Arrangement.spacedBy(Spacing.page),
    Alignment.CenterVertically
) {
    val colours = MaterialTheme.colorScheme
    val style = MaterialTheme.typography
    if (item.isCurrent) {
        Icon(Icons.Rounded.GraphicEq, null, Modifier.width(NUMBER_WIDTH), tint = colours.primary)
    } else {
        Text(
            "$number",
            Modifier.widthIn(min = NUMBER_WIDTH),
            color = colours.onSurfaceVariant,
            textAlign = TextAlign.Center,
            maxLines = 1,
            style = style.bodyMedium.withTabularDigits
        )
    }
    Column(Modifier.weight(1f)) {
        Text(
            item.title ?: stringResource(R.string.value_unknown),
            color = if (item.isCurrent) colours.primary else colours.onSurface,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            style = style.titleMedium
        )
        val by = listOfNotNull(item.artist, item.album).joinToString(" · ")
        if (by.isEmpty()) return@Column
        Text(
            by,
            color = colours.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = style.bodyMedium
        )
    }
}

private val NUMBER_WIDTH = 28.dp

package io.github.varitras.denoncontrol.ui.player

import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.DragHandle
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LocalPinnableContainer
import androidx.compose.ui.layout.PinnableContainer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.QueueEdit
import io.github.varitras.denoncontrol.core.QueueItem
import io.github.varitras.denoncontrol.receiver.QueueWork
import io.github.varitras.denoncontrol.ui.NameDialog
import io.github.varitras.denoncontrol.ui.NameEntry
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.noticeText
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.NAME_LINES
import io.github.varitras.denoncontrol.ui.parts.Question
import io.github.varitras.denoncontrol.ui.parts.QuestionDialog
import io.github.varitras.denoncontrol.ui.parts.Sheet
import io.github.varitras.denoncontrol.ui.parts.asHeading
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits

/** Entries before the end at which the next ones are read. */
private const val READS_AHEAD = 5
private const val NEVER = -1

private val NUMBER_WIDTH = 28.dp
private val LIFTED_SHADOW = 10.dp
private const val MAKES_WAY_MILLISECONDS = 150

/** For each second that a dragged entry hangs over the edge of the list with its whole height. */
private val SCROLLED_PER_SECOND = 1_200.dp
private const val NANOSECONDS_PER_SECOND = 1e9f

/** The queue; it is read on while it is scrolled, and its entries are played, moved and removed here. */
@Composable
fun QueueSheet(content: HomeContent, playing: PlayingView, close: () -> Unit) {
    val controls = content.controls
    DisposableEffect(controls) {
        controls.showQueue(true)
        onDispose { controls.showQueue(false) }
    }
    val isEmpty = content.isPlayingCurrent && playing.queueComplete && !playing.queueStale && playing.queueTotal == 0u
    LaunchedEffect(isEmpty) { if (isEmpty) close() }
    Sheet(close) { QueueContent(content, playing) }
}

@Composable
internal fun QueueContent(content: HomeContent, playing: PlayingView) = Column {
    QueueHeading(content, playing)
    QueueList(content, playing)
}

/** Asked before the whole queue is used. */
private enum class QueueQuestion { Clear, Save }

@Composable
private fun QueueHeading(content: HomeContent, playing: PlayingView) {
    val revision = playing.queueRevision
    val canEdit = content.canEditQueue && playing.queueTotal > 0u
    val isUnread = playing.queueStale && playing.queueTotal == 0u
    var question by rememberSaveable { mutableStateOf<QueueQuestion?>(null) }
    // The queue asked about may be another by now.
    var askedOn by rememberSaveable { mutableLongStateOf(0) }
    val ask = { asked: QueueQuestion ->
        question = asked
        askedOn = revision.toLong()
    }
    LaunchedEffect(revision, canEdit) { if (askedOn != revision.toLong() || !canEdit) question = null }
    Column(Modifier.padding(start = Spacing.section, end = Spacing.gap).padding(vertical = Spacing.gap)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                FittingText(stringResource(R.string.queue), MaterialTheme.typography.titleLarge, Modifier.asHeading())
                if (!isUnread) Text(queueLength(playing), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            IconButton({ ask(QueueQuestion.Save) }, enabled = canEdit, colors = quietButton()) {
                Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, stringResource(R.string.queue_save))
            }
            IconButton({ ask(QueueQuestion.Clear) }, enabled = canEdit, colors = quietButton()) {
                Icon(Icons.Rounded.DeleteSweep, stringResource(R.string.queue_clear))
            }
        }
        if (playing.queueStale) {
            val text = if (isUnread) R.string.queue_unread else R.string.queue_stale
            Text(stringResource(text), color = MaterialTheme.colorScheme.tertiary)
        }
        content.queue.message?.let { noticeText(LocalResources.current, it) }?.let {
            Text(it, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        }
    }
    if (askedOn != revision.toLong() || !canEdit) return
    val edit = { edit: QueueEdit -> content.controls.editQueue(revision, edit) }
    when (question) {
        QueueQuestion.Clear -> {
            val text = stringResource(R.string.queue_count, playing.queueTotal.toInt())
            val yes = stringResource(R.string.queue_clear_confirm)
            val asked = Question(stringResource(R.string.queue_clear_question), text, yes)
            QuestionDialog(asked, { question = null }) { edit(QueueEdit.Clear) }
        }

        QueueQuestion.Save -> {
            val entry = remember { playlistEntry({ edit(QueueEdit.Save(it)) }) { question = null } }
            NameDialog(
                entry,
                stringResource(R.string.queue_save),
                stringResource(R.string.queue_save_name),
                confirm = stringResource(R.string.queue_save_confirm)
            )
        }

        null -> Unit
    }
}

internal fun playlistEntry(save: (String) -> Unit, close: () -> Unit) = NameEntry(
    "",
    save = { name, answer ->
        save(name.trim())
        answer(null)
    },
    close = close,
    isNeeded = true
)

@Composable
private fun queueLength(playing: PlayingView): String {
    val known = playing.queue.size
    if (playing.queueComplete) return stringResource(R.string.queue_count, known)
    return stringResource(R.string.queue_part, known, playing.queueTotal.toInt())
}

/** In the order asked for, until the receiver has told its own. */
private fun orderShown(playing: PlayingView, work: QueueWork?, held: HeldEntry?): List<QueueItem> {
    val queue = playing.queue
    if (held != null) return queue.moved(held.from, held.to)
    val move = work?.takeIf { it.revision == playing.queueRevision }?.edit as? QueueEdit.Move ?: return queue
    return queue.moved(queue.indexOfFirst { it.id == move.id }, queue.indexOfFirst { it.id == move.to })
}

/** The entry whose menu is open, and the queue it was opened on. */
private class OpenMenu(val id: Long, val shown: List<QueueItem>)

@Composable
private fun QueueList(content: HomeContent, playing: PlayingView) {
    val queue = playing.queue
    val canEdit = content.canEditQueue
    val list = rememberLazyListState(queue.indexOfFirst(QueueItem::isCurrent).coerceAtLeast(0))
    KeepPlace(list, playing.queueRevision)
    ReadAhead(content, playing, list)
    val drag = remember(list) { QueueDrag(list) }
    var openMenu by remember { mutableStateOf<OpenMenu?>(null) }
    val isStillThere = { shown: List<QueueItem> -> canEdit && queue.keepsPlacesOf(shown) }
    LaunchedEffect(queue, canEdit) {
        if (drag.held?.let { isStillThere(it.shown) } == false) drag.cancel()
        if (openMenu?.let { isStillThere(it.shown) } == false) openMenu = null
    }
    ScrollAtEdge(drag)
    val held = drag.held?.takeIf { isStillThere(it.shown) }
    val edit = { edit: QueueEdit -> content.controls.editQueue(playing.queueRevision, edit) }
    val shown = orderShown(playing, content.queue.work, held)
    LazyColumn(state = list) {
        itemsIndexed(shown, key = { _, item -> item.id }) { index, item ->
            val isHeld = held?.to == index
            QueueRow(
                index + 1,
                item,
                QueueRowActions(
                    isEnabled = canEdit,
                    edit = edit,
                    above = shown.getOrNull(index - 1)?.id,
                    below = shown.getOrNull(index + 1)?.id,
                    isMenuOpen = openMenu?.takeIf { isStillThere(it.shown) }?.id == item.id,
                    openMenu = { isOpen -> openMenu = if (isOpen) OpenMenu(item.id, queue) else null }
                ),
                when {
                    isHeld -> Modifier.lifted(drag)
                    held != null -> Modifier.animateItem(null, tween(MAKES_WAY_MILLISECONDS), null)
                    else -> Modifier
                }
            ) {
                DragHandle(
                    canEdit,
                    grab = { drag.grab(index, queue) },
                    pull = drag::pull,
                    cancel = drag::cancel,
                    release = {
                        val dropped = drag.release()?.takeIf { isStillThere(it.shown) && it.from != it.to }
                        if (dropped != null) edit(QueueEdit.Move(queue[dropped.from].id, queue[dropped.to].id))
                    }
                )
            }
        }
        if (!playing.queueComplete || playing.queueStale) {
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

/** The places are counted anew in every queue, so the list must not go after the entry it began with. */
@Composable
private fun KeepPlace(list: LazyListState, revision: ULong) {
    var shownBefore by remember { mutableStateOf(revision) }
    SideEffect {
        if (shownBefore == revision) return@SideEffect
        shownBefore = revision
        list.requestScrollToItem(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
    }
}

@Composable
private fun ReadAhead(content: HomeContent, playing: PlayingView, list: LazyListState) {
    val isNearEnd by remember(playing.queue.size) {
        derivedStateOf {
            val last = list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
            last >= playing.queue.size - READS_AHEAD
        }
    }
    // Once for every length: when nothing came, the button asks again.
    var askedAt by remember(playing.queueRevision) { mutableIntStateOf(NEVER) }
    val isWanted = isNearEnd && !playing.queueComplete && content.isCurrent && askedAt != playing.queue.size
    LaunchedEffect(isWanted) {
        if (!isWanted) return@LaunchedEffect
        askedAt = playing.queue.size
        content.controls.loadMoreQueue()
    }
}

/** While an entry is held over the edge of the list, the list moves on below it. */
@Composable
private fun ScrollAtEdge(drag: QueueDrag) {
    val isOver by remember(drag) { derivedStateOf { drag.overEdge != 0f } }
    val speed = with(LocalDensity.current) { SCROLLED_PER_SECOND.toPx() }
    LaunchedEffect(drag, isOver) {
        if (!isOver) return@LaunchedEffect
        var before = withFrameNanos { it }
        while (true) {
            val now = withFrameNanos { it }
            drag.scroll(speed * drag.overEdge * (now - before) / NANOSECONDS_PER_SECOND)
            before = now
        }
    }
}

@Composable
private fun Modifier.lifted(drag: QueueDrag): Modifier {
    val behind = MaterialTheme.colorScheme.surfaceContainerHighest
    return zIndex(1f)
        .graphicsLayer { translationY = drag.offsetFromPlace() }
        .padding(horizontal = Spacing.gap)
        .shadow(LIFTED_SHADOW, Shapes.button)
        .background(behind, Shapes.button)
}

/** What can be done with one entry of the queue. */
private class QueueRowActions(
    val isEnabled: Boolean,
    val edit: (QueueEdit) -> Unit,
    /** The entries beside it, `null` at the ends. */
    val above: Long?,
    val below: Long?,
    val isMenuOpen: Boolean,
    val openMenu: (Boolean) -> Unit
)

@Composable
private fun QueueRow(
    number: Int,
    item: QueueItem,
    actions: QueueRowActions,
    modifier: Modifier,
    handle: @Composable () -> Unit
) {
    val moves = listOfNotNull(
        actions.above?.let { moveAction(R.string.queue_move_up, item, it, actions) },
        actions.below?.let { moveAction(R.string.queue_move_down, item, it, actions) }
    )
    Row(
        modifier
            .fillMaxWidth()
            .clickable(actions.isEnabled, stringResource(R.string.music_play_now), Role.Button) {
                actions.edit(QueueEdit.Play(item.id))
            }
            .semantics {
                selected = item.isCurrent
                if (actions.isEnabled) customActions = moves
            }
            .heightIn(min = Sizes.control)
            .padding(start = Spacing.section, end = Spacing.gap),
        verticalAlignment = Alignment.CenterVertically
    ) {
        EntryNumber(number, item.isCurrent)
        EntryNames(item, Modifier.weight(1f).padding(start = Spacing.page).padding(vertical = Spacing.gap))
        EntryMenu(item, actions)
        handle()
    }
}

@Composable
private fun moveAction(label: Int, item: QueueItem, to: Long, actions: QueueRowActions) =
    CustomAccessibilityAction(stringResource(label)) {
        actions.edit(QueueEdit.Move(item.id, to))
        true
    }

@Composable
private fun EntryNumber(number: Int, isCurrent: Boolean) {
    val colours = MaterialTheme.colorScheme
    if (isCurrent) {
        return Icon(Icons.Rounded.GraphicEq, null, Modifier.width(NUMBER_WIDTH), tint = colours.primary)
    }
    Text(
        "$number",
        Modifier.widthIn(min = NUMBER_WIDTH),
        color = colours.onSurfaceVariant,
        textAlign = TextAlign.Center,
        maxLines = 1,
        style = MaterialTheme.typography.bodyMedium.withTabularDigits
    )
}

@Composable
private fun EntryNames(item: QueueItem, modifier: Modifier) = Column(modifier) {
    val colours = MaterialTheme.colorScheme
    FittingText(
        item.title ?: stringResource(R.string.value_unknown),
        MaterialTheme.typography.titleMedium,
        colour = if (item.isCurrent) colours.primary else colours.onSurface,
        maxLines = NAME_LINES
    )
    val by = listOfNotNull(item.artist, item.album).joinToString(" · ")
    if (by.isEmpty()) return@Column
    FittingText(
        by,
        MaterialTheme.typography.bodyMedium,
        colour = colours.onSurfaceVariant,
        maxLines = NAME_LINES
    )
}

/** Less than the titles beside it. */
@Composable
private fun quietButton() =
    IconButtonDefaults.iconButtonColors(contentColor = MaterialTheme.colorScheme.onSurfaceVariant)

@Composable
private fun EntryMenu(item: QueueItem, actions: QueueRowActions) = Box {
    val close = { actions.openMenu(false) }
    IconButton({ actions.openMenu(true) }, enabled = actions.isEnabled, colors = quietButton()) {
        val name = item.title ?: stringResource(R.string.value_unknown_spoken)
        Icon(Icons.Rounded.MoreVert, stringResource(R.string.music_item_menu, name))
    }
    DropdownMenu(actions.isMenuOpen, close, shape = Shapes.button) {
        listOfNotNull(
            R.string.music_play_now to QueueEdit.Play(item.id),
            (R.string.music_play_next to QueueEdit.PlayNext(item.id)).takeIf { item.canPlayNext },
            (R.string.music_add_to_end to QueueEdit.MoveToEnd(item.id)).takeIf { item.canMoveToEnd },
            R.string.music_remove to QueueEdit.Remove(item.id)
        ).forEach { (text, edit) ->
            DropdownMenuItem(
                { Text(stringResource(text)) },
                {
                    close()
                    actions.edit(edit)
                }
            )
        }
    }
}

/** For the finger only: a screen reader moves an entry with the actions of its row. */
@Composable
private fun DragHandle(
    isEnabled: Boolean,
    grab: () -> Unit,
    pull: (Float) -> Unit,
    cancel: () -> Unit,
    release: () -> Unit
) {
    val grabNow by rememberUpdatedState(grab)
    val pullNow by rememberUpdatedState(pull)
    val cancelNow by rememberUpdatedState(cancel)
    val releaseNow by rememberUpdatedState(release)
    // Else the finger would lose an entry it takes past the edge of the list.
    val place = LocalPinnableContainer.current
    val colours = MaterialTheme.colorScheme
    Box(
        Modifier
            .size(Sizes.touch)
            // A finger that does not move here would play the title.
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown(requireUnconsumed = false).consume() } }
            .pointerInput(isEnabled, place) {
                if (!isEnabled) return@pointerInput
                var pin: PinnableContainer.PinnedHandle? = null
                try {
                    detectVerticalDragGestures(
                        onDragStart = {
                            pin = place?.pin()
                            grabNow()
                        },
                        onDragEnd = {
                            pin?.release()
                            pin = null
                            releaseNow()
                        },
                        onDragCancel = {
                            pin?.release()
                            pin = null
                            cancelNow()
                        }
                    ) { change, by ->
                        change.consume()
                        pullNow(by)
                    }
                } finally {
                    pin?.release()
                }
            },
        Alignment.Center
    ) {
        val colour = colours.onSurfaceVariant.copy(alpha = if (isEnabled) 1f else DISABLED_ALPHA)
        Icon(Icons.Rounded.DragHandle, null, tint = colour)
    }
}

/** As Material greys its buttons. */
private const val DISABLED_ALPHA = 0.38f

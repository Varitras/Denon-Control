package io.github.varitras.denoncontrol.ui.player

import androidx.compose.foundation.lazy.LazyListItemInfo
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.varitras.denoncontrol.core.QueueItem

/** Whether the places of the entries [before] still hold the same titles; more may have come behind them. */
internal fun List<QueueItem>.keepsPlacesOf(before: List<QueueItem>): Boolean =
    size >= before.size && before.indices.all { this[it].isSameTitleAs(before[it]) }

private fun QueueItem.isSameTitleAs(other: QueueItem) =
    id == other.id && title == other.title && artist == other.artist && album == other.album

internal fun <T> List<T>.moved(from: Int, to: Int): List<T> {
    if (from == to || from !in indices || to !in indices) return this
    return toMutableList().apply { add(to, removeAt(from)) }
}

/** An entry under the finger: taken from the place [from] of the queue [shown] and now over the place [to]. */
internal data class HeldEntry(
    val shown: List<QueueItem>,
    val from: Int,
    val to: Int,
    /** Where its upper edge is in the list, in pixels, as its [height]. */
    val top: Float,
    val height: Int
)

/** Moves one entry of the list with the finger; the others make way. The list begins with the entries. */
internal class QueueDrag(private val list: LazyListState) {
    var held by mutableStateOf<HeldEntry?>(null)
        private set

    private val LazyListItemInfo.middle get() = offset + size / 2f

    private fun entries(held: HeldEntry) = list.layoutInfo.visibleItemsInfo.filter { it.index < held.shown.size }

    fun grab(index: Int, shown: List<QueueItem>) {
        val place = list.layoutInfo.visibleItemsInfo.find { it.index == index } ?: return
        held = HeldEntry(shown, index, index, place.offset.toFloat(), place.size)
    }

    fun pull(by: Float) {
        val now = held ?: return
        val edges = list.layoutInfo.run { viewportStartOffset - now.height..viewportEndOffset }
        settle(now.copy(top = (now.top + by).coerceIn(edges.first.toFloat(), edges.last.toFloat())))
    }

    /** Another entry makes way once more than half of it is covered. */
    private fun settle(now: HeldEntry) {
        val entries = entries(now)
        val below = entries.lastOrNull { it.index > now.to && it.middle < now.top + now.height }
        val above = entries.firstOrNull { it.index < now.to && it.middle > now.top }
        val to = (below ?: above)?.index ?: now.to
        // Else the list would follow the entry at its upper edge, which is the one that moves.
        if (to != now.to) list.requestScrollToItem(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
        held = now.copy(to = to)
    }

    /** How far the entry hangs over the edge of the list, as a part of its height; negative at the upper one. */
    val overEdge: Float
        get() {
            val now = held ?: return 0f
            val above = list.layoutInfo.viewportStartOffset - now.top
            val below = now.top + now.height - list.layoutInfo.viewportEndOffset
            return when {
                above > 0 -> -above / now.height
                below > 0 -> below / now.height
                else -> 0f
            }
        }

    suspend fun scroll(by: Float) {
        list.scroll { scrollBy(by) }
        pull(0f)
    }

    /** How far the entry is from the place the list keeps for it. */
    fun offsetFromPlace(): Float {
        val now = held ?: return 0f
        val place = list.layoutInfo.visibleItemsInfo.find { it.index == now.to } ?: return 0f
        return now.top - place.offset
    }

    fun cancel() {
        held = null
    }

    fun release(): HeldEntry? = held.also { held = null }
}

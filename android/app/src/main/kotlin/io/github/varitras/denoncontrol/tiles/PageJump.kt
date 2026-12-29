package io.github.varitras.denoncontrol.tiles

import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.core.SourceView

/** What a jump to another page depends on, apart from the source. */
data class JumpConditions(
    val page: PageId,
    /** The pages that can be reached. */
    val shown: List<PageId>,
    val isWanted: Boolean,
    val isArranging: Boolean,
    /** A list or sheet is open. */
    val isChoosing: Boolean
)

/**
 * Finds the page for a source that was just chosen, here or at the receiver. [clock] counts
 * milliseconds.
 */
class PageJump(private val isSoundOnly: (SourceKind) -> Boolean, private val clock: () -> Long) {
    private var source: String? = null
    private var turnedAt: Long? = null

    /** The user turned to a page himself. */
    fun turned() {
        turnedAt = clock()
    }

    /**
     * The page to turn to, `null` to stay. [now] is `null` while the source is not known; the first
     * one known after that is no change.
     */
    fun follow(now: SourceView?, conditions: JumpConditions): PageId? {
        val before = source
        source = now?.token
        val isChanged = before != null && now != null && now.token != before
        if (!isChanged || !isFree(conditions)) return null
        val target = if (isSoundOnly(now.kind)) PageId.Music else PageId.Cinema
        return target.takeIf { it != conditions.page && it in conditions.shown }
    }

    private fun isFree(conditions: JumpConditions): Boolean {
        val hasJustTurned = turnedAt?.let { clock() - it < AFTER_TURNING } ?: false
        val isBusy = conditions.isArranging || conditions.isChoosing || hasJustTurned
        return conditions.isWanted && !isBusy && conditions.page != PageId.Engineering
    }

    companion object {
        /** Milliseconds. */
        const val AFTER_TURNING = 10_000L
    }
}

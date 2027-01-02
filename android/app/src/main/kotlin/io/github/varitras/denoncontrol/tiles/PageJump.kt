package io.github.varitras.denoncontrol.tiles

import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.settings.OpeningPage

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
 * Finds the page to open the app with, and later the one for a source that was just chosen, here or
 * at the receiver. [clock] counts milliseconds.
 */
class PageJump(private val isSoundOnly: (SourceKind) -> Boolean, private val clock: () -> Long) {
    private var source: String? = null
    private var turnedAt: Long? = null

    /** The app has just opened, and the page waits for the first source the receiver tells. */
    private var isOpening = false

    /** Since the app has opened, neither was a source told nor did the user do anything. */
    private var isFresh = false

    /** The user turned to a page himself. */
    fun turned() {
        turnedAt = clock()
        used()
    }

    /** The user is busy with the page he sees. */
    fun used() {
        isOpening = false
        isFresh = false
    }

    fun receiverChanged() {
        source = null
        used()
    }

    /**
     * The page to open with, a hidden one gives way to the first of those [shown]. [last] is the one
     * shown last, [known] the source told last, before this start.
     */
    fun open(opening: OpeningPage, last: PageId, known: SourceView?, shown: List<PageId>): PageId {
        isOpening = opening == OpeningPage.Source
        isFresh = true
        val wanted = when (opening) {
            OpeningPage.Source -> known?.let(::pageFor) ?: last
            OpeningPage.Last -> last
            OpeningPage.Cinema -> PageId.Cinema
            OpeningPage.Music -> PageId.Music
        }
        return wanted.takeIf { it in shown } ?: shown.first()
    }

    /**
     * The page to turn to, `null` to stay. [now] is `null` while the source is not known; one chosen
     * in the meantime is a change like any other.
     */
    fun follow(now: SourceView?, conditions: JumpConditions): PageId? {
        if (now == null) return null
        val before = source
        source = now.token
        val target = pageFor(now)
        if (isOpening) {
            isOpening = false
            return (target.takeIf { it in conditions.shown } ?: conditions.shown.first())
                .takeIf { it != conditions.page }
        }
        val isChanged = before != null && now.token != before
        if (!isChanged || !isFree(conditions)) return null
        return target.takeIf { it != conditions.page && it in conditions.shown }
    }

    /** `true` once after the start, for the first source told if the user did nothing before it. */
    fun isFirst(now: SourceView?): Boolean {
        val isFirst = isFresh && now != null
        if (isFirst) isFresh = false
        return isFirst
    }

    fun pageFor(source: SourceView) = if (isSoundOnly(source.kind)) PageId.Music else PageId.Cinema

    private fun isFree(conditions: JumpConditions): Boolean {
        val hasJustTurned = turnedAt?.let { clock() - it < AFTER_TURNING } ?: false
        val isBusy = conditions.isArranging || conditions.isChoosing || hasJustTurned
        return conditions.isWanted && !isBusy && conditions.page.hasTiles
    }

    companion object {
        /** Milliseconds. */
        const val AFTER_TURNING = 10_000L
    }
}

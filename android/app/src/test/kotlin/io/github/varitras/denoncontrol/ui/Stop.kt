package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.Density

private const val LEAST_TOUCH = 48f

/** Android widens what a finger finds, but not what the eye sees. */
private const val LEAST_SEEN = 24f

/** The height of Material's own slider, which Android widens under the finger. */
private const val SLIDER_HEIGHT = 44f

/** Below this width what is left of a control at the edge of its page counts as scrolled away. */
private const val ROUNDING = 1f

/** One stop of a screen reader, a node of the unmerged tree. */
class Stop(private val node: SemanticsNode) {
    private val config get() = node.config
    private val isButton get() = SemanticsActions.OnClick in config || SemanticsActions.SetProgress in config

    val words: String
        get() = (if (config.isMergingSemanticsOfDescendants) node.wordsWithin() else node.ownWords()).joinToString()

    /** A description takes the place of the text. */
    private fun SemanticsNode.ownWords(): List<String> {
        val texts = config.getOrNull(SemanticsProperties.Text).orEmpty() +
            listOfNotNull(config.getOrNull(SemanticsProperties.EditableText))
        val words = config.getOrNull(SemanticsProperties.ContentDescription) ?: texts.map { it.text }
        return words.filter { it.isNotBlank() }
    }

    /** With all below that is no stop of its own. */
    private fun SemanticsNode.wordsWithin(): List<String> = ownWords() + told()
        .filterNot { it.config.isMergingSemanticsOfDescendants }
        .flatMap { it.wordsWithin() }

    val actions get() = config.getOrNull(SemanticsActions.CustomActions).orEmpty().map { it.label }

    private val traits: List<String>
        get() = listOfNotNull(
            config.getOrNull(SemanticsProperties.StateDescription),
            config.getOrNull(SemanticsProperties.Selected)?.let { if (it) "selected" else "not selected" },
            config.getOrNull(SemanticsProperties.ToggleableState)?.let {
                if (it ==
                    ToggleableState.On
                ) {
                    "on"
                } else {
                    "off"
                }
            },
            "slider".takeIf { SemanticsActions.SetProgress in config },
            config.getOrNull(SemanticsProperties.Role)?.toString(),
            "heading".takeIf { SemanticsProperties.Heading in config },
            "disabled".takeIf { SemanticsProperties.Disabled in config }
        ) + actions.map { "($it)" }

    override fun toString() = "$words [${traits.joinToString(", ")}]"

    /** What somebody who cannot see the screen would miss. */
    fun problems(density: Density): List<String> {
        if (!isButton) return emptyList()
        val hasRole = config.getOrNull(SemanticsProperties.Role) != null ||
            SemanticsActions.SetProgress in config || SemanticsActions.SetText in config
        val touch: Rect = node.touchBoundsInRoot
        val least = LEAST_TOUCH * density.density - ROUNDING
        val leastHeight = if (SemanticsActions.SetProgress in
            config
        ) {
            SLIDER_HEIGHT * density.density - ROUNDING
        } else {
            least
        }
        val isWhole = node.boundsInRoot.height >= node.size.height - ROUNDING &&
            node.boundsInRoot.width >= node.size.width - ROUNDING
        return listOfNotNull(
            "$this has no name".takeIf { words.isBlank() },
            "$this has no role".takeIf { !hasRole },
            "$this has no room: ${node.size}".takeIf { node.size.width < LEAST_SEEN * density.density },
            "$this is too small: $touch".takeIf { isWhole && (touch.width < least || touch.height < leastHeight) }
        )
    }

    companion object {
        /** Every stop from [node] of the unmerged tree down, in the order they are laid out. */
        fun allOf(node: SemanticsNode, isPartOfStop: Boolean = false): List<Stop> {
            val stop = Stop(node)
            val isMerging = node.config.isMergingSemanticsOfDescendants
            val isStop = (isMerging || !isPartOfStop) && (stop.words.isNotEmpty() || stop.isButton)
            return listOfNotNull(stop.takeIf { isStop }) +
                node.told().flatMap { allOf(it, isPartOfStop = isMerging || isPartOfStop) }
        }
    }
}

/** The nodes below this one that Android hears of. */
private fun SemanticsNode.told(): List<SemanticsNode> = if (config.isClearingSemantics) {
    emptyList()
} else {
    children.filter {
        SemanticsProperties.HideFromAccessibility !in
            it.config
    }
}

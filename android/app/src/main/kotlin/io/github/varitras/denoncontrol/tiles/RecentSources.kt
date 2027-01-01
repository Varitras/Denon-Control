package io.github.varitras.denoncontrol.tiles

import io.github.varitras.denoncontrol.core.SourceView

/** How many sources the tile offers directly. */
const val RECENT_SOURCES = 4

/** [recent] are tokens, the one used last first. */
fun withUsedSource(recent: List<String>, token: String): List<String> =
    (listOf(token) + (recent - token)).take(RECENT_SOURCES)

/**
 * The sources used last, filled up with the first ones of the receiver. They stand in the
 * receiver's order: a button that moved with every choice would have to be looked for.
 */
fun recentSources(all: List<SourceView>, recent: List<String>): List<SourceView> {
    val choosable = all.filter { it.mainZoneTakes && (it.used || it.token in recent) }
    val usedLast = recent.mapNotNull { token -> choosable.find { it.token == token } }
    val chosen = (usedLast + choosable).distinct().take(RECENT_SOURCES)
    return choosable.filter { it in chosen }
}

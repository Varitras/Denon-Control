package io.github.varitras.denoncontrol.tiles

/**
 * The start pages, in the order they are swiped through. [key] is the name in the settings, [template]
 * what a page of tiles comes with; `null` for one that is always the same.
 */
enum class PageId(val key: String, val template: Template?) {
    Cinema("cinema", Template.Cinema),
    Music("music", Template.Music),
    Signal("signal", template = null);

    /** Only such a page can be arranged, renamed and hidden. */
    val hasTiles: Boolean get() = template != null
}

/** A tile this version does not know: as it was saved, at its place among the others. */
data class ForeignTile(val index: Int, val saved: String)

data class HomePage(
    val id: PageId,
    val tiles: List<Tile> = id.template?.tiles.orEmpty(),
    /** The user's own name; `null` for the usual one. */
    val name: String? = null,
    val isHidden: Boolean = false,
    val foreign: List<ForeignTile> = emptyList()
) {
    /** As it is shown where what the tile does stands beside it; the last tile stays. */
    fun without(kind: TileKind): HomePage {
        val others = tiles.filterNot { it.kind == kind }
        return if (others.isEmpty()) this else copy(tiles = others)
    }
}

/**
 * All start pages and the way back to what they were. Every change gives a new object; one that
 * changes nothing gives the same, and there is nothing to undo then.
 */
data class HomePages(
    val pages: List<HomePage> = PageId.entries.map { HomePage(it) },
    private val before: HomePages? = null
) {
    val shown: List<HomePage> get() = pages.filterNot(HomePage::isHidden)

    /** Those that can be arranged. */
    val ofTiles: List<HomePage> get() = pages.filter { it.id.hasTiles }
    val canUndo: Boolean get() = before != null

    operator fun get(id: PageId): HomePage = pages.first { it.id == id }

    fun add(id: PageId, kind: TileKind) = changeTiles(id) { tiles ->
        if (tiles.any { it.kind == kind }) tiles else tiles + Tile(kind)
    }

    fun remove(id: PageId, kind: TileKind) = changeTiles(id) { tiles -> tiles.filterNot { it.kind == kind } }

    fun resize(id: PageId, kind: TileKind) = changeTiles(id) { tiles ->
        tiles.map { if (it.kind == kind) it.resized() else it }
    }

    /** Puts the tile at [index] of the page's order, or as far that way as there are tiles. */
    fun move(id: PageId, kind: TileKind, index: Int) = changeTiles(id) { tiles ->
        val moved = tiles.firstOrNull { it.kind == kind } ?: return@changeTiles tiles
        val others = tiles - moved
        val at = index.coerceIn(0, others.size)
        others.take(at) + moved + others.drop(at)
    }

    /** Fills the page anew, without what the receiver does not have. */
    fun load(id: PageId, template: Template, offered: Set<TileKind>) = changeTiles(id) {
        template.tiles.filter { it.kind in offered }
    }

    fun rename(id: PageId, name: String) = change(id) { it.copy(name = name.trim().ifEmpty { null }) }

    fun show(id: PageId) = change(id) { it.copy(isHidden = false) }

    /** The last page of tiles stays. */
    fun canHide(id: PageId): Boolean = id.hasTiles && pages.filterNot { it.id == id }.showTiles()

    fun hide(id: PageId): HomePages = if (canHide(id)) change(id) { it.copy(isHidden = true) } else this

    /** Another version may have saved every page of tiles as hidden; they come back then. */
    fun reachable(): HomePages = if (pages.showTiles()) this else HomePages(pages.map { it.copy(isHidden = false) })

    private fun List<HomePage>.showTiles() = any { it.id.hasTiles && !it.isHidden }

    fun undo(): HomePages = before ?: this

    /** From here on nothing can be undone. */
    fun settled(): HomePages = if (before == null) this else copy(before = null)

    /**
     * A page that still is as it came leaves out what the receiver does not have. On one the user
     * arranged such a tile stays and says why it is empty.
     */
    fun fittedTo(offered: Set<TileKind>, id: PageId): HomePages {
        val fitted = pages.map { page ->
            val isAsItCame = page.id == id && page.tiles == page.id.template?.tiles
            if (isAsItCame) page.copy(tiles = page.tiles.filter { it.kind in offered }) else page
        }
        return if (fitted == pages) this else copy(pages = fitted)
    }

    private fun changeTiles(id: PageId, change: (List<Tile>) -> List<Tile>) =
        change(id) { it.copy(tiles = change(it.tiles)) }

    private fun change(id: PageId, change: (HomePage) -> HomePage): HomePages {
        if (!id.hasTiles) return this
        val changed = pages.map { if (it.id == id) change(it) else it }
        return if (changed == pages) this else HomePages(changed, before = this)
    }
}

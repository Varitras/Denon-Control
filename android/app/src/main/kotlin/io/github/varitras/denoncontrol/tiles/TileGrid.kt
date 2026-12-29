package io.github.varitras.denoncontrol.tiles

import kotlin.math.abs

/** A tile with its upper left corner. */
data class PlacedTile(val tile: Tile, val column: Int, val row: Int) {
    fun covers(column: Int, row: Int) =
        column in this.column until this.column + tile.size.width && row in this.row until this.row + tile.size.height
}

/** Where tiles lie follows from their order alone: each takes the first free place from the upper left. */
object TileGrid {
    const val COLUMNS = 4

    fun place(tiles: List<Tile>): List<PlacedTile> {
        val placed = mutableListOf<PlacedTile>()
        tiles.forEach { tile -> placed += firstFree(tile, placed) }
        return placed
    }

    fun rows(placed: List<PlacedTile>): Int = placed.maxOfOrNull { it.row + it.tile.size.height } ?: 0

    /**
     * The order that brings the middle of the tile [kind] closest to [column] and [row], which count
     * from the upper left corner of the grid. Of equally close ones the one
     * that moves it least.
     */
    fun orderNearest(tiles: List<Tile>, kind: TileKind, column: Float, row: Float): List<Tile> {
        val moved = tiles.first { it.kind == kind }
        val others = tiles - moved
        val now = tiles.indexOf(moved)
        return (0..others.size)
            .sortedBy { index -> abs(index - now) }
            .map { index -> others.take(index) + moved + others.drop(index) }
            .minBy { order ->
                val place = place(order).first { it.tile == moved }
                val across = place.column + moved.size.width / 2f - column
                val down = place.row + moved.size.height / 2f - row
                across * across + down * down
            }
    }

    private fun firstFree(tile: Tile, placed: List<PlacedTile>): PlacedTile =
        generateSequence(0) { it + 1 }.firstNotNullOf { row ->
            (0..COLUMNS - tile.size.width)
                .map { column -> PlacedTile(tile, column, row) }
                .firstOrNull { place -> isFree(place, placed) }
        }

    private fun isFree(place: PlacedTile, placed: List<PlacedTile>): Boolean {
        val columns = place.column until place.column + place.tile.size.width
        val rows = place.row until place.row + place.tile.size.height
        return columns.none { column -> rows.any { row -> placed.any { it.covers(column, row) } } }
    }
}

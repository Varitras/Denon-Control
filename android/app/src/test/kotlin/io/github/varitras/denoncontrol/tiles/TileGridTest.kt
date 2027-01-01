package io.github.varitras.denoncontrol.tiles

import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TileGridTest {
    private fun randomTiles(random: Random): List<Tile> =
        TileKind.entries.shuffled(random).take(random.nextInt(TileKind.entries.size + 1)).map {
            Tile(it, it.sizes.random(random))
        }

    private fun PlacedTile.cells() = (row until row + tile.size.height).flatMap { row ->
        (column until column + tile.size.width).map { it to row }
    }

    @Test
    fun `in any arrangement no tile is lost, overlaps another or leaves the grid`() {
        val random = Random(seed = 17)
        repeat(2_000) {
            val tiles = randomTiles(random)
            val placed = TileGrid.place(tiles)
            assertEquals(tiles, placed.map { it.tile })
            val cells = placed.flatMap { it.cells() }
            assertEquals("$placed", cells.size, cells.toSet().size)
            assertTrue("$placed", cells.all { (column, row) -> column in 0 until TileGrid.COLUMNS && row >= 0 })
            assertEquals((cells.maxOfOrNull { it.second } ?: -1) + 1, TileGrid.rows(placed))
        }
    }

    @Test
    fun `every tile takes the first free place`() {
        val random = Random(seed = 23)
        repeat(300) {
            val placed = TileGrid.place(randomTiles(random))
            placed.forEachIndexed { index, tile ->
                val taken = placed.take(index).flatMap { it.cells() }.toSet()
                val earlier = (0..tile.row).flatMap { row ->
                    (0..TileGrid.COLUMNS - tile.tile.size.width).map { it to row }
                }.takeWhile { it != (tile.column to tile.row) }
                val free = earlier.filter { (column, row) ->
                    tile.copy(column = column, row = row).cells().none { it in taken }
                }
                assertEquals(emptyList<Pair<Int, Int>>(), free)
            }
        }
    }

    @Test
    fun `a gap is filled by a later tile that fits`() {
        val wide = Tile(TileKind.Sources, TileSize(4, 1))
        val half = Tile(TileKind.Sound, TileSize(2, 1))
        val small = Tile(TileKind.Sleep, TileSize(1, 1))
        val places = TileGrid.place(listOf(half, wide, small)).map { it.column to it.row }
        assertEquals(listOf(0 to 0, 0 to 1, 2 to 0), places)
    }

    @Test
    fun `a tile held over its own place stays, over another it takes that place`() {
        val tiles = Template.Cinema.tiles
        TileGrid.place(tiles).forEach { place ->
            val column = place.column + place.tile.size.width / 2f
            val row = place.row + place.tile.size.height / 2f
            assertEquals(tiles, TileGrid.orderNearest(tiles, place.tile.kind, column, row))
        }
        val picture = TileGrid.orderNearest(tiles, TileKind.Picture, column = 1f, row = 1f)
        assertEquals(listOf(TileKind.Picture, TileKind.Sound), picture.take(2).map { it.kind })
        val last = TileGrid.orderNearest(tiles, TileKind.Sound, column = 2f, row = 40f)
        assertEquals(TileKind.Sound, last.last().kind)
    }

    @Test
    fun `dragging only changes the order`() {
        val random = Random(seed = 5)
        repeat(300) {
            val tiles = randomTiles(random)
            if (tiles.isEmpty()) return@repeat
            val moved = tiles.random(random)
            val order =
                TileGrid.orderNearest(tiles, moved.kind, random.nextFloat() * 4, random.nextFloat() * 12)
            assertEquals(tiles.toSet(), order.toSet())
            assertEquals(tiles - moved, order - moved)
        }
    }
}

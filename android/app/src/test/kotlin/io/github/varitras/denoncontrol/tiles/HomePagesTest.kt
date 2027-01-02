package io.github.varitras.denoncontrol.tiles

import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class HomePagesTest {
    private val everything = TileKind.entries.toSet()
    private val pages = HomePages()

    private fun HomePages.kinds(id: PageId = PageId.Cinema) = this[id].tiles.map { it.kind }

    @Test
    fun `every template fits its kinds and names each once`() {
        for (template in Template.entries) {
            assertTrue("$template", template.tiles.all { it.size in it.kind.sizes })
            assertEquals("$template", template.tiles.size, template.tiles.distinctBy { it.kind }.size)
        }
    }

    @Test
    fun `every template fills its page without a gap`() {
        for (template in Template.entries) {
            val cells = template.tiles.sumOf { it.size.width * it.size.height }
            assertEquals("$template", TileGrid.rows(TileGrid.place(template.tiles)) * TileGrid.COLUMNS, cells)
        }
    }

    @Test
    fun `tiles are added at the end, resized, moved and removed`() {
        val added = pages.add(PageId.Cinema, TileKind.Sleep)
        assertEquals(Tile(TileKind.Sleep, TileSize(1, 1)), added[PageId.Cinema].tiles.last())
        val resized = added.resize(PageId.Cinema, TileKind.Sleep)
        assertEquals(Tile(TileKind.Sleep, TileSize(2, 1)), resized[PageId.Cinema].tiles.last())
        assertEquals(added[PageId.Cinema], resized.resize(PageId.Cinema, TileKind.Sleep)[PageId.Cinema])
        val moved = resized.move(PageId.Cinema, TileKind.Sleep, 1)
        assertEquals(listOf(TileKind.Sound, TileKind.Sleep, TileKind.Picture), moved.kinds().take(3))
        assertEquals(pages.kinds(), moved.remove(PageId.Cinema, TileKind.Sleep).kinds())
        assertEquals(pages[PageId.Music], moved[PageId.Music])
    }

    @Test
    fun `a move beyond the ends stops there`() {
        assertSame(pages, pages.move(PageId.Cinema, TileKind.Sound, -1))
        assertEquals(TileKind.Sound, pages.move(PageId.Cinema, TileKind.Sound, 99).kinds().last())
    }

    @Test
    fun `what changes nothing leaves nothing to undo`() {
        assertSame(pages, pages.add(PageId.Cinema, TileKind.Sound))
        assertSame(pages, pages.remove(PageId.Cinema, TileKind.Sleep))
        assertSame(pages, pages.load(PageId.Cinema, Template.Cinema, everything))
        assertSame(pages, pages.show(PageId.Cinema))
        assertSame(pages, pages.undo())
        assertFalse(pages.canUndo)
    }

    @Test
    fun `any number of steps is undone one by one, templates too`() {
        val random = Random(seed = 3)
        val steps = generateSequence(pages) { now ->
            val id = PageId.entries.random(random)
            val kind = TileKind.entries.random(random)
            when (random.nextInt(8)) {
                0 -> now.add(id, kind)
                1 -> now.remove(id, kind)
                2 -> now.resize(id, kind)
                3 -> now.move(id, kind, random.nextInt(10))
                4 -> now.load(id, Template.entries.random(random), everything)
                5 -> now.rename(id, "Page ${random.nextInt(100)}")
                6 -> now.hide(id)
                else -> now.show(id)
            }
        }.take(400).toList().distinct()
        var now = steps.last()
        for (step in steps.dropLast(1).reversed()) {
            assertTrue(now.canUndo)
            now = now.undo()
            assertEquals(step.pages, now.pages)
        }
        assertFalse(now.canUndo)
        assertFalse(steps.last().settled().canUndo)
        assertEquals(steps.last().pages, steps.last().settled().pages)
    }

    @Test
    fun `the last page of tiles cannot be hidden`() {
        assertTrue(pages.canHide(PageId.Music))
        val one = pages.hide(PageId.Cinema)
        assertEquals(listOf(PageId.Music, PageId.Signal), one.shown.map { it.id })
        assertFalse(one.canHide(PageId.Music))
        assertSame(one, one.hide(PageId.Music))
        assertEquals(PageId.entries, one.show(PageId.Cinema).shown.map { it.id })
    }

    @Test
    fun `the signal page stays as it is`() {
        val signal = PageId.Signal
        assertFalse(pages.canHide(signal))
        for (change in listOf(
            pages.hide(signal),
            pages.rename(signal, "Values"),
            pages.add(signal, TileKind.Sleep),
            pages.load(signal, Template.Cinema, everything),
            pages.fittedTo(emptySet(), signal)
        )) {
            assertSame(pages, change)
        }
        assertEquals(listOf(PageId.Cinema, PageId.Music), pages.ofTiles.map { it.id })
    }

    @Test
    fun `an empty name is the usual one again`() {
        val named = pages.rename(PageId.Music, "  Vinyl ")
        assertEquals("Vinyl", named[PageId.Music].name)
        assertEquals(null, named.rename(PageId.Music, " ")[PageId.Music].name)
    }

    @Test
    fun `a template leaves out what the receiver does not have`() {
        val offered = everything - TileKind.RoomCorrection - TileKind.QuickSelect
        val loaded = pages.load(PageId.Music, Template.Cinema, offered)
        assertEquals(Template.Cinema.tiles.map { it.kind }.filter { it in offered }, loaded.kinds(PageId.Music))
    }

    @Test
    fun `only an untouched page adapts to the receiver`() {
        val offered = everything - TileKind.RoomCorrection
        assertFalse(TileKind.RoomCorrection in pages.fittedTo(offered, PageId.Cinema).kinds())
        assertSame(pages, pages.fittedTo(offered, PageId.Music))
        val arranged = pages.remove(PageId.Cinema, TileKind.Sources)
        assertSame(arranged, arranged.fittedTo(offered, PageId.Cinema))
    }

    @Test
    fun `a tile that stands elsewhere is left out, unless the page were empty`() {
        val page = HomePage(PageId.Cinema, listOf(Tile(TileKind.Remote), Tile(TileKind.Sleep)))
        assertEquals(listOf(TileKind.Sleep), page.without(TileKind.Remote).tiles.map { it.kind })
        val alone = HomePage(PageId.Cinema, listOf(Tile(TileKind.Remote)))
        assertSame(alone, alone.without(TileKind.Remote))
        val empty = HomePage(PageId.Cinema, emptyList())
        assertSame(empty, empty.without(TileKind.Remote))
    }
}

package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Test

/** The pages stand at the side of a window wider than high and take 80 dp of it. */
private const val RAIL = 80

class ColumnsTest {
    private val start = ColumnConditions(Page.Start)
    private val library = ColumnConditions(Page.Library, hasTitle = true)
    private val sound = ColumnConditions(Page.Sound)

    private fun columns(width: Int, height: Int, now: ColumnConditions = start) =
        columnsFor(DpSize(width.dp, height.dp), now)

    @Test
    fun `tiles, signal and remote control stand side by side from 1040 dp on`() {
        assertEquals(Columns.TilesSignalRemote, columns(1040, 1300))
        assertEquals(Columns.TilesSignalRemote, columns(1040 + RAIL, 700))
        assertEquals("the pages at the side take their part", Columns.TilesSignal, columns(1039 + RAIL, 700))
        assertEquals(Columns.TilesAboveRemoteSignal, columns(1039, 1300))
    }

    @Test
    fun `tiles and signal stand side by side from 700 dp on`() {
        assertEquals(Columns.TilesSignal, columns(700, 900))
        assertEquals(Columns.Single, columns(699, 900))
        assertEquals(Columns.TilesSignal, columns(700 + RAIL, 600))
        assertEquals(Columns.Single, columns(699 + RAIL, 600))
    }

    @Test
    fun `the remote control stands below the tiles from a height of 1000 dp on`() {
        assertEquals(Columns.TilesAboveRemoteSignal, columns(800, 1000))
        assertEquals(Columns.TilesSignal, columns(800, 999))
        assertEquals("beside them it needs no such height", Columns.TilesSignalRemote, columns(1280, 999))
    }

    @Test
    fun `a window lower than 480 dp has one column, however wide`() {
        for (now in listOf(start, library, sound)) assertEquals(Columns.Single, columns(1600, 479, now))
        assertEquals(Columns.TilesSignalRemote, columns(1600, 480))
        assertEquals(Columns.LibraryPlayer, columns(1600, 480, library))
        assertEquals(Columns.SoundSignal, columns(1600, 480, sound))
    }

    @Test
    fun `phones have one column, upright and turned`() {
        for ((width, height) in listOf(360 to 640, 411 to 891, 480 to 1040, 640 to 360, 1040 to 480 - 1)) {
            for (now in listOf(start, library, sound)) assertEquals(Columns.Single, columns(width, height, now))
        }
    }

    @Test
    fun `the player stands beside the library while there is a title`() {
        assertEquals(Columns.LibraryPlayer, columns(700, 900, library))
        assertEquals(Columns.Single, columns(699, 900, library))
        assertEquals(Columns.LibraryPlayer, columns(700 + RAIL, 600, library))
        assertEquals(Columns.Single, columns(699 + RAIL, 600, library))
        assertEquals(Columns.Single, columns(1280, 800, library.copy(hasTitle = false)))
    }

    @Test
    fun `the signal stands beside the sound settings, but not beside the equalizer`() {
        assertEquals(Columns.SoundSignal, columns(700, 900, sound))
        assertEquals(Columns.Single, columns(699, 900, sound))
        assertEquals(Columns.Single, columns(1280, 800, sound.copy(isEqualizerOpen = true)))
    }

    @Test
    fun `without values, while tiles are arranged and on the page More there is one column`() {
        for (now in listOf(start, library, sound)) {
            assertEquals(Columns.Single, columns(1280, 800, now.copy(showsValues = false)))
        }
        assertEquals(Columns.Single, columns(1280, 800, start.copy(isArranging = true)))
        assertEquals(Columns.Single, columns(1280, 800, ColumnConditions(Page.More, hasTitle = true)))
    }
}

package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RoomPlanTest {
    private val floor = listOf("FL", "C", "FR", "SW", "SL", "SR", "SBL", "SBR")
    private val wide = listOf("FWL", "FWR")

    /** What a receiver can have at the same time above: one kind for each place. */
    private val above = listOf(
        listOf("TFL", "TFR", "TRL", "TRR"),
        listOf("FHL", "FHR", "TML", "TMR", "RHL", "RHR"),
        listOf("FDL", "FDR", "SDL", "SDR", "BDL", "BDR"),
        listOf("FHL", "FHR", "CH", "SHL", "SHR", "TS"),
        emptyList()
    )
    private val setups = above.flatMap { listOf(floor + it, floor + wide + it, floor - "SBL" - "SBR" + "SB" + it) }

    @Test
    fun `every speaker of every setup has a place, left and right mirror each other`() {
        for (setup in setups) {
            for (label in setup) assertNotNull(label, placeOf(label, setup.toSet()))
        }
        val left = placeOf("TML", emptySet())!!
        assertEquals(Offset(1 - left.x, left.y), placeOf("TMR", emptySet()))
        assertEquals(null, placeOf("XYZ", emptySet()))
    }

    @Test
    fun `speakers never touch each other, and stay large enough to be told apart`() {
        for (setup in setups) {
            val places = setup.map { placeOf(it, setup.toSet())!! }
            for ((width, height, largest) in listOf(Triple(154, 148, 24), Triple(362, 234, 48))) {
                val cell = cellSize(places, width.dp, height.dp, largest.dp).value
                assertTrue("$setup $cell", cell >= largest / 2)
                places.forEachIndexed { index, one ->
                    places.drop(index + 1).forEach { other ->
                        val across = abs(one.x - other.x) * (width - cell)
                        val down = abs(one.y - other.y) * (height - cell)
                        assertTrue("$setup $one $other", maxOf(across, down) >= cell + 1.9f)
                    }
                }
            }
        }
    }

    @Test
    fun `a plan without room has no cells, but does not fail`() {
        val places = floor.map { placeOf(it, floor.toSet())!! }
        for (side in listOf(0, 1, 5)) assertTrue(cellSize(places, side.dp, side.dp, 24.dp) >= 0.dp)
    }
}

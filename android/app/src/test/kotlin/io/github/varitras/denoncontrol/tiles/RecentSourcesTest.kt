package io.github.varitras.denoncontrol.tiles

import io.github.varitras.denoncontrol.receiver.source
import org.junit.Assert.assertEquals
import org.junit.Test

class RecentSourcesTest {
    private val all = listOf("SAT/CBL", "MPLAY", "BD", "GAME1", "TV", "CD", "NET").map { source(it) }

    private fun offered(vararg recent: String) = recentSources(all, recent.toList()).map { it.token }

    @Test
    fun `at first the first four used ones are there`() {
        assertEquals(listOf("SAT/CBL", "MPLAY", "BD", "GAME1"), offered())
        val hidden = all.map { it.copy(used = it.token != "MPLAY") }
        assertEquals(listOf("SAT/CBL", "BD", "GAME1", "TV"), recentSources(hidden, emptyList()).map { it.token })
    }

    @Test
    fun `the ones used last push out others but keep the receiver's order`() {
        assertEquals(listOf("SAT/CBL", "MPLAY", "BD", "NET"), offered("NET"))
        assertEquals(listOf("BD", "GAME1", "CD", "NET"), offered("NET", "CD", "BD", "GAME1"))
    }

    @Test
    fun `what the receiver cannot be told to play is never offered`() {
        val odd = all.map { it.copy(mainZoneTakes = it.token != "NET") }
        assertEquals(
            listOf("SAT/CBL", "MPLAY", "BD", "GAME1"),
            recentSources(odd, listOf("NET", "OLD")).map {
                it.token
            }
        )
    }

    @Test
    fun `each use moves a source to the front, four are kept`() {
        val used = listOf("TV", "CD", "TV", "NET", "BD", "MPLAY").fold(emptyList(), ::withUsedSource)
        assertEquals(listOf("MPLAY", "BD", "NET", "TV"), used)
    }
}

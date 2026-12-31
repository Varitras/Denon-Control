package io.github.varitras.denoncontrol.ui

import androidx.compose.runtime.saveable.SaverScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NavigationTest {
    private val Navigation.place get() = Triple(page, morePart, isPlayerOpen)

    @Test
    fun `back leaves the player, goes up and ends at the start page`() {
        val navigation = Navigation()
        assertFalse(navigation.canGoBack)
        navigation.show(MorePart.RustLicences)
        navigation.openPlayer()
        val way = generateSequence {
            if (navigation.canGoBack) navigation.apply { back() }.place else null
        }.toList()
        val expected = listOf(
            Triple(Page.More, MorePart.RustLicences, false),
            Triple(Page.More, MorePart.About, false),
            Triple(Page.More, MorePart.Overview, false),
            Triple(Page.Start, MorePart.Overview, false)
        )
        assertEquals(expected, way)
    }

    @Test
    fun `the music closes before the player it was opened from`() {
        val navigation = Navigation()
        navigation.openPlayer()
        navigation.openMusic()
        navigation.back()
        assertTrue(navigation.isPlayerOpen && !navigation.isMusicOpen)
        navigation.back()
        assertFalse(navigation.canGoBack)
    }

    @Test
    fun `a page chosen below begins at its top`() {
        val navigation = Navigation()
        navigation.show(MorePart.Appearance)
        navigation.show(Page.More)
        assertEquals(MorePart.Overview, navigation.morePart)
    }

    @Test
    fun `the place survives a restart of the screen`() {
        val navigation = Navigation(Page.More, MorePart.About, isPlayerOpen = true, isMusicOpen = true)
        val saved = with(Navigation.Saver) { SaverScope { true }.save(navigation) }
        val restored = checkNotNull(Navigation.Saver.restore(checkNotNull(saved)))
        assertEquals(navigation.place, restored.place)
        assertTrue(restored.isMusicOpen)
        assertTrue(navigation.canGoBack)
    }
}

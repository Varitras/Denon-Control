package io.github.varitras.denoncontrol.ui

import androidx.compose.runtime.saveable.SaverScope
import io.github.varitras.denoncontrol.ui.sound.SoundTab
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
    fun `the library takes the place of the player and leads back to the start page`() {
        val navigation = Navigation()
        navigation.openPlayer()
        navigation.openLibrary()
        assertEquals(Triple(Page.Library, MorePart.Overview, false), navigation.place)
        navigation.back()
        assertEquals(Page.Start, navigation.page)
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
    fun `the equalizer leads back to its tab and is closed by any other page`() {
        val navigation = Navigation(Page.Sound, soundTab = SoundTab.Room)
        navigation.openEqualizer()
        navigation.back()
        assertFalse(navigation.isEqualizerOpen)
        assertEquals(Page.Sound to SoundTab.Room, navigation.page to navigation.soundTab)
        navigation.openEqualizer()
        navigation.show(Page.Library)
        navigation.show(Page.Sound)
        assertFalse(navigation.isEqualizerOpen)
    }

    @Test
    fun `a page that no longer exists gives way to the start page`() {
        val restored = Navigation.Saver.restore(listOf("Signal", "Overview", false, "Mode", false))
        assertEquals(Triple(Page.Start, MorePart.Overview, false), restored?.place)
    }

    @Test
    fun `the place survives a restart of the screen`() {
        val navigation = Navigation(Page.More, MorePart.About, isPlayerOpen = true, SoundTab.Room)
        val saved = with(Navigation.Saver) { SaverScope { true }.save(navigation) }
        val restored = checkNotNull(Navigation.Saver.restore(checkNotNull(saved)))
        assertEquals(navigation.place, restored.place)
        assertEquals(SoundTab.Room, restored.soundTab)
        assertTrue(navigation.canGoBack)
    }
}

package io.github.varitras.denoncontrol.settings

import io.github.varitras.denoncontrol.tiles.HomePages
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.tiles.Template
import io.github.varitras.denoncontrol.tiles.Tile
import io.github.varitras.denoncontrol.tiles.TileKind
import io.github.varitras.denoncontrol.tiles.TileSize
import java.io.File
import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class SettingsStoreTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val file get() = File(folder.root, "settings.json")
    private val saved get() = JSONObject(file.readText())

    private fun store() = SettingsStore(folder.root)

    private val arranged = HomeSettings(
        pages = HomePages()
            .add(PageId.Cinema, TileKind.Sleep)
            .resize(PageId.Cinema, TileKind.Sleep)
            .move(PageId.Cinema, TileKind.Sleep, 0)
            .load(PageId.Music, Template.CoverAndData, TileKind.entries.toSet())
            .rename(PageId.Music, "Vinyl")
            .hide(PageId.Cinema)
            .settled(),
        page = PageId.Music,
        followsSource = false,
        takesCoverColour = false,
        brightness = Brightness.Dark,
        accent = AccentSource.Wallpaper,
        background = Background.Tinted,
        opening = OpeningPage.Last
    )

    @Test
    fun `a new app has the usual pages and nothing to complain about`() {
        val store = store()
        assertFalse(store.takeDamage())
        assertNull(store.receiver)
        assertEquals(HomeSettings(), store.home)
        assertEquals(emptyList<String>(), store.recentSources("Living room"))
    }

    @Test
    fun `the receiver is remembered and forgotten`() {
        store().saveReceiver("Living room")
        assertEquals("Living room", store().receiver)
        store().saveReceiver(null)
        assertNull(store().receiver)
    }

    @Test
    fun `colours saved before there were more of them stay, unknown ones become the usual`() {
        file.writeText("""{"home": {"accent": "wallpaper"}}""")
        assertEquals(HomeSettings(accent = AccentSource.Wallpaper), store().home)
        file.writeText("""{"home": {"accent": "plaid", "background": "striped"}}""")
        assertEquals(HomeSettings(), store().home)
    }

    @Test
    fun `every colour comes back as it was chosen`() {
        for (accent in AccentSource.entries) {
            for (background in Background.entries) {
                val chosen = HomeSettings(accent = accent, background = background)
                store().saveHome(chosen)
                assertEquals(chosen, store().home)
            }
        }
        val keys = AccentSource.entries.map { it.key }
        assertTrue("blue" in keys && "wallpaper" in keys)
        assertEquals(listOf("blueGrey", "neutral", "tinted", "plain"), Background.entries.map { it.key })
    }

    @Test
    fun `arranged pages come back as they were, without the way to undo`() {
        store().saveHome(arranged.copy(pages = arranged.pages.show(PageId.Cinema).hide(PageId.Cinema)))
        assertEquals(arranged, store().home)
    }

    @Test
    fun `sources used last belong to one receiver and go with its name`() {
        val store = store()
        store.saveRecentSources("Living room", listOf("NET", "TV"))
        store.saveRecentSources("Den", listOf("CD"))
        store.moveReceiver("Living room", "Cinema")
        store.moveReceiver("Den", null)
        assertEquals(listOf("NET", "TV"), store().recentSources("Cinema"))
        assertEquals(emptyList<String>(), store().recentSources("Living room"))
        assertEquals(emptyList<String>(), store().recentSources("Den"))
    }

    @Test
    fun `a damaged file is put aside and said once`() {
        for (damaged in listOf(
            "{ \"receiver\": ",
            """{"home": 5}""",
            """{"home": {"pages": [{"id": "cinema"}]}}""",
            """{"recentSources": {"Den": "TV"}}"""
        )) {
            file.writeText(damaged)
            val store = store()
            assertEquals(HomeSettings(), store.home)
            assertTrue(damaged, store.takeDamage())
            assertFalse(store.takeDamage())
            assertEquals(damaged, File(folder.root, "settings.json.damaged").readText())
            store.saveHome(arranged)
            assertEquals(arranged, store().home)
        }
    }

    @Test
    fun `where an older version had its speaker plan is the remote control, and back again`() {
        val plan = """{"kind": "speakers", "size": "4x3"}"""
        val sound = """{"kind": "sound", "size": "2x2"}"""
        file.writeText("""{"format": 1, "home": {"pages": [{"id": "music", "tiles": [$sound, $plan]}]}}""")
        val store = store()
        val tiles = store.home.pages[PageId.Music].tiles
        assertEquals(listOf(Tile(TileKind.Sound), Tile(TileKind.Remote, TileSize(4, 3))), tiles)
        store.saveHome(store.home)
        val saved = saved.getJSONObject("home").getJSONArray("pages").byId().getValue("music").getJSONArray("tiles")
        assertEquals("speakers", saved.getJSONObject(1).getString("kind"))
        assertEquals("4x3", saved.getJSONObject(1).getString("size"))
    }

    @Test
    fun `what a newer version saved survives`() {
        file.writeText(
            """
            {"format": 7, "receiver": "Den", "widgets": [1, 2], "home": {
              "density": "tight",
              "pages": [
                {"id": "garden", "tiles": [{"kind": "clock", "size": "1x1"}]},
                {"id": "cinema", "colour": "red", "tiles": [
                  {"kind": "clock", "size": "2x1", "zone": "UTC"},
                  {"kind": "sound", "size": "2x2"},
                  {"kind": "sleep", "size": "4x4"},
                  {"kind": "picture", "size": "2x1"}
                ]}
              ]
            }}
            """
        )
        val store = store()
        assertFalse(store.takeDamage())
        assertEquals(listOf(TileKind.Sound, TileKind.Picture), store.home.pages[PageId.Cinema].tiles.map { it.kind })
        store.saveReceiver("Living room")
        store.saveHome(store.home.copy(pages = store.home.pages.move(PageId.Cinema, TileKind.Picture, 0)))

        assertEquals(7, saved.getInt("format"))
        assertEquals("[1,2]", saved.getJSONArray("widgets").toString())
        val home = saved.getJSONObject("home")
        assertEquals("tight", home.getString("density"))
        val pages = home.getJSONArray("pages").byId()
        assertEquals("clock", pages.getValue("garden").getJSONArray("tiles").getJSONObject(0).getString("kind"))
        val cinema = pages.getValue("cinema")
        assertEquals("red", cinema.getString("colour"))
        val tiles = cinema.getJSONArray("tiles")
        assertEquals("UTC", tiles.getJSONObject(0).getString("zone"))
        val kinds = List(tiles.length()) { tiles.getJSONObject(it).getString("kind") }
        assertEquals(listOf("clock", "picture", "sleep", "sound"), kinds)
    }

    @Test
    fun `pages that a newer version hid for its own are reachable`() {
        val hidden = PageId.entries.joinToString { """{"id": "${it.key}", "hidden": true, "tiles": []}""" }
        file.writeText("""{"home": {"pages": [$hidden]}}""")
        assertEquals(PageId.entries, store().home.pages.shown.map { it.id })
    }

    @Test
    fun `both pages of tiles hidden come back, whatever else was shown`() {
        val hidden = listOf("cinema", "music").joinToString { """{"id": "$it", "hidden": true, "tiles": []}""" }
        file.writeText("""{"home": {"pages": [$hidden, {"id": "engineering", "tiles": []}], "page": "engineering"}}""")
        val store = store()
        assertEquals(PageId.entries, store.home.pages.shown.map { it.id })
        assertEquals(PageId.Cinema, store.home.page)
        assertFalse(store.takeDamage())
    }

    @Test
    fun `of the signal page only is saved that it was shown`() {
        file.writeText("""{"home": {"pages": [{"id": "signal", "hidden": true, "tiles": []}]}}""")
        val store = store()
        assertEquals(HomePages(), store.home.pages)
        file.delete()
        store().saveHome(HomeSettings(page = PageId.Signal))
        assertEquals(PageId.Signal, store().home.page)
        assertEquals(setOf("cinema", "music"), saved.getJSONObject("home").getJSONArray("pages").byId().keys)
    }

    @Test
    fun `an opening page this version does not know is the usual one`() {
        file.writeText("""{"home": {"opening": "garden"}}""")
        val store = store()
        assertEquals(OpeningPage.Source, store.home.opening)
        assertFalse(store.takeDamage())
    }

    @Test
    fun `whose the volume keys are is kept, a word of a newer version means the receiver's`() {
        assertEquals(VolumeKeys.Always, store().volumeKeys)
        for (keys in VolumeKeys.entries) {
            store().saveVolumeKeys(keys)
            assertEquals(keys, store().volumeKeys)
        }
        file.writeText("""{"volumeKeys": "on Sundays"}""")
        val store = store()
        assertEquals(VolumeKeys.Always, store.volumeKeys)
        assertFalse(store.takeDamage())
    }

    @Test
    fun `a file that cannot be written is an error, not silence`() {
        val store = store()
        store.home
        folder.delete()
        assertThrows(IOException::class.java) { store.saveHome(arranged) }
    }

    private fun JSONArray.byId() = List(length(), ::getJSONObject).associateBy { it.getString("id") }
}

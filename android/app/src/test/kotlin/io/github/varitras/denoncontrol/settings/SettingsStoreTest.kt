package io.github.varitras.denoncontrol.settings

import java.io.File
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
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

    @Test
    fun `a new app has no settings and nothing to complain about`() {
        val store = SettingsStore(folder.root)
        assertTrue(store.load())
        assertNull(store.receiver)
    }

    @Test
    fun `the receiver is remembered and forgotten`() {
        val store = SettingsStore(folder.root)
        store.saveReceiver("Living room")
        assertEquals("Living room", SettingsStore(folder.root).apply { load() }.receiver)
        store.saveReceiver(null)
        assertNull(SettingsStore(folder.root).apply { load() }.receiver)
    }

    @Test
    fun `a damaged file is put aside and said once`() {
        file.writeText("{ \"receiver\": ")
        val store = SettingsStore(folder.root)
        assertFalse(store.load())
        assertEquals("{ \"receiver\": ", File(folder.root, "settings.json.damaged").readText())
        assertTrue(store.load())
    }

    @Test
    fun `what a newer version saved survives`() {
        file.writeText("""{"format": 7, "receiver": "Den", "pages": [{"kind": "clock"}]}""")
        SettingsStore(folder.root).apply { load() }.saveReceiver("Living room")
        val saved = JSONObject(file.readText())
        assertEquals(7, saved.getInt("format"))
        assertEquals("Living room", saved.getString("receiver"))
        assertEquals("clock", saved.getJSONArray("pages").getJSONObject(0).getString("kind"))
    }
}

package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.HistoryEntry
import io.github.varitras.denoncontrol.core.QueueItem
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private const val LIVING_ROOM = "Living room"

@RunWith(RobolectricTestRunner::class)
class ViewCacheTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val file get() = File(folder.root, "cache.json")
    private val view = receiverView().copy(playing = song("Slow River – Übermut"))

    private fun cache(appVersion: Long = 7) = ViewCache(folder.root, appVersion)

    @Test
    fun `a view comes back as it was, but nothing can be controlled`() {
        cache().save(LIVING_ROOM, KeptView(view, at = 5))
        val kept =
            view.copy(connection = Connection.Disconnected, main = view.main.copy(takesCommands = false))
        assertEquals(KeptView(kept, at = 5), cache().load(LIVING_ROOM))
        assertNull(cache().load("Den"))
    }

    @Test
    fun `queue and history are not kept`() {
        val item = QueueItem(1, "Paper Boats", null, null, isCurrent = true)
        val entry = HistoryEntry(1u, value("PCM"), value("2.0"), value("48 kHz"), value("4K60"))
        val long = view.copy(playing = view.playing?.copy(queue = listOf(item)), history = listOf(entry))
        cache().save(LIVING_ROOM, KeptView(long, at = 5))
        val kept = cache().load(LIVING_ROOM)!!.view
        assertEquals(0, kept.playing!!.queue.size + kept.history.size)
    }

    @Test
    fun `values of another version of the app are not read`() {
        cache().save(LIVING_ROOM, KeptView(view, at = 5))
        assertNull(cache(appVersion = 8).load(LIVING_ROOM))
    }

    @Test
    fun `a damaged file is deleted and written anew`() {
        val damages = listOf("{", "{}", """{"version": 7, "views": {"$LIVING_ROOM": "AAAA"}}""", """{"version": 7}""")
        for (damaged in damages) {
            file.writeText(damaged)
            assertNull(damaged, cache().load(LIVING_ROOM))
            assertFalse(damaged, file.exists())
            cache().save(LIVING_ROOM, KeptView(view, at = 5))
            assertEquals(view.main.volume, cache().load(LIVING_ROOM)?.view?.main?.volume)
        }
    }

    @Test
    fun `values go with the name of the receiver`() {
        val cache = cache()
        cache.save(LIVING_ROOM, KeptView(view, at = 5))
        cache.move(LIVING_ROOM, "Den")
        assertNull(cache.load(LIVING_ROOM))
        assertEquals(view.model, cache.load("Den")?.view?.model)
        cache.move("Den", null)
        assertNull(cache.load("Den"))
    }
}

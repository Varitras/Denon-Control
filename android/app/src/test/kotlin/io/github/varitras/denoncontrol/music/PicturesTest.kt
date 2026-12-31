package io.github.varitras.denoncontrol.music

import android.graphics.Bitmap
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private fun file(width: Int, height: Int): ByteArray = ByteArrayOutputStream().also {
    Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it)
}.toByteArray()

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class PicturesTest {
    private val loaded = mutableListOf<String>()

    private fun TestScope.pictures(load: suspend (String) -> ByteArray?) =
        Pictures(StandardTestDispatcher(testScheduler)) {
            loaded += it
            load(it)
        }

    @Test
    fun `a picture is no larger than a row shows and keeps its shape`() = runTest {
        val pictures = pictures { file(1000, 500) }
        val wide = checkNotNull(pictures.get("wide"))
        assertEquals(192 to 96, wide.width to wide.height)
        assertEquals(wide, pictures.kept("wide"))
        val small = checkNotNull(pictures { file(40, 60) }.get("small"))
        assertEquals(40 to 60, small.width to small.height)
    }

    @Test
    fun `four are loaded at once, and one who scrolled on gives up the place`() = runTest {
        val end = CompletableDeferred<Unit>()
        val pictures = pictures {
            end.await()
            file(8, 8)
        }
        val rows = (1..6).map { launch { pictures.get("$it") } }
        runCurrent()
        assertEquals(4, loaded.size)
        rows[4].cancel()
        end.complete(Unit)
        rows.forEach { it.join() }
        assertEquals(listOf("1", "2", "3", "4", "6"), loaded)
    }

    @Test
    fun `the same picture in many rows is loaded once`() = runTest {
        val end = CompletableDeferred<Unit>()
        val pictures = pictures {
            end.await()
            file(8, 8)
        }
        val rows = (1..5).map { async { pictures.get("album") } }
        runCurrent()
        end.complete(Unit)
        rows.awaitAll().forEach { assertNotNull(it) }
        assertEquals(listOf("album"), loaded)
    }

    @Test
    fun `one that did not arrive is asked for again only after the list was`() = runTest {
        val pictures = pictures { null }
        repeat(2) { assertNull(pictures.get("gone")) }
        assertEquals(1, loaded.size)
        pictures.forgetFailures()
        assertEquals(1, pictures.attempt.value)
        assertNull(pictures.get("gone"))
        assertEquals(2, loaded.size)
    }

    @Test
    fun `the last 160 are kept`() = runTest {
        val picture = file(4, 4)
        val pictures = pictures { picture }
        (0..160).forEach { pictures.get("$it") }
        assertNull(pictures.kept("0"))
        assertNotNull(pictures.kept("1"))
    }
}

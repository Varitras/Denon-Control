package io.github.varitras.denoncontrol.music

import android.graphics.Bitmap
import android.util.LruCache
import androidx.core.graphics.scale
import io.github.varitras.denoncontrol.tiles.decodePicture
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext

/**
 * The small pictures of the music lists, the last of them in memory. Call it on the main thread.
 * [load] gives the file at an address, `null` when it did not arrive.
 */
class Pictures(
    private val work: CoroutineDispatcher = Dispatchers.Default,
    private val load: suspend (String) -> ByteArray?
) {
    private val kept = LruCache<String, Bitmap>(KEPT)
    private val failed = mutableSetOf<String>()
    private val downloads = Semaphore(DOWNLOADS)

    /** The titles of an album all have the same picture, which is loaded once. */
    private val underWay = mutableMapOf<String, Mutex>()

    /** Counts up when a picture that did not arrive is worth another [get]. */
    val attempt: StateFlow<Int> get() = attempts
    private val attempts = MutableStateFlow(0)

    fun kept(url: String): Bitmap? = kept[url]

    /** `null` when there is no picture. Whoever stops waiting gives up the place in the queue. */
    suspend fun get(url: String): Bitmap? {
        if (isKnown(url)) return kept[url]
        return underWay.getOrPut(url, ::Mutex).withLock { if (isKnown(url)) kept[url] else fetch(url) }
    }

    private fun isKnown(url: String) = url in failed || kept[url] != null

    private suspend fun fetch(url: String): Bitmap? {
        val picture = downloads.withPermit { load(url) }?.let { file -> withContext(work) { decode(file) } }
        if (picture == null) failed += url else kept.put(url, picture)
        underWay -= url
        return picture
    }

    /** Pictures that did not arrive are tried again. */
    fun forgetFailures() {
        if (failed.isEmpty()) return
        failed.clear()
        attempts.value++
    }

    private fun decode(file: ByteArray): Bitmap? {
        // Read at up to twice the size, so that it does not get coarse on the way down.
        val picture = decodePicture(file, LARGEST_SIDE * 2) ?: return null
        val side = maxOf(picture.width, picture.height)
        if (side <= LARGEST_SIDE) return picture
        fun small(length: Int) = (length * LARGEST_SIDE / side).coerceAtLeast(1)
        return picture.scale(small(picture.width), small(picture.height))
    }

    companion object {
        const val KEPT = 160
        const val DOWNLOADS = 4

        /** Pixels, what a row shows on a phone with a very fine screen. */
        const val LARGEST_SIDE = 192
    }
}

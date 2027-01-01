package io.github.varitras.denoncontrol.tiles

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.scale
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class Cover(
    val picture: Bitmap,
    /** In degrees, `null` for a picture without a clear colour. */
    val hue: Float?
)

/**
 * Pictures of what plays, the last few of them in memory. [load] gives the file at an address,
 * `null` when it did not arrive.
 */
class Covers(
    private val work: CoroutineDispatcher = Dispatchers.Default,
    private val load: suspend (String) -> ByteArray?
) {
    private val kept = LruCache<String, Cover>(KEPT)

    fun kept(url: String): Cover? = kept[url]

    /** `null` when there is no picture; the next call tries again. */
    suspend fun get(url: String): Cover? {
        kept[url]?.let { return it }
        val file = load(url) ?: return null
        return withContext(work) { decode(file) }?.also { kept.put(url, it) }
    }

    private fun decode(file: ByteArray): Cover? {
        val picture = decodePicture(file, LARGEST_SIDE) ?: return null
        val small = picture.scale(SAMPLE_SIDE, SAMPLE_SIDE)
        val pixels = IntArray(SAMPLE_SIDE * SAMPLE_SIDE)
        small.getPixels(pixels, 0, SAMPLE_SIDE, 0, 0, SAMPLE_SIDE, SAMPLE_SIDE)
        return Cover(picture, dominantHue(pixels))
    }

    private companion object {
        const val KEPT = 4

        /** Pixels. A little more than the width of most phones; a larger picture is only memory. */
        const val LARGEST_SIDE = 1440

        /** Pixels, enough to tell the colours apart. */
        const val SAMPLE_SIDE = 32
    }
}

/** The picture in [file], halved until neither side is longer than [largestSide] pixels. */
internal fun decodePicture(file: ByteArray, largestSide: Int): Bitmap? {
    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(file, 0, file.size, options)
    val side = maxOf(options.outWidth, options.outHeight)
    options.inSampleSize = generateSequence(1) { it * 2 }.first { side / it <= largestSide }
    options.inJustDecodeBounds = false
    return BitmapFactory.decodeByteArray(file, 0, file.size, options)
}

private const val HUE_GROUPS = 12
private const val FULL_CIRCLE = 360f

/** Chroma. Below, a pixel is grey to the eye. */
private const val LEAST_CHROMA = 14f

/** Of the picture. Fewer coloured pixels are a detail, not its colour. */
private const val LEAST_COLOURED = 0.06f

/** The hue most of the colour in the picture has, in degrees; `null` when it is as good as grey. */
fun dominantHue(pixels: IntArray): Float? {
    val parts = FloatArray(3)
    val coloured = pixels.asList().mapNotNull { pixel ->
        ColorUtils.colorToM3HCT(pixel, parts)
        val (hue, chroma) = parts
        if (chroma >= LEAST_CHROMA) hue to chroma else null
    }
    if (coloured.size < pixels.size * LEAST_COLOURED) return null
    val groupSize = FULL_CIRCLE / HUE_GROUPS
    val strongest = coloured
        .groupBy { (hue, _) -> (hue / groupSize).toInt() % HUE_GROUPS }
        .maxBy { (_, group) -> group.sumOf { it.second.toDouble() } }
        .value
    val weight = strongest.sumOf { (_, chroma) -> chroma.toDouble() }
    return (strongest.sumOf { (hue, chroma) -> hue.toDouble() * chroma } / weight).toFloat()
}

package io.github.varitras.denoncontrol.background

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import androidx.core.graphics.createBitmap

/** Pixels. Android stretches it, and a gradient has nothing to lose. */
private const val SIDE = 256
private const val TOP = 0xFF35526F.toInt()
private const val BOTTOM = 0xFF141B24.toInt()

/** Stands where music has its cover. The same in light and dark, as pictures are. */
fun drawCalmSurface(): Bitmap {
    val side = SIDE.toFloat()
    val paint = Paint().apply { shader = LinearGradient(0f, 0f, side, side, TOP, BOTTOM, Shader.TileMode.CLAMP) }
    return createBitmap(SIDE, SIDE).also { Canvas(it).drawPaint(paint) }
}

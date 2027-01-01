package io.github.varitras.denoncontrol.ui

import android.graphics.Bitmap
import android.graphics.Color as AndroidColour
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.lifecycle.SavedStateHandle
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingOption
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.music.Pictures
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.receiver.choiceSetting
import io.github.varitras.denoncontrol.receiver.level
import io.github.varitras.denoncontrol.receiver.station
import io.github.varitras.denoncontrol.ui.music.MusicRow
import io.github.varitras.denoncontrol.ui.sound.SoundControls
import io.github.varitras.denoncontrol.ui.sound.SoundTab
import java.io.ByteArrayOutputStream
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private val red = ByteArrayOutputStream().also {
    val square = Bitmap.createBitmap(8, 8, Bitmap.Config.ARGB_8888)
    square.eraseColor(AndroidColour.RED)
    square.compress(Bitmap.CompressFormat.PNG, 100, it)
}.toByteArray()

/** What only the eye can tell. */
@RunWith(RobolectricTestRunner::class)
class RowPicturesTest {
    @get:Rule
    val screen = createComposeRule()

    private fun hasRed() = screen.onRoot().captureToImage().toPixelMap().let { pixels ->
        (0 until pixels.width step 4).any { x ->
            (0 until pixels.height step 4).any { y -> pixels[x, y] == Color.Red }
        }
    }

    @Test
    fun `a row that shows another entry does not keep the cover of the one before`() {
        val arrives = CompletableDeferred<ByteArray?>()
        val pictures = Pictures(Dispatchers.Unconfined) { if (it == "first") red else arrives.await() }
        val state = MutableStateFlow(AppState(VolumeState(minimum = -80f)))
        val model = MusicModel(FakeReceiverLink(), state, pictures, {}, SavedStateHandle())
        var url by mutableStateOf("first")
        screen.setContent {
            Phone(1f, Locale.ENGLISH, isDark = true) {
                MusicRow(station("News").copy(imageUrl = url), isBusy = false, isEnabled = true, model)
            }
        }
        screen.waitForIdle()
        assertTrue("the first cover", hasRed())
        url = "second"
        screen.waitForIdle()
        assertFalse("still to come", hasRed())
        arrives.complete(red)
        screen.waitForIdle()
        assertTrue("its own", hasRed())
    }

    private fun pixels(name: String): IntArray = screen.onNodeWithText(name, useUnmergedTree = true)
        .captureToImage().argb()

    private fun ImageBitmap.argb() = IntArray(width * height).also(::readPixels)

    /** The page greys everything while it waits for the receiver; a row greyed once more can hardly be read. */
    @Test
    fun `no level is greyed by itself while the page is`() {
        val film = Scenes.film.run {
            val channels = sound.channels.map { it.copy(level = level(1f)) }
            copy(sound = sound.copy(bass = level(1f), subwoofers = listOf(level(1f)), channels = channels))
        }
        var isCurrent by mutableStateOf(true)
        screen.setContent {
            Phone(1f, Locale.ENGLISH, isDark = true) {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    SoundControls(SoundTab.Levels, contentOf(film, isCurrent = isCurrent)) {}
                }
            }
        }
        val names = listOf("Bass", "Subwoofer", "Front left")
        val now = names.associateWith(::pixels)
        isCurrent = false
        screen.waitForIdle()
        for (name in names) assertArrayEquals(name, now[name], pixels(name))
    }

    /** For seconds after connecting a value is there, but not whether the receiver takes another. */
    @Test
    fun `a setting that is still locked looks locked`() {
        val compression = { block: BlockReason? ->
            val id = SettingId.DYNAMIC_COMPRESSION
            val setting = choiceSetting(id, SettingOption.Off, SettingOption.Off, SettingOption.High, block = block)
            contentOf(Scenes.film.copy(settings = listOf(setting)))
        }
        var content by mutableStateOf(compression(null))
        screen.setContent {
            Phone(1f, Locale.ENGLISH, isDark = true) {
                Column(Modifier.verticalScroll(rememberScrollState())) { SoundControls(SoundTab.Mode, content) {} }
            }
        }
        val names = listOf("Dynamic compression", "High")
        val free = names.associateWith(::pixels)
        content = compression(BlockReason.NOT_FOR_THIS_SIGNAL)
        screen.waitForIdle()
        val locked = names.associateWith(::pixels)
        content = compression(BlockReason.NOT_READ_YET)
        screen.waitForIdle()
        for (name in names) {
            assertFalse(name, free.getValue(name).contentEquals(locked[name]))
            assertArrayEquals(name, locked[name], pixels(name))
        }
    }
}

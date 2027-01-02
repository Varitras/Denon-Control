package io.github.varitras.denoncontrol.background

import android.content.Context
import android.graphics.Bitmap
import android.media.session.MediaSession
import android.media.session.PlaybackState
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowMediaSession

/** Keeps what the card on the lock screen is told, and who hears of its knob. */
@Implements(MediaSession::class)
class NotingSession : ShadowMediaSession() {
    @Implementation
    fun setCallback(callback: MediaSession.Callback?) {
        told = callback
    }

    @Implementation
    fun setPlaybackState(state: PlaybackState?) {
        states += checkNotNull(state)
    }

    companion object {
        val states = mutableListOf<PlaybackState>()
        var told: MediaSession.Callback? = null
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(shadows = [NotingSession::class])
class ReceiverMediaSessionTest {
    private val asked = mutableListOf<Pair<ULong?, Long>>()
    private val cover = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888)
    private val song = LockScreenCard("Paper Boats", isPlaying = true, buttons = listOf(CardButton.Pause))
    private val progress = TitleProgress(60_000, duration = 180_000, at = 7, isRunning = true, titleNumber = 4u)
    private val session by lazy {
        val context = ApplicationProvider.getApplicationContext<Context>()
        ReceiverMediaSession(context, {}, {}, {}) { title, position -> asked += title to position }
    }

    private val state get() = NotingSession.states.last()
    private val hasKnob get() = state.actions and PlaybackState.ACTION_SEEK_TO != 0L

    @Before
    fun forget() = NotingSession.states.clear()

    @Test
    fun `the bar has a knob only where the title takes jumps`() {
        session.show(song, cover, progress)
        assertTrue(hasKnob)
        session.show(song, cover, progress.copy(titleNumber = null))
        assertFalse(hasKnob)
        session.show(LockScreenCard("Media Player", isPlaying = true, isFilm = true), cover, progress = null)
        assertFalse(hasKnob)
    }

    @Test
    fun `the knob asks for the title shown, and the bar stands at the target`() {
        session.show(song, cover, progress)
        NotingSession.told?.onSeekTo(120_000)
        assertEquals(listOf(4uL to 120_000L), asked)
        session.show(song, cover, progress.copy(position = 120_000, isRunning = false))
        assertEquals(120_000, state.position)
        assertEquals(0f, state.playbackSpeed)
    }

    /** Android leaves the knob where the finger was until it is told a place. */
    @Test
    fun `a jump that fails at once still brings the knob back`() {
        session.show(song, cover, progress)
        session.show(song, cover, progress)
        assertEquals("nothing new", 1, NotingSession.states.size)
        NotingSession.told?.onSeekTo(120_000)
        session.show(song, cover, progress)
        assertEquals(2, NotingSession.states.size)
        assertEquals(60_000, state.position)
        session.show(song, cover, progress)
        assertEquals(2, NotingSession.states.size)
    }
}

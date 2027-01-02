package io.github.varitras.denoncontrol.background

import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Jump
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.VolumeState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class TitleProgressTest {
    private val music = AppState(
        VolumeState(minimum = -80f),
        ConnectionState.Connected,
        view = Scenes.music,
        viewAt = 7,
        told = Scenes.music
    )

    private fun playing(change: PlayingView.() -> PlayingView) =
        TitleProgress.of(music.copy(told = Scenes.music.run { copy(playing = playing?.change()) }))

    @Test
    fun `a title goes on from where it was told, and stands still while paused`() {
        val running = TitleProgress(60_000, duration = 180_000, at = 7, isRunning = true, titleNumber = 1u)
        assertEquals(running, TitleProgress.of(music))
        assertEquals(running.copy(isRunning = false), playing { copy(state = PlayingState.PAUSED) })
    }

    @Test
    fun `there is none for a source that does not tell how long and where`() {
        assertNull(playing { copy(durationMs = null) })
        assertNull(playing { copy(durationMs = 0u) })
        assertNull(playing { copy(positionMs = null) })
        assertNull("nothing plays", playing { copy(title = null, station = null) })
        assertNull(TitleProgress.of(music.copy(told = Scenes.station)))
        assertNull(TitleProgress.of(music.copy(told = Scenes.film)))
    }

    @Test
    fun `only where the receiver takes jumps there is a title to jump in`() {
        assertEquals(1uL, TitleProgress.of(music)?.titleNumber)
        val fixed = checkNotNull(playing { copy(canSeek = false) })
        assertNull(fixed.titleNumber)
    }

    @Test
    fun `a jump shows its target at once, and stays there until the receiver tells it`() {
        val jump = Jump(titleNumber = 1u, positionMs = 120_000)
        val target = TitleProgress(120_000, duration = 180_000, at = 7, isRunning = false, titleNumber = 1u)
        assertEquals(target, TitleProgress.of(music.copy(jump = jump)))
        val other = TitleProgress.of(music.copy(jump = jump.copy(titleNumber = 2u)))
        assertEquals("of another title", TitleProgress.of(music), other)
    }

    @Test
    fun `there is none from an earlier time`() {
        assertNull(TitleProgress.of(music.copy(told = Scenes.music.copy(playing = null))))
        assertNull(TitleProgress.of(music.copy(connection = ConnectionState.Connecting, told = null)))
        assertNotNull(TitleProgress.of(music.copy(connection = ConnectionState.Reading)))
        assertNull(TitleProgress.of(music.copy(told = Scenes.music.run { copy(main = main.copy(power = false)) })))
    }
}

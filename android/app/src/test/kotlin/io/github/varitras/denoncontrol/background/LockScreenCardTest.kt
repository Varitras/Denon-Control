package io.github.varitras.denoncontrol.background

import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.VolumeScale
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.VolumeState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class LockScreenCardTest {
    private val resources = RuntimeEnvironment.getApplication().resources

    private fun state(view: ReceiverView, connection: ConnectionState = ConnectionState.Connected) =
        AppState(VolumeState(minimum = -80f), connection, receiver = "Living room", view = view, viewAt = 7)

    private fun card(
        view: ReceiverView,
        connection: ConnectionState = ConnectionState.Connected,
        isScreenOn: Boolean = true
    ) = LockScreenCard.of(state(view, connection), isScreenOn, resources)

    @Test
    fun `music has its title, its cover and the keys of a player`() {
        val music = Scenes.music.run { copy(playing = playing?.copy(coverUrl = "http://192.0.2.1/lake.png")) }
        val buttons =
            listOf(CardButton.Previous, CardButton.Pause, CardButton.Next, CardButton.Mute, CardButton.End)
        val shown = LockScreenCard(
            "Paper Boats",
            "Nora Vale · Living room",
            "http://192.0.2.1/lake.png",
            isPlaying = true,
            buttons = buttons
        )
        assertEquals(shown, card(music))
    }

    @Test
    fun `paused music can go on`() {
        val paused = card(Scenes.music.run { copy(playing = playing?.copy(state = PlayingState.PAUSED)) })
        assertFalse(paused.isPlaying)
        assertTrue(CardButton.Play in paused.buttons)
        assertFalse(CardButton.Pause in paused.buttons)
    }

    @Test
    fun `a station has nothing to skip and no end`() {
        val station = card(Scenes.station)
        assertEquals("The Evening Programme", station.title)
        assertEquals("Radio North · Living room", station.detail)
        assertEquals(listOf(CardButton.Pause, CardButton.Mute, CardButton.End), station.buttons)
    }

    @Test
    fun `a film shows what arrives and has the keys of the volume`() {
        val film = card(Scenes.film)
        assertEquals("Dolby Atmos · 7.1 → 7.1.4", film.title)
        assertEquals("Media Player · 4K24 HDR10 · Living room", film.detail)
        assertNull(film.coverUrl)
        assertTrue(film.isPlaying)
        assertEquals(listOf(CardButton.Softer, CardButton.Louder, CardButton.Mute, CardButton.End), film.buttons)
    }

    @Test
    fun `with the screen off nothing is named that may have changed unnoticed`() {
        assertEquals("Media Player · 4K24 · Living room", card(Scenes.film, isScreenOn = false).detail)
    }

    @Test
    fun `a source without a picture names none, one without a signal says so`() {
        assertEquals("TV Audio · Living room", card(Scenes.television).detail)
        val off = card(Scenes.playerOff)
        assertEquals("No signal", off.title)
        assertEquals("Media Player · Living room", off.detail)
    }

    @Test
    fun `before the signal is read the source stands in its place`() {
        val unread = Scenes.nothing.copy(main = Scenes.film.main)
        assertEquals("Media Player", card(unread).title)
        assertEquals("Living room", card(unread).detail)
    }

    @Test
    fun `a muted receiver can be heard again`() {
        val muted = card(Scenes.film.run { copy(main = main.copy(muted = true)) })
        assertTrue(CardButton.Unmute in muted.buttons)
        assertFalse(CardButton.Mute in muted.buttons)
    }

    @Test
    fun `in standby there is nothing to press but the end`() {
        val standby = card(Scenes.film.run { copy(main = main.copy(power = false)) })
        assertEquals(LockScreenCard("Standby", "Living room"), standby)
        assertEquals(listOf(CardButton.End), standby.buttons)
    }

    @Test
    fun `without a connection no old value is shown as one of now`() {
        val titles = listOf(
            ConnectionState.Connecting to "Updating…",
            ConnectionState.Reading to "Updating…",
            ConnectionState.NoWifi to "No Wi-Fi"
        )
        for ((connection, title) in titles) {
            assertEquals(LockScreenCard(title, "Living room"), card(Scenes.music, connection))
        }
    }

    @Test
    fun `a receiver out of reach stays so while it is tried again`() {
        for (connection in listOf(ConnectionState.Waiting(until = 0), ConnectionState.Connecting)) {
            val state = state(Scenes.music, connection).copy(isUnreachable = true)
            assertEquals("Receiver not reachable", LockScreenCard.of(state, isScreenOn = true, resources).title)
        }
    }

    private val volume = VolumeState(minimum = -80f, decibels = -34.5f)

    private fun cardAt(volume: VolumeState, view: ReceiverView = Scenes.film) =
        LockScreenCard.of(state(view).copy(volume = volume), isScreenOn = true, resources)

    @Test
    fun `the volume stands before the rest, in the scale of the receiver`() {
        val film = cardAt(volume)
        assertEquals("Volume 45.5", film.volume)
        assertEquals("Volume 45.5 · Media Player · 4K24 HDR10 · Living room", film.line)
        assertEquals("Volume \u221234.5 dB", cardAt(volume.copy(scale = VolumeScale.DECIBELS)).volume)
        assertEquals("Muted", cardAt(volume.copy(isMuted = true)).volume)
    }

    @Test
    fun `no volume is named that is not one of now`() {
        assertNull(cardAt(volume, Scenes.film.run { copy(main = main.copy(power = false)) }).volume)
        val lost = state(Scenes.film, ConnectionState.Connecting).copy(volume = volume)
        val card = LockScreenCard.of(lost, isScreenOn = true, resources)
        assertNull(card.volume)
        assertEquals("Living room", card.line)
    }
}

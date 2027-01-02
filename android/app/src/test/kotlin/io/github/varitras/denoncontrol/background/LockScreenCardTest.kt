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

    private fun state(view: ReceiverView, connection: ConnectionState = ConnectionState.Connected) = AppState(
        VolumeState(minimum = -80f),
        connection,
        receiver = "Living room",
        view = view,
        viewAt = 7,
        told = view.takeIf { connection.isUp }
    )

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
            "Nora Vale",
            "Living room",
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
        assertEquals("The Evening Programme", station.headline)
        assertEquals("Radio North · Living room", station.line)
        assertEquals(listOf(CardButton.Pause, CardButton.Mute, CardButton.End), station.buttons)
    }

    @Test
    fun `a film shows source and volume above what arrives, and has the keys of the volume`() {
        val film = cardAt(volume)
        assertEquals("Media Player · 45.5", film.headline)
        assertEquals("Dolby Atmos · 7.1 → 7.1.4 · 4K24 HDR10", film.line)
        assertNull(film.coverUrl)
        assertTrue(film.isPlaying)
        assertEquals(listOf(CardButton.End, CardButton.Softer, CardButton.Louder, CardButton.Mute), film.buttons)
    }

    @Test
    fun `in a closed notification the keys of the volume come before the end`() {
        val film = listOf(CardButton.Softer, CardButton.Louder, CardButton.Mute, CardButton.End)
        assertEquals(film, inNotificationOrder(card(Scenes.film).buttons))
        val music = card(Scenes.music).buttons
        assertEquals(music, inNotificationOrder(music))
    }

    @Test
    fun `a film whose volume is unknown shows the source alone`() {
        assertEquals("Media Player", card(Scenes.film).headline)
        assertEquals("Media Player · Muted", cardAt(volume.copy(isMuted = true)).headline)
        assertEquals("Media Player · \u221234.5 dB", cardAt(volume.copy(scale = VolumeScale.DECIBELS)).headline)
    }

    @Test
    fun `without a source the receiver is named, and only once`() {
        val unnamed = cardAt(volume, Scenes.nothing)
        assertEquals("Living room · 45.5", unnamed.headline)
        assertEquals("", unnamed.line)
        assertEquals("", unnamed.about)
    }

    @Test
    fun `the controls name the source, what arrives and the receiver but no volume`() {
        val film = cardAt(volume)
        assertEquals("Media Player", film.title)
        assertEquals("Dolby Atmos · 7.1 → 7.1.4 · 4K24 HDR10 · Living room", film.about)
        assertEquals("Nora Vale · Living room", cardAt(volume, Scenes.music).about)
    }

    @Test
    fun `with the screen off nothing is named that may have changed unnoticed`() {
        assertEquals("Dolby Atmos · 7.1 → 7.1.4 · 4K24", card(Scenes.film, isScreenOn = false).line)
    }

    @Test
    fun `a source without a picture names none, one without a signal says so`() {
        val television = card(Scenes.television)
        assertEquals("TV Audio", television.headline)
        assertFalse("4K" in television.line)
        val off = card(Scenes.playerOff)
        assertEquals("Media Player", off.headline)
        assertEquals("No signal", off.line)
    }

    @Test
    fun `before the signal is read the receiver stands in its place`() {
        val unread = Scenes.nothing.copy(main = Scenes.film.main)
        assertEquals("Media Player", card(unread).headline)
        assertEquals("Living room", card(unread).line)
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
        assertEquals(LockScreenCard("Standby", receiver = "Living room"), standby)
        assertEquals(listOf(CardButton.End), standby.buttons)
    }

    @Test
    fun `without a connection no old value is shown as one of now`() {
        val titles = listOf(
            ConnectionState.Connecting to "Updating…",
            ConnectionState.NoWifi to "No Wi-Fi"
        )
        for ((connection, title) in titles) {
            assertEquals(LockScreenCard(title, receiver = "Living room"), card(Scenes.music, connection))
        }
    }

    private fun cardWhileRead(told: ReceiverView, volume: VolumeState = this.volume) = LockScreenCard.of(
        state(Scenes.music, ConnectionState.Reading).copy(told = told, volume = volume),
        isScreenOn = true,
        resources
    )

    @Test
    fun `while the receiver is read nothing old stands beside what it has told`() {
        val unread = Scenes.nothing.run { copy(main = main.copy(power = null, volume = null)) }
        assertEquals(LockScreenCard("Updating…", receiver = "Living room"), cardWhileRead(unread))
        val on = unread.copy(main = unread.main.copy(power = true, volume = -34.5f))
        assertEquals("Updating…", cardWhileRead(on).title)
        val withSource = on.copy(main = on.main.copy(source = Scenes.film.main.source))
        assertEquals("Media Player · 45.5", cardWhileRead(withSource).headline)
        assertEquals("Living room", cardWhileRead(withSource).line)
        val withSound = withSource.copy(signal = Scenes.film.signal)
        assertEquals("Dolby Atmos · 7.1 → 7.1.4 · 4K24 HDR10", cardWhileRead(withSound).line)
    }

    @Test
    fun `a receiver that is off is told at once`() {
        val off = Scenes.nothing.run { copy(main = main.copy(power = false)) }
        assertEquals(LockScreenCard("Standby", receiver = "Living room"), cardWhileRead(off))
    }

    @Test
    fun `an old volume is not named before it is told again, and none without its scale`() {
        val withoutVolume = Scenes.film.run { copy(main = main.copy(volume = null)) }
        assertNull(cardWhileRead(withoutVolume).volume)
        assertNull(cardWhileRead(Scenes.film, volume.copy(scale = null)).volume)
        assertEquals("45.5", cardWhileRead(Scenes.film).volume)
    }

    @Test
    fun `the buttons do not change from the volume to the player under the finger`() {
        val untitled = Scenes.music.copy(playing = null)
        assertEquals(listOf(CardButton.Mute, CardButton.End), cardWhileRead(untitled).buttons)
        assertTrue(CardButton.Pause in cardWhileRead(Scenes.music).buttons)
        val withoutPlayer = listOf(CardButton.End, CardButton.Softer, CardButton.Louder, CardButton.Mute)
        assertEquals(withoutPlayer, card(untitled).buttons)
        assertEquals(withoutPlayer, cardWhileRead(Scenes.film).buttons)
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
    fun `the volume of music stands before the rest, in the scale of the receiver`() {
        val music = cardAt(volume, Scenes.music)
        assertEquals("Paper Boats", music.headline)
        assertEquals("Volume 45.5 · Nora Vale · Living room", music.line)
        val decibels = cardAt(volume.copy(scale = VolumeScale.DECIBELS), Scenes.music)
        assertEquals("Volume \u221234.5 dB", decibels.volume)
        assertEquals("Muted", cardAt(volume.copy(isMuted = true), Scenes.music).volume)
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

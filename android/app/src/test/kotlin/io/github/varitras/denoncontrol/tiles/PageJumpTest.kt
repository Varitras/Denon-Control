package io.github.varitras.denoncontrol.tiles

import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.receiver.isSoundOnlyInTests
import io.github.varitras.denoncontrol.receiver.source
import org.junit.Assert.assertEquals
import org.junit.Test

class PageJumpTest {
    private var now = 100_000L
    private val jump = PageJump(::isSoundOnlyInTests) { now }
    private val film = source("MPLAY", SourceKind.PLAYER)
    private val turntable = source("PHONO", SourceKind.TURNTABLE)

    private val onCinema = JumpConditions(
        page = PageId.Cinema,
        shown = PageId.entries,
        isWanted = true,
        isArranging = false,
        isChoosing = false
    )
    private val onMusic = onCinema.copy(page = PageId.Music)

    @Test
    fun `sound only leads to the music page, a picture to the cinema page`() {
        assertEquals(null, jump.follow(film, onCinema))
        assertEquals(PageId.Music, jump.follow(turntable, onCinema))
        assertEquals(PageId.Cinema, jump.follow(film, onMusic))
        assertEquals(PageId.Music, jump.follow(source("NET", SourceKind.STREAMING), onCinema))
    }

    @Test
    fun `the first source after opening or connecting is no change`() {
        assertEquals(null, jump.follow(turntable, onCinema))
        assertEquals(null, jump.follow(null, onCinema))
        assertEquals(null, jump.follow(film, onMusic))
    }

    @Test
    fun `a change that finds the page in use is not made up for later`() {
        for (busy in listOf(
            onCinema.copy(page = PageId.Engineering),
            onCinema.copy(isArranging = true),
            onCinema.copy(isChoosing = true),
            onCinema.copy(isWanted = false),
            onCinema.copy(shown = listOf(PageId.Cinema, PageId.Engineering))
        )) {
            jump.follow(film, busy)
            assertEquals("$busy", null, jump.follow(turntable, busy))
            assertEquals("$busy", null, jump.follow(turntable, onCinema))
        }
    }

    @Test
    fun `for ten seconds the user's own turning counts more`() {
        jump.follow(film, onCinema)
        jump.turned()
        now += PageJump.AFTER_TURNING - 1
        assertEquals(null, jump.follow(turntable, onCinema))
        now += 1
        assertEquals(PageId.Cinema, jump.follow(film, onMusic))
    }

    @Test
    fun `nothing happens when the page is there already`() {
        jump.follow(film, onMusic)
        assertEquals(null, jump.follow(turntable, onMusic))
    }
}

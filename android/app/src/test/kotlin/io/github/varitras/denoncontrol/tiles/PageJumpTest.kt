package io.github.varitras.denoncontrol.tiles

import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.receiver.isSoundOnlyInTests
import io.github.varitras.denoncontrol.receiver.source
import io.github.varitras.denoncontrol.settings.OpeningPage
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
    fun `the first source of a receiver is no change`() {
        assertEquals(null, jump.follow(turntable, onCinema))
        jump.receiverChanged()
        assertEquals(null, jump.follow(film, onMusic))
    }

    @Test
    fun `a source chosen while the app was away is a change`() {
        jump.follow(film, onCinema)
        assertEquals(null, jump.follow(null, onCinema))
        assertEquals(null, jump.follow(film, onCinema))
        assertEquals(null, jump.follow(null, onCinema))
        assertEquals(PageId.Music, jump.follow(turntable, onCinema))
    }

    private fun open(opening: OpeningPage, last: PageId, known: SourceView?, shown: List<PageId> = PageId.entries) =
        jump.open(opening, last, known, shown)

    @Test
    fun `the page to open with suits the source told last`() {
        assertEquals(PageId.Music, open(OpeningPage.Source, PageId.Cinema, turntable))
        assertEquals(PageId.Cinema, open(OpeningPage.Source, PageId.Signal, film))
        assertEquals("nothing is known", PageId.Signal, open(OpeningPage.Source, PageId.Signal, null))
    }

    @Test
    fun `the page to open with can be a fixed one`() {
        for ((opening, page) in listOf(
            OpeningPage.Last to PageId.Signal,
            OpeningPage.Cinema to PageId.Cinema,
            OpeningPage.Music to PageId.Music
        )) {
            assertEquals(page, open(opening, PageId.Signal, turntable))
            assertEquals("the first source is no change", null, jump.follow(film, onMusic.copy(page = page)))
            jump.receiverChanged()
        }
    }

    @Test
    fun `a hidden page to open with gives way to the first`() {
        val withoutMusic = listOf(PageId.Cinema, PageId.Signal)
        for (opening in listOf(OpeningPage.Source, OpeningPage.Music, OpeningPage.Last)) {
            assertEquals("$opening", PageId.Cinema, open(opening, PageId.Music, turntable, withoutMusic))
        }
        val onSignal = onCinema.copy(page = PageId.Signal, shown = listOf(PageId.Music, PageId.Signal))
        open(OpeningPage.Source, PageId.Signal, null, onSignal.shown)
        assertEquals(PageId.Music, jump.follow(film, onSignal))
    }

    @Test
    fun `after opening the first source told turns the page once, also when it does not follow the source`() {
        val staying = onCinema.copy(isWanted = false)
        open(OpeningPage.Source, PageId.Cinema, film)
        assertEquals(null, jump.follow(null, staying))
        assertEquals(PageId.Music, jump.follow(turntable, staying))
        assertEquals(null, jump.follow(film, staying.copy(page = PageId.Music)))
    }

    @Test
    fun `whatever the user did since opening keeps the page`() {
        val deeds = listOf(PageJump::turned, PageJump::used, PageJump::receiverChanged)
        for (deed in deeds) {
            open(OpeningPage.Source, PageId.Cinema, film)
            deed(jump)
            now += PageJump.AFTER_TURNING + 1_000
            assertEquals("$deed", null, jump.follow(turntable, onCinema))
            jump.receiverChanged()
        }
    }

    @Test
    fun `a change that finds the page in use is not made up for later`() {
        for (busy in listOf(
            onCinema.copy(page = PageId.Signal),
            onCinema.copy(isArranging = true),
            onCinema.copy(isChoosing = true),
            onCinema.copy(isWanted = false),
            onCinema.copy(shown = listOf(PageId.Cinema, PageId.Signal))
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

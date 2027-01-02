package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.RefusalReason
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private const val TARGET = 120_000L

/** Longer than a report of the jump may take. */
private const val LONG = 10_000L

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class SeekControlTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val dispatcher = StandardTestDispatcher()
    private val link = FakeReceiverLink("Living room")
    private val answers = mutableListOf<CompletableDeferred<CommandOutcome>>()
    private lateinit var bench: ConnectionBench

    private val jump get() = bench.state.jump
    private val asked = Jump(titleNumber = 1u, TARGET)

    /** The title stands at a minute of three. */
    @Before
    fun playMusic() {
        Dispatchers.setMain(dispatcher)
        bench = ConnectionBench(link, folder.root, dispatcher)
        bench.enter()
        link.goOnline(Scenes.music)
        bench.settle()
        link.calls.clear()
        link.seekAnswers = answers
    }

    @After
    fun resetMain() = Dispatchers.resetMain()

    private fun seek(positionMs: Long = TARGET) {
        bench.model.seek(titleNumber = 1u, positionMs)
        bench.settle()
    }

    private fun answer(outcome: CommandOutcome, index: Int = answers.lastIndex) {
        answers[index].complete(outcome)
        bench.settle()
    }

    private fun tell(change: PlayingView.() -> PlayingView) {
        link.goOnline(Scenes.music.run { copy(playing = playing?.change()) })
        bench.settle()
    }

    @Test
    fun `a jump is sent once, in the whole seconds the receiver takes`() {
        seek(TARGET + 700)
        assertEquals(listOf("seek in 1 to $TARGET"), link.calls)
        assertEquals(asked, jump)
    }

    @Test
    fun `the target stays until the receiver tells it, whether that or the answer comes first`() {
        for (isAnswerFirst in listOf(true, false)) {
            seek()
            bench.pass(900)
            tell { copy(positionMs = 61_000u, shuffle = isAnswerFirst) }
            assertEquals("told before the jump", asked, jump)
            if (isAnswerFirst) answer(CommandOutcome.Confirmed)
            assertEquals(asked, jump)
            tell { copy(positionMs = TARGET.toULong() + 300u) }
            assertNull("the receiver counts from there", jump)
            if (!isAnswerFirst) answer(CommandOutcome.Confirmed)
            assertNull(jump)
            assertNull(bench.state.notice)
            bench.pass(LONG)
        }
    }

    @Test
    fun `a place that was told long ago does not pass for the target`() {
        bench.pass(LONG)
        seek(60_000)
        bench.model.setAccess(LocalNetworkAccess.Allowed)
        bench.settle()
        assertEquals(60_000L, jump?.positionMs)
    }

    @Test
    fun `a jump that fails ends at once and says why`() {
        val failures = listOf(
            CommandOutcome.Refused(RefusalReason.NotSupported),
            CommandOutcome.Refused(RefusalReason.ReportedByReceiver("701")),
            CommandOutcome.NotConfirmed
        )
        for (failure in failures) {
            seek()
            answer(failure)
            assertNull(jump)
            assertEquals(Notice.Command(failure), bench.state.notice)
        }
    }

    @Test
    fun `a jump in a title that has ended needs no words`() {
        seek()
        tell { copy(titleNumber = 2u, positionMs = 0u) }
        assertNull("another title plays", jump)
        answer(CommandOutcome.Superseded)
        assertNull(bench.state.notice)
        seek()
        answer(CommandOutcome.Superseded)
        assertNull(jump)
        assertNull(bench.state.notice)
    }

    @Test
    fun `only the newest of two jumps counts`() {
        seek()
        seek(30_000)
        answer(CommandOutcome.Confirmed, index = 0)
        tell { copy(positionMs = TARGET.toULong()) }
        bench.pass(LONG)
        assertEquals(30_000L, jump?.positionMs)
        answer(CommandOutcome.NotConfirmed)
        assertNull(jump)
    }

    @Test
    fun `a target the receiver never tells does not stay for ever`() {
        seek()
        bench.pass(LONG)
        assertEquals("not answered yet", asked, jump)
        answer(CommandOutcome.Confirmed)
        assertEquals(asked, jump)
        bench.pass(LONG)
        assertNull(jump)
    }

    @Test
    fun `a jump ends with the connection`() {
        seek()
        assertEquals(asked, jump)
        link.report(Scenes.music.copy(connection = Connection.Waiting(5_000u)))
        bench.settle()
        assertNull(jump)
    }
}

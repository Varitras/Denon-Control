package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.QueueEdit
import io.github.varitras.denoncontrol.core.RefusalReason
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class QueueControlTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val dispatcher = StandardTestDispatcher()
    private val link = FakeReceiverLink("Living room")
    private val answers = mutableListOf<CompletableDeferred<CommandOutcome>>()
    private lateinit var bench: ConnectionBench

    private val work get() = bench.state.queue.work
    private val message get() = bench.state.queue.message
    private val move = QueueEdit.Move(4, 1)
    private val changed = CommandOutcome.Refused(RefusalReason.ListChanged)

    @Before
    fun playMusic() {
        Dispatchers.setMain(dispatcher)
        bench = ConnectionBench(link, folder.root, dispatcher)
        bench.enter()
        link.goOnline(Scenes.music)
        bench.settle()
        link.calls.clear()
        link.queueAnswers = answers
        bench.model.showQueue(true)
    }

    @After
    fun resetMain() = Dispatchers.resetMain()

    private fun edit(edit: QueueEdit, revision: ULong = 1u) {
        bench.model.editQueue(revision, edit)
        bench.settle()
    }

    private fun answer(outcome: CommandOutcome) {
        answers.last().complete(outcome)
        bench.settle()
    }

    private fun tell(change: PlayingView.() -> PlayingView) {
        link.goOnline(Scenes.music.run { copy(playing = playing?.change()) })
        bench.settle()
    }

    @Test
    fun `after a move the next edit waits for the new queue, not only for the answer`() {
        edit(move)
        assertEquals(QueueWork(move, 1u), work)
        edit(QueueEdit.Remove(2))
        assertEquals(listOf("$move on 1"), link.calls)
        answer(CommandOutcome.Confirmed)
        assertNotNull(work)
        tell { copy(queueComplete = true) }
        assertNotNull("the same queue, only longer", work)
        tell { copy(queueRevision = 2u) }
        assertNull(work)
        edit(QueueEdit.Remove(2), revision = 2u)
        assertEquals(2, link.calls.size)
    }

    @Test
    fun `a new queue that could not be read ends the wait as well`() {
        for (edit in listOf(QueueEdit.Remove(1), QueueEdit.PlayNext(5), QueueEdit.MoveToEnd(1), QueueEdit.Clear)) {
            tell { copy(queueRevision = 1u) }
            edit(edit)
            answer(CommandOutcome.Confirmed)
            assertNotNull("$edit", work)
            tell { copy(queueRevision = 2u, queueStale = true) }
            assertNull("$edit", work)
        }
    }

    @Test
    fun `a new queue that comes before the answer does not end the work`() {
        edit(move)
        tell { copy(queueRevision = 2u) }
        assertNotNull(work)
        answer(CommandOutcome.Confirmed)
        assertNull(work)
    }

    @Test
    fun `playing and saving end with the answer`() {
        for (edit in listOf(QueueEdit.Play(3), QueueEdit.Save("Evening"))) {
            edit(edit)
            assertNotNull(work)
            answer(CommandOutcome.Confirmed)
            assertNull("$edit", work)
        }
    }

    @Test
    fun `an entry that is there already needs no new queue`() {
        edit(QueueEdit.PlayNext(3))
        answer(CommandOutcome.AlreadySet)
        assertNull(work)
        assertNull(message)
    }

    @Test
    fun `a refusal ends the work and is told where the queue is shown`() {
        edit(move)
        answer(changed)
        assertNull(work)
        assertEquals(Notice.Command(changed), message)
        assertNull("not a second time on the page", bench.state.notice)
        edit(move)
        assertNull("gone with the next edit", message)
    }

    @Test
    fun `what becomes of an edit after the queue was closed is told on the page`() {
        edit(move)
        bench.model.showQueue(false)
        answer(changed)
        assertEquals(Notice.Command(changed), bench.state.notice)
        assertNull(message)
    }

    @Test
    fun `a message goes when the queue is closed`() {
        edit(move)
        answer(changed)
        bench.model.showQueue(false)
        assertNull(message)
    }

    @Test
    fun `a saved playlist is told by its name`() {
        edit(QueueEdit.Save("Evening"))
        answer(CommandOutcome.Confirmed)
        assertEquals(Notice.PlaylistSaved("Evening"), message)
        assertEquals(1, bench.state.queue.savedPlaylists)
        edit(QueueEdit.Save("Morning"))
        answer(changed)
        assertEquals(1, bench.state.queue.savedPlaylists)
    }

    @Test
    fun `the end of the connection or another source ends the wait`() {
        edit(move)
        answer(CommandOutcome.Confirmed)
        link.report(Scenes.music.copy(connection = Connection.Connecting))
        bench.settle()
        assertNull(work)
        tell { this }
        edit(move)
        link.goOnline(Scenes.film)
        bench.settle()
        assertNull(work)
    }

    @Test
    fun `a late answer does not end the work that came after`() {
        edit(move)
        link.goOnline(Scenes.film)
        bench.settle()
        tell { this }
        val next = QueueEdit.Remove(2)
        edit(next)
        answers.first().complete(CommandOutcome.Confirmed)
        bench.settle()
        assertEquals(next, work?.edit)
    }
}

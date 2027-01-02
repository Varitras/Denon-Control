package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.QueueEdit
import io.github.varitras.denoncontrol.core.SessionInterface
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** An edit under way, made on the queue with this [revision]. */
data class QueueWork(val edit: QueueEdit, val revision: ULong)

data class QueueState(
    /** While there is one, no other can be given: the places in the queue may be about to change. */
    val work: QueueWork? = null,
    /** What became of the last edit, where the queue is on the screen. */
    val message: Notice? = null,
    /** How many playlists were saved since the app started. */
    val savedPlaylists: Int = 0
)

/**
 * Changes the queue, one edit at a time. Call it on the main thread. [changed] is called after every
 * change of [state]; [tell] takes what there is to say while the queue is not on the screen.
 */
class QueueControl(
    private val link: SessionInterface,
    private val scope: CoroutineScope,
    private val changed: () -> Unit,
    private val tell: (Notice) -> Unit
) {
    var state = QueueState()
        private set

    private var isShown = false

    /** Of the queue told last; `null` while none is. */
    private var revision: ULong? = null

    /** The edit under way has succeeded, and only the new queue is missing. */
    private var isDone = false

    fun edit(on: ULong, edit: QueueEdit) {
        if (state.work != null) return
        val work = QueueWork(edit, on)
        isDone = false
        change(state.copy(work = work, message = null))
        scope.launch { answered(work, link.editQueue(on, edit)) }
    }

    private fun answered(work: QueueWork, outcome: CommandOutcome) {
        val isTaken = outcome == CommandOutcome.Confirmed
        if (isTaken && work.edit is QueueEdit.Save) {
            change(state.copy(savedPlaylists = state.savedPlaylists + 1))
            say(Notice.PlaylistSaved(work.edit.name))
        }
        // The connection ended, or another input was chosen, before the answer came.
        if (state.work !== work) return
        isDone = true
        if (!isTaken || !work.edit.changesQueue || revision != work.revision) change(state.copy(work = null))
        val isFailure = !isTaken && outcome != CommandOutcome.AlreadySet
        if (isFailure) say(Notice.Command(outcome))
    }

    private fun say(notice: Notice) = if (isShown) change(state.copy(message = notice)) else tell(notice)

    /** [playing] is what this connection has told, `null` while there is none or another input plays. */
    fun follow(playing: PlayingView?) {
        revision = playing?.queueRevision
        val work = state.work ?: return
        val isOver = playing == null || (isDone && revision != work.revision)
        if (isOver) change(state.copy(work = null))
    }

    /** What was said goes with the page. */
    fun show(isVisible: Boolean) {
        isShown = isVisible
        if (!isVisible && state.message != null) change(state.copy(message = null))
    }

    private fun change(new: QueueState) {
        state = new
        changed()
    }
}

/** The places in the queue are others afterwards. */
private val QueueEdit.changesQueue: Boolean
    get() = when (this) {
        is QueueEdit.Remove, is QueueEdit.PlayNext, is QueueEdit.MoveToEnd, is QueueEdit.Move, QueueEdit.Clear -> true
        is QueueEdit.Play, is QueueEdit.Save -> false
    }

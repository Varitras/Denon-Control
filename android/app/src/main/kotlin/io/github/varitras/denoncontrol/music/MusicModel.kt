package io.github.varitras.denoncontrol.music

import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.varitras.denoncontrol.core.MusicException
import io.github.varitras.denoncontrol.core.MusicItem
import io.github.varitras.denoncontrol.core.MusicKey
import io.github.varitras.denoncontrol.core.MusicKind
import io.github.varitras.denoncontrol.core.MusicPage
import io.github.varitras.denoncontrol.core.MusicSearchKind
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.core.MusicService
import io.github.varitras.denoncontrol.core.MusicStep
import io.github.varitras.denoncontrol.core.PlayHow
import io.github.varitras.denoncontrol.core.SessionInterface
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Notice
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

private const val TAB = "music tab"
private const val RECENT = "recent music"

/**
 * The way through the music of HEOS: which lists the user went into, what was read of them, and what
 * was asked for. Call it on the main thread. [saved] outlives this model.
 */
class MusicModel(
    private val link: SessionInterface,
    private val connection: StateFlow<AppState>,
    val pictures: Pictures,
    private val tell: (Notice) -> Unit,
    private val saved: SavedStateHandle
) : ViewModel() {
    private val current = MutableStateFlow(
        MusicState(
            tab = saved.get<String>(TAB)?.let(MusicTab::valueOf) ?: MusicTab.Favourites,
            recent = saved.get<String>(RECENT)?.let(MusicSection::valueOf) ?: MusicSection.RECENT_STATIONS
        )
    )
    val state: StateFlow<MusicState> = current.asStateFlow()

    private var lastId = 0
    private var receiver: String? = null
    private var work: Job? = null
    private var savedPlaylists = connection.value.queue.savedPlaylists

    /** By the number of their list. */
    private val reads = mutableMapOf<Int, Job>()

    init {
        viewModelScope.launch { connection.collect(::follow) }
    }

    /** Shows the list that was open last. */
    fun open() {
        if (current.value.isOpen) return
        current.update { it.copy(isOpen = true) }
        if (current.value.levels.isEmpty()) showTab() else readWhatIsDue()
    }

    /** The lists stay for the next time. */
    fun close() {
        endReads()
        current.update { it.copy(isOpen = false) }
        // Whatever plays in the meantime belongs to them.
        markOld(MusicSection.RECENT_STATIONS, MusicSection.RECENT_TRACKS)
    }

    fun show(tab: MusicTab) {
        saved[TAB] = tab.name
        current.update { it.copy(tab = tab) }
        showTab()
    }

    fun showRecent(section: MusicSection) {
        saved[RECENT] = section.name
        current.update { it.copy(recent = section) }
        showTab()
    }

    private fun showTab() {
        endReads()
        val place = with(current.value) {
            when (tab) {
                MusicTab.Favourites -> MusicPlace.Account(MusicSection.FAVOURITES)
                MusicTab.Recent -> MusicPlace.Account(recent)
                MusicTab.Playlists -> MusicPlace.Account(MusicSection.PLAYLISTS)
                MusicTab.Services -> MusicPlace.Services
            }
        }
        current.update { it.copy(levels = emptyList()) }
        goInto(place)
    }

    /** Opens an entry of the list shown. */
    fun open(item: MusicItem) {
        val step = item.opens ?: return
        val level = current.value.level ?: return
        // The second of two quick taps comes when another list is shown already.
        if (level.items.none { it === item }) return
        val path = when (val place = level.place) {
            is MusicPlace.Account, MusicPlace.Services -> emptyList()
            is MusicPlace.Folder -> place.path
            is MusicPlace.Hits -> place.path
        }
        val kinds = if (step is MusicStep.Folder) level.searchKinds else emptyList()
        goInto(MusicPlace.Folder(path + step), kinds)
    }

    /** Looks for [text] in the service shown. */
    fun search(kind: MusicSearchKind, text: String) {
        val service = current.value.level?.service ?: return
        if (text.isBlank()) return
        goInto(MusicPlace.Hits(service, kind, text.trim()))
    }

    private fun goInto(place: MusicPlace, searchKinds: List<MusicSearchKind> = emptyList()) {
        val level = MusicLevel(++lastId, place, searchKinds = searchKinds)
        current.update { it.copy(levels = it.levels + level) }
        read(level, start = 0u)
    }

    /** Up to the list above; `false` when there is none. */
    fun back(): Boolean {
        val depth = current.value.levels.size
        if (depth < 2) return false
        backTo(depth - 1)
        return true
    }

    /** Up to the list of the tab. */
    fun toTop() = backTo(depth = 1)

    private fun backTo(depth: Int) {
        val levels = current.value.levels
        levels.drop(depth).forEach { reads.remove(it.id)?.cancel() }
        current.update { it.copy(levels = levels.take(depth)) }
        readWhatIsDue()
    }

    fun refresh() {
        current.value.level?.let { read(it, start = 0u) }
    }

    /** Reads on where the known part of the list ends; after a failure only [retry] does. */
    fun readOn() {
        val level = current.value.level ?: return
        val next = level.next ?: return
        if (!level.isReading && level.failure == null) read(level, next)
    }

    fun retry() {
        val level = current.value.level ?: return
        level.failure?.let { read(level, it.start) }
    }

    private fun follow(app: AppState) {
        followReceiver(app.receiver)
        followPlaylists(app.queue.savedPlaylists)
        val isReachable = app.connection == ConnectionState.Connected && app.view?.main?.power != false
        if (isReachable == current.value.isReachable) return
        current.update { it.copy(isReachable = isReachable) }
        if (isReachable) readWhatIsDue() else endReads()
    }

    /** Lists, questions and tasks belong to one receiver. */
    private fun followReceiver(name: String?) {
        // There is none for a moment when the app starts, and after the last one was removed.
        if (name == null || name == receiver) return
        val isAnother = receiver != null
        receiver = name
        if (!isAnother) return
        endReads()
        work?.cancel()
        current.update { it.copy(levels = emptyList(), question = null, task = null) }
        if (current.value.isOpen) showTab()
    }

    private fun followPlaylists(saved: Int) {
        if (saved == savedPlaylists) return
        savedPlaylists = saved
        markOld(MusicSection.PLAYLISTS)
        readWhatIsDue()
    }

    private fun readWhatIsDue() {
        if (!current.value.isOpen) return
        val shown = listOfNotNull(current.value.levels.firstOrNull(), current.value.level).distinct()
        shown.filter { (!it.isRead || it.isOld) && !it.isReading }.forEach { read(it, start = 0u) }
    }

    private fun markOld(vararg sections: MusicSection) = current.update { state ->
        val places = sections.map(MusicPlace::Account)
        state.copy(levels = state.levels.map { if (it.place in places) it.copy(isOld = true) else it })
    }

    /** What was on its way would come too late; what is there stays. */
    private fun endReads() {
        reads.values.forEach(Job::cancel)
        reads.clear()
        current.update { state -> state.copy(levels = state.levels.map { it.copy(readingFrom = null) }) }
    }

    private fun read(level: MusicLevel, start: UInt) {
        if (!current.value.isReachable) return
        if (start == 0u) pictures.forgetFailures()
        reads[level.id]?.cancel()
        change(level) { copy(readingFrom = start, failure = null) }
        reads[level.id] = viewModelScope.launch {
            var from = start
            val problem = problemOf {
                // A page can hold only what is of no use, with more after it.
                while (true) {
                    val page = pageAt(level.place, from)
                    change(level) { with(page, isFirst = from == 0u) }
                    from = page.next.takeIf { page.items.isEmpty() } ?: break
                }
            }
            change(level) { copy(readingFrom = null, failure = problem?.let { FailedRead(it, from) }) }
            if (problem == null && start == 0u) readSearchKinds(level.place)
        }
    }

    private fun MusicLevel.with(page: MusicPage, isFirst: Boolean) = copy(
        items = if (isFirst) page.items else items + page.items,
        next = page.next,
        total = page.total.toInt(),
        isRead = true,
        isOld = isOld && !isFirst
    )

    private suspend fun pageAt(place: MusicPlace, start: UInt): MusicPage = when (place) {
        is MusicPlace.Account -> link.musicSection(place.section)
        MusicPlace.Services -> servicesAsPage(link.musicSources())
        is MusicPlace.Folder -> link.browseMusic(place.path, start)
        is MusicPlace.Hits -> link.searchMusic(place.path.last().sourceId, place.kind.id, place.text, start)
    }

    /** Beside the reads of the list, which scrolling may begin anew. */
    private fun readSearchKinds(place: MusicPlace) {
        val service = (place as? MusicPlace.Folder)?.path ?: return
        if (service.last() is MusicStep.Folder) return
        viewModelScope.launch {
            var kinds = emptyList<MusicSearchKind>()
            // Without them the service has no search, and its list is there all the same.
            problemOf { kinds = link.musicSearchKinds(service.last().sourceId) }
            current.update { state ->
                state.copy(
                    levels = state.levels.map {
                        if (it.service ==
                            service
                        ) {
                            it.copy(searchKinds = kinds)
                        } else {
                            it
                        }
                    }
                )
            }
        }
    }

    /** Nothing happens to a list the user has left. */
    private fun change(level: MusicLevel, edit: MusicLevel.() -> MusicLevel) = current.update { state ->
        state.copy(levels = state.levels.map { if (it.id == level.id) it.edit() else it })
    }

    fun play(item: MusicItem, how: PlayHow = PlayHow.NOW) = start(MusicTask.Play(item, how))

    fun askToRemove(item: MusicItem) = current.update { it.copy(question = MusicQuestion.Remove(item)) }

    /** Makes the station that plays a favourite. */
    fun saveStation() = start(MusicTask.SaveStation)

    fun answer(isYes: Boolean) {
        val question = current.value.question ?: return
        current.update { it.copy(question = null) }
        if (!isYes) return
        when (question) {
            is MusicQuestion.ChooseSource -> start(question.wanted, mayChooseSource = true)
            is MusicQuestion.Remove -> start(MusicTask.Remove(question.item))
        }
    }

    private fun start(task: MusicTask, mayChooseSource: Boolean = false) {
        if (current.value.task != null) return
        current.update { it.copy(task = task) }
        work = viewModelScope.launch {
            val problem = problemOf {
                when (task) {
                    is MusicTask.Play -> link.playMusic(task.item, task.how, mayChooseSource)
                    is MusicTask.Remove -> link.removeFavourite(task.item)
                    MusicTask.SaveStation -> link.saveStation()
                }
            }
            current.update { it.copy(task = null) }
            if (problem == null) done(task) else failed(task, problem)
        }
    }

    private fun done(task: MusicTask) = when (task) {
        is MusicTask.Play -> tell(Notice.MusicStarted(task.item.title, task.how))

        is MusicTask.Remove -> favouritesChanged()

        MusicTask.SaveStation -> {
            tell(Notice.StationSaved)
            favouritesChanged()
        }
    }

    private fun failed(task: MusicTask, problem: MusicException) {
        if (problem is MusicException.OtherSource && task is MusicTask.Play) {
            return current.update { it.copy(question = MusicQuestion.ChooseSource(task)) }
        }
        tell(Notice.Music(problem))
        if (problem is MusicException.Changed) favouritesChanged()
    }

    private fun favouritesChanged() {
        markOld(MusicSection.FAVOURITES)
        val list = current.value.levels.firstOrNull()?.takeIf { current.value.isOpen } ?: return
        // Also while it is being read, which may have begun too early.
        if (list.isOld) read(list, start = 0u)
    }
}

/** The way to the service or server a folder lies in. */
private val MusicLevel.service: List<MusicStep>?
    get() = (place as? MusicPlace.Folder)?.path?.dropLastWhile { it is MusicStep.Folder }

/** What HEOS knows a service or server by. */
private val MusicStep.sourceId: Long
    get() = when (this) {
        is MusicStep.Source -> id
        is MusicStep.Server -> id
        is MusicStep.Folder -> error("a folder is searched by its service")
    }

private fun servicesAsPage(services: List<MusicService>) = MusicPage(
    services.map { service ->
        MusicItem(
            name = service.name,
            title = service.name,
            genre = null,
            kind = MusicKind.OTHER,
            imageUrl = service.imageUrl,
            playable = false,
            opens = service.opens,
            canQueue = false,
            canRemove = false,
            key = MusicKey(service.opens.sourceId, containerId = null, mediaId = null, favourite = null)
        )
    },
    next = null,
    total = services.size.toUInt()
)

/** `null` when nothing went wrong. */
private suspend fun problemOf(work: suspend () -> Unit): MusicException? = try {
    work()
    null
} catch (problem: MusicException) {
    problem
}

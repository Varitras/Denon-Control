package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.MusicException
import io.github.varitras.denoncontrol.core.MusicItem
import io.github.varitras.denoncontrol.core.MusicKey
import io.github.varitras.denoncontrol.core.MusicKind
import io.github.varitras.denoncontrol.core.MusicPage
import io.github.varitras.denoncontrol.core.MusicSearchKind
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.core.MusicService
import io.github.varitras.denoncontrol.core.MusicStep
import io.github.varitras.denoncontrol.music.name
import kotlinx.coroutines.CompletableDeferred

const val RADIO = 3L

private fun item(name: String, kind: MusicKind, opens: MusicStep? = null) = MusicItem(
    name = name,
    title = name,
    genre = null,
    kind = kind,
    imageUrl = null,
    playable = opens == null,
    opens = opens,
    canQueue = opens == null && kind != MusicKind.STATION,
    canRemove = false,
    key = MusicKey(RADIO, containerId = null, mediaId = name, favourite = null)
)

fun station(name: String, genre: String? = null) = item(name, MusicKind.STATION).copy(genre = genre)

fun favourite(name: String, place: Int, genre: String? = null) = station(name, genre).run {
    copy(canRemove = true, key = key.copy(favourite = place.toUInt()))
}

fun track(name: String) = item(name, MusicKind.TRACK)

/** Opens and plays. */
fun album(name: String) =
    item(name, MusicKind.ALBUM, MusicStep.Folder(name, name)).copy(playable = true, canQueue = true)

fun folder(name: String) = item(name, MusicKind.FOLDER, MusicStep.Folder(name, name))

fun service(name: String, id: Long) = MusicService(name, imageUrl = null, MusicStep.Source(id, name))

fun pageOf(items: List<MusicItem>, next: Int? = null, total: Int = items.size) =
    MusicPage(items, next?.toUInt(), total.toUInt())

/** The music of a [FakeReceiverLink]; every call is told to [note]. */
class FakeMusic(private val note: (String) -> Unit) {
    val sections = mutableMapOf<MusicSection, MusicPage>()
    var services = emptyList<MusicService>()

    /** By the names of the steps and the start: `Radio/Folder 0`. */
    val pages = mutableMapOf<String, MusicPage>()
    val searchKinds = mutableMapOf<Long, List<MusicSearchKind>>()

    /** The next reads fail with these, one after the other. */
    val problems = ArrayDeque<MusicException>()

    /** While not `null`, every read waits here until it is let go. */
    var waiting: MutableList<CompletableDeferred<Unit>>? = null

    /** What the next task ends with. */
    var taskProblem: MusicException? = null

    /** While not `null`, every task waits for it. */
    var taskEnds: CompletableDeferred<Unit>? = null

    private suspend fun <T> read(call: String, answer: () -> T): T {
        note(call)
        waiting?.let { reads -> CompletableDeferred<Unit>().also(reads::add).await() }
        problems.removeFirstOrNull()?.let { throw it }
        return answer()
    }

    suspend fun section(section: MusicSection) = read("list $section") { sections[section] ?: pageOf(emptyList()) }

    suspend fun services() = read("services") { services }

    suspend fun browse(path: List<MusicStep>, start: UInt): MusicPage {
        val place = path.joinToString("/") { it.name } + " $start"
        return read("browse $place") { pages[place] ?: pageOf(emptyList()) }
    }

    suspend fun search(sourceId: Long, kindId: Long, text: String, start: UInt): MusicPage {
        val place = "$sourceId/$kindId/$text $start"
        return read("search $place") { pages[place] ?: pageOf(emptyList()) }
    }

    suspend fun carryOut(task: String) {
        note(task)
        taskEnds?.await()
        taskProblem?.let {
            taskProblem = null
            throw it
        }
    }
}

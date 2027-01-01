package io.github.varitras.denoncontrol.music

import io.github.varitras.denoncontrol.core.MusicException
import io.github.varitras.denoncontrol.core.MusicItem
import io.github.varitras.denoncontrol.core.MusicSearchKind
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.core.MusicStep
import io.github.varitras.denoncontrol.core.PlayHow

enum class MusicTab { Favourites, Recent, Playlists, Services }

/** What a list shows. */
sealed interface MusicPlace {
    data class Account(val section: MusicSection) : MusicPlace

    /** The services themselves. */
    data object Services : MusicPlace

    data class Folder(val path: List<MusicStep>) : MusicPlace

    /** What [text] found in the service at the end of [path]. */
    data class Hits(val path: List<MusicStep>, val kind: MusicSearchKind, val text: String) : MusicPlace
}

/** A read that failed, and where in the list it began. */
data class FailedRead(val problem: MusicException, val start: UInt)

/** A list the user went into, as far as it was read. */
data class MusicLevel(
    /** Never used twice, so that a late answer finds only the list it was asked for. */
    val id: Int,
    val place: MusicPlace,
    val items: List<MusicItem> = emptyList(),
    /** Where the next page starts, `null` when there is none. */
    val next: UInt? = null,
    /** How many entries there are, also beyond those that can be read. */
    val total: Int = 0,
    /** An answer came, so that a list without entries is an empty one. */
    val isRead: Boolean = false,
    /** What was read may be out of date. */
    val isOld: Boolean = false,
    /** Where the read under way began, `null` while there is none. */
    val readingFrom: UInt? = null,
    val failure: FailedRead? = null,
    /** What the service around it can be searched for. */
    val searchKinds: List<MusicSearchKind> = emptyList()
) {
    val isReading get() = readingFrom != null

    /** Read again while what was read before stays. */
    val isRefreshing get() = readingFrom == 0u && items.isNotEmpty()

    val isEmpty get() = isRead && items.isEmpty() && next == null && !isReading && failure == null

    /** Entries of a list of the account that HEOS has but does not give out. */
    val missing get() = if (place is MusicPlace.Account) (total - items.size).coerceAtLeast(0) else 0
}

/** Something asked of the receiver; the next one has to wait for it. */
sealed interface MusicTask {
    data class Play(val item: MusicItem, val how: PlayHow) : MusicTask

    data class Remove(val item: MusicItem) : MusicTask

    data object SaveStation : MusicTask
}

/** Asked before something changes that the page does not show. */
sealed interface MusicQuestion {
    /** The main zone plays another input. */
    data class ChooseSource(val wanted: MusicTask.Play) : MusicQuestion

    data class Remove(val item: MusicItem) : MusicQuestion
}

data class MusicState(
    val tab: MusicTab = MusicTab.Favourites,
    /** Which of its two lists the tab [MusicTab.Recent] shows. */
    val recent: MusicSection = MusicSection.RECENT_STATIONS,
    val isOpen: Boolean = false,
    /** From the list of the tab to the one on the screen; they stay while the page goes from the screen. */
    val levels: List<MusicLevel> = emptyList(),
    val question: MusicQuestion? = null,
    val task: MusicTask? = null,
    /** Whether lists can be read and music be played now. */
    val isReachable: Boolean = false
) {
    val level: MusicLevel? get() = levels.lastOrNull()
}

val MusicStep.name: String
    get() = when (this) {
        is MusicStep.Source -> name
        is MusicStep.Server -> name
        is MusicStep.Folder -> name
    }

/** The names of the places above the one shown, outermost first. */
val MusicPlace.above: List<String>
    get() = when (this) {
        is MusicPlace.Account, MusicPlace.Services -> emptyList()
        is MusicPlace.Folder -> path.dropLast(1).map { it.name }
        is MusicPlace.Hits -> path.map { it.name }
    }

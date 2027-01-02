package io.github.varitras.denoncontrol.ui.home

import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.receiver.Jump
import io.github.varitras.denoncontrol.receiver.QueueState
import io.github.varitras.denoncontrol.receiver.ReceiverControls
import io.github.varitras.denoncontrol.receiver.heading
import io.github.varitras.denoncontrol.tiles.Cover
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.TileKind
import io.github.varitras.denoncontrol.ui.remote.Remote

/** The pages a tile leads to; [openSignal] is `null` where the signal stands beside the tiles. */
class HomeNavigation(val openSignal: (() -> Unit)?, val openPlayer: () -> Unit, val openLibrary: () -> Unit)

/** All that tiles and pages show, and whom they tell what was tapped. */
class HomeContent(
    val view: ReceiverView,
    /** When [view] was told, on the phone's running time. */
    val viewAt: Long,
    /** The lowest volume, where the receiver's other scale has its 0. */
    val minimumVolume: Float,
    /** The highest volume that needs no permission. */
    val quietVolume: Float,
    val recentSources: List<String>,
    val cover: Cover?,
    val offered: Set<TileKind>,
    /** The values are those of now, and with them the controls work. */
    val isCurrent: Boolean,
    /** What plays is not among them: this connection has not told it yet. */
    val isPlayingOld: Boolean,
    /** The source is that of now, which is known earlier than the rest. */
    val knowsSource: Boolean,
    /** The main zone takes another source. */
    val takesSource: Boolean,
    val controls: ReceiverControls,
    val remote: Remote,
    val navigation: HomeNavigation,
    val queue: QueueState,
    /** Where the title was asked to go on, until the receiver tells that it does. */
    val jump: Jump?,
    val open: (HomeSheet) -> Unit
) {
    val isPlayingCurrent get() = isCurrent && !isPlayingOld

    /** The queue shown is that of now, and nothing is about to change it. */
    val canEditQueue: Boolean
        get() = isPlayingCurrent && queue.work == null && view.playing?.queueStale == false

    /** HEOS is the source and has said that it plays nothing. */
    val isWaitingForMusic: Boolean
        get() = isPlayingCurrent && view.main.source?.kind == SourceKind.STREAMING &&
            view.playing?.let { it.heading == null } == true
}

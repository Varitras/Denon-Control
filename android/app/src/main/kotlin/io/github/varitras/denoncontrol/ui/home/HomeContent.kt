package io.github.varitras.denoncontrol.ui.home

import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.ReceiverControls
import io.github.varitras.denoncontrol.tiles.Cover
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.TileKind

/** The pages a tile leads to; `null` for one that cannot be opened. */
class HomeNavigation(val openSignal: (() -> Unit)? = null, val openPlayer: (() -> Unit)? = null)

/** All the tiles show, and whom they tell what was tapped. */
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
    /** The values are those of now. */
    val isCurrent: Boolean,
    /** The main zone takes another source. */
    val takesSource: Boolean,
    val controls: ReceiverControls,
    val navigation: HomeNavigation,
    val open: (HomeSheet) -> Unit
)

package io.github.varitras.denoncontrol.tiles

import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RoomCorrection

/** The tiles this receiver can fill; all of them while its model is not known. */
fun offeredTiles(view: ReceiverView?): Set<TileKind> {
    if (view?.model == null) return TileKind.entries.toSet()
    val missing = setOfNotNull(
        TileKind.RoomCorrection.takeIf { view.sound.room == RoomCorrection.None },
        TileKind.Zone2.takeIf { view.zone2 == null },
        TileKind.QuickSelect.takeIf { view.quickSelects.isEmpty() }
    )
    return TileKind.entries.toSet() - missing
}

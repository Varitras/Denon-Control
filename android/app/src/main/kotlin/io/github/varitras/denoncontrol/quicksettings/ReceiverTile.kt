package io.github.varitras.denoncontrol.quicksettings

import android.graphics.drawable.Icon
import android.service.quicksettings.TileService
import io.github.varitras.denoncontrol.DenonControlApplication
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.background.ReceiverService
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.Overview
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** The receiver among the quick settings: on or off. Pulling them down connects to nothing. */
class ReceiverTile : TileService() {
    private val app get() = application as DenonControlApplication
    private var watching: CoroutineScope? = null

    override fun onStartListening() {
        app.withReceiverKnown { _, _ -> }
        watching = CoroutineScope(Dispatchers.Main.immediate).also { scope ->
            scope.launch { app.connection.state.collect(::show) }
        }
    }

    override fun onStopListening() {
        watching?.cancel()
        watching = null
    }

    override fun onClick() = whenUnlocked(isLocked, ::unlockAndRun, ::switch)

    private fun switch() {
        val overview = overviewOf(app.connection.state.value) ?: return
        ReceiverService.start(this, ReceiverService.tapIntent(this, overview.powerOrder, overview.receiver))
    }

    private fun show(state: AppState) {
        val content = TileContent.of(overviewOf(state), this)
        val tile = qsTile ?: return
        tile.icon = Icon.createWithResource(this, R.drawable.status_icon)
        tile.label = content.label
        tile.subtitle = content.subtitle
        tile.state = content.state
        tile.updateTile()
    }

    private fun overviewOf(state: AppState) = Overview.of(state, System.currentTimeMillis())
}

/**
 * Whoever holds a locked phone has to unlock it before anything is switched. [act] finds out only
 * then what to ask for: meanwhile the receiver may have been switched by somebody else.
 */
internal fun whenUnlocked(isLocked: Boolean, unlock: (Runnable) -> Unit, act: () -> Unit) =
    if (isLocked) unlock(Runnable(act)) else act()

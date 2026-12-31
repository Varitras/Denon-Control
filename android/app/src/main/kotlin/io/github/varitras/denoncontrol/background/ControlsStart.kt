package io.github.varitras.denoncontrol.background

import io.github.varitras.denoncontrol.receiver.AppState
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.map

private data class StartReason(val isDue: Boolean, val power: Boolean?)

/**
 * Tells when to bring the controls to the lock screen: once each time the app has its receiver on
 * the screen, and once more when it is switched on there. Not over and over, or controls ended by
 * hand would be back at once.
 */
fun controlsStarts(states: Flow<AppState>): Flow<Unit> = states
    .map { state ->
        val isDue = state.isOnLockScreen && state.isVisible && state.connection.isUp
        StartReason(isDue, state.view?.main?.power.takeIf { isDue })
    }
    .distinctUntilChanged()
    .filter { it.isDue }
    .map {}

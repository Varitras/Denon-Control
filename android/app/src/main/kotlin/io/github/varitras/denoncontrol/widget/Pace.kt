package io.github.varitras.denoncontrol.widget

import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.transform
import kotlinx.coroutines.flow.transformLatest

/** Milliseconds between two drawings; every one of them wakes the start screen of the phone. */
private const val LEAST_PAUSE = 1_000L

/** Milliseconds after which the time shown has moved on although nothing changed. */
private const val MINUTE = 60_000L

/** The states worth drawing: the newest once a second at most, and a connected one every minute. */
@OptIn(ExperimentalCoroutinesApi::class)
fun drawnStates(states: Flow<AppState>): Flow<AppState> = states
    .transformLatest {
        emit(it)
        while (it.connection == ConnectionState.Connected) {
            delay(MINUTE)
            emit(it)
        }
    }
    .conflate()
    .transform {
        emit(it)
        delay(LEAST_PAUSE)
    }

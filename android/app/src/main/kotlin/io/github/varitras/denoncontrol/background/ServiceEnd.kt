package io.github.varitras.denoncontrol.background

import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.ConnectionUser

/**
 * Knows when the service in the background has nothing left to do. All times are milliseconds: `now`
 * goes on while the phone sleeps, `awake` stands still meanwhile.
 */
class ServiceEnd {
    /** Whom the times below are about. */
    private var receiver: String? = null
    private var offSince: Long? = null
    private var loss: Loss? = null
    private var tapEnds = 0L

    fun tapped(now: Long) {
        tapEnds = now + ConnectionUser.Tap.stays
    }

    /** A connection lost long ago gets one try: in a sleep there was none worth the name. */
    fun screenWentOn(now: Long, awake: Long) {
        val loss = loss ?: return
        if (now - loss.since >= GIVES_UP) this.loss = loss.copy(ends = awake + LAST_TRY)
    }

    /** How long the service stays if nothing changes, 0 when it ends now, `null` for no end in sight. */
    fun remaining(state: AppState, now: Long, awake: Long = now): Long? {
        follow(state, now, awake)
        if (hasNoReceiver(state.connection)) return 0
        val ofTap = (tapEnds - now).coerceAtLeast(0)
        if (!state.isOnLockScreen) return ofTap
        val ofStandby = offSince?.let { it + GIVES_UP - now }
        val ofLoss = loss?.let { it.ends - awake }
        return listOfNotNull(ofStandby, ofLoss).minOrNull()?.coerceAtLeast(ofTap)
    }

    private fun follow(state: AppState, now: Long, awake: Long) {
        if (state.receiver != receiver) {
            receiver = state.receiver
            offSince = null
            loss = null
        }
        // Not before everything is read: some take the connection and then say nothing.
        val isThere = state.connection == ConnectionState.Connected
        loss = if (isThere) null else loss ?: Loss(since = now, ends = awake + GIVES_UP)
        // A receiver that cannot be reached may still be off.
        if (!isThere) return
        offSince = if (state.view?.main?.power == false) offSince ?: now else null
    }

    private fun hasNoReceiver(connection: ConnectionState) = when (connection) {
        ConnectionState.NoReceiver, is ConnectionState.PermissionMissing, is ConnectionState.DevicesUnreadable -> true
        else -> false
    }

    private companion object {
        /** Milliseconds a receiver may be off or out of reach. */
        const val GIVES_UP = 5 * 60_000L

        /** Milliseconds for the Wi-Fi to come back and the receiver to tell everything. */
        const val LAST_TRY = 30_000L
    }
}

/** A connection lost [since] then, by `now`; the service [ends] for it at that time, by `awake`. */
private data class Loss(val since: Long, val ends: Long)

package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.Device
import io.github.varitras.denoncontrol.core.DeviceException
import io.github.varitras.denoncontrol.core.MusicException
import io.github.varitras.denoncontrol.core.PlayHow
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.settings.VolumeKeys

/** Where the app stands on its way to a receiver; each has its own next step for the user. */
sealed interface ConnectionState {
    /** The saved receivers are still being read. */
    data object Starting : ConnectionState

    data class PermissionMissing(val canAsk: Boolean) : ConnectionState

    data class DevicesUnreadable(val problem: DeviceException) : ConnectionState

    data object NoReceiver : ConnectionState

    data object NoWifi : ConnectionState

    data object Connecting : ConnectionState

    /** Connected; the values arrive one after the other. */
    data object Reading : ConnectionState

    data object Connected : ConnectionState

    /** Did not answer; the next try comes at [until] on the clock of [ReceiverConnection]. */
    data class Waiting(val until: Long) : ConnectionState

    /** Whether the values shown are those of now. */
    val isUp: Boolean get() = this is Reading || this is Connected
}

/** What the user should know once. */
sealed interface Notice {
    data class Command(val outcome: CommandOutcome) : Notice

    /** The main zone went off by the user's hand, and can come back at once. */
    data object SwitchedOff : Notice

    data class Devices(val problem: DeviceException) : Notice

    /** The saved settings were damaged and were put aside. */
    data object SettingsReset : Notice

    data object SettingsNotSaved : Notice

    /** The music called [title] was started or queued. */
    data class MusicStarted(val title: String, val how: PlayHow) : Notice

    data object StationSaved : Notice

    data class PlaylistSaved(val name: String) : Notice

    data class Music(val problem: MusicException) : Notice

    /** HEOS gave up on the music; [reason] is in its own words, `null` when it gave none. */
    data class PlaybackStopped(val reason: String?) : Notice
}

/** All the app shows, apart from what only one screen knows. */
data class AppState(
    val volume: VolumeState,
    val connection: ConnectionState = ConnectionState.Starting,
    val devices: List<Device> = emptyList(),
    val queue: QueueState = QueueState(),
    /** Where the title was asked to go on, until the receiver tells that it does. */
    val jump: Jump? = null,
    /** The name of the receiver on the screen. */
    val receiver: String? = null,
    /** Its last known values; those of now only while [ConnectionState.isUp]. */
    val view: ReceiverView? = null,
    /** When [view] was told, on the clock of [ReceiverConnection]. */
    val viewAt: Long = 0,
    /** Until when [view] had the values of now, in milliseconds since 1970; `null` when never. */
    val valuesAt: Long? = null,
    /** The user wants to control the receiver from the lock screen. */
    val isOnLockScreen: Boolean = false,
    /** Where the phone's volume keys set the receiver. */
    val volumeKeys: VolumeKeys = VolumeKeys.Always,
    /** The controls for it are there. */
    val hasLockScreenControls: Boolean = false,
    /** The app is on the screen. */
    val isVisible: Boolean = false,
    /** Somebody waits for the connection, not only the moment after the app has left the screen. */
    val isWanted: Boolean = false,
    /** The receiver did not answer the last time it was tried. */
    val isUnreachable: Boolean = false,
    /** HDR and the other HDMI values are kept up to date; else they may have changed unnoticed. */
    val hasLiveHdmi: Boolean = false,
    /** What [view] says is playing comes from an earlier connection, this one has not told it yet. */
    val isPlayingOld: Boolean = false,
    /**
     * All that was told on this connection, and nothing from before: no more than a source whose name
     * is still to come has the one it had, and the volume the scale it was written in.
     */
    val told: ReceiverView? = null,
    val setup: SetupState = SetupState(),
    /** Whether the phone is in a network where a receiver can be. */
    val hasNetwork: Boolean = true,
    /** The user adds a receiver besides the saved ones. */
    val isAdding: Boolean = false,
    val notice: Notice? = null
) {
    /** The source as told on this connection; `null` before, while [view] still names the last known. */
    val source: SourceView? get() = told?.main?.source

    /**
     * [told] as soon as it says what goes on, for places that name no old value as one of now: the
     * receiver is off, or on with a source. What else it has to tell may still be to come.
     */
    val now: ReceiverView?
        get() {
            val main = told?.main ?: return null
            val isEnough = main.power == false || (main.power == true && main.source != null)
            return told.takeIf { isEnough || connection == ConnectionState.Connected }
        }

    /** What Android gives its volume keys to outside the app; `null` leaves them to the phone. */
    val sessionVolume: VolumeSteps?
        get() = if (volumeKeys == VolumeKeys.Always) VolumeSteps.of(volume) else null

    /** As [now], for the [volume]. */
    val volumeNow: VolumeState
        get() {
            val main = told?.main
            return if (main?.volume == null) volume.copy(decibels = null, isMuted = main?.muted) else volume
        }
}

/** What [ConnectionState] follows from. */
data class ConnectionFacts(
    val access: LocalNetworkAccess,
    val hasNetwork: Boolean,
    /** `null` until read. */
    val devices: List<Device>? = null,
    val devicesProblem: DeviceException? = null,
    val connection: Connection = Connection.Disconnected,
    /** When [connection] was reported. */
    val reportedAt: Long = 0
) {
    fun state(): ConnectionState = when {
        access != LocalNetworkAccess.Allowed ->
            ConnectionState.PermissionMissing(canAsk = access == LocalNetworkAccess.Askable)

        devicesProblem != null -> ConnectionState.DevicesUnreadable(devicesProblem)

        devices == null -> ConnectionState.Starting

        devices.isEmpty() -> ConnectionState.NoReceiver

        else -> receiverState()
    }

    /** A connection that stands counts more than what the phone says about its networks. */
    private fun receiverState(): ConnectionState = when (connection) {
        Connection.Online -> ConnectionState.Connected

        Connection.Reading -> ConnectionState.Reading

        Connection.Connecting, Connection.Disconnected -> withoutConnection(ConnectionState.Connecting)

        is Connection.Waiting ->
            withoutConnection(ConnectionState.Waiting(until = reportedAt + connection.milliseconds.toLong()))
    }

    private fun withoutConnection(state: ConnectionState) = if (hasNetwork) state else ConnectionState.NoWifi
}

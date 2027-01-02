package io.github.varitras.denoncontrol.background

import android.app.Notification
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.os.PowerManager
import android.os.SystemClock
import io.github.varitras.denoncontrol.DenonControlApplication
import io.github.varitras.denoncontrol.core.PlaybackTask
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.ConnectionUser
import io.github.varitras.denoncontrol.receiver.LocalNetworkPermission
import io.github.varitras.denoncontrol.receiver.Order
import io.github.varitras.denoncontrol.receiver.PendingOrder
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Lets Android keep the app running while it is not on the screen: for the controls on the lock
 * screen, or for the moment after a tap on the widget or the quick setting. It decides nothing
 * itself, see [LockScreenCard] and [ServiceEnd].
 */
class ReceiverService : Service() {
    private val app get() = application as DenonControlApplication
    private val connection get() = app.connection
    private val state get() = connection.state.value
    private val powerManager get() = getSystemService(PowerManager::class.java)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val end = ServiceEnd()
    private val sleep = SleepWatch(running = SystemClock::elapsedRealtime, awake = SystemClock::uptimeMillis)
    private val notifications by lazy { ServiceNotification(this) }
    private val pace = Pace(scope, SystemClock::elapsedRealtime, BETWEEN_NOTIFICATIONS, ::showNewest)

    private var following: Job? = null
    private var waitingForEnd: Job? = null
    private var isScreenOn = true
    private var isEnding = false
    private var lastStart = 0

    /** The controls while they are wanted. */
    private var session: ReceiverMediaSession? = null

    /** What the notification shows. */
    private var shown: Any? = null

    private val calmSurface by lazy(::drawCalmSurface)
    private var cover: Bitmap? = null
    private var coverUrl: String? = null
    private var loadingCover: Job? = null

    private val screen = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                Intent.ACTION_SCREEN_ON -> screenWentOn()
                Intent.ACTION_SCREEN_OFF -> screenWentOff()
                PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED -> if (powerManager.isDeviceIdleMode) sleep.wentIdle()
            }
        }
    }

    override fun onBind(intent: Intent?) = null

    override fun onCreate() {
        super.onCreate()
        isScreenOn = powerManager.isInteractive
        val changes = IntentFilter(Intent.ACTION_SCREEN_ON)
        changes.addAction(Intent.ACTION_SCREEN_OFF)
        changes.addAction(PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED)
        registerReceiver(screen, changes)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        lastStart = startId
        isEnding = false
        // Before anything else: Android ends an app that lets it wait.
        if (!goToForeground(notificationOf(state))) return START_NOT_STICKY
        when (intent?.action) {
            ACTION_TAP -> tap(intent)
            ACTION_PRESS -> CardButton.entries.find { it.name == intent.identifier }?.let(::press)
        }
        if (following == null) following = scope.launch { connection.state.collect(::follow) } else follow(state)
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        scope.cancel()
        unregisterReceiver(screen)
        leaveLockScreen()
        super.onDestroy()
    }

    private fun goToForeground(notification: Notification): Boolean = try {
        startForeground(ServiceNotification.ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        true
    } catch (_: IllegalStateException) {
        // Too long after the app was last used. The next look at it starts the service again.
        finish()
        false
    }

    private fun tap(intent: Intent) {
        val now = SystemClock.elapsedRealtime()
        end.tapped(now)
        val order = Order.of(intent.identifier)
        val receiver = intent.getStringExtra(EXTRA_RECEIVER)
        val pending = if (order == null || receiver == null) null else PendingOrder(order, receiver, now)
        connection.tap(LocalNetworkPermission.accessNow(this), pending)
        connection.showHdmiValues(isScreenOn, ConnectionUser.Tap)
    }

    private fun press(button: CardButton) = when (button) {
        CardButton.Previous -> connection.playback(PlaybackTask.Previous)

        CardButton.Play -> connection.playback(PlaybackTask.Play)

        CardButton.Pause -> connection.playback(PlaybackTask.Pause)

        CardButton.Next -> connection.playback(PlaybackTask.Next)

        CardButton.Softer -> connection.give(Order.Softer)

        CardButton.Louder -> connection.give(Order.Louder)

        CardButton.Mute -> connection.give(Order.Mute)

        CardButton.Unmute -> connection.give(Order.Unmute)

        CardButton.End -> {
            finish()
            connection.leave(ConnectionUser.Tap, isForGood = true)
        }
    }

    private fun seek(titleNumber: ULong?, positionMs: Long) {
        if (titleNumber != null) connection.seek(titleNumber, positionMs)
        // Also when nothing came of it: the card waits for the place to show.
        pace.due()
    }

    private fun screenWentOn() {
        isScreenOn = true
        end.screenWentOn(SystemClock.elapsedRealtime(), SystemClock.uptimeMillis())
        follow(state)
        connection.showHdmiValues(!isEnding, ConnectionUser.Tap)
        if (session == null) return
        connection.showHdmiValues(true, ConnectionUser.LockScreen)
        // Nobody tells a sleeping phone that the connection has ended.
        if (sleep.isConnectionDoubtful() || state.connection is ConnectionState.Waiting) {
            connection.reconnectAfterSleep()
        }
    }

    private fun screenWentOff() {
        isScreenOn = false
        sleep.screenWentOff()
        connection.showHdmiValues(false, ConnectionUser.Tap)
        connection.showHdmiValues(false, ConnectionUser.LockScreen)
        follow(state)
    }

    private fun followNow() = follow(state)

    private fun follow(state: AppState) {
        if (isEnding) return
        val remaining = end.remaining(state, SystemClock.elapsedRealtime(), SystemClock.uptimeMillis())
        if (remaining == 0L) return finish()
        waitingForEnd?.cancel()
        waitingForEnd = remaining?.let {
            scope.launch {
                delay(it)
                followNow()
            }
        }
        session?.setVolume(state.sessionVolume)
        pace.due()
    }

    private fun showNewest() {
        val before = shown
        val notification = notificationOf(state)
        if (shown != before) notifications.replace(notification)
    }

    private fun finish() {
        isEnding = true
        waitingForEnd?.cancel()
        pace.cancel()
        leaveLockScreen()
        connection.showHdmiValues(false, ConnectionUser.Tap)
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf(lastStart)
    }

    /** Brings the controls up to date on the way. */
    private fun notificationOf(state: AppState): Notification {
        if (!state.isOnLockScreen) {
            leaveLockScreen()
            shown = notifications.plainText(state)
            return notifications.plain(state)
        }
        val session = session ?: enterLockScreen()
        val card = LockScreenCard.of(state, isScreenOn, resources)
        followCover(card.coverUrl)
        session.show(card, cover ?: calmSurface, TitleProgress.of(state))
        session.setVolume(state.sessionVolume)
        shown = card
        return notifications.controls(card, session.token)
    }

    private fun enterLockScreen(): ReceiverMediaSession {
        val new = ReceiverMediaSession(
            this,
            ::press,
            connection::stepVolumeFromOutside,
            connection::slideVolumeFromOutside,
            ::seek
        )
        session = new
        connection.enter(LocalNetworkPermission.accessNow(this), ConnectionUser.LockScreen)
        connection.showHdmiValues(isScreenOn, ConnectionUser.LockScreen)
        return new
    }

    private fun leaveLockScreen() {
        val old = session ?: return
        session = null
        old.release()
        connection.showHdmiValues(false, ConnectionUser.LockScreen)
        connection.leave(ConnectionUser.LockScreen)
    }

    /** The one before stays until the new one is there. */
    private fun followCover(url: String?) {
        if (url == coverUrl) return
        coverUrl = url
        loadingCover?.cancel()
        if (url == null) {
            cover = null
            return
        }
        loadingCover = scope.launch {
            cover = app.cover(url)
            follow(state)
        }
    }

    companion object {
        private const val ACTION_SHOW = "show"
        private const val ACTION_TAP = "tap"
        private const val ACTION_PRESS = "press"
        private const val EXTRA_RECEIVER = "receiver"

        /** Milliseconds; Android takes five a second. */
        private const val BETWEEN_NOTIFICATIONS = 250L

        /** Brings the controls to the lock screen. */
        fun showIntent(context: Context): Intent = intent(context, ACTION_SHOW)

        /** Connects for a moment; without an [order] only to see how things are. */
        fun tapIntent(context: Context, order: Order?, receiver: String?): Intent =
            intent(context, ACTION_TAP).setIdentifier(order?.key).putExtra(EXTRA_RECEIVER, receiver)

        fun pressIntent(context: Context, button: CardButton): Intent =
            intent(context, ACTION_PRESS).setIdentifier(button.name)

        private fun intent(context: Context, action: String) =
            Intent(context, ReceiverService::class.java).setAction(action)

        fun start(context: Context, intent: Intent) {
            try {
                context.startForegroundService(intent)
            } catch (_: IllegalStateException) {
                // Android lets the app start nothing while it is out of sight; the next look at it does.
            }
        }
    }
}

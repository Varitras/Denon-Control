package io.github.varitras.denoncontrol.background

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.media.session.MediaSession
import android.os.Build
import io.github.varitras.denoncontrol.MainActivity
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.quickcontrols.QuickControlsActivity
import io.github.varitras.denoncontrol.receiver.AppState

/** Opens the app. */
fun openAppIntent(context: Context): PendingIntent = PendingIntent.getActivity(
    context,
    0,
    Intent(context, MainActivity::class.java),
    PendingIntent.FLAG_IMMUTABLE
)

/** Opens the controls over the lock screen, which lead on to the app while the phone is not locked. */
private fun openControlsIntent(context: Context): PendingIntent = PendingIntent.getActivity(
    context,
    0,
    Intent(context, QuickControlsActivity::class.java),
    PendingIntent.FLAG_IMMUTABLE
)

/** Closed, it has room for the first three only. */
fun inNotificationOrder(buttons: List<CardButton>): List<CardButton> = buttons.sortedBy { it == CardButton.End }

/** What Android wants to see while the service runs. */
class ServiceNotification(private val context: Context) {
    private val manager = context.getSystemService(NotificationManager::class.java)

    init {
        val channel = NotificationChannel(
            CHANNEL,
            context.getString(R.string.controls_channel),
            NotificationManager.IMPORTANCE_LOW
        )
        manager.createNotificationChannel(channel)
    }

    fun replace(notification: Notification) = manager.notify(ID, notification)

    /** The controls; Android takes most of them from the [session]. */
    fun controls(card: LockScreenCard, session: MediaSession.Token): Notification {
        val style = Notification.MediaStyle().setMediaSession(session)
        val builder = builder()
            .setContentTitle(card.headline)
            .setContentText(card.line)
            .setContentIntent(openControlsIntent(context))
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        // From Android 13 on the buttons come from the session as well.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            inNotificationOrder(card.buttons).forEach { builder.addAction(action(it)) }
            style.setShowActionsInCompactView(*IntArray(minOf(card.buttons.size, COMPACT_BUTTONS)) { it })
        }
        return builder.setStyle(style).build()
    }

    /** For the moment a tap on the widget or the quick setting takes. */
    fun plain(state: AppState): Notification =
        builder().setContentTitle(plainText(state)).setCategory(Notification.CATEGORY_SERVICE).build()

    fun plainText(state: AppState): String = if (state.connection.isUp && state.receiver != null) {
        context.getString(R.string.connected_to, state.receiver)
    } else {
        context.getString(R.string.connecting)
    }

    private fun builder() = Notification.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.status_icon)
        .setContentIntent(openAppIntent(context))
        .setVisibility(Notification.VISIBILITY_PRIVATE)
        .setOngoing(true)
        .setShowWhen(false)

    private fun action(button: CardButton): Notification.Action = Notification.Action.Builder(
        Icon.createWithResource(context, button.icon),
        context.getString(button.label),
        PendingIntent.getForegroundService(
            context,
            0,
            ReceiverService.pressIntent(context, button),
            PendingIntent.FLAG_IMMUTABLE
        )
    ).build()

    companion object {
        const val ID = 1
        private const val CHANNEL = "controls"
        private const val COMPACT_BUTTONS = 3
    }
}

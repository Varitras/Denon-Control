package io.github.varitras.denoncontrol.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.util.SizeF
import android.widget.RemoteViews
import androidx.annotation.IdRes
import androidx.annotation.LayoutRes
import androidx.annotation.StringRes
import io.github.varitras.denoncontrol.DenonControlApplication
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.background.ReceiverService
import io.github.varitras.denoncontrol.background.openAppIntent
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.Order
import io.github.varitras.denoncontrol.receiver.Overview
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/** The least size of a widget for each layout, in dp. */
private val SMALL = SizeF(200f, 40f)
private val LARGE = SizeF(200f, 120f)

private const val DISABLED_ALPHA = 0.4f

/** The receiver on the start screen of the phone. It shows and passes on, and never connects by itself. */
class ReceiverWidget : AppWidgetProvider() {
    /** For a new widget, after a restart of the phone and after an update of the app. */
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val result = goAsync()
        (context.applicationContext as DenonControlApplication).withReceiverKnown { state ->
            draw(context, contentOf(state, context))
            result.finish()
        }
    }

    companion object {
        /** Keeps the widgets up to date for as long as the app runs. */
        suspend fun follow(states: Flow<AppState>, context: Context) = drawnStates(states)
            .map { contentOf(it, context) }
            .distinctUntilChanged()
            .collect { if (it.isKnown) draw(context, it) }

        private fun contentOf(state: AppState, context: Context) =
            WidgetContent.of(Overview.of(state, System.currentTimeMillis()), context)

        private fun draw(context: Context, content: WidgetContent) {
            val manager = AppWidgetManager.getInstance(context)
            val widgets = ComponentName(context, ReceiverWidget::class.java)
            if (manager.getAppWidgetIds(widgets).isEmpty()) return
            manager.updateAppWidget(widgets, widgetViews(context, content))
        }
    }
}

/** Android takes the layout that fits the size of the widget. */
private fun widgetViews(context: Context, content: WidgetContent) = RemoteViews(
    mapOf(
        SMALL to views(context, content, R.layout.widget_small),
        LARGE to views(context, content, R.layout.widget_large)
    )
)

internal fun views(context: Context, content: WidgetContent, @LayoutRes layout: Int): RemoteViews {
    val views = RemoteViews(context.packageName, layout)
    views.setTextViewText(R.id.widget_name, content.name)
    views.setTextViewText(R.id.widget_volume, content.volume)
    if (layout == R.layout.widget_large) {
        views.setTextViewText(R.id.widget_status, content.status)
        views.setTextViewText(R.id.widget_source, content.source)
    } else {
        views.setTextViewText(R.id.widget_status, content.brief)
    }
    views.setOnClickPendingIntent(android.R.id.background, openAppIntent(context))

    fun button(@IdRes id: Int, @StringRes label: Int, order: Order?, isEnabled: Boolean) {
        views.setContentDescription(id, context.getString(label))
        views.setBoolean(id, "setEnabled", isEnabled)
        views.setFloat(id, "setAlpha", if (isEnabled) 1f else DISABLED_ALPHA)
        val tap = if (isEnabled) orderIntent(context, order, content.receiver) else null
        views.setOnClickPendingIntent(id, tap)
    }
    val hasReceiver = content.receiver != null
    button(R.id.widget_power, powerLabel(content.isOn), content.power, hasReceiver)
    button(R.id.widget_softer, R.string.softer, Order.Softer, content.takesVolume)
    button(R.id.widget_louder, R.string.louder, Order.Louder, content.takesVolume)
    button(R.id.widget_mute, if (content.isMuted) R.string.unmute else R.string.mute, content.mute, content.takesVolume)
    val power = if (content.isOn == true) R.color.widget_accent else R.color.widget_quiet
    views.setColorStateList(R.id.widget_power, "setImageTintList", power)
    val mute = if (content.isMuted) R.color.widget_accent else R.color.widget_text
    views.setColorStateList(R.id.widget_mute, "setImageTintList", mute)
    return views
}

@StringRes
private fun powerLabel(isOn: Boolean?): Int = when (isOn) {
    true -> R.string.switch_off
    false -> R.string.switch_on
    null -> R.string.widget_look
}

private fun orderIntent(context: Context, order: Order?, receiver: String?): PendingIntent =
    PendingIntent.getForegroundService(
        context,
        0,
        ReceiverService.tapIntent(context, order, receiver),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )

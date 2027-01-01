package io.github.varitras.denoncontrol.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.util.SizeF
import android.view.View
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

/** The least size of a widget for each kind of content, in dp. */
private const val LEAST_WIDTH = 200f
private const val SMALL_HEIGHT = 40f
private const val LARGE_HEIGHT = 136f
private const val LARGE_HEIGHT_WITH_SOURCES = 196f

/** Large type needs more of it for each step of 100 %. */
private const val HEIGHT_FOR_LARGE_TYPE = 40f

private const val DISABLED_ALPHA = 0.4f

/** The receiver on the start screen of the phone. It shows and passes on, and never connects by itself. */
class ReceiverWidget : AppWidgetProvider() {
    /** For a new widget, after a restart of the phone and after an update of the app. */
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val result = goAsync()
        (context.applicationContext as DenonControlApplication).withReceiverKnown { state, recentSources ->
            draw(context, contentOf(state, recentSources, context))
            result.finish()
        }
    }

    companion object {
        /** Keeps the widgets up to date for as long as the app runs; [recentSources] are those of a receiver. */
        suspend fun follow(states: Flow<AppState>, recentSources: suspend (String?) -> List<String>, context: Context) =
            drawnStates(states)
                .map { contentOf(it, recentSources(it.receiver), context) }
                .distinctUntilChanged()
                .collect { if (it.isKnown) draw(context, it) }

        private fun contentOf(state: AppState, recentSources: List<String>, context: Context) =
            WidgetContent.of(Overview.of(state, System.currentTimeMillis()), recentSources, context)

        private fun draw(context: Context, content: WidgetContent) {
            val manager = AppWidgetManager.getInstance(context)
            val widgets = ComponentName(context, ReceiverWidget::class.java)
            if (manager.getAppWidgetIds(widgets).isEmpty()) return
            manager.updateAppWidget(widgets, widgetViews(context, content))
        }
    }
}

/** Android takes the layout that fits the size of the widget. */
private fun widgetViews(context: Context, content: WidgetContent): RemoteViews {
    val largerType = (context.resources.configuration.fontScale - 1).coerceAtLeast(0f)
    val withSources = LARGE_HEIGHT_WITH_SOURCES + largerType * HEIGHT_FOR_LARGE_TYPE
    return RemoteViews(
        mapOf(
            SizeF(LEAST_WIDTH, SMALL_HEIGHT) to smallViews(context, content),
            SizeF(LEAST_WIDTH, LARGE_HEIGHT) to largeViews(context, content, hasSources = false),
            SizeF(LEAST_WIDTH, withSources) to largeViews(context, content, hasSources = true)
        )
    )
}

internal fun smallViews(context: Context, content: WidgetContent): RemoteViews {
    val views = viewsWithButtons(context, content, R.layout.widget_small)
    views.setTextViewText(R.id.widget_name, content.name)
    views.setTextViewText(R.id.widget_volume, content.volume)
    views.setTextViewText(R.id.widget_status, content.brief)
    return views
}

internal fun largeViews(context: Context, content: WidgetContent, hasSources: Boolean): RemoteViews {
    val views = viewsWithButtons(context, content, R.layout.widget_large)
    views.setTextViewText(R.id.widget_headline, content.headline)
    views.setTextViewText(R.id.widget_facts, content.facts)
    views.setTextViewText(R.id.widget_origin, content.origin)
    views.setTextViewText(R.id.widget_volume, content.level)
    val isShown = hasSources && content.sources.isNotEmpty()
    views.setViewVisibility(R.id.widget_sources, if (isShown) View.VISIBLE else View.GONE)
    if (isShown) SOURCE_BUTTONS.forEachIndexed { place, id -> showSource(views, context, content, id, place) }
    return views
}

private val SOURCE_BUTTONS =
    listOf(R.id.widget_source_1, R.id.widget_source_2, R.id.widget_source_3, R.id.widget_source_4)

private fun showSource(views: RemoteViews, context: Context, content: WidgetContent, @IdRes id: Int, place: Int) {
    val source = content.sources.getOrNull(place)
    views.setViewVisibility(id, if (source == null) View.GONE else View.VISIBLE)
    if (source == null) return
    views.setTextViewText(id, source.name)
    // A single word would be broken in the middle rather than written smaller.
    views.setInt(id, "setMaxLines", if (' ' in source.name) 2 else 1)
    val background = if (source.isChosen) R.drawable.widget_button_chosen else R.drawable.widget_button
    views.setInt(id, "setBackgroundResource", background)
    views.setColor(id, "setTextColor", if (source.isChosen) R.color.widget_on_accent else R.color.widget_text)
    views.setCharSequence(id, "setStateDescription", if (source.isChosen) context.getString(R.string.chosen) else null)
    views.setTap(context, id, content, source.order, content.takesSource)
}

private fun RemoteViews.setTap(
    context: Context,
    @IdRes id: Int,
    content: WidgetContent,
    order: Order?,
    isEnabled: Boolean
) {
    setBoolean(id, "setEnabled", isEnabled)
    setFloat(id, "setAlpha", if (isEnabled) 1f else DISABLED_ALPHA)
    setOnClickPendingIntent(id, if (isEnabled) orderIntent(context, order, content.receiver) else null)
}

/** What every size has. */
private fun viewsWithButtons(context: Context, content: WidgetContent, @LayoutRes layout: Int): RemoteViews {
    val views = RemoteViews(context.packageName, layout)
    views.setOnClickPendingIntent(android.R.id.background, openAppIntent(context))

    fun button(@IdRes id: Int, @StringRes label: Int, order: Order?, isEnabled: Boolean) {
        views.setContentDescription(id, context.getString(label))
        views.setTap(context, id, content, order, isEnabled)
    }
    val hasReceiver = content.receiver != null
    button(R.id.widget_power, powerLabel(content.isOn), content.power, hasReceiver)
    button(R.id.widget_softer, R.string.softer, Order.Softer, content.takesVolume)
    button(R.id.widget_louder, R.string.louder, Order.Louder, content.takesVolume)
    button(R.id.widget_mute, muteLabel(content), content.mute, content.takesVolume)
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

@StringRes
private fun muteLabel(content: WidgetContent): Int = when {
    content.mute == null -> R.string.widget_look
    content.isMuted -> R.string.unmute
    else -> R.string.mute
}

private fun orderIntent(context: Context, order: Order?, receiver: String?): PendingIntent =
    PendingIntent.getForegroundService(
        context,
        0,
        ReceiverService.tapIntent(context, order, receiver),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )

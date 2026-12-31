package io.github.varitras.denoncontrol.ui

import android.content.Context
import android.text.format.DateUtils
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.receiver.Freshness
import io.github.varitras.denoncontrol.receiver.Overview

/** Why the values may not be those of now; `null` when there is nothing to say. */
fun freshnessText(overview: Overview, context: Context): String? = when (overview.freshness) {
    Freshness.Updating -> context.getString(R.string.updating)
    Freshness.Unreachable -> context.getString(R.string.receiver_unreachable)
    Freshness.Now, Freshness.Earlier -> null
}

/** The time the values are from, with the day as soon as nobody keeps them up to date. */
fun timeText(overview: Overview, context: Context): String? {
    val day = if (overview.freshness == Freshness.Now) 0 else DateUtils.FORMAT_SHOW_WEEKDAY
    val format = DateUtils.FORMAT_SHOW_TIME or DateUtils.FORMAT_ABBREV_ALL or day
    return overview.at?.let { DateUtils.formatDateTime(context, it, format) }
}

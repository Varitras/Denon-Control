package io.github.varitras.denoncontrol.receiver

import android.content.res.Resources
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.core.SourceView

private const val FAMILY_MARK = " - "
private const val DOLBY_AUDIO = "Dolby Audio$FAMILY_MARK"

/**
 * The sound format in short: `Dolby Atmos - TrueHD` is above all Atmos, while in `Dolby Audio - DD+`
 * the family says nothing.
 */
fun shortFormatName(full: String): String =
    if (full.startsWith(DOLBY_AUDIO)) full.removePrefix(DOLBY_AUDIO) else full.substringBefore(FAMILY_MARK)

/** The name set at the receiver, which has none for its streaming module. */
fun sourceName(source: SourceView, resources: Resources): String {
    val isNameless = source.name == source.token
    return when {
        source.followsMainZone -> resources.getString(R.string.source_follow_main)
        isNameless && source.kind == SourceKind.STREAMING -> resources.getString(R.string.source_streaming)
        else -> source.name
    }
}

/** Title or station, whichever there is; `null` for a source that tells neither. */
val PlayingView.heading: String? get() = title ?: station

package io.github.varitras.denoncontrol.receiver

import android.content.res.Resources
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.VideoValue

// What arrives and leaves in few words, for places outside the app.

/** `Dolby Atmos`, or that there is no signal; `null` until read. */
fun formatText(signal: SignalView, resources: Resources): String? = if (signal.format == Reading.NoSignal) {
    resources.getString(R.string.value_no_signal)
} else {
    signal.format.text?.let(::shortFormatName)
}

/** `7.1 → 7.1.4`. */
fun channelsText(signal: SignalView, resources: Resources): String? {
    if (signal.format == Reading.NoSignal) return null
    val arriving = signal.channelsIn.text
    val leaving = signal.channelsOut.text
    val isChanged = arriving != null && leaving != null && arriving != leaving
    return if (isChanged) resources.getString(R.string.value_converted, arriving, leaving) else arriving ?: leaving
}

/** `4K24 HDR10`. HDR only [hasLiveHdmi]: else it may have changed unnoticed. */
fun pictureText(signal: SignalView, hasLiveHdmi: Boolean): String? {
    if (signal.kind == SignalKind.NOTHING || signal.kind == SignalKind.SOUND_ONLY) return null
    val resolution = shownSide(signal.resolution) ?: return null
    return listOfNotNull(resolution, shownSide(signal.hdr).takeIf { hasLiveHdmi }).joinToString(" ")
}

private fun shownSide(value: VideoValue): String? = value.output.text ?: value.input.text

private val Reading.text: String? get() = (this as? Reading.Value)?.text

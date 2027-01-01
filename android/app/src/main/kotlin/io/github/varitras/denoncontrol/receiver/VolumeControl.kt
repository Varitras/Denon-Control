package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.VolumeScale
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.core.ZoneView
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The main zone's volume as the slider shows it, in decibels. */
data class VolumeState(
    /** Where the scale begins, 0 on the receiver's other one. */
    val minimum: Float,
    /** The highest one that needs no permission. */
    val quiet: Float = 0f,
    /** [quiet], or what the receiver takes at all where that is less. */
    val quietMaximum: Float = quiet,
    val step: Float = 0.5f,
    /** What the user asks for right now, else what the receiver told; `null` until read. */
    val decibels: Float? = null,
    /** How the receiver writes it; `null` while that is not known, and then there is no number to show. */
    val scale: VolumeScale? = VolumeScale.ABSOLUTE,
    val isMuted: Boolean? = null,
    /** Whether the receiver takes a volume now. */
    val canSet: Boolean = false,
    /** It stands at the highest volume that needs no permission, and louder ones exist. */
    val offersLoud: Boolean = false
)

/** A finger on Android's volume slider: the [lowest] volume since it began, and when it [last] moved. */
private data class Slide(val lowest: Float, val last: Long)

/**
 * Turns finger, keys and the receiver's reports into one volume. Everything runs on the main thread.
 *
 * [clock] counts milliseconds, [changed] is told of every new [state].
 */
class VolumeControl(
    private val link: ReceiverLink,
    private val scope: CoroutineScope,
    private val clock: () -> Long,
    private val report: (CommandOutcome) -> Unit,
    private val changed: () -> Unit
) {
    private var zone: ZoneView? = null
    private var scale: VolumeScale? = null
    private var isUp = false
    private var isLoudAllowed = false

    /** What the user asks for; `null` while the receiver's own value is shown. */
    private var wanted: Float? = null

    /** Counts what was asked for, so that only the answer to the newest matters. */
    private var request = 0
    private var isAnswered = false
    private var isDragging = false

    /** The finger's place between two steps of the receiver. */
    private var dragged = 0f
    private var lastKeyStep = 0L

    private var stepFromOutside: Job? = null

    /** Where the last step from outside ended, until the receiver has told it. */
    private var steppedTo: Float? = null

    /** The finger on Android's slider; `null` once nothing can be set any more. */
    private var slide: Slide? = null

    val state: VolumeState
        get() {
            val shown = wanted ?: zone?.volume
            return VolumeState(
                minimum = link.volumeLimits.minimum,
                quiet = quiet,
                quietMaximum = minOf(maximum, quiet),
                step = zone?.step ?: MAIN_ZONE_STEP,
                decibels = shown,
                scale = scale,
                isMuted = zone?.muted,
                canSet = canSet,
                offersLoud = canSet && !isLoudAllowed && shown != null && shown >= quiet && maximum > quiet
            )
        }

    private val quiet get() = link.volumeLimits.quiet
    private val maximum get() = zone?.maximum ?: quiet
    private val limit get() = if (isLoudAllowed) maximum else minOf(maximum, quiet)

    private val canSet: Boolean
        get() {
            val zone = zone ?: return false
            return isUp && zone.takesCommands && zone.power == true && zone.volume != null
        }

    fun follow(view: ReceiverView?, isUp: Boolean) {
        if (!isUp || view?.main?.volume != zone?.volume) steppedTo = null
        zone = view?.main
        scale = view?.volumeScale
        this.isUp = isUp
        if (!isUp) {
            endLoud()
            // Its answer may never come.
            stepFromOutside?.cancel()
        }
        if (!canSet) {
            forgetWanted()
            slide = null
        }
        zone?.volume?.let(::lowerSlide)
        if (!isDragging && isAnswered && wanted == zone?.volume) forgetWanted()
    }

    /** A drag starts from the volume shown, wherever the finger is. */
    fun startDrag() {
        dragged = state.decibels ?: return
        isDragging = true
    }

    fun drag(byDecibels: Float) {
        if (!isDragging || !canSet) return
        // A volume set louder at the receiver itself stays where it is until the finger comes down
        // to what needs no permission.
        val top = maxOf(limit, dragged)
        dragged = (dragged + byDecibels).coerceIn(link.volumeLimits.minimum, top)
        if (dragged <= limit) want(dragged)
    }

    fun endDrag() {
        isDragging = false
        if (isAnswered) settle()
    }

    /** One value, for a screen reader. */
    fun set(decibels: Float) {
        if (canSet) want(decibels.coerceIn(link.volumeLimits.minimum, limit))
    }

    /**
     * A volume key went down or, with [isHeld], still is. `false` when the receiver takes no volume:
     * then the key is the phone's.
     */
    fun pressKey(isUpKey: Boolean, isHeld: Boolean): Boolean {
        val shown = state.decibels
        if (!canSet || shown == null) return false
        val isAtEnd = if (isUpKey) shown >= limit else shown <= link.volumeLimits.minimum
        when {
            isAtEnd -> Unit
            isHeld -> stepHeldKey(shown, isUpKey)
            else -> stepOnce(isUpKey)
        }
        return true
    }

    /**
     * One step for somebody who does not see the app: never louder than what needs no permission,
     * and none while the one before is under way, so that nothing goes on after a key was let go.
     */
    fun stepFromOutside(isUp: Boolean) {
        val before = zone ?: return
        val from = steppedTo ?: before.volume ?: return
        val isAtEnd = if (isUp) from >= minOf(maximum, quiet) else from <= link.volumeLimits.minimum
        if (!canSet || isAtEnd || stepFromOutside?.isActive == true) return
        forgetWanted()
        stepFromOutside = scope.launch {
            val outcome = link.stepVolume(ZoneId.MAIN, isUp)
            val isStillUntold = zone?.volume == before.volume
            if (outcome == CommandOutcome.Confirmed && isStillUntold) {
                steppedTo = from + if (isUp) before.step else -before.step
            }
            report(outcome)
        }
    }

    /**
     * A finger on Android's own volume slider. A tap jumps to its place there, so one movement ends
     * a little above the lowest volume since it began, and never louder than what needs no permission.
     */
    fun slideFromOutside(step: Int) {
        val shown = state
        val from = shown.decibels?.takeIf { shown.canSet } ?: return
        val now = clock()
        val isSameMovement = slide?.let { now - it.last < SLIDE_PAUSE } == true
        val before = if (isSameMovement) slide?.lowest else zone?.volume
        val lowest = minOf(from, before ?: from)
        steppedTo = null
        val loudest = minOf(shown.quietMaximum, lowest + LOUDER_AT_ONCE)
        val wanted = (shown.minimum + step * shown.step).coerceIn(shown.minimum, loudest)
        slide = Slide(minOf(lowest, wanted), now)
        want(wanted)
    }

    private fun lowerSlide(volume: Float) {
        slide = slide?.let { it.copy(lowest = minOf(it.lowest, volume)) }
    }

    private fun stepOnce(isUpKey: Boolean) {
        forgetWanted()
        lastKeyStep = clock()
        scope.launch { report(link.stepVolume(ZoneId.MAIN, isUpKey)) }
    }

    /** Android repeats a held key far more often than the line to the receiver takes. */
    private fun stepHeldKey(shown: Float, isUpKey: Boolean) {
        val now = clock()
        if (now - lastKeyStep < HELD_KEY_INTERVAL) return
        lastKeyStep = now
        val next = if (isUpKey) shown + HELD_KEY_STEP else shown - HELD_KEY_STEP
        // Louder than allowed only when the receiver's own knob went there; down is then one step.
        if (next > limit && !isUpKey) return stepOnce(false)
        want(next.coerceIn(link.volumeLimits.minimum, limit))
    }

    fun allowLoud() {
        isLoudAllowed = true
        link.setLoudAllowed(true)
        changed()
    }

    fun endLoud() {
        if (!isLoudAllowed) return
        isLoudAllowed = false
        link.setLoudAllowed(false)
        changed()
    }

    private fun want(decibels: Float) {
        val step = zone?.step ?: return
        val value = (decibels / step).roundToInt() * step
        if (value == state.decibels) return
        wanted = value
        isAnswered = false
        val mine = ++request
        scope.launch {
            val outcome = link.setVolumeDragging(ZoneId.MAIN, value)
            report(outcome)
            if (mine == request) answered(outcome)
        }
        changed()
    }

    private fun answered(outcome: CommandOutcome) {
        isAnswered = true
        val isTaken = outcome is CommandOutcome.Confirmed || outcome is CommandOutcome.AlreadySet
        if (isDragging) return
        if (isTaken) settle() else showReceiver()
    }

    /** The report with the new value comes a little after the answer; until then the old one would flash up. */
    private fun settle() {
        if (wanted == zone?.volume) return showReceiver()
        val mine = request
        scope.launch {
            delay(REPORT_GRACE)
            if (mine == request && !isDragging) showReceiver()
        }
    }

    private fun showReceiver() {
        forgetWanted()
        changed()
    }

    private fun forgetWanted() {
        wanted = null
        isAnswered = false
        request++
    }

    private companion object {
        /** Decibels, until the receiver has told its own. */
        const val MAIN_ZONE_STEP = 0.5f

        /** Milliseconds. Four steps a second leave the line to the receiver free for others. */
        const val HELD_KEY_INTERVAL = 250L
        const val HELD_KEY_STEP = 1f

        /** Milliseconds. */
        const val REPORT_GRACE = 300L

        /** Decibels above the lowest volume of one movement on Android's slider. */
        const val LOUDER_AT_ONCE = 5f

        /** Milliseconds without a new place, after which the next one is another movement. */
        const val SLIDE_PAUSE = 1_000L
    }
}

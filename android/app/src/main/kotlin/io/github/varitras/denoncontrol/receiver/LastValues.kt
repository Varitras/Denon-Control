package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.SoundView
import io.github.varitras.denoncontrol.core.VideoValue
import io.github.varitras.denoncontrol.core.ZoneView

/**
 * A new connection reads its values one after the other. Until it has one, the last known stands in
 * from [before]. What can be done is always that of now.
 */
fun ReceiverView.completedFrom(before: ReceiverView): ReceiverView {
    val isSameSource = main.source == null || main.source.token == before.main.source?.token
    return copy(
        model = model ?: before.model,
        // Told together with the volume; before, the library reports one of the two all the same.
        volumeScale = if (main.volume == null) before.volumeScale else volumeScale,
        main = main.completedFrom(before.main),
        zone2 = zone2?.let { now -> before.zone2?.let(now::completedFrom) ?: now } ?: before.zone2,
        sources = sources.ifEmpty { before.sources },
        sound = sound.completedFrom(before.sound),
        signal = signal.completedFrom(before.signal),
        playing = playing ?: before.playing.takeIf { isSameSource },
        history = history.ifEmpty { before.history },
        quickSelects = quickSelects.ifEmpty { before.quickSelects },
        televisions = televisions.ifEmpty { before.televisions },
        hasDirac = if (model == null) before.hasDirac else hasDirac
    )
}

private fun ZoneView.completedFrom(before: ZoneView) = copy(
    power = power ?: before.power,
    volume = volume ?: before.volume,
    maximum = if (volume == null) before.maximum else maximum,
    fixedVolume = fixedVolume ?: before.fixedVolume,
    muted = muted ?: before.muted,
    source = source ?: before.source,
    sleep = if (sleep == SleepView.Unknown) before.sleep else sleep,
    quickSelect = quickSelect ?: before.quickSelect,
    // A step from an old volume could end anywhere.
    takesCommands = takesCommands && volume != null
)

private fun SoundView.completedFrom(before: SoundView): SoundView {
    if (mode == null) return before
    // Without its menu the receiver tells the mode by a code in capitals.
    val isSameMode = menu.isEmpty() && mode.equals(before.mode, ignoreCase = true)
    return copy(
        mode = if (isSameMode) before.mode else mode,
        category = category ?: before.category,
        menu = menu.ifEmpty { before.menu },
        room = room.completedFrom(before.room)
    )
}

private fun RoomCorrection.completedFrom(before: RoomCorrection): RoomCorrection {
    if (this == RoomCorrection.Unknown) return before
    if (this !is RoomCorrection.Dirac || before !is RoomCorrection.Dirac) return this
    val names = before.slots.associate { it.slot to it.name }
    return copy(
        slots = slots.map { it.copy(name = it.name ?: names[it.slot]) }.ifEmpty { before.slots },
        active = if (active == DiracActive.Unknown) before.active else active
    )
}

private fun SignalView.completedFrom(before: SignalView) = copy(
    format = format.or(before.format),
    sampleRate = sampleRate.or(before.sampleRate),
    layout = layout.or(before.layout),
    channelsIn = channelsIn.or(before.channelsIn),
    channelsOut = channelsOut.or(before.channelsOut),
    speakers = speakers.ifEmpty { before.speakers },
    skippedSpeakers = if (speakers.isEmpty()) before.skippedSpeakers else skippedSpeakers,
    resolution = resolution.or(before.resolution),
    hdr = hdr.or(before.hdr),
    colourSpace = colourSpace.or(before.colourSpace),
    colourDepth = colourDepth.or(before.colourDepth),
    colorimetry = colorimetry.or(before.colorimetry),
    kind = if (kind == SignalKind.UNKNOWN) before.kind else kind
)

private fun Reading.or(before: Reading) = if (this == Reading.Unknown) before else this

private fun VideoValue.or(before: VideoValue) =
    if (input == Reading.Unknown && output == Reading.Unknown) before else this

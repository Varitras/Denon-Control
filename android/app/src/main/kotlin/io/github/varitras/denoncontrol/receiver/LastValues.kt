package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.SoundView
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.core.VideoValue
import io.github.varitras.denoncontrol.core.ZoneView

/**
 * A new connection reads its values one after the other, and until it has one, the last known stands
 * in from [before]. Once it is online its values look like those of now, so from then on only names
 * and lists do that, and the title, which the app greys while it is an old one. What can be done is
 * always that of now.
 */
fun ReceiverView.completedFrom(before: ReceiverView): ReceiverView {
    val isSameSource = main.source == null || main.source.token == before.main.source?.token
    val named = writtenAs(before).copy(
        sources = sources.ifEmpty { before.sources },
        sound = sound.namedFrom(before.sound),
        playing = playing ?: before.playing.takeIf { isSameSource },
        history = history.ifEmpty { before.history },
        quickSelects = quickSelects.ifEmpty { before.quickSelects },
        televisions = televisions.ifEmpty { before.televisions }
    )
    if (connection == Connection.Online) return named
    return named.copy(
        model = model ?: before.model,
        main = named.main.completedFrom(before.main),
        zone2 = zone2?.let { now -> before.zone2?.let(now::completedFrom) ?: now } ?: before.zone2,
        sound = named.sound.completedFrom(before.sound),
        signal = signal.completedFrom(before.signal),
        hasDirac = if (model == null) before.hasDirac else hasDirac
    )
}

private fun ZoneView.completedFrom(before: ZoneView) = copy(
    power = power ?: before.power,
    volume = volume ?: before.volume,
    maximum = if (volume == null) before.maximum else maximum,
    fixedVolume = fixedVolume ?: before.fixedVolume,
    // With the volume the main zone can be controlled, and what is shown then is that of now.
    muted = muted ?: before.muted.takeIf { volume == null },
    source = source?.namedFrom(listOfNotNull(before.source)) ?: before.source,
    sleep = if (sleep == SleepView.Unknown) before.sleep else sleep,
    quickSelect = quickSelect ?: before.quickSelect,
    // A step from an old volume could end anywhere.
    takesCommands = takesCommands && volume != null
)

/** The receiver tells the names it gave its sources a little later than the source. */
private fun SourceView.namedFrom(known: List<SourceView>) =
    if (name == token) known.find { it.token == token } ?: this else this

/** What was told, with nothing [before] had but how things are called and written. */
fun ReceiverView.writtenAs(before: ReceiverView): ReceiverView {
    val knownSources = listOfNotNull(before.main.source) + before.sources
    return copy(
        volumeScale = volumeScale ?: before.volumeScale,
        main = main.copy(source = main.source?.namedFrom(knownSources))
    )
}

private fun SoundView.namedFrom(before: SoundView): SoundView {
    // Without its menu the receiver tells the mode by a code in capitals.
    val isSameMode = menu.isEmpty() && mode != null && mode.equals(before.mode, ignoreCase = true)
    val named = copy(room = room.namedFrom(before.room))
    if (!isSameMode) return named
    return named.copy(mode = before.mode, category = category ?: before.category, menu = before.menu)
}

private fun SoundView.completedFrom(before: SoundView): SoundView {
    if (mode == null) return before
    return copy(
        category = category ?: before.category,
        menu = menu.ifEmpty { before.menu },
        room = room.completedFrom(before.room)
    )
}

private fun RoomCorrection.namedFrom(before: RoomCorrection): RoomCorrection {
    if (this !is RoomCorrection.Dirac || before !is RoomCorrection.Dirac) return this
    val names = before.slots.associate { it.slot to it.name }
    return copy(slots = slots.map { it.copy(name = it.name ?: names[it.slot]) }.ifEmpty { before.slots })
}

private fun RoomCorrection.completedFrom(before: RoomCorrection): RoomCorrection {
    if (this == RoomCorrection.Unknown) return before
    if (this !is RoomCorrection.Dirac || before !is RoomCorrection.Dirac) return this
    return copy(active = if (active == DiracActive.Unknown) before.active else active)
}

private fun SignalView.completedFrom(before: SignalView) = copy(
    format = format.or(before.format),
    sampleRate = sampleRate.or(before.sampleRate),
    layout = layout.or(before.layout),
    channelsIn = channelsIn.or(before.channelsIn),
    channelsOut = channelsOut.or(before.channelsOut),
    arriving = if (channelsIn == Reading.Unknown) before.arriving else arriving,
    speakers = if (channelsOut == Reading.Unknown) before.speakers else speakers,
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

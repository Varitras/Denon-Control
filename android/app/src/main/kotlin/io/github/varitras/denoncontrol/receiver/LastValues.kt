package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.ChannelLevelView
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.CurvesState
import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.EqualizerView
import io.github.varitras.denoncontrol.core.LevelView
import io.github.varitras.denoncontrol.core.QuickSelectView
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SettingValue
import io.github.varitras.denoncontrol.core.SettingView
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.SoundModeChoice
import io.github.varitras.denoncontrol.core.SoundView
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.core.VideoValue
import io.github.varitras.denoncontrol.core.ZoneView

/**
 * A new connection reads its values one after the other, and until it has one, the last known stands
 * in from [before]. Once it is online its values look like those of now, so from then on only names,
 * lists, which settings the sound mode offers and whether zone 2 takes a volume do that, and the title, which the app greys while it is
 * an old one. What can be done is always that of now.
 */
fun ReceiverView.completedFrom(before: ReceiverView): ReceiverView =
    if (connection == Connection.Online) namedFrom(before) else filledFrom(before)

private fun ReceiverView.namedFrom(before: ReceiverView): ReceiverView {
    val isSameSource = main.source == null || main.source.token == before.main.source?.token
    return writtenAs(before).copy(
        zone2 = zone2?.copy(fixedVolume = zone2.fixedVolume ?: before.zone2?.fixedVolume),
        sources = sources.ifEmpty { before.sources },
        sound = sound.namedFrom(before.sound),
        playing = playing ?: before.playing.takeIf { isSameSource },
        history = history.ifEmpty { before.history },
        quickSelects = quickSelects.namedFrom(before.quickSelects),
        settings = settings.offeredAs(before.settings),
        televisions = televisions.ifEmpty { before.televisions }
    )
}

/**
 * All that is known, whether it was told on this connection or before: what the app keeps. As long
 * as not everything was read, a gap says nothing. The zones and the signal are read before the
 * receiver is online.
 */
fun ReceiverView.filledFrom(before: ReceiverView): ReceiverView {
    val named = namedFrom(before)
    if (connection == Connection.Online) {
        return named.copy(
            sound = named.sound.completedFrom(before.sound),
            settings = named.settings.filledFrom(before.settings)
        )
    }
    return named.copy(
        model = model ?: before.model,
        main = named.main.completedFrom(before.main),
        zone2 = zone2?.let { now -> before.zone2?.let(now::completedFrom) ?: now } ?: before.zone2,
        sound = named.sound.completedFrom(before.sound),
        signal = signal.completedFrom(before.signal),
        // Which settings there are only the model tells.
        settings = if (model == null) before.settings.locked() else named.settings.filledFrom(before.settings),
        equalizer = equalizer?.filledFrom(before.equalizer) ?: before.equalizer?.locked().takeIf { model == null },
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

private fun List<QuickSelectView>.namedFrom(before: List<QuickSelectView>): List<QuickSelectView> {
    val names = before.associate { it.slot to it.name }
    return map { it.copy(name = it.name ?: names[it.slot]) }.ifEmpty { before }
}

/** Whether the receiver has told it, see [SoundModeChoice]. */
private val List<SoundModeChoice>.isOwn get() = any { it.category != null }

private fun SoundView.namedFrom(before: SoundView): SoundView {
    // Until its menu is there, the receiver tells the mode by a code in capitals, and the library
    // offers the modes that every receiver has, without their group.
    val isSameMode = !menu.isOwn && mode != null && mode.equals(before.mode, ignoreCase = true)
    val named = copy(room = room.namedFrom(before.room))
    if (!isSameMode) return named
    return named.copy(mode = before.mode, category = category ?: before.category, menu = before.menu)
}

private fun SoundView.completedFrom(before: SoundView): SoundView {
    if (mode == null) return before.copy(channels = before.channels.locked())
    return copy(
        // With the same mode they were taken over already.
        menu = if (menu.isOwn || !before.menu.isOwn) menu else before.menu.map { it.copy(active = false) },
        room = room.completedFrom(before.room),
        toneControl = toneControl ?: before.toneControl,
        bass = bass.filledFrom(before.bass),
        treble = treble.filledFrom(before.treble),
        subwoofers = subwoofers.filledFrom(before.subwoofers),
        channels = channels.filledFrom(before.channels)
    )
}

private fun LevelView.filledFrom(before: LevelView) = copy(value = value ?: before.value)

private fun List<LevelView>.filledFrom(before: List<LevelView>) =
    mapIndexed { index, level -> before.getOrNull(index)?.let(level::filledFrom) ?: level }.ifEmpty { before }

@JvmName("channelsLocked")
private fun List<ChannelLevelView>.locked() = map { it.copy(level = it.level.copy(block = BlockReason.OFFLINE)) }

@JvmName("channelsFilledFrom")
private fun List<ChannelLevelView>.filledFrom(before: List<ChannelLevelView>): List<ChannelLevelView> {
    if (isEmpty()) return before.locked()
    val known = before.associateBy(ChannelLevelView::channel)
    return map { row -> row.copy(level = known[row.channel]?.level?.let(row.level::filledFrom) ?: row.level) }
}

private fun List<SettingView>.locked() = map { it.copy(block = BlockReason.OFFLINE) }

/** What the sound mode offered last, or a list of it would come and go with every connection. */
private fun List<SettingView>.offeredAs(before: List<SettingView>): List<SettingView> {
    val last = before.associate { it.id to it.isOffered }
    return map { it.copy(isOffered = it.isOffered ?: last[it.id]) }
}

/** A setting of which nothing is known now is left out when the receiver did not have it before. */
@JvmName("settingsFilledFrom")
private fun List<SettingView>.filledFrom(before: List<SettingView>): List<SettingView> {
    if (isEmpty() || before.isEmpty()) return ifEmpty { before.locked() }
    val known = before.associate { it.id to it.value }
    return mapNotNull { setting ->
        if (setting.value.isKnown) setting else known[setting.id]?.let { setting.copy(value = it) }
    }
}

val SettingValue.isKnown
    get() = when (this) {
        is SettingValue.Switch -> on != null
        is SettingValue.Choice -> chosen != null
        is SettingValue.Number -> value != null
    }

private fun EqualizerView.locked() = copy(state = CurvesState.NOT_READ, block = BlockReason.OFFLINE)

private fun EqualizerView.filledFrom(before: EqualizerView?) =
    copy(curves = curves.ifEmpty { before?.curves.orEmpty() })

private fun RoomCorrection.namedFrom(before: RoomCorrection): RoomCorrection {
    if (this !is RoomCorrection.Dirac || before !is RoomCorrection.Dirac) return this
    val names = before.slots.associate { it.slot to it.name }
    return copy(slots = slots.map { it.copy(name = it.name ?: names[it.slot]) }.ifEmpty { before.slots })
}

private fun RoomCorrection.completedFrom(before: RoomCorrection): RoomCorrection {
    if (this == RoomCorrection.Unknown) return before
    if (this is RoomCorrection.Audyssey && before is RoomCorrection.Audyssey) {
        return copy(mode = mode ?: before.mode, calibrated = calibrated ?: before.calibrated)
    }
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

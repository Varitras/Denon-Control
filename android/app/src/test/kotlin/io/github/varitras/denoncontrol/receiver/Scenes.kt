package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.CurvesState
import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.DiracChoice
import io.github.varitras.denoncontrol.core.EqualizerCurveView
import io.github.varitras.denoncontrol.core.EqualizerSpeakerChoice
import io.github.varitras.denoncontrol.core.EqualizerView
import io.github.varitras.denoncontrol.core.GridCellView
import io.github.varitras.denoncontrol.core.Headphones
import io.github.varitras.denoncontrol.core.HistoryEntry
import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.core.QueueItem
import io.github.varitras.denoncontrol.core.QuickSelectView
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RepeatMode
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingOption
import io.github.varitras.denoncontrol.core.SettingUnit
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.core.SoundModeChoice
import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.core.TelevisionView
import io.github.varitras.denoncontrol.core.VideoValue

private val none = VideoValue(Reading.NoSignal, Reading.NoSignal, isConverted = false)
private val unknown = VideoValue(Reading.Unknown, Reading.Unknown, isConverted = false)

fun converted(from: String, to: String) = VideoValue(value(from), value(to), isConverted = true)

private fun cell(label: String, row: Int, column: Int, isActive: Boolean) =
    GridCellView(label, row.toUByte(), column.toUByte(), isActive)

private val arriving = listOf(
    cell("FHL", 0, 0, isActive = false),
    cell("LFE", 0, 1, isActive = true),
    cell("FHR", 0, 4, isActive = false),
    cell("FL", 1, 1, isActive = true),
    cell("C", 1, 2, isActive = true),
    cell("FR", 1, 3, isActive = true),
    cell("SL", 2, 1, isActive = true),
    cell("SR", 2, 3, isActive = true)
)

private val speakers = listOf(
    cell("TFL", 0, 0, isActive = false),
    cell("SW", 0, 1, isActive = true),
    cell("TFR", 0, 4, isActive = false),
    cell("FWL", 1, 0, isActive = true),
    cell("FL", 1, 1, isActive = true),
    cell("C", 1, 2, isActive = true),
    cell("FR", 1, 3, isActive = true),
    cell("FWR", 1, 4, isActive = true)
)

private fun history(vararg entries: Pair<String, String>) = entries.mapIndexed { index, (format, resolution) ->
    HistoryEntry(
        1_798_000_000_000u - index.toULong() * 60_000u,
        value(format),
        value("7.1"),
        value("48 kHz"),
        value(resolution)
    )
}

private fun dirac(vararg names: String?) = RoomCorrection.Dirac(
    names.mapIndexed { index, name -> DiracChoice((index + 1).toUByte(), name, hasFilter = name != null) },
    DiracActive.Slot(1u)
)

private val inputs = listOf(
    source("SAT/CBL", SourceKind.TELEVISION, "CBL/SAT"),
    source("MPLAY", name = "Media Player"),
    source("GAME1", SourceKind.GAME, "Game"),
    source("TV", SourceKind.TELEVISION, "TV Audio"),
    source("NET", SourceKind.STREAMING),
    source("PHONO", SourceKind.TURNTABLE, "Phono")
)

private fun ReceiverView.playedBy(source: SourceView) = copy(main = main.copy(source = source))

fun queueItem(number: Int, isCurrent: Boolean = false, canPlayNext: Boolean = !isCurrent) = QueueItem(
    number.toLong(),
    "Title $number",
    "Nora Vale",
    "North Window",
    isCurrent,
    canPlayNext,
    canMoveToEnd = true
)

private val intensities = arrayOf(SettingOption.Off, SettingOption.Low, SettingOption.Medium, SettingOption.High)

private val deviceSettings = listOf(
    choiceSetting(
        SettingId.DIMMER,
        SettingOption.Bright,
        SettingOption.Bright,
        SettingOption.Dim,
        SettingOption.Dark,
        SettingOption.Off
    ),
    choiceSetting(
        SettingId.HDMI_MONITOR,
        SettingOption.First,
        SettingOption.Automatic,
        SettingOption.First,
        SettingOption.Second
    )
)

private fun filmAndSpeech(block: BlockReason?) = listOf(
    choiceSetting(
        SettingId.DYNAMIC_COMPRESSION,
        SettingOption.Automatic,
        SettingOption.Off,
        SettingOption.Automatic,
        SettingOption.Low,
        SettingOption.Medium,
        SettingOption.High,
        block = block
    ),
    switchSetting(SettingId.CINEMA_EQ, false, block),
    switchSetting(SettingId.LOUDNESS_MANAGEMENT, true, block),
    numberSetting(SettingId.AUDIO_DELAY, 43, 0..500, SettingUnit.MILLISECONDS)
)

/** Of a receiver with Dirac, which is on. */
private val diracSettings = listOf(choiceSetting(SettingId.DIALOGUE_ENHANCER, SettingOption.Low, *intensities)) +
    filmAndSpeech(block = null) + listOf(
        switchSetting(SettingId.HEADPHONE_EQ, false, BlockReason.HEADPHONES_MISSING),
        choiceSetting(
            SettingId.IMAX_HIGH_PASS,
            SettingOption.Hertz(80u),
            *listOf(40, 60, 70, 80, 90, 100, 110, 120, 150, 180, 200, 250)
                .map { SettingOption.Hertz(it.toUShort()) }
                .toTypedArray()
        ),
        numberSetting(SettingId.EFFECT_LEVEL, 10, 1..15, SettingUnit.DECIBELS),
        choiceSetting(
            SettingId.RESTORER,
            SettingOption.Off,
            *intensities,
            block = BlockReason.NOT_FOR_THIS_SIGNAL
        ),
        switchSetting(SettingId.CENTER_SPREAD, false),
        switchSetting(SettingId.GRAPHIC_EQ, false, BlockReason.DIRAC_ON),
        choiceSetting(SettingId.SPEAKER_PRESET, SettingOption.First, SettingOption.First, SettingOption.Second)
    ) + deviceSettings + listOf(
        switchSetting(SettingId.BLUETOOTH_TRANSMITTER, false),
        choiceSetting(
            SettingId.BLUETOOTH_OUTPUT,
            SettingOption.WithSpeakers,
            SettingOption.WithSpeakers,
            SettingOption.BluetoothOnly,
            block = BlockReason.BLUETOOTH_TRANSMITTER_OFF
        )
    )

/** Of a receiver with Audyssey; [block] holds for all of it. */
fun audysseySettings(block: BlockReason? = null, isDynamicEqOn: Boolean = true) = listOf(
    choiceSetting(
        SettingId.MULT_EQ,
        SettingOption.Audyssey,
        SettingOption.Audyssey,
        SettingOption.BypassLeftRight,
        SettingOption.Flat,
        SettingOption.Off,
        block = block
    ),
    switchSetting(SettingId.DYNAMIC_EQ, isDynamicEqOn, block),
    choiceSetting(
        SettingId.REFERENCE_LEVEL,
        SettingOption.Decibels(0u),
        *listOf(0, 5, 10, 15).map { SettingOption.Decibels(it.toUByte()) }.toTypedArray(),
        block = block ?: BlockReason.DYNAMIC_EQ_OFF.takeIf { !isDynamicEqOn }
    ),
    choiceSetting(
        SettingId.DYNAMIC_VOLUME,
        SettingOption.Medium,
        SettingOption.Off,
        SettingOption.Light,
        SettingOption.Medium,
        SettingOption.Heavy,
        block = block
    )
)

/** One for all speakers, for each pair and for each speaker; [bands] is the curve of the front pair. */
fun equalizer(
    bands: List<Int> = List(9) { 0 },
    block: BlockReason? = null,
    state: CurvesState = CurvesState.READ,
    reading: ULong = 7u
): EqualizerView {
    val flat = List(9) { 0 }
    fun pair(group: String, bands: List<Int> = flat) =
        EqualizerCurveView(EqualizerSpeakerChoice.Pair(group), bands, differs = false)
    val pairs = listOf(pair("FRO", bands), pair("CEN"), pair("SUA"), pair("SBK"), pair("TFR"))
    val single = listOf("FL", "C", "FR", "SL", "SR", "SBL", "SBR", "TFL", "TFR").map {
        EqualizerCurveView(EqualizerSpeakerChoice.Single(it), if (it.startsWith("F")) bands else flat, false)
    }
    val all = EqualizerCurveView(EqualizerSpeakerChoice.All, bands, differs = bands != flat)
    return EqualizerView(
        state = state,
        reading = reading,
        bandHertz = listOf(63, 125, 250, 500, 1_000, 2_000, 4_000, 8_000, 16_000).map { it.toUShort() },
        minimum = -200,
        maximum = 60,
        step = 5,
        curves = listOf(all) + pairs + single,
        block = block
    )
}

/** The scenes of the simulator, with every part of the receiver there. */
object Scenes {
    val film: ReceiverView = receiverView().run {
        copy(
            zone2 = main.copy(
                power = true,
                volume = -40f,
                step = 1f,
                source = source("MPLAY", name = "Media Player").copy(followsMainZone = true)
            ),
            main = main.copy(sleep = SleepView.Minutes(90u), quickSelect = 1u),
            sources = inputs,
            sound = sound.copy(
                mode = "Dolby Atmos",
                category = SoundCategory.MOVIE,
                menu = listOf(
                    SoundModeChoice(SoundCategory.MOVIE, "Dolby Atmos", active = true),
                    SoundModeChoice(SoundCategory.MUSIC, "Stereo", active = false)
                ),
                room = dirac("Sofa", "Whole room", null),
                toneControl = true,
                bass = level(2f),
                treble = level(-1f),
                subwoofers = listOf(level(-3.5f, step = 0.5f), level(0f, step = 0.5f)),
                channels = listOf("FL", "C", "FR", "SL", "SR", "TFL", "TFR").map {
                    channel(it, value = null, BlockReason.DIRAC_ON)
                }
            ),
            settings = diracSettings,
            equalizer = equalizer(listOf(0, 40, 0, -125, 0, 0, 30, 60, 0), BlockReason.DIRAC_ON),
            signal = signal.copy(
                format = value("Dolby Atmos - TrueHD"),
                resolution = unchanged("4K24"),
                arriving = arriving,
                speakers = speakers
            ),
            history = history(
                "Dolby Atmos - TrueHD" to "4K24",
                "PCM" to "1080p60",
                "Dolby Audio - DD+" to "1080p60",
                "DTS-HD" to "4K24"
            ),
            quickSelects = (1..4).map { QuickSelectView(it.toUByte(), name = null) },
            televisions = listOf(
                TelevisionView(1u, "4K120", listOf("HDR10", "HLG", "Dolby Vision", "HDR10+"), "40Gbps"),
                TelevisionView(2u, null, emptyList(), null)
            )
        )
    }

    val game: ReceiverView = film.playedBy(inputs[2]).run {
        copy(
            sound = sound.copy(category = SoundCategory.GAME, mode = "Multi Ch In", room = dirac(null, null)),
            signal = signal.copy(
                format = value("PCM"),
                channelsOut = value("7.1"),
                resolution = converted("1080p60", "4K60"),
                hdr = unknown,
                colourSpace = converted("RGB", "YCbCr 4:4:4"),
                colourDepth = unchanged("8 bit"),
                colorimetry = unknown
            ),
            headphones = Headphones.BLUETOOTH,
            quickSelects = listOf("Kino", "Musik", "Spielen", "Nacht").mapIndexed { index, name ->
                QuickSelectView((index + 1).toUByte(), name)
            }
        )
    }

    val television: ReceiverView = film.playedBy(inputs[3]).run {
        copy(
            zone2 = zone2?.copy(power = false),
            main = main.copy(sleep = SleepView.Off),
            sound = sound.copy(
                room = RoomCorrection.Audyssey("AUDYSSEY", calibrated = false),
                toneControl = false,
                bass = level(2f, BlockReason.TONE_CONTROL_OFF),
                treble = level(-1f, BlockReason.TONE_CONTROL_OFF),
                subwoofers = listOf(level(-3.5f, step = 0.5f)),
                channels = listOf(channel("FL", 1.5f), channel("C", value = null), channel("FR", -2f))
            ),
            settings = filmAndSpeech(BlockReason.NOT_FOR_THIS_SIGNAL) +
                switchSetting(SettingId.GRAPHIC_EQ, false, BlockReason.MULT_EQ_ON) +
                audysseySettings(BlockReason.NOT_CALIBRATED) + deviceSettings,
            equalizer = equalizer(block = BlockReason.MULT_EQ_ON),
            signal = signal.copy(
                format = value("Dolby Audio - DD+"),
                kind = SignalKind.SOUND_ONLY,
                resolution = none,
                hdr = none,
                colourSpace = none,
                colourDepth = none,
                colorimetry = none
            ),
            headphones = Headphones.PLUGGED_IN,
            history = emptyList()
        )
    }

    /** An HDMI source whose player is off. */
    val playerOff: ReceiverView = film.playedBy(inputs[1]).run {
        copy(
            signal = signal.copy(
                format = Reading.NoSignal,
                sampleRate = Reading.NoSignal,
                channelsIn = Reading.NoSignal,
                kind = SignalKind.NOTHING,
                resolution = none,
                hdr = none,
                colourSpace = none,
                colourDepth = none,
                colorimetry = none
            )
        )
    }

    val music: ReceiverView = television.playedBy(inputs[4]).run {
        copy(
            headphones = Headphones.NONE,
            sound = sound.copy(category = SoundCategory.MUSIC, mode = "Stereo", room = dirac("Sofa")),
            signal = signal.copy(
                format = value("PCM"),
                sampleRate = value("44.1 kHz"),
                channelsIn = value("2.0"),
                channelsOut = value("2.1")
            ),
            playing = song("Paper Boats").copy(
                artist = "Nora Vale",
                album = "North Window",
                positionMs = 60_000u,
                durationMs = 180_000u,
                canSeek = true,
                titleNumber = 1u,
                service = "Example Music",
                repeat = RepeatMode.OFF,
                shuffle = false,
                queue = (1..8).map { queueItem(it, isCurrent = it == 2, canPlayNext = it !in 2..3) },
                queueTotal = 20u,
                queueComplete = false
            )
        )
    }

    /** A station has no album, no end and nothing to skip. */
    val station: ReceiverView = music.copy(
        playing = song(
            "The Evening Programme"
        ).copy(station = "Radio North", service = "Example Radio", canSkip = false)
    )

    /** HEOS is the source, and there is nothing it plays. */
    val waitingForMusic: ReceiverView = music.copy(
        playing = song("").copy(title = null, state = PlayingState.STOPPED)
    )

    /** Read not one value yet. */
    val nothing: ReceiverView = receiverView().run {
        copy(
            model = null,
            main = main.copy(source = null, sleep = SleepView.Unknown),
            sources = emptyList(),
            sound = sound.copy(mode = null, room = RoomCorrection.Unknown),
            signal = signal.copy(
                format = Reading.Unknown,
                sampleRate = Reading.Unknown,
                layout = Reading.Unknown,
                channelsIn = Reading.Unknown,
                channelsOut = Reading.Unknown,
                resolution = unknown,
                hdr = unknown,
                colourSpace = unknown,
                colourDepth = unknown,
                colorimetry = unknown,
                kind = SignalKind.UNKNOWN
            )
        )
    }

    private const val LONG = "An uncommonly long name that nobody would ever give to anything"

    /** Whatever can be named by the user or a music service has a name far too long. */
    val longNames: ReceiverView = music.run {
        copy(
            sources = sources.map { it.copy(name = LONG) },
            main = main.copy(source = main.source?.copy(name = LONG)),
            zone2 = film.zone2?.copy(source = source("CD", name = LONG)),
            sound = sound.copy(mode = "Dolby Audio - DD +   + Neural:X", room = dirac(LONG, LONG)),
            signal = signal.copy(format = value("Dolby Audio - $LONG")),
            playing = playing?.copy(title = "Donaudampfschifffahrtsgesellschaft $LONG", artist = LONG, album = LONG),
            quickSelects = film.quickSelects.map { it.copy(name = LONG) },
            history = history("Dolby Audio - $LONG" to "4K24")
        )
    }

    val longNamesWithoutTitle: ReceiverView = longNames.copy(playing = null)
}

package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.ChannelLevelView
import io.github.varitras.denoncontrol.core.ChoiceView
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.Headphones
import io.github.varitras.denoncontrol.core.LevelView
import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingOption
import io.github.varitras.denoncontrol.core.SettingUnit
import io.github.varitras.denoncontrol.core.SettingValue
import io.github.varitras.denoncontrol.core.SettingView
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.SoundView
import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.core.VideoValue
import io.github.varitras.denoncontrol.core.VolumeScale
import io.github.varitras.denoncontrol.core.ZoneView

private val lockedLevel = LevelView(
    value = null,
    minimum = -6f,
    maximum = 6f,
    step = 1f,
    stepsOnly = false,
    block = BlockReason.NOT_OFFERED
)
private val lockedChoice = ChoiceView(value = null, choices = 4u, block = BlockReason.NOT_OFFERED)

/** One that can be changed, unless [block] says why not. */
fun level(value: Float?, block: BlockReason? = null, step: Float = 1f, stepsOnly: Boolean = false) =
    LevelView(value, minimum = -6f, maximum = 6f, step, stepsOnly, block)

fun choice(value: Int?, block: BlockReason? = null) = ChoiceView(value?.toUByte(), choices = 4u, block)

/** The level of a speaker, which takes steps only. */
fun channel(name: String, value: Float?, block: BlockReason? = null) =
    ChannelLevelView(name, level(value, block, step = 0.5f, stepsOnly = true))

fun switchSetting(id: SettingId, isOn: Boolean?, block: BlockReason? = null) =
    SettingView(id, SettingValue.Switch(isOn), block)

fun choiceSetting(id: SettingId, chosen: SettingOption?, vararg options: SettingOption, block: BlockReason? = null) =
    SettingView(id, SettingValue.Choice(options.toList(), chosen), block)

fun numberSetting(id: SettingId, value: Int?, range: IntRange, unit: SettingUnit, block: BlockReason? = null) =
    SettingView(id, SettingValue.Number(value, range.first, range.last, step = 1, unit), block)

/** With [changed] in place of the settings of the same kind. */
fun ReceiverView.withSettings(vararg changed: SettingView) =
    copy(settings = settings.map { setting -> changed.find { it.id == setting.id } ?: setting })

fun ReceiverView.withoutSetting(id: SettingId) = copy(settings = settings.filterNot { it.id == id })

fun value(text: String) = Reading.Value(text)

fun unchanged(text: String) = VideoValue(value(text), value(text), isConverted = false)

private val signal = SignalView(
    format = value("Dolby TrueHD"),
    sampleRate = value("48 kHz"),
    layout = value("3/4/.1"),
    channelsIn = value("7.1"),
    channelsOut = value("7.1.4"),
    arriving = emptyList(),
    speakers = emptyList(),
    resolution = VideoValue(value("1080p24"), value("4K24"), isConverted = true),
    hdr = unchanged("HDR10"),
    colourSpace = unchanged("YCbCr 4:2:2"),
    colourDepth = unchanged("12 bit"),
    colorimetry = unchanged("BT.2020"),
    kind = SignalKind.PICTURE
)

fun source(token: String, kind: SourceKind = SourceKind.PLAYER, name: String = token) = SourceView(
    token = token,
    name = name,
    kind = kind,
    used = true,
    followsMainZone = false,
    mainZoneTakes = true,
    zone2Takes = true
)

/** The library decides this in the app, and it is not loaded in the tests. */
fun isSoundOnlyInTests(kind: SourceKind) = kind in setOf(
    SourceKind.CD,
    SourceKind.STREAMING,
    SourceKind.TURNTABLE,
    SourceKind.RADIO,
    SourceKind.BLUETOOTH
)

fun song(title: String) = PlayingView(
    title = title,
    artist = null,
    album = null,
    station = null,
    service = null,
    coverUrl = null,
    state = PlayingState.PLAYING,
    positionMs = null,
    durationMs = null,
    canSkip = true,
    repeat = null,
    shuffle = null,
    queue = emptyList(),
    queueTotal = 0u,
    queueComplete = true,
    queueStale = false
)

/** A receiver that is on and plays a film. */
fun receiverView(
    connection: Connection = Connection.Online,
    volume: Float? = -40f,
    maximum: Float = 18f,
    power: Boolean? = true,
    takesCommands: Boolean = true,
    isMuted: Boolean? = false
): ReceiverView {
    val source = source("MPLAY", name = "Media Player")
    return ReceiverView(
        session = 1u,
        connection = connection,
        everythingRead = connection == Connection.Online,
        model = "AVR-X3800H",
        volumeScale = VolumeScale.ABSOLUTE,
        main = ZoneView(
            power = power,
            volume = volume,
            maximum = maximum,
            step = 0.5f,
            fixedVolume = false,
            muted = isMuted,
            source = source,
            sleep = SleepView.Off,
            takesCommands = takesCommands,
            quickSelect = null
        ),
        zone2 = null,
        sources = listOf(source),
        sound = SoundView(
            mode = "Dolby Surround",
            category = null,
            menu = emptyList(),
            room = RoomCorrection.None,
            toneControl = false,
            bass = lockedLevel,
            treble = lockedLevel,
            center = lockedLevel,
            subwoofers = emptyList(),
            channels = emptyList(),
            dialogueEnhancer = lockedChoice,
            dynamicVolume = lockedChoice
        ),
        settings = emptyList(),
        equalizer = null,
        signal = signal,
        menuOpen = false,
        playing = null,
        headphones = Headphones.NONE,
        history = emptyList(),
        quickSelects = emptyList(),
        televisions = emptyList(),
        hasDirac = true
    )
}

package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.Device
import io.github.varitras.denoncontrol.core.DeviceException
import io.github.varitras.denoncontrol.core.EqualizerSpeakerChoice
import io.github.varitras.denoncontrol.core.FoundDevice
import io.github.varitras.denoncontrol.core.LevelControl
import io.github.varitras.denoncontrol.core.MusicItem
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.core.MusicStep
import io.github.varitras.denoncontrol.core.PlayHow
import io.github.varitras.denoncontrol.core.PlaybackFailureListener
import io.github.varitras.denoncontrol.core.PlaybackTask
import io.github.varitras.denoncontrol.core.QueueEdit
import io.github.varitras.denoncontrol.core.ReceiverListener
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RemoteKey
import io.github.varitras.denoncontrol.core.SessionInterface
import io.github.varitras.denoncontrol.core.SettingChange
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingOption
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.core.ZoneId
import java.lang.reflect.Proxy
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.delay

/** What a test does not set up fails loudly. */
private val nothing = Proxy.newProxyInstance(
    SessionInterface::class.java.classLoader,
    arrayOf(SessionInterface::class.java)
) { _, method, _ -> error("not expected: ${method.name}") } as SessionInterface

/** A receiver library that notes what it was asked and reports what the test tells it. */
class FakeReceiverLink(vararg names: String) :
    ReceiverLink,
    SessionInterface by nothing {
    override val volumeLimits = VolumeLimits(minimum = -80f, quiet = 0f)

    val saved = names.map { Device(it, "192.0.2.${it.length}") }.toMutableList()
    var devicesProblem: DeviceException? = null
    var inNetwork = emptyList<FoundDevice>()
    var searches = 0

    /** Milliseconds until an address answers. */
    var checkTime = 0L

    /** Milliseconds until the receiver has taken a step of the volume. */
    var stepTime = 0L

    /** Milliseconds until the receiver has confirmed that it goes on or off. */
    var powerTime = 0L

    /** Milliseconds until a connection has ended. */
    var endTime = 0L

    /** Milliseconds until a key of the remote control is sent. */
    var keyTime = 0L

    /** `open Living room`, `disconnect`, `volume -40.0` and so on, in order. */
    val calls = mutableListOf<String>()
    val listeners = mutableListOf<ReceiverListener>()
    var outcome: CommandOutcome = CommandOutcome.Confirmed

    /** While not `null`, every volume waits for its own answer here. */
    var volumeAnswers: MutableList<CompletableDeferred<CommandOutcome>>? = null

    /** The same for every setting. */
    var settingAnswers: MutableList<CompletableDeferred<CommandOutcome>>? = null
    var isLoud = false
    var showsHdmiValues = false
    var showsDetails = true
    var showsEqualizer = false

    /** Reports every volume it takes, as a receiver does. */
    var tellsVolume = false

    fun report(view: ReceiverView) = listeners.last().changed(view)

    /** The usual way up: everything read, unless [isEverythingRead] says that some is still to come. */
    fun goOnline(view: ReceiverView = receiverView(), isEverythingRead: Boolean = true) =
        report(view.copy(connection = Connection.Online, everythingRead = isEverythingRead))

    override suspend fun devices(): List<Device> {
        devicesProblem?.let { throw it }
        return saved.toList()
    }

    override suspend fun open(deviceName: String, listener: ReceiverListener): ULong {
        calls += "open $deviceName"
        if (saved.none { it.name == deviceName }) throw DeviceException.NoSuchDevice()
        listeners += listener
        isLoud = false
        return listeners.size.toULong()
    }

    override suspend fun disconnect() {
        calls += "disconnect"
        delay(endTime)
    }

    override suspend fun networkChanged() {
        calls += "networkChanged"
    }

    override suspend fun addDevice(found: FoundDevice): Device {
        val device = Device(found.name, found.host)
        saved.removeAll { it.name == device.name }
        saved += device
        return device
    }

    override suspend fun renameDevice(name: String, newName: String) {
        if (saved.any { it.name == newName }) throw DeviceException.NameTaken()
        saved.replaceAll { if (it.name == name) it.copy(name = newName) else it }
    }

    override suspend fun removeDevice(name: String) {
        calls += "remove $name"
        saved.removeAll { it.name == name }
    }

    override suspend fun resetDevices() {
        devicesProblem = null
        saved.clear()
    }

    override suspend fun search(): List<FoundDevice> {
        searches++
        delay(SEARCH_TIME)
        return inNetwork
    }

    override suspend fun checkAddress(host: String): FoundDevice? {
        delay(checkTime)
        return inNetwork.find { it.host == host }
    }

    override suspend fun setVolumeDragging(zone: ZoneId, decibels: Float): CommandOutcome {
        calls += "volume $decibels"
        volumeAnswers?.let { answers ->
            return CompletableDeferred<CommandOutcome>().also(answers::add).await()
        }
        if (tellsVolume) goOnline(receiverView(volume = decibels))
        return outcome
    }

    override suspend fun stepVolume(zone: ZoneId, up: Boolean): CommandOutcome {
        note(if (up) "step up" else "step down", zone)
        delay(stepTime)
        return outcome
    }

    override suspend fun setPower(zone: ZoneId, on: Boolean): CommandOutcome {
        delay(powerTime)
        return note("power $on", zone)
    }

    override suspend fun setMuted(zone: ZoneId, muted: Boolean) = note("muted $muted", zone)

    override suspend fun selectSource(zone: ZoneId, token: String) = note("source $token", zone)

    override suspend fun quickSelect(zone: ZoneId, slot: UByte) = note("quick select $slot", zone)

    override suspend fun selectSoundCategory(category: SoundCategory) = note("category $category")

    override suspend fun selectSoundMode(category: SoundCategory?, name: String) = note("mode $category $name")

    override suspend fun selectDiracSlot(slot: UByte?) = note("dirac $slot")

    override suspend fun setSleep(zone: ZoneId, minutes: UShort?) = note("sleep $minutes", zone)

    override suspend fun setToneControl(on: Boolean) = note("tone control $on")

    override suspend fun setLevel(control: LevelControl, decibels: Float) = note("$control $decibels")

    override suspend fun setSetting(id: SettingId, change: SettingChange): CommandOutcome {
        note("$id ${change.words}")
        settingAnswers?.let { answers ->
            return CompletableDeferred<CommandOutcome>().also(answers::add).await()
        }
        return outcome
    }

    private val SettingChange.words
        get() = when (this) {
            is SettingChange.Switch -> "$on"
            is SettingChange.Option -> option.words
            is SettingChange.Number -> "$value"
        }

    private val SettingOption.words
        get() = when (this) {
            is SettingOption.Hertz -> "$value Hz"
            is SettingOption.Decibels -> "$value dB"
            else -> checkNotNull(this::class.simpleName)
        }

    override suspend fun stepChannelLevel(channel: String, up: Boolean) =
        note("level of $channel ${if (up) "up" else "down"}")

    override suspend fun setEqualizerBand(
        reading: ULong,
        speakers: EqualizerSpeakerChoice,
        band: UByte,
        tenths: Int
    ): CommandOutcome = note("band $band of ${speakers.words} to $tenths, reading $reading")

    override suspend fun flattenEqualizer(reading: ULong, speakers: EqualizerSpeakerChoice) =
        note("flatten ${speakers.words}, reading $reading")

    private val EqualizerSpeakerChoice.words
        get() = when (this) {
            EqualizerSpeakerChoice.All -> "all"
            is EqualizerSpeakerChoice.Pair -> "pair $group"
            is EqualizerSpeakerChoice.Single -> channel
        }

    override fun readEqualizerAgain() {
        calls += "read the curves again"
    }

    override suspend fun playback(task: PlaybackTask) = note("playback $task")

    override suspend fun pressRemoteKey(key: RemoteKey): CommandOutcome {
        note("key $key")
        delay(keyTime)
        return outcome
    }

    override suspend fun setMenuOpen(open: Boolean) = note("menu $open")

    /** While not `null`, every jump waits for its own answer here. */
    var seekAnswers: MutableList<CompletableDeferred<CommandOutcome>>? = null

    override suspend fun seek(titleNumber: ULong, positionMs: ULong): CommandOutcome {
        note("seek in $titleNumber to $positionMs")
        seekAnswers?.let { answers ->
            return CompletableDeferred<CommandOutcome>().also(answers::add).await()
        }
        return outcome
    }

    override suspend fun loadMoreQueue() = note("more queue")

    /** While not `null`, every edit of the queue waits for its own answer here. */
    var queueAnswers: MutableList<CompletableDeferred<CommandOutcome>>? = null

    override suspend fun editQueue(revision: ULong, edit: QueueEdit): CommandOutcome {
        note("$edit on $revision")
        queueAnswers?.let { answers ->
            return CompletableDeferred<CommandOutcome>().also(answers::add).await()
        }
        return outcome
    }

    val music = FakeMusic(calls::add)

    override suspend fun musicSection(section: MusicSection) = music.section(section)

    override suspend fun musicSources() = music.services()

    override suspend fun browseMusic(path: List<MusicStep>, start: UInt) = music.browse(path, start)

    override suspend fun musicSearchKinds(sourceId: Long) = music.searchKinds[sourceId].orEmpty()

    override suspend fun searchMusic(sourceId: Long, kindId: Long, text: String, start: UInt) =
        music.search(sourceId, kindId, text, start)

    override suspend fun playMusic(item: MusicItem, how: PlayHow, chooseSource: Boolean) =
        music.carryOut("play ${item.name} $how" + if (chooseSource) " on HEOS" else "")

    override suspend fun removeFavourite(item: MusicItem) = music.carryOut("remove favourite ${item.name}")

    override suspend fun saveStation() = music.carryOut("save station")

    private fun note(call: String, zone: ZoneId = ZoneId.MAIN): CommandOutcome {
        calls += if (zone == ZoneId.MAIN) call else "$call in zone 2"
        return outcome
    }

    /** Who is told when HEOS gives up on the music, `null` while nobody is. */
    var playbackFailures: PlaybackFailureListener? = null

    override fun watchPlaybackFailures(listener: PlaybackFailureListener?) {
        playbackFailures = listener
    }

    override fun setLoudAllowed(allowed: Boolean) {
        isLoud = allowed
    }

    override fun showHdmiValues(visible: Boolean) {
        showsHdmiValues = visible
    }

    override fun showEqualizer(visible: Boolean) {
        showsEqualizer = visible
    }

    override fun showDetails(visible: Boolean) {
        showsDetails = visible
    }

    companion object {
        const val SEARCH_TIME = 2_000L
    }
}

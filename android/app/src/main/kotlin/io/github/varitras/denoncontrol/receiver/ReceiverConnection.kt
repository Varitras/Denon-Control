package io.github.varitras.denoncontrol.receiver

import android.os.SystemClock
import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.Device
import io.github.varitras.denoncontrol.core.DeviceException
import io.github.varitras.denoncontrol.core.EqualizerSpeakerChoice
import io.github.varitras.denoncontrol.core.FoundDevice
import io.github.varitras.denoncontrol.core.LevelControl
import io.github.varitras.denoncontrol.core.PlaybackFailureListener
import io.github.varitras.denoncontrol.core.PlaybackTask
import io.github.varitras.denoncontrol.core.QueueEdit
import io.github.varitras.denoncontrol.core.ReceiverListener
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RemoteKey
import io.github.varitras.denoncontrol.core.SettingChange
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.core.SoundModeChoice
import io.github.varitras.denoncontrol.core.VolumeScale
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.settings.SettingsStore
import io.github.varitras.denoncontrol.settings.VolumeKeys
import java.io.IOException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * The only owner of the connection: which receiver, whether it is reached, and what it told last.
 * One per app, whether it is on the screen or not: the connection stands while one of its
 * [ConnectionUser]s needs it. Call it on the main thread, where [scope] has to run, too.
 *
 * [clock] counts milliseconds, [wallClock] those since 1970.
 */
class ReceiverConnection(
    private val link: ReceiverLink,
    private val settings: SettingsStore,
    private val cache: ViewCache,
    private val network: HomeNetwork,
    private val scope: CoroutineScope,
    private val disk: CoroutineDispatcher = Dispatchers.IO,
    private val wallClock: () -> Long = System::currentTimeMillis,
    private val clock: () -> Long = SystemClock::elapsedRealtime
) : ReceiverControls {
    private val users = ConnectionUsers(clock)
    private var facts = ConnectionFacts(LocalNetworkAccess.Askable, hasNetwork = network.current.value != null)
    private var receiver: String? = null
    private var view: ReceiverView? = null

    /** All that is known of it, now or from before; what is kept for the next start. */
    private var last: ReceiverView? = null
    private var valuesAt: Long? = null
    private var isUnreachable = false

    /** The last report as it came, without what stands in [view] from an earlier connection. */
    private var told: ReceiverView? = null

    private var isAdding = false

    /** Read on another thread when it is saved. */
    @Volatile
    private var isOnLockScreen = false

    /** As [isOnLockScreen]. */
    @Volatile
    private var volumeKeys = VolumeKeys.Always

    /** The setup shown now has begun its search. */
    private var hasSearched = false
    private var notice: Notice? = null

    /** Every connection has a listener of its own; a report of an earlier one is not shown. */
    private var listener: Listener? = null

    /** Beginning and ending connections happens in the order asked for. */
    private val turn = Mutex()
    private var isLoading = false
    private var leaving: Job? = null

    /** The last tap outside the app, while it waits for the connection; a newer one takes its place. */
    private var pending: PendingOrder? = null

    private val hdmiViewers = mutableSetOf<ConnectionUser>()

    private var isEqualizerOpen = false

    /** The key of the remote control sent last. */
    private var remoteKey: Job? = null

    private val volume = VolumeControl(link, scope, clock, ::report, ::publish)
    private val queue = QueueControl(link, scope, ::publish, ::tell)
    private val jumps = SeekControl(link, scope, clock, ::report, ::publish)
    private val setup = DeviceSetup(link, scope, ::publish, ::deviceAdded)

    private val shown = MutableStateFlow(AppState(volume.state))
    val state: StateFlow<AppState> = shown.asStateFlow()

    init {
        scope.launch {
            network.current.drop(1).collect { networkChanged() }
        }
    }

    /**
     * [user] needs the connection from now on, and does not wait for the next try; [access] is what
     * Android allows the app now.
     */
    fun enter(access: LocalNetworkAccess, user: ConnectionUser = ConnectionUser.Screen) {
        leaving?.cancel()
        // The end waits while the phone sleeps, and a connection that old may be dead without a word.
        val isOverdue = listener != null && !users.isNeeded
        val isNew = !users.isHere(user)
        users.enter(user)
        askForDetails()
        askForPlaybackFailures()
        askForEqualizer()
        askForHdmiValues()
        if (user == ConnectionUser.Screen) tellLostSettings()
        setAccess(access)
        if (isOverdue || (isNew && facts.connection is Connection.Waiting)) reconnect()
        publish()
    }

    /**
     * Whoever comes back within a moment finds the connection as it was, unless the app was closed
     * ([isForGood]).
     */
    fun leave(user: ConnectionUser = ConnectionUser.Screen, isForGood: Boolean = false) {
        users.leave(user, isForGood)
        askForDetails()
        askForPlaybackFailures()
        askForEqualizer()
        askForHdmiValues()
        if (user == ConnectionUser.Screen) leaveScreen(isForGood)
        endWhenUnused()
        publish()
    }

    /** A tap outside the app: connects for a moment, and carries out the [order] if there is one. */
    fun tap(access: LocalNetworkAccess, order: PendingOrder?) {
        if (order != null) pending = order
        enter(access, ConnectionUser.Tap)
        leave(ConnectionUser.Tap)
    }

    /** Asks for something on a connection that is there. */
    fun give(order: Order) {
        pending = PendingOrder(order, receiver ?: return, clock())
        followOrder()
    }

    private fun followOrder() {
        val order = pending ?: return
        val step = order.next(shown.value, clock())
        if (step == OrderStep.Wait) return
        pending = null
        if (step == OrderStep.CarryOut) carryOut(order.order)
    }

    private fun carryOut(order: Order) = when (order) {
        Order.SwitchOn -> setPower(true)
        Order.SwitchOff -> setPower(false)
        Order.Mute -> setMuted(true)
        Order.Unmute -> setMuted(false)
        Order.Louder -> stepVolumeFromOutside(isUp = true)
        Order.Softer -> stepVolumeFromOutside(isUp = false)
        is Order.ChooseSource -> selectSource(order.token)
    }

    private fun tellLostSettings() {
        scope.launch { if (withContext(disk) { settings.takeDamage() }) tell(Notice.SettingsReset) }
    }

    private fun leaveScreen(isForGood: Boolean) {
        volume.endLoud()
        keepValues()
        if (!isForGood) return
        isAdding = false
        notice = null
        hasSearched = false
        // The next one to open the app may be asked again.
        if (facts.access == LocalNetworkAccess.Refused) facts = facts.copy(access = LocalNetworkAccess.Askable)
        setup.clear()
    }

    private fun endWhenUnused() {
        leaving?.cancel()
        val remaining = users.remaining() ?: return
        if (remaining == 0L) return end()
        leaving = scope.launch {
            delay(remaining)
            end()
        }
    }

    private fun end() {
        askForHdmiValues()
        keepValues()
        val wasOpen = listener != null
        listener = null
        change(facts.copy(connection = Connection.Disconnected))
        if (wasOpen) inTurn { link.disconnect() }
    }

    fun setAccess(access: LocalNetworkAccess) {
        // Android tells it only right after the question, so it stays known here.
        val isStillRefused =
            facts.access == LocalNetworkAccess.Refused && access == LocalNetworkAccess.Askable
        if (!isStillRefused) change(facts.copy(access = access))
        if (facts.access != LocalNetworkAccess.Allowed) return
        if (facts.devices == null) loadDevices() else connect()
    }

    fun choose(name: String) {
        closeSetup()
        if (name != receiver) show(name)
    }

    private fun networkChanged() {
        change(facts.copy(hasNetwork = network.current.value != null))
        reconnect()
        if (isSetupShown && users.isHere(ConnectionUser.Screen) && facts.hasNetwork) setup.search()
    }

    /** Tries at once instead of waiting for the next try. */
    fun reconnect() {
        if (listener == null) return
        change(facts.copy(connection = Connection.Connecting))
        inTurn { link.networkChanged() }
    }

    /** As [reconnect], for a phone that could not try properly: the tries before say nothing about the receiver. */
    fun reconnectAfterSleep() {
        isUnreachable = false
        reconnect()
    }

    fun setOnLockScreen(isWanted: Boolean) {
        isOnLockScreen = isWanted
        publish()
        // The last of several quick changes is what every one of them saves.
        scope.launch { save { settings.saveOnLockScreen(isOnLockScreen) } }
    }

    fun setVolumeKeys(wanted: VolumeKeys) {
        volumeKeys = wanted
        publish()
        scope.launch { save { settings.saveVolumeKeys(volumeKeys) } }
    }

    fun openSetup() {
        isAdding = true
        publish()
    }

    fun closeSetup() {
        isAdding = false
        publish()
    }

    fun search() = setup.search()

    fun checkAddress(address: String) = setup.check(address)

    fun add(found: FoundDevice) = setup.add(found)

    /** [answer] gets what is wrong with the name, or `null` when it was taken. */
    fun rename(name: String, newName: String, answer: (DeviceException?) -> Unit) {
        scope.launch {
            val problem = problemOf { link.renameDevice(name, newName) }
            if (problem == null) {
                if (receiver == name) receiver = newName.trim()
                withContext(disk) { cache.move(name, newName.trim()) }
                save { settings.moveReceiver(name, newName.trim()) }
                readDevices()
                remember()
            }
            answer(problem)
        }
    }

    fun remove(name: String) {
        // Its last report says no more than that it is gone.
        if (name == receiver) listener = null
        inTurn {
            val problem = problemOf { link.removeDevice(name) }
            if (problem == null) forget(name) else tell(Notice.Devices(problem))
            readDevices()
            if (listener == null) show(if (problem == null) facts.devices?.firstOrNull()?.name else name)
        }
    }

    private suspend fun forget(name: String) {
        if (name == receiver) {
            view = null
            last = null
            valuesAt = null
        }
        withContext(disk) { cache.move(name, null) }
        save { settings.moveReceiver(name, null) }
    }

    /** Puts the unreadable list of receivers aside. */
    fun resetDevices() {
        scope.launch {
            val problem = problemOf { link.resetDevices() }
            if (problem != null) tell(Notice.Devices(problem))
            readDevices()
        }
    }

    override fun setPower(isOn: Boolean, zone: ZoneId) {
        val isMain = zone == ZoneId.MAIN
        if (isMain && notice == Notice.SwitchedOff) noticeShown(Notice.SwitchedOff)
        // Stays the same while the receiver does, also under a new name.
        val asked = listener
        command {
            val outcome = link.setPower(zone, isOn)
            val isSwitchedOff = isMain && !isOn && outcome == CommandOutcome.Confirmed
            if (isSwitchedOff && listener === asked) tell(Notice.SwitchedOff)
            outcome
        }
    }

    override fun setMuted(isMuted: Boolean, zone: ZoneId) = command { link.setMuted(zone, isMuted) }

    override fun stepVolume(isUp: Boolean, zone: ZoneId) = command { link.stepVolume(zone, isUp) }

    override fun selectSource(token: String, zone: ZoneId) = command { link.selectSource(zone, token) }

    override fun quickSelect(slot: UByte, zone: ZoneId) = command { link.quickSelect(zone, slot) }

    override fun selectSoundCategory(category: SoundCategory) = command { link.selectSoundCategory(category) }

    override fun selectSoundMode(choice: SoundModeChoice) = command {
        link.selectSoundMode(choice.category, choice.name)
    }

    override fun selectDiracSlot(slot: UByte?) = command { link.selectDiracSlot(slot) }

    override fun setToneControl(isOn: Boolean) = command { link.setToneControl(isOn) }

    override fun setLevel(control: LevelControl, decibels: Float, answered: (isTaken: Boolean) -> Unit) =
        command(answered) { link.setLevel(control, decibels) }

    override fun stepChannelLevel(channel: String, isUp: Boolean) = command { link.stepChannelLevel(channel, isUp) }

    override fun setSetting(id: SettingId, change: SettingChange, answered: (isTaken: Boolean) -> Unit) =
        command(answered) { link.setSetting(id, change) }

    override fun setEqualizerBand(
        reading: ULong,
        speakers: EqualizerSpeakerChoice,
        band: Int,
        tenths: Int,
        answered: (isTaken: Boolean) -> Unit
    ) = command(answered) { link.setEqualizerBand(reading, speakers, band.toUByte(), tenths) }

    override fun flattenEqualizer(reading: ULong, speakers: EqualizerSpeakerChoice) =
        command { link.flattenEqualizer(reading, speakers) }

    override fun readEqualizerAgain() = link.readEqualizerAgain()

    override fun setSleep(minutes: Int?, zone: ZoneId) = command { link.setSleep(zone, minutes?.toUShort()) }

    override fun playback(task: PlaybackTask) = command { link.playback(task) }

    override fun seek(titleNumber: ULong, positionMs: Long) = jumps.seek(titleNumber, positionMs)

    override fun pressRemoteKey(key: RemoteKey, isHeld: Boolean) {
        // Else a slow line would go on after the finger is gone.
        if (isHeld && remoteKey?.isActive == true) return
        remoteKey = scope.launch { report(link.pressRemoteKey(key)) }
    }

    override fun setMenuOpen(isOpen: Boolean) = command { link.setMenuOpen(isOpen) }

    override fun loadMoreQueue() = command { link.loadMoreQueue() }

    override fun editQueue(revision: ULong, edit: QueueEdit) = queue.edit(revision, edit)

    override fun showQueue(isVisible: Boolean) = queue.show(isVisible)

    fun startVolumeDrag() = volume.startDrag()

    fun dragVolume(byDecibels: Float) = volume.drag(byDecibels)

    fun endVolumeDrag() = volume.endDrag()

    fun setVolume(decibels: Float) = volume.set(decibels)

    /** `false` when the key is the phone's. */
    fun pressVolumeKey(isUp: Boolean, isHeld: Boolean): Boolean =
        volumeKeys != VolumeKeys.Never && volume.pressKey(isUp, isHeld)

    /** In the controls over the lock screen; `false` when the key is the phone's. */
    fun pressVolumeKeyOverLockScreen(isUp: Boolean): Boolean {
        if (volumeKeys == VolumeKeys.Never || !volume.state.canSet) return false
        stepVolumeFromOutside(isUp)
        return true
    }

    fun stepVolumeFromOutside(isUp: Boolean) = volume.stepFromOutside(isUp)

    /** [step] counts as [VolumeSteps] does. */
    fun slideVolumeFromOutside(step: Int) = volume.slideFromOutside(step)

    fun allowLoud() = volume.allowLoud()

    /**
     * Whether [user] shows HDR, colour space or colour depth. The page that does so stays when the
     * app leaves the screen, but does not count then.
     */
    fun showHdmiValues(isVisible: Boolean, user: ConnectionUser = ConnectionUser.Screen) {
        if (isVisible) hdmiViewers += user else hdmiViewers -= user
        askForHdmiValues()
        publish()
    }

    /** Whether the page of the equalizer is open; it stays so when the app leaves the screen, but does not count then. */
    fun showEqualizer(isOpen: Boolean) {
        isEqualizerOpen = isOpen
        askForEqualizer()
    }

    private val hasHdmiViewer get() = hdmiViewers.any(users::isWatching)

    /** Nobody else shows them, and they are most of what there is to read. */
    private fun askForDetails() = link.showDetails(users.isHere(ConnectionUser.Screen))

    /** One that nobody can read is not told later either. */
    private fun askForPlaybackFailures() =
        link.watchPlaybackFailures(playbackFailures.takeIf { users.isHere(ConnectionUser.Screen) })

    private fun askForEqualizer() = link.showEqualizer(isEqualizerOpen && users.isHere(ConnectionUser.Screen))

    private fun askForHdmiValues() = link.showHdmiValues(hasHdmiViewer)

    fun noticeShown(shownNotice: Notice) {
        if (notice == shownNotice) notice = null
        publish()
    }

    private fun loadDevices() {
        if (isLoading) return
        isLoading = true
        scope.launch {
            // Together: the way back to the main thread is long while the first page is built there.
            val (shownLast, lastValues) = withContext(disk) {
                isOnLockScreen = settings.isOnLockScreen
                volumeKeys = settings.volumeKeys
                settings.receiver.let { it to it?.let(cache::load) }
            }
            readDevices()
            isLoading = false
            val names = facts.devices.orEmpty().map(Device::name)
            if (shownLast in names) show(shownLast, lastValues) else show(names.firstOrNull())
        }
    }

    private suspend fun readDevices() {
        var devices: List<Device>? = null
        val problem = problemOf { devices = link.devices() }
        facts = facts.copy(devices = devices, devicesProblem = problem)
        publish()
    }

    private fun deviceAdded(device: Device) {
        closeSetup()
        scope.launch {
            readDevices()
            // Also when it is the one shown: its address may be another now.
            show(device.name)
        }
    }

    /** Leaves the receiver shown so far, if any, and connects to this one, whose last values may be known. */
    private fun show(name: String?, kept: KeptView? = null) {
        keepValues()
        listener = null
        facts = facts.copy(connection = Connection.Disconnected)
        receiver = name
        last = kept?.view
        valuesAt = kept?.at
        isUnreachable = false
        told = null
        // It offers to switch on the one left here.
        if (notice == Notice.SwitchedOff) notice = null
        change(facts)
        scope.launch {
            if (name != null && kept == null) showLastValues(name)
            remember()
        }
        connect()
    }

    /** Something to look at until the receiver answers. */
    private suspend fun showLastValues(name: String) {
        val kept = withContext(disk) { cache.load(name) } ?: return
        if (receiver != name || facts.connection == Connection.Online) return
        last = last?.filledFrom(kept.view) ?: kept.view
        if (valuesAt == null) valuesAt = kept.at
        change(facts)
    }

    private fun keepValues() {
        val name = receiver ?: return
        if (isCurrent(facts)) valuesAt = wallClock()
        val kept = KeptView(last ?: return, valuesAt ?: return)
        scope.launch(disk) { cache.save(name, kept) }
    }

    private suspend fun remember() {
        val name = receiver
        save { settings.saveReceiver(name) }
    }

    private suspend fun save(write: () -> Unit) {
        try {
            withContext(disk) { write() }
        } catch (_: IOException) {
            tell(Notice.SettingsNotSaved)
        }
    }

    private fun connect() {
        val name = receiver ?: return
        if (listener != null || !users.isNeeded) return
        val mine = Listener()
        listener = mine
        inTurn {
            // Another receiver was chosen, or the app was left, while this one waited for its turn.
            if (listener !== mine) return@inTurn
            val problem = problemOf { link.open(name, mine) }
            if (problem != null && listener === mine) {
                listener = null
                tell(Notice.Devices(problem))
                readDevices()
            }
        }
    }

    private fun inTurn(work: suspend () -> Unit) {
        scope.launch { turn.withLock { work() } }
    }

    private inner class Listener : ReceiverListener {
        override fun changed(view: ReceiverView) {
            scope.launch { if (listener === this@Listener) received(view) }
        }
    }

    private val playbackFailures = object : PlaybackFailureListener {
        override fun playbackFailed(session: ULong, reason: String?) {
            scope.launch { if (told?.session == session) tell(Notice.PlaybackStopped(reason)) }
        }
    }

    private fun received(new: ReceiverView) {
        val isOnline = new.connection == Connection.Online
        val before = last
        val written = before?.let(new::writtenAs) ?: new
        // Asked and not told, so the usual one has to do.
        val scale = written.volumeScale ?: VolumeScale.ABSOLUTE.takeIf { isOnline }
        val now = written.copy(volumeScale = scale)
        // Once everything was read, a name or title missing is one the receiver really does not tell.
        val isComplete = now.everythingRead || before == null
        val wasComplete = told?.everythingRead == true
        told = now
        view = if (isComplete) now else before.let(now::completedFrom)
        last = if (isComplete) now else before.let(now::filledFrom)
        jumps.follow(now.playing)
        change(facts.copy(connection = new.connection, reportedAt = clock()))
        // An app that Android ends does not hear of it.
        if (now.everythingRead && !wasComplete) keepValues()
    }

    private fun command(answered: (isTaken: Boolean) -> Unit = {}, task: suspend () -> CommandOutcome) {
        scope.launch {
            val outcome = task()
            report(outcome)
            answered(outcome == CommandOutcome.Confirmed || outcome == CommandOutcome.AlreadySet)
        }
    }

    private fun report(outcome: CommandOutcome) {
        when (outcome) {
            CommandOutcome.Confirmed, CommandOutcome.AlreadySet, CommandOutcome.Superseded -> Unit

            // The slider offers the permission already.
            CommandOutcome.NeedsLoud -> Unit

            CommandOutcome.NotConfirmed, CommandOutcome.NotConnected, is CommandOutcome.Refused ->
                tell(Notice.Command(outcome))
        }
    }

    /** Without a screen nobody could read it, and later it would be out of date. */
    fun tell(new: Notice) {
        if (!users.isHere(ConnectionUser.Screen)) return
        notice = new
        publish()
    }

    /** Before everything is read, old values stand among the new ones. */
    private fun isCurrent(facts: ConnectionFacts) = facts.state() == ConnectionState.Connected

    private fun change(new: ConnectionFacts) {
        // Also when a connection ends: until then the values were those of now.
        if (isCurrent(facts) || isCurrent(new)) valuesAt = wallClock()
        val state = new.state()
        val isOutOfReach = state is ConnectionState.Waiting || state == ConnectionState.NoWifi
        if (state.isUp) isUnreachable = false
        if (isOutOfReach && users.haveNetwork) isUnreachable = true
        facts = new
        if (new.connection != Connection.Online) view = last
        volume.follow(view, new.state().isUp)
        queue.follow(told?.playing.takeIf { new.state().isUp })
        if (!new.state().isUp) jumps.drop()
        publish()
    }

    private fun publish() {
        shown.value = AppState(
            volume = volume.state,
            queue = queue.state,
            jump = jumps.jump,
            connection = facts.state(),
            devices = facts.devices.orEmpty(),
            receiver = receiver,
            view = view,
            viewAt = facts.reportedAt,
            valuesAt = valuesAt,
            isOnLockScreen = isOnLockScreen,
            volumeKeys = volumeKeys,
            hasLockScreenControls = users.isHere(ConnectionUser.LockScreen),
            isVisible = users.isHere(ConnectionUser.Screen),
            isWanted = users.haveNetwork,
            isUnreachable = isUnreachable,
            hasLiveHdmi = isCurrent(facts) && hasHdmiViewer,
            isPlayingOld = view?.playing != null && told?.playing == null,
            told = told.takeIf { facts.state().isUp },
            setup = setup.state,
            hasNetwork = facts.hasNetwork,
            isAdding = isAdding,
            notice = notice
        )
        followSetup()
        followOrder()
    }

    private fun followSetup() {
        val isDue = isSetupShown && users.isHere(ConnectionUser.Screen)
        if (isDue && !hasSearched) {
            hasSearched = true
            setup.search()
        }
        if (!isSetupShown && hasSearched) {
            hasSearched = false
            setup.clear()
        }
    }

    private val isSetupShown: Boolean
        get() = shown.value.isAdding || shown.value.connection == ConnectionState.NoReceiver
}

/** What went wrong with the saved receivers, `null` when nothing did. */
private suspend fun problemOf(work: suspend () -> Unit): DeviceException? = try {
    work()
    null
} catch (problem: DeviceException) {
    problem
}

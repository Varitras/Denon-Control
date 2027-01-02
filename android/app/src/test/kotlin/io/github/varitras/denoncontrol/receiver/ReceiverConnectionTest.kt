package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.DeviceException
import io.github.varitras.denoncontrol.core.FoundDevice
import io.github.varitras.denoncontrol.core.FoundStatus
import io.github.varitras.denoncontrol.core.RemoteKey
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.core.SoundModeChoice
import io.github.varitras.denoncontrol.core.VolumeScale
import io.github.varitras.denoncontrol.settings.SettingsStore
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private const val LIVING_ROOM = "Living room"
private const val CINEMA = "Cinema"

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class ReceiverConnectionTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val dispatcher = StandardTestDispatcher()

    @Before
    fun setMain() = Dispatchers.setMain(dispatcher)

    @After
    fun resetMain() = Dispatchers.resetMain()

    private fun bench(vararg names: String, network: FakeNetwork = FakeNetwork()) =
        ConnectionBench(FakeReceiverLink(*names), folder.root, dispatcher, network)

    private val waiting = receiverView(Connection.Waiting(5_000u))

    @Test
    fun `without a saved receiver the setup searches at once`() {
        val bench = bench()
        bench.enter()
        assertEquals(ConnectionState.NoReceiver, bench.connection)
        assertTrue(bench.state.setup.isSearching)
        bench.pass(FakeReceiverLink.SEARCH_TIME)
        assertFalse(bench.state.setup.isSearching)
        assertEquals(1, bench.link.searches)
    }

    @Test
    fun `every step of a connection has a state of its own`() {
        val bench = bench(LIVING_ROOM)
        assertEquals(ConnectionState.Starting, bench.connection)
        bench.enter()
        assertEquals(ConnectionState.Connecting, bench.connection)
        for ((reported, state) in listOf(
            Connection.Connecting to ConnectionState.Connecting,
            Connection.Reading to ConnectionState.Reading,
            Connection.Online to ConnectionState.Connected,
            Connection.Waiting(3_000u) to ConnectionState.Waiting(until = dispatcher.scheduler.currentTime + 3_000)
        )) {
            bench.link.report(receiverView(reported))
            bench.settle()
            assertEquals(state, bench.connection)
        }
    }

    @Test
    fun `nothing is searched or connected before Android allows it`() {
        val bench = bench(LIVING_ROOM)
        bench.enter(LocalNetworkAccess.Askable)
        assertEquals(ConnectionState.PermissionMissing(canAsk = true), bench.connection)
        bench.model.setAccess(LocalNetworkAccess.Refused)
        assertEquals(ConnectionState.PermissionMissing(canAsk = false), bench.connection)
        assertEquals(emptyList<String>(), bench.link.calls)
        bench.model.setAccess(LocalNetworkAccess.Allowed)
        bench.settle()
        assertEquals(listOf("open $LIVING_ROOM"), bench.link.calls)
    }

    @Test
    fun `a refused permission still leads to the settings after coming back`() {
        val bench = bench()
        bench.enter(LocalNetworkAccess.Askable)
        bench.model.setAccess(LocalNetworkAccess.Refused)
        bench.model.leave()
        bench.enter(LocalNetworkAccess.Askable)
        assertEquals(ConnectionState.PermissionMissing(canAsk = false), bench.connection)
        assertEquals(0, bench.link.searches)
    }

    @Test
    fun `without a network the app says so and connects again as soon as there is one`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.network.current.value = null
        bench.settle()
        assertEquals(ConnectionState.NoWifi, bench.connection)
        assertEquals(-40f, bench.state.view?.main?.volume)
        assertFalse(bench.volume.canSet)
        bench.network.current.value = 2
        bench.settle()
        assertEquals(ConnectionState.Connecting, bench.connection)
        assertEquals(listOf("open $LIVING_ROOM", "networkChanged", "networkChanged"), bench.link.calls)
    }

    @Test
    fun `a receiver that answers counts more than a phone that sees no network`() {
        val bench = bench(LIVING_ROOM, network = FakeNetwork(null))
        bench.enter()
        assertEquals(ConnectionState.NoWifi, bench.connection)
        bench.link.goOnline()
        bench.settle()
        assertEquals(ConnectionState.Connected, bench.connection)
    }

    @Test
    fun `the search begins anew when the phone joins a network`() {
        val bench = bench(network = FakeNetwork(null))
        bench.enter()
        bench.pass(FakeReceiverLink.SEARCH_TIME)
        bench.network.current.value = 1
        bench.settle()
        assertTrue(bench.state.setup.isSearching)
        assertEquals(2, bench.link.searches)
    }

    @Test
    fun `a short look at another app keeps the connection`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.model.leave()
        bench.pass(ConnectionUser.Screen.stays - 1)
        bench.enter()
        bench.pass(ConnectionUser.Screen.stays * 2)
        assertEquals(ConnectionState.Connected, bench.connection)
        assertEquals(listOf("open $LIVING_ROOM"), bench.link.calls)
    }

    @Test
    fun `after ten seconds away the connection ends, and coming back begins a new one`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.model.leave()
        bench.pass(ConnectionUser.Screen.stays)
        assertEquals(listOf("open $LIVING_ROOM", "disconnect"), bench.link.calls)
        bench.enter()
        assertEquals("open $LIVING_ROOM", bench.link.calls.last())
        assertEquals(ConnectionState.Connecting, bench.connection)
        assertEquals("the last values stay", -40f, bench.state.view?.main?.volume)
        bench.link.report(receiverView(Connection.Connecting, volume = null))
        bench.settle()
        bench.link.report(receiverView(Connection.Reading, volume = null, takesCommands = false))
        bench.settle()
        assertEquals("until the receiver told them again", -40f, bench.state.view?.main?.volume)
        assertFalse("they cannot be changed yet", bench.volume.canSet)
        bench.link.goOnline(receiverView(volume = null))
        bench.settle()
        assertNull("nothing old among the values of now", bench.state.view?.main?.volume)
    }

    @Test
    fun `the title of before stays for a moment, but is not called the one of now`() {
        val bench = bench(LIVING_ROOM)
        bench.enter()
        bench.link.goOnline(Scenes.music)
        bench.settle()
        assertFalse(bench.state.isPlayingOld)
        bench.link.report(Scenes.music.copy(connection = Connection.Connecting))
        bench.settle()
        val withoutTitle = Scenes.music.copy(playing = null)
        bench.link.goOnline(withoutTitle, isEverythingRead = false)
        bench.settle()
        assertEquals("Paper Boats", bench.state.view?.playing?.title)
        assertTrue(bench.state.isPlayingOld)
        bench.link.goOnline(withoutTitle)
        bench.settle()
        assertNull("a gap that stays is one", bench.state.view?.playing)
        assertFalse(bench.state.isPlayingOld)
        bench.link.goOnline(Scenes.music)
        bench.settle()
        assertFalse(bench.state.isPlayingOld)
    }

    @Test
    fun `a late report of the receiver shown before is dropped`() {
        val bench = bench(LIVING_ROOM, CINEMA)
        bench.enterOnline()
        bench.model.choose(CINEMA)
        bench.settle()
        bench.link.listeners.first().changed(receiverView(volume = -10f))
        bench.settle()
        assertNull(bench.state.view)
        assertEquals(ConnectionState.Connecting, bench.connection)
        bench.link.goOnline(receiverView(volume = -50f))
        bench.settle()
        assertEquals(-50f, bench.state.view?.main?.volume)
    }

    @Test
    fun `the receiver chosen last is shown the next time`() {
        val bench = bench(LIVING_ROOM, CINEMA)
        bench.enterOnline()
        bench.model.choose(CINEMA)
        bench.settle()
        val next = bench(LIVING_ROOM, CINEMA)
        next.enter()
        assertEquals(CINEMA, next.state.receiver)
        assertEquals(listOf("open $CINEMA"), next.link.calls)
    }

    @Test
    fun `the first sight of a receiver has its last values`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.model.leave()
        bench.settle()
        val next = bench(LIVING_ROOM)
        val seen = mutableListOf<AppState>()
        val watching = CoroutineScope(Dispatchers.Unconfined).launch { next.model.state.toList(seen) }
        next.enter()
        watching.cancel()
        assertEquals(setOf(-40f), seen.filter { it.receiver != null }.map { it.view?.main?.volume }.toSet())
    }

    @Test
    fun `an added receiver is shown, and the setup closes`() {
        val bench = bench(LIVING_ROOM)
        bench.link.inNetwork = listOf(FoundDevice(CINEMA, "AVR-X3600H", "192.0.2.9", null, FoundStatus.New))
        bench.enterOnline()
        bench.model.openSetup()
        bench.pass(FakeReceiverLink.SEARCH_TIME)
        bench.model.add(bench.state.setup.found!!.single())
        bench.settle()
        assertFalse(bench.state.isAdding)
        assertEquals(CINEMA, bench.state.receiver)
        assertEquals("open $CINEMA", bench.link.calls.last())
    }

    @Test
    fun `an address still being checked when the setup closes adds no receiver`() {
        val bench = bench(LIVING_ROOM)
        bench.link.inNetwork = listOf(FoundDevice(CINEMA, "AVR-X3600H", "192.0.2.9", null, FoundStatus.New))
        bench.link.checkTime = 3_000
        bench.enterOnline()
        bench.model.openSetup()
        bench.model.checkAddress("192.0.2.9")
        bench.pass(1_000)
        assertTrue(bench.state.setup.isChecking)
        bench.model.closeSetup()
        bench.pass(5_000)
        assertEquals(listOf(LIVING_ROOM), bench.link.saved.map { it.name })
        assertEquals(LIVING_ROOM, bench.state.receiver)
        bench.model.openSetup()
        assertFalse(bench.state.setup.isChecking)
    }

    @Test
    fun `an address without a receiver is named, one with is added`() {
        val bench = bench()
        bench.link.inNetwork = listOf(FoundDevice(CINEMA, "AVR-X3600H", "192.0.2.9", null, FoundStatus.New))
        bench.enter()
        bench.model.checkAddress(" 192.0.2.8 ")
        bench.settle()
        assertEquals(SetupProblem.NoReceiverAt("192.0.2.8"), bench.state.setup.problem)
        bench.model.checkAddress("192.0.2.9")
        bench.settle()
        assertEquals(CINEMA, bench.state.receiver)
        assertEquals(ConnectionState.Connecting, bench.connection)
    }

    @Test
    fun `an address that would change a saved receiver is shown before it does`() {
        val bench = bench(LIVING_ROOM)
        val status = FoundStatus.Moved(LIVING_ROOM, "192.0.2.11")
        val moved = FoundDevice(CINEMA, "AVR-X3800H", "192.0.2.9", null, status)
        bench.link.inNetwork = listOf(moved)
        bench.enterOnline()
        bench.model.openSetup()
        bench.pass(FakeReceiverLink.SEARCH_TIME)
        repeat(2) {
            bench.model.checkAddress("192.0.2.9")
            bench.settle()
        }
        assertEquals(listOf(moved), bench.state.setup.found)
        assertEquals(listOf(LIVING_ROOM), bench.link.saved.map { it.name })
        assertTrue("still open, to choose it", bench.state.isAdding)
    }

    @Test
    fun `a receiver found at a new address is connected to again`() {
        val bench = bench(LIVING_ROOM)
        bench.enter()
        bench.link.report(waiting)
        bench.settle()
        bench.model.openSetup()
        val moved =
            FoundDevice(LIVING_ROOM, "AVR-X3800H", "192.0.2.9", null, FoundStatus.Moved(LIVING_ROOM, "192.0.2.11"))
        bench.model.add(moved)
        bench.settle()
        assertEquals(listOf("open $LIVING_ROOM", "open $LIVING_ROOM"), bench.link.calls)
        assertEquals("192.0.2.9", bench.state.devices.single().host)
    }

    @Test
    fun `a renamed receiver keeps its connection and is found the next time`() {
        val bench = bench(LIVING_ROOM, CINEMA)
        bench.enterOnline()
        var answer: DeviceException? = DeviceException.NameEmpty()
        bench.model.rename(LIVING_ROOM, "Den") { answer = it }
        bench.settle()
        assertNull(answer)
        assertEquals("Den", bench.state.receiver)
        assertEquals(ConnectionState.Connected, bench.connection)
        assertEquals("Den", SettingsStore(folder.root).receiver)
        bench.model.rename("Den", CINEMA) { answer = it }
        bench.settle()
        assertTrue(answer is DeviceException.NameTaken)
        assertEquals("Den", bench.state.receiver)
    }

    @Test
    fun `removing the receiver shown goes on with another, removing the last one to the setup`() {
        val bench = bench(LIVING_ROOM, CINEMA)
        bench.enterOnline()
        bench.model.remove(LIVING_ROOM)
        bench.settle()
        assertEquals(CINEMA, bench.state.receiver)
        assertEquals("open $CINEMA", bench.link.calls.last())
        bench.model.remove(CINEMA)
        bench.settle()
        assertEquals(ConnectionState.NoReceiver, bench.connection)
        assertNull(bench.state.view)
        assertTrue(bench.state.setup.isSearching)
    }

    @Test
    fun `removing another receiver leaves the connection alone`() {
        val bench = bench(LIVING_ROOM, CINEMA)
        bench.enterOnline()
        bench.model.remove(CINEMA)
        bench.settle()
        assertEquals(ConnectionState.Connected, bench.connection)
        assertEquals(listOf("open $LIVING_ROOM", "remove $CINEMA"), bench.link.calls)
    }

    @Test
    fun `an unreadable list of receivers is said, and can be put aside`() {
        val bench = bench()
        bench.link.devicesProblem = DeviceException.Damaged("broken")
        bench.enter()
        assertTrue(bench.connection is ConnectionState.DevicesUnreadable)
        bench.model.resetDevices()
        bench.settle()
        assertEquals(ConnectionState.NoReceiver, bench.connection)
    }

    @Test
    fun `trying at once ends the wait`() {
        val bench = bench(LIVING_ROOM)
        bench.enter()
        bench.link.report(waiting)
        bench.settle()
        bench.model.reconnect()
        bench.settle()
        assertEquals(ConnectionState.Connecting, bench.connection)
        assertEquals("networkChanged", bench.link.calls.last())
    }

    @Test
    fun `opening the app tries at once instead of waiting for the next try, turning the phone does not`() {
        val bench = bench(LIVING_ROOM)
        bench.enter(user = ConnectionUser.LockScreen)
        bench.link.report(waiting)
        bench.settle()
        bench.enter()
        assertEquals(ConnectionState.Connecting, bench.connection)
        bench.link.report(waiting)
        bench.settle()
        bench.enter()
        assertEquals("the same screen once more", listOf("networkChanged"), bench.sent)
        bench.model.leave()
        bench.enter()
        assertEquals(listOf("networkChanged", "networkChanged"), bench.sent)
    }

    @Test
    fun `back after a sleep longer than the connection was to stay, nothing old is called current`() {
        for (user in listOf(ConnectionUser.Screen, ConnectionUser.Tap)) {
            val bench = bench(LIVING_ROOM)
            bench.enterOnline()
            bench.model.leave()
            bench.slept = ConnectionUser.Screen.stays
            bench.enter(user = user)
            assertEquals("$user", ConnectionState.Connecting, bench.connection)
            assertEquals("$user", listOf("networkChanged"), bench.sent)
            assertFalse("$user", bench.volume.canSet)
        }
    }

    @Test
    fun `a try after a sleep is no failed one yet`() {
        val bench = bench(LIVING_ROOM)
        bench.enter(user = ConnectionUser.LockScreen)
        bench.link.report(waiting)
        bench.settle()
        assertTrue(bench.state.isUnreachable)
        bench.model.reconnectAfterSleep()
        bench.settle()
        assertEquals(ConnectionState.Connecting, bench.connection)
        assertFalse(bench.state.isUnreachable)
        bench.link.report(waiting)
        bench.settle()
        assertTrue(bench.state.isUnreachable)
    }

    @Test
    fun `the offer to switch on again goes with the receiver that was switched off`() {
        for (isLate in listOf(false, true)) {
            val bench = bench(LIVING_ROOM, CINEMA)
            bench.enterOnline()
            bench.link.powerTime = if (isLate) 1_000 else 0
            bench.model.setPower(false)
            bench.settle()
            val offer = Notice.SwitchedOff.takeUnless { isLate }
            assertEquals(offer, bench.state.notice)
            bench.model.choose(if (bench.state.receiver == CINEMA) LIVING_ROOM else CINEMA)
            bench.pass(2_000)
            assertNull("confirmed late: $isLate", bench.state.notice)
        }
    }

    @Test
    fun `a receiver renamed meanwhile is still offered to be switched on again`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.link.powerTime = 1_000
        bench.model.setPower(false)
        bench.model.rename(LIVING_ROOM, "Kitchen") {}
        bench.pass(2_000)
        assertEquals(Notice.SwitchedOff, bench.state.notice)
    }

    @Test
    fun `closing the app for good ends the connection`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.model.leave(isForGood = true)
        bench.settle()
        assertEquals("disconnect", bench.link.calls.last())
    }

    @Test
    fun `a closed app forgets its setup and its messages`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.model.openSetup()
        bench.model.tell(Notice.StationSaved)
        bench.settle()
        bench.model.leave(isForGood = true)
        assertFalse(bench.state.isAdding)
        assertNull(bench.state.notice)
        assertEquals(SetupState(), bench.state.setup)
        bench.enter()
        assertEquals("open $LIVING_ROOM", bench.link.calls.last())
        assertEquals("only that of the setup opened before", 1, bench.link.searches)
    }

    @Test
    fun `without the screen nothing is searched and nothing is said`() {
        val bench = bench()
        bench.enter(user = ConnectionUser.LockScreen)
        assertEquals(ConnectionState.NoReceiver, bench.connection)
        bench.network.current.value = 2
        bench.model.tell(Notice.StationSaved)
        bench.settle()
        assertEquals(0, bench.link.searches)
        assertNull(bench.state.notice)
        bench.enter()
        assertEquals(1, bench.link.searches)
    }

    private fun ConnectionBench.tap(order: Order?, receiver: String = LIVING_ROOM) {
        val pending = order?.let { PendingOrder(it, receiver, dispatcher.scheduler.currentTime) }
        model.tap(LocalNetworkAccess.Allowed, pending)
        settle()
    }

    private val ConnectionBench.sent get() = link.calls.filterNot { it.startsWith("open") }

    @Test
    fun `a tap outside the app connects, carries out and lets go after half a minute`() {
        val bench = bench(LIVING_ROOM)
        bench.tap(Order.Mute)
        assertEquals(emptyList<String>(), bench.sent)
        bench.pass(1_000)
        bench.link.goOnline()
        bench.settle()
        assertEquals(listOf("muted true"), bench.sent)
        bench.pass(ConnectionUser.Tap.stays - 1_001)
        assertEquals(listOf("muted true"), bench.sent)
        bench.pass(1)
        assertEquals(listOf("muted true", "disconnect"), bench.sent)
    }

    @Test
    fun `a tap that says off never switches on`() {
        val bench = bench(LIVING_ROOM)
        bench.tap(Order.SwitchOff)
        bench.link.goOnline(receiverView(power = false))
        bench.settle()
        assertEquals("switched off by somebody else meanwhile", listOf("power false"), bench.sent)
    }

    @Test
    fun `a source tapped outside the app is chosen once the receiver is there`() {
        val bench = bench(LIVING_ROOM)
        bench.tap(Order.ChooseSource("GAME1"))
        bench.tap(Order.ChooseSource("TV"))
        bench.link.goOnline()
        bench.settle()
        assertEquals("the last one only", listOf("source TV"), bench.sent)
    }

    @Test
    fun `a source tapped on an old widget leaves a receiver off that is off by now`() {
        val bench = bench(LIVING_ROOM)
        bench.tap(Order.ChooseSource("TV"))
        bench.link.goOnline(receiverView(power = false))
        bench.settle()
        bench.link.goOnline()
        bench.settle()
        assertEquals(emptyList<String>(), bench.sent)
    }

    @Test
    fun `five quick taps without a connection are one step`() {
        val bench = bench(LIVING_ROOM)
        repeat(5) { bench.tap(Order.Louder) }
        bench.link.goOnline()
        bench.pass(5_000)
        assertEquals(listOf("step up"), bench.sent)
    }

    @Test
    fun `a tap that never met a connection is forgotten`() {
        val bench = bench(LIVING_ROOM, network = FakeNetwork(null))
        bench.tap(Order.SwitchOff)
        bench.pass(10_000)
        bench.link.goOnline()
        bench.settle()
        assertEquals(emptyList<String>(), bench.sent)
    }

    @Test
    fun `a tap meant for another receiver does nothing`() {
        val bench = bench(LIVING_ROOM, CINEMA)
        bench.tap(Order.SwitchOff, receiver = CINEMA)
        bench.link.goOnline()
        bench.settle()
        assertEquals(emptyList<String>(), bench.sent)
    }

    @Test
    fun `a tap tries at once instead of waiting for the next try`() {
        val bench = bench(LIVING_ROOM)
        bench.enter(user = ConnectionUser.LockScreen)
        bench.link.report(waiting)
        bench.settle()
        bench.tap(Order.SwitchOn)
        assertEquals(listOf("networkChanged"), bench.sent)
        bench.link.goOnline(receiverView(power = false))
        bench.settle()
        assertEquals(listOf("networkChanged", "power true"), bench.sent)
    }

    @Test
    fun `the controls on the lock screen are off at first and stay as they are set`() {
        val bench = bench(LIVING_ROOM)
        bench.enter()
        assertFalse(bench.state.isOnLockScreen)
        repeat(3) { bench.model.setOnLockScreen(it % 2 == 0) }
        bench.settle()
        assertTrue(bench.state.isOnLockScreen)
        val next = bench(LIVING_ROOM)
        next.enter()
        assertTrue(next.state.isOnLockScreen)
    }

    @Test
    fun `HDMI values are asked for only while somebody sees them`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.model.showHdmiValues(true)
        assertTrue(bench.link.showsHdmiValues)
        bench.enter(user = ConnectionUser.LockScreen)
        bench.model.leave()
        assertFalse("the page is still there, but not on the screen", bench.link.showsHdmiValues)
        bench.model.showHdmiValues(true, ConnectionUser.LockScreen)
        assertTrue(bench.link.showsHdmiValues)
        bench.model.showHdmiValues(false, ConnectionUser.LockScreen)
        assertFalse(bench.link.showsHdmiValues)
        bench.enter()
        assertTrue(bench.link.showsHdmiValues)
    }

    @Test
    fun `the lock screen goes with the receiver chosen, renamed and removed in the app`() {
        val bench = bench(LIVING_ROOM, CINEMA)
        bench.enterOnline()
        bench.enter(user = ConnectionUser.LockScreen)
        bench.model.choose(CINEMA)
        bench.settle()
        bench.link.goOnline(receiverView(volume = -20f))
        bench.model.rename(CINEMA, "Den") {}
        bench.model.leave()
        bench.pass(60_000)
        assertEquals("Den", bench.state.receiver)
        assertEquals(ConnectionState.Connected, bench.connection)
        bench.enter()
        bench.model.remove("Den")
        bench.settle()
        assertEquals(LIVING_ROOM, bench.state.receiver)
        assertEquals("open $LIVING_ROOM", bench.link.calls.last())
        bench.model.remove(LIVING_ROOM)
        bench.settle()
        assertEquals(ConnectionState.NoReceiver, bench.connection)
    }

    @Test
    fun `after a tap HDMI values are asked for as long as the tap counts`() {
        val bench = bench(LIVING_ROOM)
        bench.tap(null)
        bench.model.showHdmiValues(true, ConnectionUser.Tap)
        bench.link.goOnline()
        bench.settle()
        assertTrue(bench.link.showsHdmiValues)
        assertTrue(bench.state.hasLiveHdmi)
        bench.pass(ConnectionUser.Tap.stays)
        assertFalse(bench.link.showsHdmiValues)
        assertFalse(bench.state.hasLiveHdmi)
    }

    @Test
    fun `the connection stays until its last user has gone`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.enter(user = ConnectionUser.LockScreen)
        bench.model.leave()
        bench.pass(60_000)
        assertEquals(ConnectionState.Connected, bench.connection)
        assertEquals(listOf("open $LIVING_ROOM"), bench.link.calls)
        assertTrue(bench.state.hasLockScreenControls)
        bench.model.leave(ConnectionUser.LockScreen)
        bench.settle()
        assertFalse("what lies over the lock screen closes with them", bench.state.hasLockScreenControls)
        assertEquals(listOf("open $LIVING_ROOM", "disconnect"), bench.link.calls)
    }

    @Test
    fun `loud ends with the screen, also when the connection stays`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.enter(user = ConnectionUser.LockScreen)
        bench.model.allowLoud()
        assertTrue(bench.link.isLoud)
        bench.model.leave()
        assertFalse(bench.link.isLoud)
        assertEquals(ConnectionState.Connected, bench.connection)
    }

    @Test
    fun `coming back while the connection ends begins a new one after it`() {
        val bench = bench(LIVING_ROOM)
        bench.link.endTime = 500
        bench.enterOnline()
        bench.model.leave()
        bench.pass(ConnectionUser.Screen.stays)
        assertEquals("disconnect", bench.link.calls.last())
        bench.enter()
        assertEquals("the old one is still ending", "disconnect", bench.link.calls.last())
        bench.pass(500)
        assertEquals("open $LIVING_ROOM", bench.link.calls.last())
        bench.link.goOnline()
        bench.settle()
        assertEquals(ConnectionState.Connected, bench.connection)
    }

    @Test
    fun `damaged settings are said on the screen, not before`() {
        File(folder.root, "settings.json").writeText("{")
        val bench = bench(LIVING_ROOM)
        bench.enter(user = ConnectionUser.LockScreen)
        assertNull(bench.state.notice)
        bench.enter()
        assertEquals(Notice.SettingsReset, bench.state.notice)
    }

    @Test
    fun `the next start shows the last values at once and takes no commands for them`() {
        val before = bench(LIVING_ROOM)
        before.enter()
        before.link.goOnline(receiverView(volume = -33f))
        before.settle()
        before.model.leave()
        before.settle()

        val bench = bench(LIVING_ROOM)
        bench.enter()
        assertEquals(ConnectionState.Connecting, bench.connection)
        assertEquals(-33f, bench.volume.decibels)
        assertEquals("Media Player", bench.state.view?.main?.source?.name)
        assertNull(bench.state.source)
        assertFalse(bench.volume.canSet)

        val empty = receiverView(Connection.Reading, volume = null)
        bench.link.report(empty.copy(main = empty.main.copy(source = null)))
        bench.settle()
        assertEquals(-33f, bench.volume.decibels)
        assertNull(bench.state.source)
        assertFalse(bench.volume.canSet)
        bench.link.report(receiverView(Connection.Reading, volume = -20f))
        bench.settle()
        assertEquals(-20f, bench.volume.decibels)
        assertEquals("MPLAY", bench.state.source?.token)
        assertTrue(bench.volume.canSet)
    }

    @Test
    fun `what was told on this connection stands apart from the last values`() {
        val bench = bench(LIVING_ROOM)
        bench.enter()
        bench.link.goOnline(Scenes.music.copy(volumeScale = VolumeScale.DECIBELS))
        bench.settle()
        bench.model.reconnect()
        bench.settle()
        assertNull("nobody knows whether it is still so", bench.state.told)
        assertNull(bench.state.now)
        assertNull(bench.state.volumeNow.decibels)

        val empty = receiverView(
            Connection.Reading,
            volume = null,
            power = null
        ).copy(volumeScale = null, sources = emptyList())
        bench.link.report(empty.copy(main = empty.main.copy(source = null)))
        bench.settle()
        assertNull("nothing to show yet", bench.state.now)
        val nameless = Scenes.film.sources.last().run { copy(name = token) }
        val some = receiverView(Connection.Reading, volume = -20f).copy(volumeScale = null, sources = emptyList())
        bench.link.report(some.copy(main = some.main.copy(source = nameless)))
        bench.settle()
        assertEquals("the name is known from the list", "Phono", bench.state.now?.main?.source?.name)
        assertNull("the title is the one of before", bench.state.now?.playing)
        assertEquals(-20f, bench.state.volumeNow.decibels)
        assertEquals(VolumeScale.DECIBELS, bench.state.volumeNow.scale)
    }

    @Test
    fun `a volume without a known scale has none until it was asked for`() {
        val bench = bench(LIVING_ROOM)
        bench.enter()
        bench.link.report(receiverView(Connection.Reading).copy(volumeScale = null))
        bench.settle()
        assertEquals(-40f, bench.volume.decibels)
        assertNull(bench.volume.scale)
        bench.link.goOnline(receiverView().copy(volumeScale = null))
        bench.settle()
        assertEquals(VolumeScale.ABSOLUTE, bench.volume.scale)
    }

    @Test
    fun `an app ended without a word keeps the values all the same`() {
        val bench = bench(LIVING_ROOM)
        bench.enter()
        bench.link.goOnline(isEverythingRead = false)
        bench.pass(60_000)
        assertNull("there may be more to keep", bench.cache.load(LIVING_ROOM))
        bench.link.goOnline()
        bench.settle()
        assertEquals(-40f, bench.cache.load(LIVING_ROOM)?.view?.main?.volume)
    }

    /** What the library tells of [Scenes.film] while nobody asks it for the details. */
    private val cardOnly = Scenes.film.run {
        copy(
            main = main.copy(volume = -20f),
            zone2 = zone2?.copy(fixedVolume = null),
            sound = sound.copy(
                mode = "DOLBY ATMOS",
                category = null,
                menu = listOf(SoundModeChoice(category = null, "STEREO", active = false))
            ),
            settings = listOf(cinemaEq(null, BlockReason.NOT_READ_YET)),
            quickSelects = quickSelects.map { it.copy(name = null) },
            televisions = emptyList()
        )
    }

    private fun cinemaEq(isOn: Boolean?, block: BlockReason? = null) = switchSetting(SettingId.CINEMA_EQ, isOn, block)

    /** As it stands after a connection that offered it. */
    private fun unreadCinemaEq(isOn: Boolean?) = cinemaEq(isOn, BlockReason.NOT_READ_YET).copy(isOffered = true)

    private val everything = Scenes.film.run {
        copy(
            settings = listOf(cinemaEq(true)),
            zone2 = zone2?.copy(fixedVolume = true),
            quickSelects = Scenes.game.quickSelects
        )
    }

    @Test
    fun `half a minute after a tap leaves none of the last values out`() {
        val before = bench(LIVING_ROOM)
        before.enter()
        before.link.goOnline(everything)
        before.settle()
        before.model.leave(isForGood = true)
        before.settle()

        val bench = bench(LIVING_ROOM)
        bench.tap(Order.Louder)
        bench.link.goOnline(cardOnly, isEverythingRead = false)
        bench.pass(ConnectionUser.Tap.stays)
        assertEquals("disconnect", bench.link.calls.last())
        val kept = bench.cache.load(LIVING_ROOM)!!.view
        assertEquals("what was told is the newer", -20f, kept.main.volume)
        val sound = everything.sound
        assertEquals(sound.mode to sound.menu, kept.sound.mode to kept.sound.menu)
        assertEquals(listOf(unreadCinemaEq(true)), kept.settings)
        assertEquals(everything.quickSelects, kept.quickSelects)
        assertEquals(everything.televisions, kept.televisions)
        assertEquals(everything.signal, kept.signal)
        assertEquals("the app shows them at once", kept.sound, bench.state.view?.sound)
    }

    @Test
    fun `opened after a short reading the app has no gap and calls nothing missing`() {
        val bench = bench(LIVING_ROOM)
        bench.enter()
        bench.link.goOnline(everything)
        bench.settle()
        bench.enter(user = ConnectionUser.LockScreen)
        bench.model.leave()
        bench.model.reconnect()
        bench.link.goOnline(cardOnly, isEverythingRead = false)
        bench.pass(60_000)
        bench.enter()
        val sound = bench.state.view!!.sound
        assertEquals(everything.sound.mode to SoundCategory.MOVIE, sound.mode to sound.category)
        assertEquals(everything.sound.menu, sound.menu)
        assertEquals(everything.quickSelects, bench.state.view?.quickSelects)
        assertEquals("a setting of the receiver", true, bench.state.view?.zone2?.fixedVolume)
        val unread = listOf(unreadCinemaEq(null))
        assertEquals("an old value does not stand as one of now", unread, bench.state.view?.settings)
        val now = everything.copy(quickSelects = Scenes.film.quickSelects)
        bench.link.goOnline(now)
        bench.settle()
        assertEquals("the names were taken away meanwhile", now.quickSelects, bench.state.view?.quickSelects)
    }

    @Test
    fun `the curves of the equalizer are wanted only while its page is on the screen`() {
        val bench = bench(LIVING_ROOM)
        bench.enter()
        bench.enter(user = ConnectionUser.LockScreen)
        assertFalse(bench.link.showsEqualizer)
        bench.model.showEqualizer(true)
        assertTrue(bench.link.showsEqualizer)
        bench.model.leave()
        assertFalse("the page is still open, but nobody sees it", bench.link.showsEqualizer)
        bench.enter()
        assertTrue(bench.link.showsEqualizer)
        bench.model.showEqualizer(false)
        assertFalse(bench.link.showsEqualizer)
    }

    @Test
    fun `details are wanted only while the app is on the screen`() {
        val bench = bench(LIVING_ROOM)
        bench.tap(null)
        assertFalse(bench.link.showsDetails)
        bench.enter(user = ConnectionUser.LockScreen)
        assertFalse(bench.link.showsDetails)
        bench.enter()
        assertTrue(bench.link.showsDetails)
        bench.model.leave()
        assertFalse("also while the connection still waits for it to come back", bench.link.showsDetails)
    }

    @Test
    fun `the last values have the time until which they were those of now`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.pass(60_000)
        bench.model.leave()
        bench.settle()
        val left = ConnectionBench.MIDNIGHT + 60_000
        assertEquals("nothing changed since, so they are still true", left, bench.cache.load(LIVING_ROOM)?.at)
        bench.enter()
        bench.link.report(waiting)
        bench.settle()
        assertEquals(left, bench.state.valuesAt)
        assertTrue(bench.state.isUnreachable)
        bench.pass(30_000)
        bench.model.leave(isForGood = true)
        bench.settle()
        assertEquals(left, bench.state.valuesAt)
        assertEquals(left, bench.cache.load(LIVING_ROOM)?.at)

        val next = bench(LIVING_ROOM)
        next.model.setAccess(LocalNetworkAccess.Allowed)
        next.settle()
        assertEquals(left, next.state.valuesAt)
        assertFalse(next.state.isWanted)
        assertEquals("nobody needs a connection yet", emptyList<String>(), next.link.calls)
    }

    @Test
    fun `a receiver that did not answer stays unreachable after the try`() {
        val bench = bench(LIVING_ROOM)
        bench.tap(Order.SwitchOn)
        assertFalse(bench.state.isUnreachable)
        bench.link.report(waiting)
        bench.pass(ConnectionUser.Tap.stays)
        assertFalse(bench.state.isWanted)
        assertTrue(bench.state.isUnreachable)
        bench.enterOnline()
        assertFalse(bench.state.isUnreachable)
    }

    @Test
    fun `a connection Android cut after the app was left does not make the receiver unreachable`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.model.leave()
        assertFalse("nobody waits for new values", bench.state.isWanted)
        bench.pass(5_000)
        bench.link.report(waiting)
        bench.pass(ConnectionUser.Screen.stays)
        assertFalse(bench.state.isUnreachable)
    }

    @Test
    fun `every receiver has last values of its own, and they go with it`() {
        val bench = bench(LIVING_ROOM, CINEMA)
        bench.enterOnline()
        bench.model.choose(CINEMA)
        bench.settle()
        assertNull(bench.state.view)
        bench.link.goOnline(receiverView(volume = -20f))
        bench.settle()
        bench.model.choose(LIVING_ROOM)
        bench.settle()
        assertEquals(-40f, bench.state.view?.main?.volume)

        bench.model.rename(CINEMA, "Den") {}
        bench.settle()
        assertEquals(-20f, bench.cache.load("Den")?.view?.main?.volume)
        bench.model.remove(LIVING_ROOM)
        bench.settle()
        assertNull(bench.cache.load(LIVING_ROOM))
        assertEquals("Den", bench.state.receiver)
        assertEquals(-20f, bench.state.view?.main?.volume)
    }

    @Test
    fun `a held key of the remote control waits for the one before, a tap does not`() {
        val bench = bench(LIVING_ROOM)
        bench.enterOnline()
        bench.link.calls.clear()
        bench.link.keyTime = 400
        fun press(isHeld: Boolean) {
            bench.model.pressRemoteKey(RemoteKey.DOWN, isHeld)
            bench.settle()
        }
        repeat(3) { press(isHeld = true) }
        assertEquals(listOf("key DOWN"), bench.link.calls)
        bench.pass(400)
        press(isHeld = true)
        press(isHeld = false)
        assertEquals(3, bench.link.calls.size)
    }

    @Test
    fun `what cannot be saved is said`() {
        val bench = bench(LIVING_ROOM, CINEMA)
        bench.enterOnline()
        folder.delete()
        bench.model.choose(CINEMA)
        bench.settle()
        assertEquals(Notice.SettingsNotSaved, bench.state.notice)
    }

    @Test
    fun `that HEOS stopped the music is told while the app is on the screen`() {
        val bench = bench(LIVING_ROOM)
        assertNull("nobody is there yet", bench.link.playbackFailures)
        bench.enterOnline()
        for (reason in listOf("Could Not Download", null)) {
            bench.link.playbackFailures?.playbackFailed(session = 1u, reason)
            bench.settle()
            assertEquals(Notice.PlaybackStopped(reason), bench.state.notice)
            bench.model.noticeShown(Notice.PlaybackStopped(reason))
        }
        bench.link.playbackFailures?.playbackFailed(session = 7u, "Could Not Download")
        bench.settle()
        assertNull("of another receiver", bench.state.notice)
        bench.enter(user = ConnectionUser.LockScreen)
        bench.model.leave()
        bench.settle()
        assertNull("only the lock screen is left", bench.link.playbackFailures)
    }
}

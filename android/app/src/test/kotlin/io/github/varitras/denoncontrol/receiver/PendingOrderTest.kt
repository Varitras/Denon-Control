package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.Device
import io.github.varitras.denoncontrol.core.ReceiverView
import org.junit.Assert.assertEquals
import org.junit.Test

private const val LIVING_ROOM = "Living room"

class PendingOrderTest {
    private fun state(
        view: ReceiverView? = receiverView(),
        connection: ConnectionState = ConnectionState.Connected,
        receiver: String? = LIVING_ROOM,
        canSet: Boolean = true
    ) = AppState(
        volume = VolumeState(minimum = -80f, decibels = view?.main?.volume, canSet = canSet),
        connection = connection,
        devices = listOf(Device(LIVING_ROOM, "192.0.2.1")),
        receiver = receiver,
        view = view
    )

    private fun next(order: Order, state: AppState, after: Long = 0) =
        PendingOrder(order, LIVING_ROOM, at = 1_000).next(state, now = 1_000 + after)

    @Test
    fun `a connected receiver gets every order at once`() {
        for (order in Order.plain) assertEquals(order.key, OrderStep.CarryOut, next(order, state()))
    }

    @Test
    fun `an order waits for the connection, but not longer than ten seconds`() {
        val connecting = state(connection = ConnectionState.Connecting)
        assertEquals(OrderStep.Wait, next(Order.SwitchOff, connecting, after = 9_999))
        assertEquals(OrderStep.Drop, next(Order.SwitchOff, connecting, after = 10_000))
        assertEquals("nor is it late", OrderStep.Drop, next(Order.SwitchOff, state(), after = 10_000))
    }

    @Test
    fun `an order for another receiver than the one shown is dropped`() {
        assertEquals(OrderStep.Drop, next(Order.SwitchOn, state(receiver = "Cinema")))
        val none = state(connection = ConnectionState.NoReceiver, receiver = null).copy(devices = emptyList())
        assertEquals(OrderStep.Drop, next(Order.SwitchOn, none))
    }

    @Test
    fun `an order waits while the saved receivers are still being read`() {
        val starting = state(view = null, connection = ConnectionState.Starting, receiver = null)
        assertEquals(OrderStep.Wait, next(Order.SwitchOn, starting))
        val isRead = starting.copy(connection = ConnectionState.Connecting)
        assertEquals("the one to show is not chosen yet", OrderStep.Wait, next(Order.SwitchOn, isRead))
    }

    @Test
    fun `the volume moves only from a value of now`() {
        val old = receiverView(Connection.Reading, takesCommands = false)
        assertEquals(OrderStep.Wait, next(Order.Louder, state(old, ConnectionState.Reading, canSet = false)))
        assertEquals(OrderStep.Wait, next(Order.Softer, state(canSet = false)))
    }

    @Test
    fun `nothing is switched while the receiver takes no commands yet`() {
        val reading = state(receiverView(Connection.Reading, takesCommands = false), ConnectionState.Reading)
        for (order in Order.plain) assertEquals(order.key, OrderStep.Wait, next(order, reading))
    }

    @Test
    fun `a receiver that is off can be switched on, and nothing else`() {
        val off = state(receiverView(power = false), canSet = false)
        for (order in Order.plain) {
            val isPower = order == Order.SwitchOn || order == Order.SwitchOff
            assertEquals(order.key, if (isPower) OrderStep.CarryOut else OrderStep.Drop, next(order, off))
        }
    }

    private val television = Order.ChooseSource("TV")

    @Test
    fun `a source is chosen on a receiver that is on`() {
        assertEquals(OrderStep.CarryOut, next(television, state()))
        assertEquals(OrderStep.Drop, next(television, state(), after = 10_000))
        assertEquals(OrderStep.Drop, next(television, state(receiver = "Cinema")))
        val old = receiverView(Connection.Reading, takesCommands = false)
        assertEquals(OrderStep.Wait, next(television, state(old, ConnectionState.Reading)))
    }

    @Test
    fun `a source never switches a receiver on`() {
        assertEquals(OrderStep.Drop, next(television, state(receiverView(power = false))))
        assertEquals("nobody knows yet", OrderStep.Wait, next(television, state(receiverView(power = null))))
    }

    @Test
    fun `every order comes back from its key`() {
        for (order in Order.plain + television) assertEquals(order, Order.of(order.key))
        assertEquals(null, Order.of("something else"))
        assertEquals(null, Order.of(null))
    }
}

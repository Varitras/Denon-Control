package io.github.varitras.denoncontrol.receiver

/** What a tap outside the app asks for: always what is to be, never the opposite of what is. */
enum class Order { SwitchOn, SwitchOff, Mute, Unmute, Louder, Softer }

enum class OrderStep { Wait, CarryOut, Drop }

/** An [order] for the receiver called [receiver], given at [at] on the clock of [ReceiverConnection]. */
data class PendingOrder(val order: Order, val receiver: String, val at: Long) {
    fun next(state: AppState, now: Long): OrderStep {
        val isLate = now - at >= STAYS_VALID
        val isNoneShownYet = state.receiver == null && state.devices.isNotEmpty()
        val isReadingReceivers = state.connection == ConnectionState.Starting || isNoneShownYet
        val main = state.view?.main
        return when {
            isLate -> OrderStep.Drop
            isReadingReceivers -> OrderStep.Wait
            state.receiver != receiver -> OrderStep.Drop
            !state.connection.isUp || main?.takesCommands != true -> OrderStep.Wait
            order == Order.SwitchOn || order == Order.SwitchOff -> OrderStep.CarryOut
            main.power == false -> OrderStep.Drop
            order == Order.Mute || order == Order.Unmute || state.volume.canSet -> OrderStep.CarryOut
            else -> OrderStep.Wait
        }
    }

    private companion object {
        /** Milliseconds. Later nobody would connect what happens with the tap. */
        const val STAYS_VALID = 10_000L
    }
}

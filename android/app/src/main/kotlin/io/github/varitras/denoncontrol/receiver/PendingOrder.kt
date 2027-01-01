package io.github.varitras.denoncontrol.receiver

/** What a tap outside the app asks for: always what is to be, never the opposite of what is. */
sealed class Order(
    /** What a tap carries through Android, see [of]. */
    val key: String
) {
    data object SwitchOn : Order("switchOn")

    data object SwitchOff : Order("switchOff")

    data object Mute : Order("mute")

    data object Unmute : Order("unmute")

    data object Louder : Order("louder")

    data object Softer : Order("softer")

    /** [token] as in the receiver's list of sources. */
    data class ChooseSource(val token: String) : Order(SOURCE + token)

    companion object {
        private const val SOURCE = "source:"

        /** All that name nothing further. */
        val plain get() = listOf(SwitchOn, SwitchOff, Mute, Unmute, Louder, Softer)

        fun of(key: String?): Order? {
            if (key?.startsWith(SOURCE) == true) return ChooseSource(key.removePrefix(SOURCE))
            return plain.find { it.key == key }
        }
    }
}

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

            // It would switch the receiver on.
            order is Order.ChooseSource -> if (main.power == true) OrderStep.CarryOut else OrderStep.Wait

            order == Order.Mute || order == Order.Unmute || state.volume.canSet -> OrderStep.CarryOut

            else -> OrderStep.Wait
        }
    }

    private companion object {
        /** Milliseconds. Later nobody would connect what happens with the tap. */
        const val STAYS_VALID = 10_000L
    }
}

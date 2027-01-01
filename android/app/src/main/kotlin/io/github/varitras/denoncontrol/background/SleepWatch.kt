package io.github.varitras.denoncontrol.background

/**
 * Knows whether the phone slept so long that the connection may have ended without a word.
 * [running] counts milliseconds through a sleep, [awake] stands still meanwhile.
 */
class SleepWatch(private val running: () -> Long, private val awake: () -> Long) {
    private var sleptBefore = 0L
    private var wasIdle = false

    fun screenWentOff() {
        sleptBefore = slept()
        wasIdle = false
    }

    /** Android kept the apps from the network, which it does without the phone being asleep. */
    fun wentIdle() {
        wasIdle = true
    }

    fun isConnectionDoubtful(): Boolean = wasIdle || slept() - sleptBefore >= DOUBTFUL

    private fun slept() = running() - awake()

    private companion object {
        /** Milliseconds a connection survives for sure. */
        const val DOUBTFUL = 10_000L
    }
}

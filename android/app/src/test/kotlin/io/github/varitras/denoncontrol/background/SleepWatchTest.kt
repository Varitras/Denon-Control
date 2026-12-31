package io.github.varitras.denoncontrol.background

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SleepWatchTest {
    private var running = 50_000L
    private var awake = 20_000L
    private val watch = SleepWatch({ running }, { awake })

    private fun pass(milliseconds: Long, isAsleep: Boolean) {
        running += milliseconds
        if (!isAsleep) awake += milliseconds
    }

    @Test
    fun `an hour with the screen off but awake leaves the connection alone`() {
        watch.screenWentOff()
        pass(3_600_000, isAsleep = false)
        pass(9_999, isAsleep = true)
        assertFalse(watch.isConnectionDoubtful())
    }

    @Test
    fun `ten seconds of sleep make it doubtful, but not once more the next time`() {
        watch.screenWentOff()
        pass(10_000, isAsleep = true)
        assertTrue(watch.isConnectionDoubtful())
        watch.screenWentOff()
        assertFalse(watch.isConnectionDoubtful())
    }

    @Test
    fun `apps kept from the network make it doubtful, too`() {
        watch.screenWentOff()
        watch.wentIdle()
        assertTrue(watch.isConnectionDoubtful())
    }
}

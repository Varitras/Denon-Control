package io.github.varitras.denoncontrol.background

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Does [work] as often as it is [due], but with [pause] milliseconds in between, and always once
 * more after the last time. Android drops notifications that follow each other faster.
 */
class Pace(
    private val scope: CoroutineScope,
    private val clock: () -> Long,
    private val pause: Long,
    private val work: () -> Unit
) {
    private var last: Long? = null
    private var waiting: Job? = null

    fun due() {
        if (waiting?.isActive == true) return
        val rest = last?.let { it + pause - clock() } ?: 0
        if (rest <= 0) return doNow()
        waiting = scope.launch {
            delay(rest)
            // What the work itself makes due is for the next time.
            waiting = null
            doNow()
        }
    }

    fun cancel() {
        waiting?.cancel()
    }

    private fun doNow() {
        last = clock()
        work()
    }
}

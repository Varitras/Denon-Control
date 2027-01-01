package io.github.varitras.denoncontrol.background

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PaceTest {
    private val done = mutableListOf<Pair<Long, Int>>()
    private var newest = 0

    private fun TestScope.pace() = Pace(backgroundScope, { currentTime }, pause = 250) { done += currentTime to newest }

    @Test
    fun `the first comes at once, the newest of many a little later, and nothing after that`() = runTest {
        val pace = pace()
        advanceTimeBy(1_000)
        repeat(5) {
            newest = it
            pace.due()
            advanceTimeBy(20)
        }
        advanceTimeBy(5_000)
        assertEquals(listOf(1_000L to 0, 1_250L to 4), done)
    }

    @Test
    fun `what the work itself makes due is not lost`() = runTest {
        lateinit var pace: Pace
        pace = Pace(backgroundScope, { currentTime }, pause = 250) {
            done += currentTime to newest
            if (done.size < 3) pace.due()
        }
        pace.due()
        advanceTimeBy(5_000)
        assertEquals(listOf(0L, 250L, 500L), done.map { it.first })
    }

    @Test
    fun `what still waits at the end never comes`() = runTest {
        val pace = pace()
        pace.due()
        pace.due()
        pace.cancel()
        advanceTimeBy(5_000)
        assertEquals(1, done.size)
    }
}

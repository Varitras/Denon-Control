package io.github.varitras.denoncontrol.ui

import androidx.compose.runtime.remember
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import io.github.varitras.denoncontrol.ui.home.pageNameEntry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private const val TAKEN = "This name is already used."

@RunWith(RobolectricTestRunner::class)
class NameEntryTest {
    @get:Rule
    val screen = createComposeRule()

    private val saved = mutableListOf<String>()
    private var isClosed = false

    private fun entry(longest: Int = Int.MAX_VALUE) = NameEntry(
        "Living room",
        longest,
        save = { name, answer ->
            saved += name
            answer(TAKEN.takeIf { name == "Den" })
        },
        close = { isClosed = true }
    )

    @Test
    fun `a refused name stays with its reason until it is changed`() {
        val entry = entry()
        entry.type("Den")
        entry.confirm()
        assertEquals(TAKEN, entry.problem)
        assertFalse(isClosed)
        entry.type("Den 2")
        assertNull(entry.problem)
        entry.confirm()
        assertTrue(isClosed)
        assertEquals(listOf("Den", "Den 2"), saved)
    }

    @Test
    fun `a name that is needed cannot be left out`() {
        val entry = NameEntry("", isNeeded = true, save = { name, answer ->
            saved += name
            answer(null)
        }, close = { isClosed = true })
        for (empty in listOf("", "  ")) {
            entry.type(empty)
            assertFalse(entry.canConfirm)
            entry.confirm()
        }
        assertEquals(emptyList<String>(), saved)
        entry.type(" Evening ")
        assertTrue(entry.canConfirm)
        entry.confirm()
        assertTrue(isClosed)
        assertTrue(
            "a name that may be empty",
            entry().run {
                type("")
                canConfirm
            }
        )
    }

    @Test
    fun `a name ends where it is long enough`() {
        val entry = entry(longest = 5)
        entry.type("Cinema")
        assertEquals("Cinem", entry.name)
    }

    @Test
    fun `the usual name of a page is saved as none`() {
        fun enter(name: String) = pageNameEntry(name = null, "Cinema", { saved += it }, {}).run {
            type(name)
            confirm()
        }
        for (name in listOf(" Cinema ", "Films", "")) enter(name)
        assertEquals(listOf("", "Films", ""), saved)
    }

    /** Without the dialog around it: a text field in a window of its own never comes to rest here. */
    @Test
    fun `the field shows the name, takes another and says what is wrong with it`() {
        val entry = entry()
        screen.setContent { NameField(entry, "New name") }
        screen.onNodeWithText("Living room").performTextReplacement("Den")
        screen.runOnIdle { entry.confirm() }
        screen.onNodeWithText(TAKEN).assertIsDisplayed()
        screen.onNodeWithText("Den").performTextReplacement("Den 2")
        screen.onNodeWithText(TAKEN).assertDoesNotExist()
    }

    @Test
    fun `typing takes the place of the old name, and the keyboard's tick confirms it`() {
        screen.setContent { NameField(entry(), "New name") }
        screen.waitForIdle()
        screen.onNode(hasSetTextAction()).performTextInput("Attic")
        screen.onNode(hasSetTextAction()).performImeAction()
        screen.waitForIdle()
        assertEquals(listOf("Attic"), saved)
        assertTrue(isClosed)
    }

    @Test
    fun `a name begun stays when the phone is turned`() {
        val tester = StateRestorationTester(screen)
        lateinit var entry: NameEntry
        tester.setContent {
            entry = remember { entry() }
            NameField(entry, "New name")
        }
        screen.onNode(hasSetTextAction()).performTextInput("Attic")
        tester.emulateSavedInstanceStateRestore()
        screen.onNodeWithText("Attic").assertIsDisplayed()
        assertEquals("Attic", entry.name)
    }
}

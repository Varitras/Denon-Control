package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.performSemanticsAction
import org.junit.Assert.assertTrue

/** Moves a slider the way a screen reader does, and fails if the slider turns the value down. */
fun SemanticsNodeInteraction.slideTo(value: Float) {
    performSemanticsAction(SemanticsActions.SetProgress) { setProgress ->
        assertTrue("The slider did not take $value", setProgress(value))
    }
}

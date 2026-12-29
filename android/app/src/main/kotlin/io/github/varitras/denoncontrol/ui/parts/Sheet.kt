package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import io.github.varitras.denoncontrol.ui.VolumeKeysReachActivity
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** Slides over the page from below, at once as far as its [content] needs. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Sheet(close: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val whole = rememberBottomSheetState(SheetValue.Hidden, setOf(SheetValue.Hidden, SheetValue.Expanded))
    ModalBottomSheet(close, sheetState = whole, containerColor = MaterialTheme.colorScheme.surfaceContainerLow) {
        VolumeKeysReachActivity()
        content()
    }
}

@Composable
fun SheetTitle(text: String) = Text(
    text,
    Modifier.padding(horizontal = Spacing.section, vertical = Spacing.gap).semantics { heading() },
    style = MaterialTheme.typography.titleLarge
)

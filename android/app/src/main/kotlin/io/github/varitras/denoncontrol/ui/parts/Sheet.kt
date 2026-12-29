package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import io.github.varitras.denoncontrol.ui.VolumeKeysReachActivity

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

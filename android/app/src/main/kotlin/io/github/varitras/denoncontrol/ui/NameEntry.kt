package io.github.varitras.denoncontrol.ui

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.ui.theme.Shapes

/**
 * A name while it is changed. [save] takes it and tells what is wrong with it, or `null`; then
 * [close] is called.
 */
class NameEntry(
    start: String,
    private val longest: Int = Int.MAX_VALUE,
    private val save: (String, (String?) -> Unit) -> Unit,
    val close: () -> Unit
) {
    var name by mutableStateOf(start)
        private set

    /** What is wrong with the name, until it is changed. */
    var problem by mutableStateOf<String?>(null)
        private set

    fun type(text: String) {
        name = text.take(longest)
        problem = null
    }

    fun confirm() = save(name) { answer -> if (answer == null) close() else problem = answer }
}

@Composable
fun NameDialog(entry: NameEntry, title: String, label: String, usual: String? = null) = AlertDialog(
    entry.close,
    confirmButton = { TextButton(entry::confirm) { Text(stringResource(R.string.receiver_rename)) } },
    dismissButton = { TextButton(entry.close) { Text(stringResource(R.string.cancel)) } },
    title = { Text(title) },
    text = {
        VolumeKeysReachActivity()
        NameField(entry, label, usual)
    },
    shape = Shapes.tile
)

@Composable
internal fun NameField(entry: NameEntry, label: String, usual: String? = null) = OutlinedTextField(
    entry.name,
    entry::type,
    label = { Text(label) },
    placeholder = usual?.let { { Text(it) } },
    supportingText = entry.problem?.let { { Text(it) } },
    isError = entry.problem != null,
    singleLine = true,
    shape = Shapes.button
)

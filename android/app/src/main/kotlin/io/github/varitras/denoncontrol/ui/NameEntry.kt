package io.github.varitras.denoncontrol.ui

import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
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
    val close: () -> Unit,
    private val isNeeded: Boolean = false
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

    val canConfirm get() = !isNeeded || name.isNotBlank()

    fun confirm() {
        if (!canConfirm) return
        save(name) { answer -> if (answer == null) close() else problem = answer }
    }
}

@Composable
fun NameDialog(
    entry: NameEntry,
    title: String,
    label: String,
    usual: String? = null,
    confirm: String = stringResource(R.string.receiver_rename)
) = AlertDialog(
    entry.close,
    confirmButton = { TextButton(entry::confirm, enabled = entry.canConfirm) { Text(confirm) } },
    dismissButton = { TextButton(entry.close) { Text(stringResource(R.string.cancel)) } },
    title = { Text(title) },
    text = {
        VolumeKeysReachActivity()
        NameField(entry, label, usual)
    },
    shape = Shapes.tile
)

/** Ready to type: the old name is selected, so that the first letter takes its place. */
@Composable
internal fun NameField(entry: NameEntry, label: String, usual: String? = null) {
    var field by rememberSaveable(stateSaver = TextFieldValue.Saver) {
        mutableStateOf(TextFieldValue(entry.name, TextRange(0, entry.name.length)))
    }
    // On a turned phone the entry is a new one.
    LaunchedEffect(entry) { if (field.text != entry.name) entry.type(field.text) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(focus) { focus.requestFocus() }
    OutlinedTextField(
        field,
        {
            if (it.text != field.text) entry.type(it.text)
            field = if (it.text == entry.name) it else it.copy(entry.name)
        },
        Modifier.focusRequester(focus),
        label = { Text(label) },
        placeholder = usual?.let { { Text(it) } },
        supportingText = entry.problem?.let { { Text(it) } },
        isError = entry.problem != null,
        singleLine = true,
        shape = Shapes.button,
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions { entry.confirm() }
    )
}

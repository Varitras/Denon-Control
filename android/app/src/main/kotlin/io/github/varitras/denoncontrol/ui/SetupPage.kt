package io.github.varitras.denoncontrol.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.FoundDevice
import io.github.varitras.denoncontrol.core.FoundStatus
import io.github.varitras.denoncontrol.receiver.SetupProblem
import io.github.varitras.denoncontrol.receiver.SetupState
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

class SetupActions(
    val search: () -> Unit,
    val add: (FoundDevice) -> Unit,
    val checkAddress: (String) -> Unit,
    val openWifiSettings: () -> Unit,
    /** `null` while there is no receiver to go back to. */
    val close: (() -> Unit)?
)

/** Finds a receiver by itself or by its address. */
@Composable
fun SetupPage(setup: SetupState, hasNetwork: Boolean, actions: SetupActions, modifier: Modifier = Modifier) {
    actions.close?.let { BackHandler(onBack = it) }
    Box(modifier.fillMaxSize().safeDrawingPadding().imePadding(), Alignment.TopCenter) {
        Column(
            Modifier
                .widthIn(max = Spacing.pageWidth)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(Spacing.page),
            Arrangement.spacedBy(Spacing.section)
        ) {
            Title(actions.close)
            if (hasNetwork) SearchResults(setup, actions) else NoNetwork(actions.openWifiSettings)
            AddressEntry(setup, actions.checkAddress)
        }
    }
}

@Composable
private fun Title(close: (() -> Unit)?) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        close?.let {
            IconButton(it) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, stringResource(R.string.back)) }
        }
        Text(
            stringResource(R.string.setup_title),
            Modifier.padding(vertical = Spacing.gap).semantics { heading() },
            style = MaterialTheme.typography.headlineMedium
        )
    }
}

@Composable
private fun NoNetwork(openWifiSettings: () -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(Spacing.gap)) {
    SectionTitle(stringResource(R.string.wifi_missing))
    Text(stringResource(R.string.wifi_missing_detail), color = MaterialTheme.colorScheme.onSurfaceVariant)
    OutlinedButton(openWifiSettings) { Text(stringResource(R.string.wifi_settings)) }
}

@Composable
private fun SearchResults(setup: SetupState, actions: SetupActions) {
    val colours = MaterialTheme.colorScheme
    Column(verticalArrangement = Arrangement.spacedBy(Spacing.gap)) {
        SectionTitle(stringResource(R.string.setup_found))
        setup.found.orEmpty().forEach { FoundRow(it, actions.add) }
        if (setup.isSearching) {
            Busy(stringResource(R.string.setup_searching))
            return@Column
        }
        if (setup.found?.isEmpty() == true) {
            Text(stringResource(R.string.setup_nothing_found), color = colours.onSurfaceVariant)
        }
        OutlinedButton(actions.search) { Text(stringResource(R.string.search_again)) }
    }
}

@Composable
private fun FoundRow(found: FoundDevice, add: (FoundDevice) -> Unit) {
    val colours = MaterialTheme.colorScheme
    val note = when (val status = found.status) {
        FoundStatus.New -> null
        FoundStatus.Saved -> stringResource(R.string.setup_saved)
        is FoundStatus.Moved -> stringResource(R.string.setup_moved, status.name)
    }
    val icon = when (found.status) {
        FoundStatus.New -> Icons.Rounded.Add
        FoundStatus.Saved -> Icons.Rounded.Check
        is FoundStatus.Moved -> Icons.Rounded.Edit
    }
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = Sizes.control)
            .clip(Shapes.tile)
            .background(colours.surfaceContainer)
            .clickable { add(found) }
            .padding(Spacing.tile),
        Arrangement.spacedBy(Spacing.page),
        Alignment.CenterVertically
    ) {
        Column(Modifier.weight(1f)) {
            Text(found.name, style = MaterialTheme.typography.titleMedium)
            Text(
                listOfNotNull(found.model.takeIf { it != found.name }, found.host, note).joinToString(" · "),
                style = MaterialTheme.typography.bodyMedium,
                color = colours.onSurfaceVariant
            )
        }
        Icon(icon, null, tint = colours.primary)
    }
}

@Composable
private fun AddressEntry(setup: SetupState, check: (String) -> Unit) {
    var address by rememberSaveable { mutableStateOf("") }
    val problem = setup.problem?.let { problemText(it) }
    Column(verticalArrangement = Arrangement.spacedBy(Spacing.gap)) {
        SectionTitle(stringResource(R.string.setup_address_title))
        OutlinedTextField(
            address,
            { address = it },
            Modifier.fillMaxWidth(),
            label = { Text(stringResource(R.string.setup_address)) },
            supportingText = { Text(problem ?: stringResource(R.string.setup_address_hint)) },
            isError = problem != null,
            singleLine = true,
            shape = Shapes.button,
            // A host name is allowed, too; this keyboard has letters and does not correct them.
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions { check(address) }
        )
        if (setup.isChecking) {
            Busy(stringResource(R.string.setup_checking))
        } else {
            Button({ check(address) }, enabled = address.isNotBlank()) { Text(stringResource(R.string.setup_add)) }
        }
    }
}

@Composable
private fun problemText(problem: SetupProblem): String = when (problem) {
    is SetupProblem.NoReceiverAt -> stringResource(R.string.setup_no_receiver_at, problem.address)
    is SetupProblem.NotSaved -> deviceProblemText(LocalResources.current, problem.problem)
}

@Composable
private fun SectionTitle(text: String) =
    Text(text, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)

@Composable
private fun Busy(text: String) = Row(
    Modifier.heightIn(min = Sizes.touch),
    Arrangement.spacedBy(Spacing.page),
    Alignment.CenterVertically
) {
    CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

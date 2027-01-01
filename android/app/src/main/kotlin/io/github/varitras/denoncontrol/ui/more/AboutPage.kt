package io.github.varitras.denoncontrol.ui.more

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.ui.parts.Centred
import io.github.varitras.denoncontrol.ui.parts.DetailRow
import io.github.varitras.denoncontrol.ui.parts.PageTitle
import io.github.varitras.denoncontrol.ui.parts.RowGroup
import io.github.varitras.denoncontrol.ui.parts.ScrollingPage
import io.github.varitras.denoncontrol.ui.theme.Spacing
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private const val PROJECT_PAGE = "https://github.com/Varitras/Denon-Control"
private const val UNIFFI_SOURCE = "https://github.com/mozilla/uniffi-rs"

@Composable
fun AboutPage(openLink: (String) -> Unit, openLicences: (LicenceList) -> Unit, back: () -> Unit) =
    ScrollingPage(header = { PageTitle(stringResource(R.string.about), back) }) {
        val context = LocalContext.current
        val version = context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty()
        RowGroup(
            listOf(
                { shape ->
                    DetailRow(stringResource(R.string.app_name), shape, stringResource(R.string.version, version))
                },
                { shape ->
                    OutsideRow(R.string.project_page, R.string.project_page_about, shape) { openLink(PROJECT_PAGE) }
                }
            )
        )
        Note(stringResource(R.string.not_affiliated))
        RowGroup(
            listOf(
                { shape ->
                    DetailRow(
                        stringResource(R.string.licences_kotlin),
                        shape,
                        stringResource(R.string.licences_kotlin_about),
                        open = { openLicences(LicenceList.Kotlin) }
                    )
                },
                { shape ->
                    DetailRow(
                        stringResource(R.string.licences_rust),
                        shape,
                        stringResource(R.string.licences_rust_about),
                        open = { openLicences(LicenceList.Rust) }
                    )
                },
                { shape ->
                    OutsideRow(R.string.uniffi, R.string.uniffi_about, shape) { openLink(UNIFFI_SOURCE) }
                }
            ),
            Modifier.padding(top = Spacing.gap)
        )
    }

@Composable
private fun Note(text: String) = Text(
    text,
    Modifier.padding(Spacing.gap),
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    style = MaterialTheme.typography.bodyMedium
)

/** The licences of the parts this app is made of. */
@Composable
fun LicencePage(list: LicenceList, back: () -> Unit) = Centred {
    val assets = LocalContext.current.assets
    val entries by produceState(emptyList<LicenceEntry>(), list) {
        value = withContext(Dispatchers.IO) { list.read(assets) }
    }
    Column(Modifier.fillMaxSize()) {
        val title = if (list == LicenceList.Rust) R.string.licences_rust else R.string.licences_kotlin
        PageTitle(stringResource(title), back)
        LazyColumn(contentPadding = PaddingValues(Spacing.section, Spacing.gap)) {
            items(entries) { entry ->
                entry.name?.let {
                    val style = MaterialTheme.typography.titleMedium
                    Text(it, Modifier.padding(top = Spacing.page), style = style)
                }
                Text(
                    entry.text ?: stringResource(R.string.licence_among_rust),
                    Modifier.padding(bottom = Spacing.gap),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall
                )
            }
        }
    }
}

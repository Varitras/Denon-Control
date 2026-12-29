package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** On a wide screen everything stays in one column in the middle. */
@Composable
fun Centred(modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    Box(modifier.fillMaxWidth(), Alignment.TopCenter) {
        Box(Modifier.widthIn(max = Spacing.pageWidth)) { content() }
    }

/** The name of a page, with [aside] at the other end; [back] leads to the page above it. */
@Composable
fun PageTitle(title: String, back: (() -> Unit)? = null, aside: @Composable () -> Unit = {}) = Row(
    Modifier
        .fillMaxWidth()
        .heightIn(min = Sizes.control)
        .padding(start = if (back == null) Spacing.section else Spacing.gap, end = Spacing.gap),
    Arrangement.spacedBy(Spacing.gap),
    Alignment.CenterVertically
) {
    back?.let { IconButton(it) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, stringResource(R.string.back)) } }
    FittingText(title, MaterialTheme.typography.headlineLarge, Modifier.weight(1f).asHeading())
    aside()
}

/** A page that scrolls below its [header]. */
@Composable
fun ScrollingPage(header: @Composable () -> Unit, content: @Composable ColumnScope.() -> Unit) = Centred {
    Column(Modifier.fillMaxSize()) {
        header()
        Column(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = Spacing.page)
                .padding(bottom = Spacing.page),
            Arrangement.spacedBy(Spacing.gap),
            content = content
        )
    }
}

@Composable
fun SectionHeading(text: String, modifier: Modifier = Modifier) = Text(
    text,
    modifier.padding(start = Spacing.gap, top = Spacing.page).semantics { heading() },
    style = MaterialTheme.typography.titleMedium
)

/** Rows that belong together, see [Shapes.inGroup]. */
@Composable
fun RowGroup(rows: List<@Composable (Modifier) -> Unit>, modifier: Modifier = Modifier) =
    Column(modifier.fillMaxWidth(), Arrangement.spacedBy(Spacing.row)) {
        val behind = MaterialTheme.colorScheme.surfaceContainerHigh
        rows.forEachIndexed { index, row ->
            row(Modifier.fillMaxWidth().clip(Shapes.inGroup(index, rows.size)).background(behind))
        }
    }

/** A row of a [RowGroup] with a name, what it is about, and something at either end. */
@Composable
fun DetailRow(
    name: String,
    modifier: Modifier,
    detail: String? = null,
    open: (() -> Unit)? = null,
    start: (@Composable () -> Unit)? = null,
    end: (@Composable RowScope.() -> Unit)? = null
) = Row(
    modifier
        .then(if (open == null) Modifier else Modifier.clickable(role = Role.Button, onClick = open))
        .heightIn(min = Sizes.control)
        .padding(Spacing.page, Spacing.gap),
    Arrangement.spacedBy(Spacing.page),
    Alignment.CenterVertically
) {
    start?.invoke()
    Column(Modifier.weight(1f)) {
        Text(name, style = MaterialTheme.typography.titleMedium)
        detail?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, style = DetailStyle) }
    }
    end?.invoke(this)
}

private val DetailStyle @Composable get() = MaterialTheme.typography.bodyMedium

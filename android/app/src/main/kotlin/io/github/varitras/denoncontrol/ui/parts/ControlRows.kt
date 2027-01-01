package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberSliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.ui.VolumeKeysReachActivity
import io.github.varitras.denoncontrol.ui.blockText
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits

private const val BLOCKED_ALPHA = 0.5f

/**
 * `null` while nothing is blocked, without a connection, which the page says once for all, and for a
 * value still to come, where a dash stands.
 */
@Composable
private fun reasonText(block: BlockReason?, words: (BlockReason) -> Int = ::blockText): String? =
    block?.takeUnless { it == BlockReason.OFFLINE || it == BlockReason.NOT_READ_YET }
        ?.let { stringResource(words(it)) }

@Composable
fun Reason(block: BlockReason?) {
    reasonText(block)?.let { Quiet(it) }
}

/** For a control that shows no value of its own, where the dash would stand. */
@Composable
fun dashOrReason(block: BlockReason?, words: (BlockReason) -> Int = ::blockText): String? =
    if (block == BlockReason.NOT_READ_YET) stringResource(R.string.value_unknown) else reasonText(block, words)

/** What blocks every one of several rows; `null` when one of them has another reason or none. */
fun sharedBlock(blocks: List<BlockReason?>): BlockReason? = blocks.distinct().singleOrNull().takeIf { blocks.size > 1 }

/** What a row still has to say itself when [shared] stands above all of them. */
fun BlockReason?.unlessSaid(shared: BlockReason?) = takeIf { it != shared || it == BlockReason.NOT_READ_YET }

/** Above the rows it is about. */
@Composable
fun Note(text: String) = Quiet(text, Modifier.padding(horizontal = Spacing.gap))

/** The reason all rows below share. */
@Composable
fun SharedReason(block: BlockReason?) {
    reasonText(block)?.let { Note(it) }
}

@Composable
fun Quiet(text: String, modifier: Modifier = Modifier) = Text(
    text,
    modifier.readAs(text),
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    style = MaterialTheme.typography.bodyMedium
)

/** Greys what cannot be changed now, but not the reason beside it. */
fun Modifier.greyedUnless(isEnabled: Boolean) = if (isEnabled) this else alpha(BLOCKED_ALPHA)

/** The name of a control with its [value] at the other end. */
@Composable
fun NameAndValue(name: String, value: String?, isEnabled: Boolean, modifier: Modifier = Modifier) = Row(
    modifier.fillMaxWidth().greyedUnless(isEnabled),
    Arrangement.spacedBy(Spacing.gap),
    Alignment.CenterVertically
) {
    Text(name, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
    if (value == null) return@Row
    Text(
        value,
        Modifier.readAs(value),
        color = MaterialTheme.colorScheme.primary,
        style = MaterialTheme.typography.titleMedium.withTabularDigits
    )
}

/** Which numbers a [ValueSlider] covers, and whether zero stands in its middle. */
class SliderScale(val range: ClosedFloatingPointRange<Float>, val isCentred: Boolean)

/** A screen reader calls it [name] and its value [text]; the page shows both above it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ValueSlider(
    name: String,
    text: String,
    value: Float,
    scale: SliderScale,
    isEnabled: Boolean,
    modifier: Modifier = Modifier,
    letGo: () -> Unit,
    hold: (Float) -> Unit
) {
    val slider = rememberSliderState(value, 0, scale.range)
    SideEffect { slider.value = value }
    Slider(
        slider,
        hold,
        modifier.semantics {
            contentDescription = name
            stateDescription = text
        },
        isEnabled,
        onValueChangeFinished = letGo,
        track = {
            if (scale.isCentred) {
                SliderDefaults.CenteredTrack(it, enabled = isEnabled)
            } else {
                SliderDefaults.Track(it, enabled = isEnabled)
            }
        }
    )
}

/** What is asked before something that may surprise; [yes] names what then happens. */
class Question(val title: String, val text: String, val yes: String)

@Composable
fun QuestionDialog(question: Question, close: () -> Unit, agree: () -> Unit) = AlertDialog(
    close,
    confirmButton = {
        TextButton(
            {
                close()
                agree()
            }
        ) { Text(question.yes) }
    },
    dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
    title = { Text(question.title) },
    text = {
        VolumeKeysReachActivity()
        Text(question.text)
    },
    shape = Shapes.tile
)

package io.github.varitras.denoncontrol.ui.sound

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.SportsEsports
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.ChoiceView
import io.github.varitras.denoncontrol.core.LevelControl
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.ui.blockText
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.diracChoices
import io.github.varitras.denoncontrol.ui.parts.Choice
import io.github.varitras.denoncontrol.ui.parts.ChoiceStrip
import io.github.varitras.denoncontrol.ui.parts.DetailRow
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.RowGroup
import io.github.varitras.denoncontrol.ui.parts.SectionHeading
import io.github.varitras.denoncontrol.ui.parts.categoryName
import io.github.varitras.denoncontrol.ui.parts.readAs
import io.github.varitras.denoncontrol.ui.parts.roomCorrectionNames
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

private const val BLOCKED_ALPHA = 0.5f

/** Everything that changes the sound. What cannot be changed now stays, greyed and with its reason. */
@Composable
fun SoundControls(content: HomeContent) {
    val sound = content.view.sound
    Categories(content)
    RowGroup(listOf { shape -> SoundModeRow(content, shape) })
    if (sound.room != RoomCorrection.None) {
        SectionHeading(stringResource(R.string.tile_room_correction))
        RoomCorrectionChoice(sound.room, content)
    }
    SectionHeading(stringResource(R.string.tone))
    Tone(content)
    SectionHeading(stringResource(R.string.levels))
    SpeakerLevels(content)
    SectionHeading(stringResource(R.string.speech_and_loudness))
    DialogueEnhancer(sound.dialogueEnhancer, content)
    RowGroup(listOf { shape -> DynamicVolumeRow(sound.dynamicVolume, shape) })
}

private fun categoryIcon(category: SoundCategory): ImageVector = when (category) {
    SoundCategory.MOVIE -> Icons.Rounded.Movie
    SoundCategory.MUSIC -> Icons.Rounded.MusicNote
    SoundCategory.GAME -> Icons.Rounded.SportsEsports
    SoundCategory.PURE -> Icons.Rounded.GraphicEq
}

@Composable
private fun Categories(content: HomeContent) =
    Row(Modifier.fillMaxWidth().selectableGroup(), Arrangement.spacedBy(Spacing.gap)) {
        SoundCategory.entries.forEach { category ->
            CategoryButton(category, category == content.view.sound.category, content, Modifier.weight(1f))
        }
    }

@Composable
private fun CategoryButton(category: SoundCategory, isChosen: Boolean, content: HomeContent, modifier: Modifier) {
    val colours = MaterialTheme.colorScheme
    val behind by animateColorAsState(if (isChosen) colours.primary else colours.surfaceContainerHigh)
    Column(
        modifier
            .clip(Shapes.tile)
            .selectable(isChosen, content.isCurrent, Role.RadioButton) {
                content.controls.selectSoundCategory(category)
            }
            .padding(bottom = Spacing.gap),
        Arrangement.spacedBy(Spacing.gap),
        Alignment.CenterHorizontally
    ) {
        Box(
            Modifier.fillMaxWidth().height(Sizes.control).clip(Shapes.tile).background(behind),
            Alignment.Center
        ) {
            Icon(categoryIcon(category), null, tint = if (isChosen) colours.onPrimary else colours.onSurfaceVariant)
        }
        FittingText(
            categoryName(category),
            MaterialTheme.typography.labelLarge,
            colour = if (isChosen) colours.primary else colours.onSurfaceVariant,
            textAlign = TextAlign.Center
        )
    }
}

@Composable
private fun SoundModeRow(content: HomeContent, modifier: Modifier) {
    val isOffered = content.view.sound.menu.isNotEmpty()
    DetailRow(
        content.view.sound.mode ?: stringResource(R.string.value_unknown),
        modifier,
        stringResource(R.string.sound_mode),
        open = { content.open(HomeSheet.SoundModes) }.takeIf { isOffered }
    ) {
        if (!isOffered) return@DetailRow
        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
        Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, stringResource(R.string.sound_mode_list), tint = quiet)
    }
}

@Composable
private fun RoomCorrectionChoice(room: RoomCorrection, content: HomeContent) {
    if (room is RoomCorrection.Dirac && room.slots.isNotEmpty()) return ChoiceStrip(diracChoices(room, content))
    val isAudyssey = room is RoomCorrection.Audyssey
    val name = if (isAudyssey) stringResource(R.string.audyssey_multeq) else stringResource(R.string.dirac)
    val reason = BlockReason.ONLY_SHOWN.takeIf { isAudyssey }
    RowGroup(listOf { shape -> ShownRow(name, roomCorrectionNames(room).first(), reason, shape) })
}

/** A value nobody can change here; it goes below its name where there is no room beside it. */
@Composable
private fun ShownRow(name: String, value: String, reason: BlockReason?, modifier: Modifier) = Column(
    modifier.semantics(mergeDescendants = true) {}.heightIn(min = Sizes.control).padding(Spacing.page, Spacing.gap),
    Arrangement.Center
) {
    val style = MaterialTheme.typography.titleMedium
    FlowRow(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
        Text(name, Modifier.padding(end = Spacing.page), style = style)
        Text(value, Modifier.readAs(value), color = MaterialTheme.colorScheme.onSurfaceVariant, style = style)
    }
    Reason(reason)
}

@Composable
private fun Tone(content: HomeContent) {
    val sound = content.view.sound
    val controls = content.controls
    RowGroup(
        listOf(
            { shape -> ToneControlRow(sound.toneControl, content, shape) },
            { shape ->
                LevelRow(stringResource(R.string.bass), sound.bass, content.isCurrent, shape) {
                    controls.setLevel(LevelControl.Bass, it)
                }
            },
            { shape ->
                LevelRow(stringResource(R.string.treble), sound.treble, content.isCurrent, shape) {
                    controls.setLevel(LevelControl.Treble, it)
                }
            }
        )
    )
}

@Composable
private fun ToneControlRow(isOn: Boolean?, content: HomeContent, modifier: Modifier) {
    val isEnabled = content.isCurrent && isOn != null
    Row(
        modifier
            .heightIn(min = Sizes.control)
            .toggleable(isOn == true, isEnabled, Role.Switch, onValueChange = content.controls::setToneControl)
            .padding(horizontal = Spacing.page, vertical = Spacing.gap),
        Arrangement.spacedBy(Spacing.page),
        Alignment.CenterVertically
    ) {
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.tone_control), style = MaterialTheme.typography.titleMedium)
            // Read together with the levels it switches.
            val isToCome = content.view.sound.bass.block == BlockReason.NOT_READ_YET
            val block = if (isToCome) BlockReason.NOT_READ_YET else BlockReason.NOT_OFFERED
            if (isOn == null && content.isCurrent) DashOrReason(block)
        }
        Switch(isOn == true, onCheckedChange = null, enabled = isEnabled)
    }
}

@Composable
private fun SpeakerLevels(content: HomeContent) {
    val sound = content.view.sound
    val controls = content.controls
    val center: @Composable (Modifier) -> Unit = { shape ->
        StepRow(stringResource(R.string.speaker_center), sound.center, content.isCurrent, shape) {
            controls.stepLevel(LevelControl.Center, it)
        }
    }
    val subwoofers = sound.subwoofers.mapIndexed<_, @Composable (Modifier) -> Unit> { index, level ->
        { shape ->
            val name = if (sound.subwoofers.size == 1) {
                stringResource(R.string.speaker_subwoofer)
            } else {
                stringResource(R.string.subwoofer_number, index + 1)
            }
            LevelRow(name, level, content.isCurrent, shape) {
                controls.setLevel(LevelControl.Subwoofer((index + 1).toUByte()), it)
            }
        }
    }
    RowGroup(listOf(center) + subwoofers)
}

@Composable
private fun DialogueEnhancer(enhancer: ChoiceView, content: HomeContent) {
    val names = listOf(R.string.off, R.string.enhancer_low, R.string.enhancer_medium, R.string.enhancer_high)
    val block = enhancer.block
    val isEnabled = content.isCurrent && block == null
    val choices = names.take(enhancer.choices.toInt()).mapIndexed { value, name ->
        Choice(
            listOf(stringResource(name)),
            isChosen = enhancer.value?.toInt() == value,
            isEnabled = isEnabled,
            isAvailable = isEnabled || !content.isCurrent || block == BlockReason.NOT_READ_YET
        ) { content.controls.setDialogueEnhancer(value.toUByte()) }
    }
    RowGroup(
        listOf { shape ->
            Column(shape.padding(vertical = Spacing.gap), Arrangement.spacedBy(Spacing.gap)) {
                Column(Modifier.padding(horizontal = Spacing.page)) {
                    Text(stringResource(R.string.dialogue_enhancer), style = MaterialTheme.typography.titleMedium)
                    DashOrReason(block)
                }
                ChoiceStrip(choices, Modifier.padding(horizontal = Spacing.gap))
            }
        }
    )
}

@Composable
private fun DynamicVolumeRow(volume: ChoiceView, modifier: Modifier) {
    val names = listOf(R.string.off, R.string.volume_light, R.string.volume_medium, R.string.volume_heavy)
    val value = volume.value?.let { names.getOrNull(it.toInt()) }
    ShownRow(
        stringResource(R.string.dynamic_volume),
        stringResource(value ?: R.string.value_unknown),
        volume.block,
        modifier
    )
}

/**
 * `null` while nothing is blocked, without a connection, which the page says once for all, and for a
 * value still to come, where a dash stands.
 */
@Composable
private fun reasonText(block: BlockReason?): String? =
    block?.takeUnless { it == BlockReason.OFFLINE || it == BlockReason.NOT_READ_YET }
        ?.let { stringResource(blockText(it)) }

@Composable
internal fun Reason(block: BlockReason?) {
    reasonText(block)?.let { Quiet(it) }
}

/** For a control that shows no value of its own, where the dash would stand. */
@Composable
private fun DashOrReason(block: BlockReason?) =
    if (block == BlockReason.NOT_READ_YET) Quiet(stringResource(R.string.value_unknown)) else Reason(block)

@Composable
internal fun Quiet(text: String) =
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)

/** Greys what cannot be changed now, but not the reason beside it. */
internal fun Modifier.greyedUnless(isEnabled: Boolean) = if (isEnabled) this else alpha(BLOCKED_ALPHA)

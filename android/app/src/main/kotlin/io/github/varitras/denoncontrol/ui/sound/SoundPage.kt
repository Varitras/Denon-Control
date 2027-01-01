package io.github.varitras.denoncontrol.ui.sound

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.SportsEsports
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingValue
import io.github.varitras.denoncontrol.core.SettingView
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.ui.equalizerBlockText
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.diracChoices
import io.github.varitras.denoncontrol.ui.parts.ChoiceStrip
import io.github.varitras.denoncontrol.ui.parts.DetailRow
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.NameAndValue
import io.github.varitras.denoncontrol.ui.parts.Note
import io.github.varitras.denoncontrol.ui.parts.RowGroup
import io.github.varitras.denoncontrol.ui.parts.SectionHeading
import io.github.varitras.denoncontrol.ui.parts.categoryName
import io.github.varitras.denoncontrol.ui.parts.reasonText
import io.github.varitras.denoncontrol.ui.parts.roomCorrectionNames
import io.github.varitras.denoncontrol.ui.setting.SettingGroup
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** What the page is divided into. */
enum class SoundTab(val label: Int) {
    Mode(R.string.sound_mode_short),
    Levels(R.string.levels),
    Room(R.string.room_short)
}

private val FILM_AND_SPEECH = setOf(
    SettingId.DIALOGUE_ENHANCER,
    SettingId.DYNAMIC_COMPRESSION,
    SettingId.CINEMA_EQ,
    SettingId.LOUDNESS_MANAGEMENT,
    SettingId.AUDIO_DELAY
)

private val OF_THE_SOUND_MODE = setOf(
    SettingId.BASS_SYNC,
    SettingId.HEADPHONE_EQ,
    SettingId.SPEAKER_VIRTUALIZER,
    SettingId.IMAX,
    SettingId.IMAX_AUDIO,
    SettingId.IMAX_HIGH_PASS,
    SettingId.IMAX_LOW_PASS,
    SettingId.IMAX_SUBWOOFER_OUTPUT,
    SettingId.EFFECT_LEVEL,
    SettingId.DELAY_TIME,
    SettingId.RESTORER,
    SettingId.CENTER_SPREAD
)

private val AUDYSSEY =
    setOf(SettingId.MULT_EQ, SettingId.DYNAMIC_EQ, SettingId.REFERENCE_LEVEL, SettingId.DYNAMIC_VOLUME)

/** Everything that changes the sound. What cannot be changed now stays, greyed and with its reason. */
@Composable
fun SoundControls(tab: SoundTab, content: HomeContent, openEqualizer: () -> Unit) = when (tab) {
    SoundTab.Mode -> ModeTab(content)
    SoundTab.Levels -> LevelsTab(content)
    SoundTab.Room -> RoomTab(content, openEqualizer)
}

@Composable
private fun ModeTab(content: HomeContent) {
    val settings = content.view.settings
    Categories(content)
    RowGroup(listOf { shape -> SoundModeRow(content, shape) })
    Section(R.string.film_and_speech, settings.filter { it.id in FILM_AND_SPEECH }, content)
    // The receiver has far more of them than it takes in any one sound mode.
    val offered = settings.filter { it.id in OF_THE_SOUND_MODE && it.isOffered == true }
    Section(R.string.of_this_sound_mode, offered, content)
}

@Composable
private fun RoomTab(content: HomeContent, openEqualizer: () -> Unit) {
    val room = content.view.sound.room
    val settings = content.view.settings
    when (room) {
        is RoomCorrection.Dirac -> {
            SectionHeading(stringResource(R.string.dirac))
            DiracChoice(room, content)
        }

        is RoomCorrection.Audyssey -> Section(R.string.audyssey, settings.filter { it.id in AUDYSSEY }, content)

        RoomCorrection.Unknown -> {
            SectionHeading(stringResource(R.string.tile_room_correction))
            Note(stringResource(R.string.value_unknown))
        }

        RoomCorrection.None -> Unit
    }
    val hasCurves = content.view.equalizer != null
    val setup = settings.filter {
        it.id == SettingId.SPEAKER_PRESET || (it.id == SettingId.GRAPHIC_EQ && !hasCurves)
    }
    val equalizer = @Composable { shape: Modifier -> EqualizerRow(content, shape, openEqualizer) }
    SettingGroup(
        setup,
        content.isCurrent,
        content.controls,
        Modifier.padding(top = Spacing.gap),
        others = listOfNotNull(equalizer.takeIf { hasCurves })
    )
}

@Composable
private fun EqualizerRow(content: HomeContent, modifier: Modifier, open: () -> Unit) {
    val setting = content.view.settings.find { it.id == SettingId.GRAPHIC_EQ }
    val state = when ((setting?.value as? SettingValue.Switch)?.on) {
        true -> stringResource(R.string.on)
        false -> stringResource(R.string.off)
        null -> stringResource(R.string.value_unknown)
    }
    val reason = reasonText(content.view.equalizer?.block ?: setting?.block, ::equalizerBlockText)
    DetailRow(stringResource(R.string.graphic_eq), modifier, reason ?: state, open) {
        Icon(
            Icons.AutoMirrored.Rounded.KeyboardArrowRight,
            null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant
        )
    }
}

@Composable
private fun Section(title: Int, settings: List<SettingView>, content: HomeContent) {
    if (settings.isEmpty()) return
    SectionHeading(stringResource(title))
    SettingGroup(settings, content.isCurrent, content.controls)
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
private fun DiracChoice(dirac: RoomCorrection.Dirac, content: HomeContent) {
    if (dirac.slots.isNotEmpty()) return ChoiceStrip(diracChoices(dirac, content))
    val active = roomCorrectionNames(dirac).first()
    RowGroup(
        listOf { shape ->
            NameAndValue(
                stringResource(R.string.dirac_filter),
                active,
                isEnabled = true,
                shape.padding(Spacing.page).semantics(mergeDescendants = true) {}
            )
        }
    )
}

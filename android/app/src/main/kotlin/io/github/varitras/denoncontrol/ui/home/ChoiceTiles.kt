package io.github.varitras.denoncontrol.ui.home

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.TileSize
import io.github.varitras.denoncontrol.tiles.recentSources
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.volumeText

/** How many quick selects a tile offers, as many as the remote control has. */
private const val QUICK_SELECTS = 4
private const val NAME_LINES = 2
private const val UNAVAILABLE_ALPHA = 0.5f
private val CHOICE_PADDING = 5.dp
private val CHOICE_GAP = 4.dp

/** One of several to choose from. */
private class Choice(
    val names: List<String>,
    val isChosen: Boolean,
    val isEnabled: Boolean,
    /** Greyed by itself, unlike all of them while the tile waits for the receiver. */
    val isAvailable: Boolean = true,
    val icon: ImageVector? = null,
    /** Not one to be chosen itself, but the way to more. */
    val opensMore: Boolean = false,
    val spoken: String = names.first(),
    val choose: () -> Unit
)

@Composable
private fun Choices(rows: List<List<Choice>>, openAll: (() -> Unit)? = null, openAllLabel: String? = null) =
    Column(Modifier.fillMaxSize().padding(CHOICE_PADDING), Arrangement.spacedBy(CHOICE_GAP)) {
        rows.forEach { row ->
            Row(Modifier.fillMaxWidth().weight(1f), Arrangement.spacedBy(CHOICE_GAP)) {
                row.forEach { ChoiceButton(it, openAll, openAllLabel, Modifier.weight(1f)) }
            }
        }
    }

@Composable
private fun ChoiceButton(choice: Choice, openAll: (() -> Unit)?, openAllLabel: String?, modifier: Modifier) {
    val colours = MaterialTheme.colorScheme
    val full = if (choice.isChosen) colours.onSecondaryContainer else colours.onSurfaceVariant
    val colour = full.copy(alpha = if (choice.isAvailable) 1f else UNAVAILABLE_ALPHA)
    val behind by animateColorAsState(if (choice.isChosen) colours.secondaryContainer else Color.Transparent)
    Column(
        modifier
            .fillMaxHeight()
            .clip(Shapes.choice)
            .background(behind)
            .combinedClickable(
                enabled = choice.isEnabled,
                onLongClick = openAll,
                onLongClickLabel = openAllLabel,
                onClick = choice.choose
            )
            .semantics {
                role = if (choice.opensMore) Role.Button else Role.RadioButton
                if (!choice.opensMore) selected = choice.isChosen
            }
            .padding(horizontal = 2.dp, vertical = 4.dp),
        Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally
    ) {
        choice.icon?.let { Icon(it, null, tint = colour) }
        val style = if (choice.icon ==
            null
        ) {
            MaterialTheme.typography.labelLarge
        } else {
            MaterialTheme.typography.labelMedium
        }
        // A name of one line leaves the second one free, so that all icons stand in line.
        val lines = with(LocalDensity.current) { style.lineHeight.toDp() * NAME_LINES }
        Box(if (choice.icon == null) Modifier else Modifier.height(lines)) {
            FittingText(choice.names, style, Modifier, colour, NAME_LINES, TextAlign.Center, choice.spoken)
        }
    }
}

@Composable
fun SourcesTile(content: HomeContent, isNarrow: Boolean) {
    val current = content.view.main.source
    if (isNarrow) {
        val name = current?.let { sourceName(it) } ?: stringResource(R.string.value_unknown)
        return SingleValue(stringResource(R.string.source), Shown(name), isNarrow = false)
    }
    val offered = recentSources(content.view.sources, content.recentSources)
    val choices = offered.map { source ->
        Choice(
            listOf(sourceName(source)),
            isChosen = source.token == current?.token,
            isEnabled = content.takesSource,
            icon = sourceIcon(source.kind)
        ) { content.controls.selectSource(source.token) }
    }
    val all = Choice(
        listOf(stringResource(R.string.sources_all)),
        isChosen = false,
        isEnabled = content.view.sources.isNotEmpty(),
        icon = Icons.Rounded.MoreHoriz,
        opensMore = true,
        spoken = stringResource(R.string.sources_all_spoken)
    ) { content.open(HomeSheet.Sources(ZoneId.MAIN)) }
    Choices(listOf(choices + all))
}

@Composable
fun SoundModeTile(content: HomeContent, isNarrow: Boolean) {
    val sound = content.view.sound
    if (isNarrow) {
        val name = sound.category?.let { categoryName(it) } ?: sound.mode ?: stringResource(R.string.value_unknown)
        return SingleValue(stringResource(R.string.tile_sound_mode), Shown(name), isNarrow = false)
    }
    val choices = SoundCategory.entries.map { category ->
        Choice(
            listOf(categoryName(category)),
            isChosen = category == sound.category,
            isEnabled = content.isCurrent
        ) { content.controls.selectSoundCategory(category) }
    }
    Choices(
        listOf(choices),
        openAll = { content.open(HomeSheet.SoundModes) },
        openAllLabel = stringResource(R.string.sound_mode_list)
    )
}

@Composable
fun RoomCorrectionTile(content: HomeContent, isNarrow: Boolean) {
    val room = content.view.sound.room
    if (isNarrow || room !is RoomCorrection.Dirac || room.slots.isEmpty()) {
        val name = stringResource(R.string.tile_room_correction)
        return SingleValue(name, Shown(roomCorrectionNames(room)), isNarrow = false)
    }
    val off = Choice(
        listOf(stringResource(R.string.off)),
        isChosen = room.active == DiracActive.Off,
        isEnabled = content.isCurrent
    ) { content.controls.selectDiracSlot(null) }
    val slots = room.slots.map { slot ->
        Choice(
            diracNames(slot).reversed(),
            isChosen = room.active == DiracActive.Slot(slot.slot),
            isEnabled = content.isCurrent && slot.hasFilter != false,
            isAvailable = slot.hasFilter != false
        ) { content.controls.selectDiracSlot(slot.slot) }
    }
    Choices(listOf(listOf(off) + slots))
}

@Composable
fun QuickSelectTile(content: HomeContent, size: TileSize) {
    val choices = content.view.quickSelects.take(QUICK_SELECTS).map { quickSelect ->
        val number = quickSelect.slot.toInt()
        val usual = stringResource(R.string.quick_select_slot, number)
        Choice(
            quickSelect.name?.let(::listOf) ?: listOf(usual, "$number"),
            isChosen = quickSelect.slot == content.view.main.quickSelect,
            isEnabled = content.isCurrent
        ) { content.controls.quickSelect(quickSelect.slot) }
    }
    Choices(choices.chunked(size.width))
}

@Composable
fun Zone2Tile(content: HomeContent, isNarrow: Boolean) {
    val zone = content.view.zone2
    val name = stringResource(R.string.tile_zone2)
    val unknown = stringResource(R.string.value_unknown)
    if (zone?.power != true) {
        val text = if (zone?.power == false) stringResource(R.string.off) else unknown
        return SingleValue(name, Shown(text), isNarrow)
    }
    val volume = zone.volume?.takeIf { zone.fixedVolume != true }?.let {
        volumeText(it, content.minimumVolume, zone.step, content.view.volumeScale).main
    }
    val on = stringResource(R.string.on)
    if (isNarrow) return SingleValue(name, Shown(volume ?: on), isNarrow = true)
    val source = zone.source?.let { sourceName(it) }
    val texts = listOfNotNull(
        listOfNotNull(source, volume).joinToString(", ").ifEmpty { null },
        source,
        on
    )
    SingleValue(name, Shown(texts), isNarrow = false)
}

@Composable
fun SleepTile(sleep: SleepView, isNarrow: Boolean) {
    val text = when (sleep) {
        SleepView.Unknown -> stringResource(R.string.value_unknown)
        SleepView.Off -> stringResource(R.string.off)
        is SleepView.Minutes -> stringResource(R.string.minutes, sleep.minutes.toInt())
    }
    SingleValue(stringResource(R.string.tile_sleep), Shown(text), isNarrow)
}

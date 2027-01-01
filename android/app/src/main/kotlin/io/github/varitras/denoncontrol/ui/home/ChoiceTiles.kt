package io.github.varitras.denoncontrol.ui.home

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.TileSize
import io.github.varitras.denoncontrol.tiles.recentSources
import io.github.varitras.denoncontrol.ui.parts.Choice
import io.github.varitras.denoncontrol.ui.parts.Choices
import io.github.varitras.denoncontrol.ui.parts.Shown
import io.github.varitras.denoncontrol.ui.parts.categoryName
import io.github.varitras.denoncontrol.ui.parts.diracNames
import io.github.varitras.denoncontrol.ui.parts.roomCorrectionNames
import io.github.varitras.denoncontrol.ui.parts.sourceIcon
import io.github.varitras.denoncontrol.ui.parts.sourceName
import io.github.varitras.denoncontrol.ui.volumeText

/** How many quick selects a tile offers, as many as the remote control has. */
private const val QUICK_SELECTS = 4

@Composable
fun SourcesTile(content: HomeContent, isNarrow: Boolean) {
    val current = content.view.main.source
    if (isNarrow) {
        val name = current?.let { sourceName(it) } ?: stringResource(R.string.value_unknown)
        return SingleValue(stringResource(R.string.source), Shown(name), isNarrow = false)
    }
    Choices(listOf(sourceChoices(content)))
}

/** The sources used last, and the way to all of them. */
@Composable
fun sourceChoices(content: HomeContent): List<Choice> {
    val current = content.view.main.source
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
    return choices + all
}

@Composable
fun SoundModeTile(content: HomeContent, isNarrow: Boolean) {
    val sound = content.view.sound
    if (isNarrow) {
        val name = sound.category?.let { categoryName(it) } ?: sound.mode ?: stringResource(R.string.value_unknown)
        return SingleValue(stringResource(R.string.sound_mode), Shown(name), isNarrow = false)
    }
    Choices(listOf(categoryChoices(content) { content.open(HomeSheet.SoundModes) }))
}

/** With [openAll] a tap on the group chosen already leads to all sound modes. */
@Composable
fun categoryChoices(content: HomeContent, openAll: (() -> Unit)? = null): List<Choice> {
    val chosen = content.view.sound.category
    val all = stringResource(R.string.sound_mode_list)
    return SoundCategory.entries.map { category ->
        val open = openAll.takeIf { category == chosen }
        Choice(
            listOf(categoryName(category)),
            isChosen = category == chosen,
            isEnabled = content.isCurrent,
            clickLabel = all.takeIf { open != null },
            choose = open ?: { content.controls.selectSoundCategory(category) }
        )
    }
}

@Composable
fun RoomCorrectionTile(content: HomeContent, isNarrow: Boolean) {
    val room = content.view.sound.room
    if (isNarrow || room !is RoomCorrection.Dirac || room.slots.isEmpty()) {
        val name = stringResource(R.string.tile_room_correction)
        return SingleValue(name, Shown(roomCorrectionNames(room)), isNarrow = false)
    }
    Choices(listOf(diracChoices(room, content)))
}

/** Off and every slot; one without a filter cannot be chosen. */
@Composable
fun diracChoices(dirac: RoomCorrection.Dirac, content: HomeContent): List<Choice> {
    val off = Choice(
        listOf(stringResource(R.string.off)),
        isChosen = dirac.active == DiracActive.Off,
        isEnabled = content.isCurrent
    ) { content.controls.selectDiracSlot(null) }
    val slots = dirac.slots.map { slot ->
        val names = diracNames(slot).reversed()
        Choice(
            if (slot.hasFilter == false) listOf(stringResource(R.string.dirac_slot_without, names.first())) else names,
            isChosen = dirac.active == DiracActive.Slot(slot.slot),
            isEnabled = content.isCurrent && slot.hasFilter != false,
            isAvailable = slot.hasFilter != false
        ) { content.controls.selectDiracSlot(slot.slot) }
    }
    return listOf(off) + slots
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
        volumeText(it, content.minimumVolume, zone.step, content.view.volumeScale)?.main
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
fun sleepText(sleep: SleepView): String = when (sleep) {
    SleepView.Unknown -> stringResource(R.string.value_unknown)
    SleepView.Off -> stringResource(R.string.off)
    is SleepView.Minutes -> stringResource(R.string.minutes, sleep.minutes.toInt())
}

@Composable
fun SleepTile(sleep: SleepView, isNarrow: Boolean) {
    val names = listOf(stringResource(R.string.sleep_timer), stringResource(R.string.sleep_short))
    SingleValue(names, Shown(sleepText(sleep)), isNarrow)
}

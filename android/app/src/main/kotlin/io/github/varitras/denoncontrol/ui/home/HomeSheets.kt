package io.github.varitras.denoncontrol.ui.home

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeDown
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.core.ZoneView
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.ValueSheet
import io.github.varitras.denoncontrol.ui.parts.Choice
import io.github.varitras.denoncontrol.ui.parts.ChoiceGrid
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.Sheet
import io.github.varitras.denoncontrol.ui.parts.SheetTitle
import io.github.varitras.denoncontrol.ui.parts.categoryName
import io.github.varitras.denoncontrol.ui.parts.diracNames
import io.github.varitras.denoncontrol.ui.parts.readAs
import io.github.varitras.denoncontrol.ui.parts.sourceIcon
import io.github.varitras.denoncontrol.ui.parts.sourceName
import io.github.varitras.denoncontrol.ui.parts.unspoken
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits
import io.github.varitras.denoncontrol.ui.volumeText

private val SLEEP_MINUTES = listOf(30, 60, 90, 120)
private const val DISABLED_ALPHA = 0.5f

/** What a tile opened; [close] is called by itself after a choice. */
@Composable
fun HomeSheets(sheet: ValueSheet, content: HomeContent, close: () -> Unit) {
    Sheet(close) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = Spacing.page)) {
            when (sheet) {
                is HomeSheet.Sources -> SourceList(sheet.zone, content, close)
                HomeSheet.SoundModes -> SoundModeList(content, close)
                HomeSheet.DiracSlots -> DiracList(content, close)
                HomeSheet.Zone2 -> content.view.zone2?.let { Zone2Controls(it, content) }
                is HomeSheet.Sleep -> SleepList(sheet.zone, content, close)
            }
        }
    }
}

@Composable
private fun OptionRow(
    text: String,
    isChosen: Boolean,
    isEnabled: Boolean,
    icon: ImageVector? = null,
    note: String? = null,
    choose: () -> Unit
) {
    val place = remember { BringIntoViewRequester() }
    // A long list opens where its choice is.
    LaunchedEffect(place) { if (isChosen) place.bringIntoView() }
    Row(
        Modifier
            .fillMaxWidth()
            .bringIntoViewRequester(place)
            .heightIn(min = Sizes.option)
            .selectable(isChosen, isEnabled, Role.RadioButton, onClick = choose)
            .alpha(if (isEnabled) 1f else DISABLED_ALPHA)
            .padding(horizontal = Spacing.section, vertical = Spacing.gap),
        Arrangement.spacedBy(Spacing.page),
        Alignment.CenterVertically
    ) {
        RadioButton(isChosen, onClick = null)
        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
        icon?.let { Icon(it, null, tint = quiet) }
        Text(text, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
        note?.let { Text(it, color = quiet) }
    }
}

@Composable
private fun SourceList(zone: ZoneId, content: HomeContent, close: () -> Unit) {
    val isMain = zone == ZoneId.MAIN
    val sources = content.view.sources.filter { it.used && if (isMain) it.mainZoneTakes else it.zone2Takes }
    val current = if (isMain) content.view.main.source else content.view.zone2?.source
    val isEnabled = if (isMain) content.takesSource else content.view.zone2.canBeSet(content)
    SheetTitle(stringResource(R.string.source))
    Column(Modifier.selectableGroup()) {
        sources.forEach { source ->
            val isChosen = when {
                source.followsMainZone -> current?.followsMainZone == true
                else -> source.token == current?.token && current.followsMainZone == false
            }
            OptionRow(sourceName(source), isChosen, isEnabled, sourceIcon(source.kind)) {
                content.controls.selectSource(source.token, zone)
                close()
            }
        }
    }
}

@Composable
private fun SoundModeList(content: HomeContent, close: () -> Unit) {
    SheetTitle(stringResource(R.string.sound_mode))
    content.view.sound.menu.groupBy { it.category }.forEach { (category, modes) ->
        if (category != null) {
            Text(
                categoryName(category),
                Modifier.padding(Spacing.section, Spacing.page, Spacing.section, Spacing.gap).semantics { heading() },
                MaterialTheme.colorScheme.primary,
                style = MaterialTheme.typography.titleSmall
            )
        }
        Column(Modifier.selectableGroup()) {
            modes.forEach { mode ->
                OptionRow(mode.name, mode.active, content.isCurrent) {
                    content.controls.selectSoundMode(mode)
                    close()
                }
            }
        }
    }
}

@Composable
private fun DiracList(content: HomeContent, close: () -> Unit) {
    val dirac = content.view.sound.room as? RoomCorrection.Dirac ?: return
    SheetTitle(stringResource(R.string.tile_room_correction))
    Column(Modifier.selectableGroup()) {
        OptionRow(stringResource(R.string.off), dirac.active == DiracActive.Off, content.isCurrent) {
            content.controls.selectDiracSlot(null)
            close()
        }
        dirac.slots.forEach { slot ->
            val isEmpty = slot.hasFilter == false
            OptionRow(
                diracNames(slot).first(),
                isChosen = dirac.active == DiracActive.Slot(slot.slot),
                isEnabled = content.isCurrent && !isEmpty,
                note = stringResource(R.string.dirac_slot_empty).takeIf { isEmpty }
            ) {
                content.controls.selectDiracSlot(slot.slot)
                close()
            }
        }
    }
}

@Composable
private fun SleepList(zone: ZoneId, content: HomeContent, close: () -> Unit) {
    val isMain = zone == ZoneId.MAIN
    val sleep = if (isMain) content.view.main.sleep else content.view.zone2?.sleep
    val isEnabled = if (isMain) content.isCurrent else content.view.zone2.canBeSet(content)
    SheetTitle(stringResource(R.string.sleep_timer))
    // A running timer stands between the times that can be set.
    if (sleep is SleepView.Minutes && sleep.minutes.toInt() !in SLEEP_MINUTES) {
        Text(
            stringResource(R.string.minutes, sleep.minutes.toInt()),
            Modifier.padding(horizontal = Spacing.section),
            MaterialTheme.colorScheme.primary,
            style = MaterialTheme.typography.titleMedium
        )
    }
    Column(Modifier.selectableGroup()) {
        OptionRow(stringResource(R.string.off), sleep == SleepView.Off, isEnabled) {
            content.controls.setSleep(null, zone)
            close()
        }
        SLEEP_MINUTES.forEach { minutes ->
            val isChosen = sleep == SleepView.Minutes(minutes.toUShort())
            OptionRow(stringResource(R.string.minutes, minutes), isChosen, isEnabled) {
                content.controls.setSleep(minutes, zone)
                close()
            }
        }
    }
}

@Composable
private fun SwitchRow(text: String, isOn: Boolean, isEnabled: Boolean, spoken: String = text, set: (Boolean) -> Unit) =
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = Sizes.option)
            .toggleable(isOn, isEnabled, Role.Switch, onValueChange = set)
            .padding(horizontal = Spacing.section),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(text, Modifier.weight(1f).readAs(text, spoken), style = MaterialTheme.typography.titleMedium)
        Switch(isOn, onCheckedChange = null, enabled = isEnabled)
    }

private fun ZoneView?.canBeSet(content: HomeContent) = content.isCurrent && this?.takesCommands == true

@Composable
private fun Zone2Controls(zone: ZoneView, content: HomeContent) {
    val controls = content.controls
    val isOn = zone.power == true
    val canSet = zone.canBeSet(content)
    SheetTitle(stringResource(R.string.tile_zone2))
    val state = stringResource(if (isOn) R.string.on else R.string.off)
    SwitchRow(state, isOn, canSet, spoken = stringResource(R.string.tile_zone2)) {
        controls.setPower(it, ZoneId.ZONE2)
    }
    if (!isOn) return
    if (zone.fixedVolume == true) {
        Text(
            stringResource(R.string.volume_fixed),
            Modifier.padding(horizontal = Spacing.section, vertical = Spacing.gap),
            MaterialTheme.colorScheme.onSurfaceVariant
        )
    } else {
        Zone2Volume(zone, content)
        SwitchRow(stringResource(R.string.mute), zone.muted == true, canSet && zone.muted != null) {
            controls.setMuted(it, ZoneId.ZONE2)
        }
    }
    val source = zone.source?.let { sourceName(it) } ?: stringResource(R.string.value_unknown)
    ListRow(stringResource(R.string.source), source, canSet) { content.open(HomeSheet.Sources(ZoneId.ZONE2)) }
    Zone2QuickSelects(zone, content)
    val sleep = stringResource(R.string.sleep_timer)
    ListRow(sleep, sleepText(zone.sleep), canSet) { content.open(HomeSheet.Sleep(ZoneId.ZONE2)) }
}

/** The receiver tells no more of them than their names. */
@Composable
private fun Zone2QuickSelects(zone: ZoneView, content: HomeContent) {
    val quickSelects = content.view.quickSelects
    if (quickSelects.isEmpty()) return
    val title = stringResource(R.string.tile_quick_select)
    Text(
        title,
        Modifier.padding(horizontal = Spacing.section, vertical = Spacing.gap),
        style = MaterialTheme.typography.titleMedium
    )
    ChoiceGrid(
        quickSelects.map { quickSelect ->
            val name = quickSelect.name ?: quickSelect.slot.toString()
            Choice(
                listOf(name),
                isChosen = quickSelect.slot == zone.quickSelect,
                isEnabled = zone.canBeSet(content),
                spoken = stringResource(R.string.setting_option, title, name)
            ) { content.controls.quickSelect(quickSelect.slot, ZoneId.ZONE2) }
        },
        Modifier.padding(horizontal = Spacing.page)
    )
}

/** Opens the list [value] is chosen from. */
@Composable
private fun ListRow(name: String, value: String, isEnabled: Boolean, open: () -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .heightIn(min = Sizes.option)
        .clickable(isEnabled, role = Role.Button, onClick = open)
        .padding(horizontal = Spacing.section),
    Arrangement.spacedBy(Spacing.page),
    Alignment.CenterVertically
) {
    Text(name, style = MaterialTheme.typography.titleMedium)
    FittingText(value, MaterialTheme.typography.bodyLarge, Modifier.weight(1f), LocalContentColor.current)
}

@Composable
private fun Zone2Volume(zone: ZoneView, content: HomeContent) = Row(
    Modifier.fillMaxWidth().heightIn(min = Sizes.option).padding(horizontal = Spacing.section),
    Arrangement.spacedBy(Spacing.page),
    Alignment.CenterVertically
) {
    val volume = zone.volume
    val written = volume?.let { volumeText(it, content.minimumVolume, zone.step, content.view.volumeScale) }
    val shown = written?.main ?: stringResource(R.string.value_unknown)
    val name = stringResource(R.string.volume)
    val value = written?.main ?: stringResource(R.string.value_unknown_spoken)
    Text(
        name,
        Modifier.weight(1f).readAs(name, "$name, $value").semantics { liveRegion = LiveRegionMode.Polite },
        style = MaterialTheme.typography.titleMedium
    )
    val canStep = zone.canBeSet(content) && volume != null
    FilledTonalIconButton(
        { content.controls.stepVolume(false, ZoneId.ZONE2) },
        enabled = canStep && volume > content.minimumVolume
    ) { Icon(Icons.AutoMirrored.Rounded.VolumeDown, stringResource(R.string.softer)) }
    Text(
        shown,
        Modifier.unspoken(),
        style = MaterialTheme.typography.titleLarge.withTabularDigits
    )
    FilledTonalIconButton(
        { content.controls.stepVolume(true, ZoneId.ZONE2) },
        // Louder than that needs the permission only the main zone's slider asks for.
        enabled = canStep && volume < minOf(zone.maximum, content.quietVolume)
    ) { Icon(Icons.AutoMirrored.Rounded.VolumeUp, stringResource(R.string.louder)) }
}

package io.github.varitras.denoncontrol.ui.music

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.music.MusicLevel
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.music.MusicPlace
import io.github.varitras.denoncontrol.music.MusicQuestion
import io.github.varitras.denoncontrol.music.MusicState
import io.github.varitras.denoncontrol.music.MusicTab
import io.github.varitras.denoncontrol.music.above
import io.github.varitras.denoncontrol.music.name
import io.github.varitras.denoncontrol.ui.Status
import io.github.varitras.denoncontrol.ui.StatusPage
import io.github.varitras.denoncontrol.ui.Step
import io.github.varitras.denoncontrol.ui.VolumeKeysReachActivity
import io.github.varitras.denoncontrol.ui.parts.Centred
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.Tabs
import io.github.varitras.denoncontrol.ui.parts.asHeading
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

private const val COMES_MILLISECONDS = 200
private const val GOES_MILLISECONDS = 120
private const val OUTDATED_ALPHA = 0.5f

/** On a turned phone the tabs stand beside the title, to leave room for the list. */
private val LEAST_HIGH = 480.dp
private val TITLE_BESIDE_TABS = 160.dp

private const val PATH_SEPARATOR = " › "

/**
 * Music of HEOS to choose from, over the whole screen. [switchOn] is there while the receiver is off;
 * [problem] says where the connection stands, if there is anything to say.
 */
@Composable
fun MusicPage(
    state: MusicState,
    model: MusicModel,
    back: () -> Unit,
    switchOn: (() -> Unit)?,
    modifier: Modifier = Modifier,
    problem: @Composable () -> Unit = {}
) = Centred(modifier) {
    BoxWithConstraints {
        val isLow = maxHeight < LEAST_HIGH
        Column(Modifier.fillMaxSize()) {
            Header(state, model, back, hasTabsBeside = isLow && switchOn == null)
            if (switchOn != null) return@Column StatusPage(receiverOff(switchOn))
            Box(Modifier.padding(horizontal = Spacing.page)) { problem() }
            Lists(state, model, Modifier.weight(1f))
        }
    }
    state.question?.let { Question(it, model::answer) }
}

@Composable
private fun receiverOff(switchOn: () -> Unit) = Status(
    Icons.Rounded.PowerSettingsNew,
    stringResource(R.string.receiver_off),
    steps = listOf(Step(stringResource(R.string.switch_on), switchOn))
)

@Composable
private fun Header(state: MusicState, model: MusicModel, back: () -> Unit, hasTabsBeside: Boolean) {
    val place = state.level?.place
    val isTop = state.levels.size < 2
    Row(
        Modifier.fillMaxWidth().heightIn(min = Sizes.control).padding(horizontal = Spacing.gap),
        Arrangement.spacedBy(Spacing.gap),
        Alignment.CenterVertically
    ) {
        IconButton(back) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, stringResource(R.string.back)) }
        val hasTabs = isTop && hasTabsBeside
        Column(if (hasTabs) Modifier.widthIn(max = TITLE_BESIDE_TABS) else Modifier.weight(1f)) {
            FittingText(titleOf(place), MaterialTheme.typography.headlineLarge, Modifier.asHeading())
            if (!isTop) Path(place?.above.orEmpty())
        }
        // In line with the rows below.
        if (hasTabs) MainTabs(state, model, Modifier.weight(1f).padding(horizontal = Spacing.gap))
    }
    if (!isTop) return
    Column(
        Modifier.padding(horizontal = Spacing.page).padding(bottom = Spacing.gap),
        Arrangement.spacedBy(Spacing.gap)
    ) {
        if (!hasTabsBeside) MainTabs(state, model)
        if (state.tab == MusicTab.Recent) RecentTabs(state.recent, model::showRecent)
    }
}

@Composable
private fun titleOf(place: MusicPlace?): String = when (place) {
    null, is MusicPlace.Account, MusicPlace.Services -> stringResource(R.string.music)
    is MusicPlace.Folder -> place.path.last().name
    is MusicPlace.Hits -> stringResource(R.string.music_hits, place.text)
}

/** The nearest place counts most, so a path that is too long loses its beginning. */
@Composable
private fun Path(names: List<String>) {
    if (names.isEmpty()) return
    Text(
        names.joinToString(PATH_SEPARATOR),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        overflow = TextOverflow.StartEllipsis,
        style = MaterialTheme.typography.bodyMedium
    )
}

@Composable
private fun MainTabs(state: MusicState, model: MusicModel, modifier: Modifier = Modifier) {
    val names = MusicTab.entries.map { tab ->
        stringResource(
            when (tab) {
                MusicTab.Favourites -> R.string.music_favourites
                MusicTab.Recent -> R.string.music_recent
                MusicTab.Playlists -> R.string.music_playlists
                MusicTab.Services -> R.string.music_services
            }
        )
    }
    Tabs(names, state.tab.ordinal, modifier) { model.show(MusicTab.entries[it]) }
}

@Composable
private fun RecentTabs(shown: MusicSection, show: (MusicSection) -> Unit) {
    val sections = listOf(MusicSection.RECENT_STATIONS, MusicSection.RECENT_TRACKS)
    val names = listOf(stringResource(R.string.music_stations), stringResource(R.string.music_tracks))
    Tabs(names, sections.indexOf(shown)) { show(sections[it]) }
}

private val MusicLevel.key get() = "$id $place"

/** Every list keeps the place it was scrolled to for as long as the user can come back to it. */
@Composable
private fun Lists(state: MusicState, model: MusicModel, modifier: Modifier) {
    val level = state.level ?: return
    val places = rememberSaveableStateHolder()
    val known = remember { mutableSetOf<String>() }
    val keys = state.levels.map { it.key }
    LaunchedEffect(keys) {
        (known - keys.toSet()).forEach(places::removeState)
        known.clear()
        known += keys
    }
    AnimatedContent(
        level,
        modifier.alpha(if (state.isReachable) 1f else OUTDATED_ALPHA),
        transitionSpec = { fadeIn(tween(COMES_MILLISECONDS)) togetherWith fadeOut(tween(GOES_MILLISECONDS)) },
        contentKey = { it.id }
    ) { shown ->
        places.SaveableStateProvider(shown.key) { MusicList(shown, state, model) }
    }
}

@Composable
private fun Question(question: MusicQuestion, answer: (Boolean) -> Unit) {
    val (title, name, yes) = when (question) {
        is MusicQuestion.ChooseSource ->
            Triple(R.string.music_choose_source, question.wanted.item.title, R.string.music_choose_source_yes)

        is MusicQuestion.Remove -> Triple(R.string.music_remove_question, question.item.title, R.string.music_remove)
    }
    AlertDialog(
        { answer(false) },
        confirmButton = { TextButton({ answer(true) }) { Text(stringResource(yes)) } },
        dismissButton = { TextButton({ answer(false) }) { Text(stringResource(R.string.cancel)) } },
        title = { Text(stringResource(title)) },
        text = {
            VolumeKeysReachActivity()
            Text(name)
        },
        shape = Shapes.tile
    )
}

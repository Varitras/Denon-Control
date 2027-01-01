package io.github.varitras.denoncontrol.ui.music

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Clear
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.MusicSearchKind
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.core.MusicStep
import io.github.varitras.denoncontrol.music.MusicLevel
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.music.MusicPlace
import io.github.varitras.denoncontrol.music.MusicState
import io.github.varitras.denoncontrol.music.MusicTask
import io.github.varitras.denoncontrol.music.above
import io.github.varitras.denoncontrol.music.name
import io.github.varitras.denoncontrol.ui.musicProblemText
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** Entries before the end at which the next page is read. */
private const val READS_AHEAD = 10

/** The search, the entries and what there is to say about them, in one list that scrolls. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MusicList(level: MusicLevel, state: MusicState, model: MusicModel) {
    val list = rememberLazyListState()
    ReadingOn(level, state.isReachable, list, model::readOn)
    val playing = (state.task as? MusicTask.Play)?.item
    val removed = (state.task as? MusicTask.Remove)?.item
    PullToRefreshBox(level.isRefreshing, model::refresh, Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize(), list, contentPadding = PaddingValues(bottom = Spacing.section)) {
            if (level.searchKinds.isNotEmpty()) item { Search(level, state.isReachable, model::search) }
            items(level.items) { item ->
                MusicRow(item, isBusy = item === playing || item === removed, state.isReachable, model)
            }
            item { Foot(level, model::retry) }
        }
    }
}

@Composable
private fun ReadingOn(level: MusicLevel, isReachable: Boolean, list: LazyListState, readOn: () -> Unit) {
    val isNearEnd by remember(level.items.size) {
        derivedStateOf {
            val last = list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
            last >= level.items.size - READS_AHEAD
        }
    }
    LaunchedEffect(isNearEnd, level.next, level.isReading, isReachable) { if (isNearEnd) readOn() }
}

/** Looks only when asked to, not with every letter. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Search(level: MusicLevel, isEnabled: Boolean, search: (MusicSearchKind, String) -> Unit) = Column(
    Modifier.padding(horizontal = Spacing.page).padding(bottom = Spacing.gap)
) {
    val kinds = level.searchKinds
    val place = level.place
    val service = (place as? MusicPlace.Folder)?.path?.last { it !is MusicStep.Folder }?.name.orEmpty()
    // At the top of a service its name stands above; further down it is needed.
    val label = if (place.above.isEmpty()) R.string.music_search else R.string.music_search_in
    var text by rememberSaveable { mutableStateOf("") }
    var chosen by rememberSaveable { mutableIntStateOf(0) }
    val kind = kinds.getOrElse(chosen) { kinds.first() }
    val focus = LocalFocusManager.current
    OutlinedTextField(
        text,
        { text = it },
        Modifier.fillMaxWidth(),
        isEnabled,
        label = {
            Text(stringResource(label, service), maxLines = 1, overflow = TextOverflow.Ellipsis)
        },
        leadingIcon = { Icon(Icons.Rounded.Search, null) },
        trailingIcon = {
            if (text.isEmpty()) return@OutlinedTextField
            IconButton({ text = "" }) { Icon(Icons.Rounded.Clear, stringResource(R.string.music_search_clear)) }
        },
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        keyboardActions = KeyboardActions {
            if (text.isBlank()) return@KeyboardActions
            focus.clearFocus()
            search(kind, text)
        },
        singleLine = true,
        shape = Shapes.button
    )
    if (kinds.size < 2) return@Column
    FlowRow(horizontalArrangement = Arrangement.spacedBy(Spacing.gap)) {
        kinds.forEachIndexed { index, offered ->
            FilterChip(
                offered == kind,
                { chosen = index },
                { Text(offered.name) },
                enabled = isEnabled,
                shape = Shapes.button
            )
        }
    }
}

@Composable
private fun Foot(level: MusicLevel, retry: () -> Unit) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    val place = Modifier.fillMaxWidth().padding(horizontal = Spacing.section, vertical = Spacing.gap)
    val failure = level.failure
    when {
        failure != null -> Column(place) {
            Text(
                stringResource(musicProblemText(failure.problem)),
                Modifier.semantics { liveRegion = LiveRegionMode.Polite }
            )
            // In line with the text above.
            TextButton(retry, contentPadding = PaddingValues(end = Spacing.gap)) {
                Text(stringResource(R.string.music_retry))
            }
        }

        level.isReading && !level.isRefreshing -> Row(
            place.heightIn(min = Sizes.touch),
            Arrangement.spacedBy(Spacing.page),
            Alignment.CenterVertically
        ) {
            CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
            Text(stringResource(R.string.music_reading), color = quiet)
        }

        level.isEmpty -> Text(stringResource(emptyText(level.place)), place, quiet)

        level.missing > 0 -> Text(
            pluralStringResource(R.plurals.music_more, level.missing, level.missing),
            place,
            quiet
        )
    }
}

private fun emptyText(place: MusicPlace): Int = when (place) {
    is MusicPlace.Account -> when (place.section) {
        MusicSection.FAVOURITES -> R.string.music_no_favourites
        MusicSection.RECENT_STATIONS -> R.string.music_no_stations
        MusicSection.RECENT_TRACKS -> R.string.music_no_tracks
        MusicSection.PLAYLISTS -> R.string.music_no_playlists
    }

    MusicPlace.Services -> R.string.music_no_services

    is MusicPlace.Folder -> R.string.music_no_entries

    is MusicPlace.Hits -> R.string.music_no_hits
}

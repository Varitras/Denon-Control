package io.github.varitras.denoncontrol.ui.music

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.MusicItem
import io.github.varitras.denoncontrol.core.MusicKind
import io.github.varitras.denoncontrol.core.PlayHow
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.music.Pictures
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

private val PICTURE = 48.dp
private val LETTER = 22.dp

/** An entry: a tap opens it, or else plays it. While it starts or goes ([isBusy]) it turns a wheel. */
@Composable
fun MusicRow(item: MusicItem, isBusy: Boolean, isEnabled: Boolean, model: MusicModel) {
    val opens = item.opens != null
    val label = stringResource(if (opens) R.string.music_open else R.string.music_play_now)
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(isEnabled, label, Role.Button) { if (opens) model.open(item) else model.play(item) }
            .heightIn(min = Sizes.control)
            .padding(start = Spacing.page, end = Spacing.gap)
            .padding(vertical = Spacing.gap),
        Arrangement.spacedBy(Spacing.page),
        Alignment.CenterVertically
    ) {
        // Else the picture of the entry before stays until the new one is there.
        key(item.imageUrl) { RowPicture(item, model.pictures) }
        Column(Modifier.weight(1f)) {
            val style = MaterialTheme.typography
            Text(item.title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = style.titleMedium)
            item.genre?.let {
                val quiet = MaterialTheme.colorScheme.onSurfaceVariant
                Text(it, color = quiet, maxLines = 1, overflow = TextOverflow.Ellipsis, style = style.bodyMedium)
            }
        }
        when {
            isBusy -> Busy()

            item.canQueue || item.canRemove -> ItemMenu(item, isEnabled, model)

            opens -> Box(Modifier.size(Sizes.touch), Alignment.Center) {
                val quiet = MaterialTheme.colorScheme.onSurfaceVariant
                Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null, tint = quiet)
            }
        }
    }
}

@Composable
private fun Busy() {
    val spoken = stringResource(R.string.music_starting)
    Box(Modifier.size(Sizes.touch).semantics { contentDescription = spoken }, Alignment.Center) {
        CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
    }
}

@Composable
private fun ItemMenu(item: MusicItem, isEnabled: Boolean, model: MusicModel) {
    var isOpen by remember { mutableStateOf(false) }
    val entries = if (item.canRemove) {
        listOf(R.string.music_remove to { model.askToRemove(item) })
    } else {
        listOf(
            R.string.music_play_now to PlayHow.NOW,
            R.string.music_play_next to PlayHow.NEXT,
            R.string.music_add_to_end to PlayHow.AT_END,
            R.string.music_replace_queue to PlayHow.REPLACE_QUEUE
        ).map { (text, how) -> text to { model.play(item, how) } }
    }
    Box {
        IconButton({ isOpen = true }, enabled = isEnabled) {
            Icon(Icons.Rounded.MoreVert, stringResource(R.string.music_item_menu, item.title))
        }
        DropdownMenu(isOpen, { isOpen = false }, shape = Shapes.button) {
            entries.forEach { (text, act) ->
                DropdownMenuItem(
                    { Text(stringResource(text)) },
                    {
                        isOpen = false
                        act()
                    }
                )
            }
        }
    }
}

/** The picture; until it is there, or where there is none, a sign of what the entry is. */
@Composable
private fun RowPicture(item: MusicItem, pictures: Pictures) {
    val url = item.imageUrl
    val attempt by pictures.attempt.collectAsStateWithLifecycle()
    val picture by produceState(url?.let(pictures::kept), url, attempt) { value = url?.let { pictures.get(it) } }
    val shape = Modifier.size(PICTURE).clip(Shapes.button)
    val shown = picture
    if (shown != null) {
        val image = remember(shown) { shown.asImageBitmap() }
        return Image(image, null, shape, contentScale = ContentScale.Crop)
    }
    val colours = MaterialTheme.colorScheme
    Box(
        shape.background(colours.surfaceContainerHighest).clearAndSetSemantics {},
        Alignment.Center
    ) {
        val letter = item.title.firstOrNull(Char::isLetterOrDigit)
        val icon = when {
            item.kind == MusicKind.FOLDER -> Icons.Rounded.Folder
            item.kind == MusicKind.SERVER -> Icons.Rounded.Storage
            letter == null -> Icons.Rounded.MusicNote
            else -> null
        }
        if (icon != null) return@Box Icon(icon, null, tint = colours.primary)
        // A picture like the others, so it does not grow with the text.
        val size = with(LocalDensity.current) { LETTER.toSp() }
        val style = MaterialTheme.typography.titleLarge.copy(fontSize = size, lineHeight = size)
        Text(letter.toString().uppercase(), Modifier, colours.primary, style = style)
    }
}

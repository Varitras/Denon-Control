package io.github.varitras.denoncontrol.ui.more

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.settings.AccentSource
import io.github.varitras.denoncontrol.settings.Brightness
import io.github.varitras.denoncontrol.settings.HomeSettings
import io.github.varitras.denoncontrol.settings.OpeningPage
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.home.pageName
import io.github.varitras.denoncontrol.ui.parts.Choice
import io.github.varitras.denoncontrol.ui.parts.ChoiceList
import io.github.varitras.denoncontrol.ui.parts.ChoiceStrip
import io.github.varitras.denoncontrol.ui.parts.DetailRow
import io.github.varitras.denoncontrol.ui.parts.PageTitle
import io.github.varitras.denoncontrol.ui.parts.RowGroup
import io.github.varitras.denoncontrol.ui.parts.ScrollingPage
import io.github.varitras.denoncontrol.ui.parts.SectionHeading
import io.github.varitras.denoncontrol.ui.parts.SwitchRow
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** [openLanguage] leads to Android's setting for this app; `null` on a phone that has none. */
@Composable
fun AppearancePage(settings: HomeSettings, model: HomeModel, openLanguage: (() -> Unit)?, back: () -> Unit) =
    ScrollingPage(header = { PageTitle(stringResource(R.string.appearance), back) }) {
        val cinema = pageName(settings.pages[PageId.Cinema])
        val music = pageName(settings.pages[PageId.Music])
        SectionHeading(stringResource(R.string.brightness))
        ChoiceStrip(
            Brightness.entries.map { brightness ->
                val name = when (brightness) {
                    Brightness.System -> R.string.brightness_system
                    Brightness.Light -> R.string.brightness_light
                    Brightness.Dark -> R.string.brightness_dark
                }
                Choice(listOf(stringResource(name)), brightness == settings.brightness, isEnabled = true) {
                    model.setBrightness(brightness)
                }
            }
        )
        SectionHeading(stringResource(R.string.accent))
        ChoiceStrip(
            AccentSource.entries.map { accent ->
                val name = when (accent) {
                    AccentSource.Blue -> R.string.accent_blue
                    AccentSource.Wallpaper -> R.string.accent_wallpaper
                }
                Choice(listOf(stringResource(name)), accent == settings.accent, isEnabled = true) {
                    model.setAccent(accent)
                }
            }
        )
        SectionHeading(stringResource(R.string.opening))
        ChoiceList(
            OpeningPage.entries.map { opening ->
                val name = when (opening) {
                    OpeningPage.Source -> stringResource(R.string.opening_source)
                    OpeningPage.Last -> stringResource(R.string.opening_last)
                    OpeningPage.Cinema -> cinema
                    OpeningPage.Music -> music
                }
                Choice(listOf(name), opening == settings.opening, isEnabled = true) { model.setOpening(opening) }
            }
        )
        val switches = listOf<@Composable (Modifier) -> Unit>(
            { shape ->
                SwitchRow(
                    stringResource(R.string.cover_colour),
                    stringResource(R.string.cover_colour_about, music),
                    settings.takesCoverColour,
                    shape,
                    model::setTakesCoverColour
                )
            },
            { shape ->
                SwitchRow(
                    stringResource(R.string.follow_source),
                    stringResource(R.string.follow_source_about, music, cinema),
                    settings.followsSource,
                    shape,
                    model::setFollowsSource
                )
            }
        )
        RowGroup(switches, Modifier.padding(top = Spacing.section))
        if (openLanguage == null) return@ScrollingPage
        RowGroup(
            listOf { shape -> OutsideRow(R.string.language, R.string.language_about, shape, openLanguage) },
            Modifier.padding(top = Spacing.gap)
        )
    }

/** Leads out of the app. */
@Composable
internal fun OutsideRow(name: Int, about: Int, modifier: Modifier, open: () -> Unit) =
    DetailRow(stringResource(name), modifier, stringResource(about), open) {
        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
        Icon(Icons.AutoMirrored.Rounded.OpenInNew, null, tint = quiet)
    }

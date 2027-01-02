package io.github.varitras.denoncontrol.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.ReceiverConnection
import io.github.varitras.denoncontrol.settings.HomeSettings
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.tiles.HomeState
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.theme.DenonControlTheme
import io.github.varitras.denoncontrol.ui.theme.chosenAccent
import io.github.varitras.denoncontrol.ui.theme.coloursOf

@Composable
fun App(
    state: AppState,
    model: ReceiverConnection,
    home: HomeState,
    homeModel: HomeModel,
    musicModel: MusicModel,
    system: SystemActions
) {
    val navigation = rememberNavigation()
    val window = windowSize()
    val isSignalBeside = hasSignalBesideTiles(window)
    LaunchedEffect(isSignalBeside) { homeModel.setSignalBeside(isSignalBeside) }
    // At once, not only after the model has heard of it.
    val fitted = remember(home, isSignalBeside) { home.copy(isSignalBeside = isSignalBeside) }
    Look(fitted, navigation) {
        val connectionActions = remember(model) {
            ConnectionActions(model::reconnect, search = model::openSetup, resetDevices = model::resetDevices)
        }
        val status = statusOf(state.connection, connectionActions, system)
        when (state.connection) {
            ConnectionState.Starting -> Box(Modifier.fillMaxSize())

            is ConnectionState.PermissionMissing, is ConnectionState.DevicesUnreadable ->
                status?.let { StatusPage(it, Modifier.safeDrawingPadding()) }

            ConnectionState.NoReceiver -> Setup(state, model, system, close = null)

            else -> when {
                state.isAdding -> Setup(state, model, system, model::closeSetup)
                !home.isOpened -> Box(Modifier.fillMaxSize())
                else -> Pages(state, model, fitted, homeModel, musicModel, navigation, status, system, window)
            }
        }
    }
}

@Composable
private fun Setup(state: AppState, model: ReceiverConnection, system: SystemActions, close: (() -> Unit)?) = SetupPage(
    state.setup,
    state.hasNetwork,
    SetupActions(
        search = model::search,
        add = model::add,
        checkAddress = model::checkAddress,
        openWifiSettings = system.openWifiSettings,
        close = close
    )
)

/** Not the library, also with the player beside it: most of the page is not about the cover. */
internal fun showsMusic(home: HomeState, navigation: Navigation): Boolean =
    navigation.isPlayerOpen || (navigation.page == Page.Start && home.page.id == PageId.Music)

/** Where the music is on the screen, the accent comes from its cover, if it can be read on it. */
@Composable
private fun Look(home: HomeState, navigation: Navigation, content: @Composable () -> Unit) {
    val isDark = isSystemInDarkTheme()
    val isWanted = home.settings?.takesCoverColour == true && showsMusic(home, navigation)
    val hue = home.cover?.hue?.takeIf { isWanted }
    val settings = home.settings ?: HomeSettings()
    val chosen = chosenAccent(settings.accent, settings.background, isDark)
    val colours = remember(chosen, settings.background, hue, isDark) {
        coloursOf(chosen, settings.background, hue, isDark)
    }
    DenonControlTheme(isDark, colours, content = content)
}

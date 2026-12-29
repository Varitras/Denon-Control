package io.github.varitras.denoncontrol.ui

import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import io.github.varitras.denoncontrol.receiver.ConnectionModel
import io.github.varitras.denoncontrol.receiver.FakeNetwork
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.LocalNetworkAccess
import io.github.varitras.denoncontrol.receiver.ViewCache
import io.github.varitras.denoncontrol.receiver.isSoundOnlyInTests
import io.github.varitras.denoncontrol.settings.SettingsStore
import io.github.varitras.denoncontrol.tiles.Covers
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.ui.theme.DenonControlTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Rule
import org.junit.rules.TemporaryFolder

const val LIVING_ROOM = "Living room"

/** The whole app on a screen, with a receiver library that does as it is told. */
abstract class AppScreen {
    @get:Rule
    val folder = TemporaryFolder()

    @get:Rule
    val screen = createComposeRule()

    protected lateinit var home: HomeModel
    protected val asked = mutableListOf<String>()
    protected val system = SystemActions(
        askForLocalNetwork = { asked += "permission" },
        openAppSettings = { asked += "app settings" },
        openWifiSettings = { asked += "wifi settings" }
    )

    protected fun show(
        link: FakeReceiverLink,
        access: LocalNetworkAccess = LocalNetworkAccess.Allowed,
        network: FakeNetwork = FakeNetwork()
    ): ConnectionModel {
        val settings = SettingsStore(folder.root)
        val model = ConnectionModel(
            link,
            settings,
            ViewCache(folder.root, appVersion = 1),
            network,
            afterwards = CoroutineScope(Dispatchers.Unconfined),
            disk = Dispatchers.Unconfined
        )
        home = HomeModel(
            model.state,
            settings,
            Covers { null },
            ::isSoundOnlyInTests,
            model::tell,
            afterwards = CoroutineScope(Dispatchers.Unconfined),
            disk = Dispatchers.Unconfined
        )
        screen.setContent {
            val state by model.state.collectAsState()
            val pages by home.state.collectAsState()
            DenonControlTheme { App(state, model, pages, home, system) }
        }
        screen.runOnIdle { model.enter(access) }
        return model
    }

    protected fun tap(text: String) {
        screen.onNodeWithText(text).performClick()
        screen.waitForIdle()
    }
}

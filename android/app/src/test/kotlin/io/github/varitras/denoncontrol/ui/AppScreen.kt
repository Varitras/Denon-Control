package io.github.varitras.denoncontrol.ui

import android.view.View
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.lifecycle.SavedStateHandle
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.music.Pictures
import io.github.varitras.denoncontrol.receiver.FakeNetwork
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.LocalNetworkAccess
import io.github.varitras.denoncontrol.receiver.ReceiverConnection
import io.github.varitras.denoncontrol.receiver.ViewCache
import io.github.varitras.denoncontrol.receiver.isSoundOnlyInTests
import io.github.varitras.denoncontrol.settings.SettingsStore
import io.github.varitras.denoncontrol.tiles.Covers
import io.github.varitras.denoncontrol.tiles.HomeModel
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

    protected lateinit var connection: ReceiverConnection
    protected lateinit var home: HomeModel
    protected lateinit var music: MusicModel
    protected val asked = mutableListOf<String>()
    protected val system = SystemActions(
        askForLocalNetwork = { asked += "permission" },
        openAppSettings = { asked += "app settings" },
        openWifiSettings = { asked += "wifi settings" },
        openLanguageSettings = { asked += "language settings" },
        openLink = { asked += it }
    )

    protected fun show(
        link: FakeReceiverLink,
        access: LocalNetworkAccess = LocalNetworkAccess.Allowed,
        network: FakeNetwork = FakeNetwork(),
        fontScale: Float = 1f
    ): ReceiverConnection {
        val settings = SettingsStore(folder.root)
        val model = ReceiverConnection(
            link,
            settings,
            ViewCache(folder.root, appVersion = 1),
            network,
            CoroutineScope(Dispatchers.Main.immediate),
            disk = Dispatchers.Unconfined
        )
        connection = model
        home = HomeModel(
            model.state,
            settings,
            Covers { null },
            ::isSoundOnlyInTests,
            model::tell,
            afterwards = CoroutineScope(Dispatchers.Unconfined),
            isNewStart = true,
            disk = Dispatchers.Unconfined
        )
        music = MusicModel(link, model.state, Pictures { null }, model::tell, SavedStateHandle())
        screen.setContent {
            view = LocalView.current
            backPresses = LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher
            val state by model.state.collectAsState()
            val pages by home.state.collectAsState()
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                App(state, model, pages, home, music, system)
            }
        }
        screen.runOnIdle { model.enter(access) }
        return model
    }

    /** The one the whole app is drawn in. */
    protected lateinit var view: View

    private var backPresses: OnBackPressedDispatcher? = null

    /** Whether back stays in the app. */
    protected val leadsBack: Boolean
        get() = screen.runOnIdle { checkNotNull(backPresses).hasEnabledCallbacks() }

    protected fun goBack() {
        screen.runOnIdle { checkNotNull(backPresses).onBackPressed() }
        screen.waitForIdle()
    }

    protected fun tap(text: String, isFirst: Boolean = false) {
        if (isFirst) {
            screen.onAllNodesWithText(text).onFirst().performScrollTo().performClick()
            return screen.waitForIdle()
        }
        screen.onNodeWithText(text).performClick()
        screen.waitForIdle()
    }
}

package io.github.varitras.denoncontrol.ui

import android.view.View
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.WindowInfo
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.roundToIntSize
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
        tester.setContent {
            view = LocalView.current
            backPresses = LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher
            val state by model.state.collectAsState()
            val pages by home.state.collectAsState()
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                InWindow { App(state, model, pages, home, music, system) }
            }
        }
        screen.runOnIdle { model.enter(access) }
        return model
    }

    /** Of the app, `null` for the whole screen of the test; another one comes with [resize]. */
    protected var window: DpSize? = null

    @Composable
    private fun InWindow(content: @Composable () -> Unit) {
        val size = remember { window } ?: return content()
        val pixels = with(LocalDensity.current) { size.toSize().roundToIntSize() }
        val information = LocalWindowInfo.current
        val own = remember(information) {
            object : WindowInfo by information {
                override val containerSize = pixels
                override val containerDpSize = size
            }
        }
        CompositionLocalProvider(LocalWindowInfo provides own) { Box(Modifier.size(size)) { content() } }
    }

    private val tester by lazy { StateRestorationTester(screen) }

    /** As Android does when the window gets another size. */
    protected fun resize(size: DpSize) {
        screen.runOnIdle { window = size }
        tester.emulateSavedInstanceStateRestore()
        screen.waitForIdle()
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

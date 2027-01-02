package io.github.varitras.denoncontrol.ui

import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.unit.Density
import androidx.test.core.app.ApplicationProvider
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.QueueState
import io.github.varitras.denoncontrol.receiver.ReceiverControls
import io.github.varitras.denoncontrol.tiles.Cover
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.offeredTiles
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.HomeNavigation
import io.github.varitras.denoncontrol.ui.remote.Remote
import io.github.varitras.denoncontrol.ui.remote.RemoteBlock
import io.github.varitras.denoncontrol.ui.theme.DenonControlTheme
import java.lang.reflect.Proxy
import java.util.Locale

/** Shows [content] as on a phone with these settings. */
@Composable
fun Phone(fontScale: Float, locale: Locale, isDark: Boolean, content: @Composable () -> Unit) {
    val context = ApplicationProvider.getApplicationContext<Context>()
    val configuration = Configuration(context.resources.configuration).apply {
        this.fontScale = fontScale
        setLocale(locale)
    }
    val phone = context.createConfigurationContext(configuration)
    CompositionLocalProvider(
        LocalConfiguration provides configuration,
        LocalContext provides phone,
        LocalResources provides phone.resources,
        LocalDensity provides Density(phone)
    ) { DenonControlTheme(isDark, content = content) }
}

/** Tells [asked] the name of everything the user asks a receiver for. */
fun notingControls(asked: (String) -> Unit): ReceiverControls = Proxy.newProxyInstance(
    ReceiverControls::class.java.classLoader,
    arrayOf(ReceiverControls::class.java)
) { self, method, arguments ->
    when (method.name) {
        // Compose compares what it draws with.
        "equals" -> self === arguments[0]

        "hashCode" -> System.identityHashCode(self)

        else -> asked(method.name)
    }
} as ReceiverControls

private val picture = Cover(Bitmap.createBitmap(8, 8, Bitmap.Config.ARGB_8888), hue = 20f)

/** What a page shows of [view]; whatever is tapped is told to [tapped]. */
fun contentOf(
    view: ReceiverView,
    hasCover: Boolean = true,
    isCurrent: Boolean = true,
    isPlayingOld: Boolean = false,
    takesSource: Boolean = isCurrent,
    knowsSource: Boolean = isCurrent,
    queue: QueueState = QueueState(),
    tapped: (String) -> Unit = { error("not expected: $it") }
) = HomeContent(
    view = view,
    viewAt = 0,
    minimumVolume = -80f,
    quietVolume = 0f,
    recentSources = emptyList(),
    cover = picture.takeIf { hasCover },
    offered = offeredTiles(view),
    isCurrent = isCurrent,
    isPlayingOld = isPlayingOld,
    knowsSource = knowsSource,
    takesSource = takesSource,
    controls = notingControls(tapped),
    remote = Remote(RemoteBlock.of(isCurrent, view.main.power), view.menuOpen == true, notingControls(tapped)),
    navigation = HomeNavigation(
        openSignal = { tapped("signal") },
        openPlayer = { tapped("player") },
        openLibrary = { tapped("library") }
    ),
    queue = queue,
    jump = null,
    open = { sheet: HomeSheet -> tapped("sheet $sheet") }
)

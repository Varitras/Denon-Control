package io.github.varitras.denoncontrol.ui

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Dashboard
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Menu
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.ui.sound.SoundTab
import kotlinx.coroutines.launch

enum class Page(val icon: ImageVector, val label: Int) {
    Start(Icons.Rounded.Dashboard, R.string.nav_start),
    Library(Icons.Rounded.LibraryMusic, R.string.library),
    Sound(Icons.Rounded.GraphicEq, R.string.nav_sound),
    More(Icons.Rounded.Menu, R.string.nav_more)
}

/** What lies below the page "More"; [above] is where back leads. */
enum class MorePart(val above: MorePart?) {
    Overview(null),
    Appearance(Overview),
    About(Overview),
    KotlinLicences(About),
    RustLicences(About)
}

/** Where the user is in the app. */
@Stable
class Navigation(
    page: Page = Page.Start,
    morePart: MorePart = MorePart.Overview,
    isPlayerOpen: Boolean = false,
    soundTab: SoundTab = SoundTab.Mode,
    isEqualizerOpen: Boolean = false,
    isQueueOpen: Boolean = false
) {
    var page by mutableStateOf(page)
        private set
    var morePart by mutableStateOf(morePart)
        private set

    /** Over the page, which stays as it is below. */
    var isPlayerOpen by mutableStateOf(isPlayerOpen)
        private set

    /** Over the player, wherever that is. */
    var isQueueOpen by mutableStateOf(isQueueOpen)
        private set

    /** Stays while other pages are shown. */
    var soundTab by mutableStateOf(soundTab)
        private set

    /** Below the page of the sound. */
    var isEqualizerOpen by mutableStateOf(isEqualizerOpen)
        private set

    val canGoBack: Boolean get() = isPlayerOpen || page != Page.Start

    fun show(page: Page) {
        this.page = page
        morePart = MorePart.Overview
        closeEqualizer()
    }

    fun show(part: MorePart) {
        page = Page.More
        morePart = part
    }

    fun show(tab: SoundTab) {
        soundTab = tab
    }

    fun openEqualizer() {
        isEqualizerOpen = true
    }

    fun closeEqualizer() {
        isEqualizerOpen = false
    }

    fun openQueue() {
        isQueueOpen = true
    }

    fun closeQueue() {
        isQueueOpen = false
    }

    fun openPlayer() {
        isPlayerOpen = true
    }

    fun closePlayer() {
        isPlayerOpen = false
    }

    /** From wherever there is music to choose, the player included. */
    fun openLibrary() {
        closePlayer()
        show(Page.Library)
    }

    /** Out of the player, up within a page, then to the start page. */
    fun back() {
        val above = morePart.above
        when {
            isPlayerOpen -> closePlayer()
            page == Page.Sound && isEqualizerOpen -> closeEqualizer()
            page == Page.More && above != null -> show(above)
            else -> show(Page.Start)
        }
    }

    companion object {
        val Saver = Saver<Navigation, List<Any>>(
            save = {
                with(it) {
                    listOf(page.name, morePart.name, isPlayerOpen, soundTab.name, isEqualizerOpen, isQueueOpen)
                }
            },
            restore = { saved ->
                val (page, part, isPlayerOpen, tab, isEqualizerOpen) = saved
                Navigation(
                    Page.valueOf(page as String),
                    MorePart.valueOf(part as String),
                    isPlayerOpen as Boolean,
                    SoundTab.valueOf(tab as String),
                    isEqualizerOpen as Boolean,
                    isQueueOpen = saved.last() as Boolean
                )
            }
        )
    }
}

@Composable
fun rememberNavigation(): Navigation = rememberSaveable(saver = Navigation.Saver) { Navigation() }

/** How far the page gives way under a finger that goes back. */
private const val YIELDS = 0.06f

/** Android's back gesture leads [back]; the page follows the finger until it is let go. */
@Composable
fun Modifier.followingBack(isEnabled: Boolean, back: () -> Unit): Modifier {
    val progress = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    PredictiveBackHandler(isEnabled) { events ->
        try {
            events.collect { progress.snapTo(it.progress) }
            back()
        } finally {
            // Also when the finger changed its mind, which ends this coroutine.
            scope.launch { progress.animateTo(0f) }
        }
    }
    return graphicsLayer {
        val size = 1f - progress.value * YIELDS
        scaleX = size
        scaleY = size
    }
}

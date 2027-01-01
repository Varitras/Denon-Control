package io.github.varitras.denoncontrol

import android.app.UiModeManager
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.KeyEvent
import android.view.View
import android.view.ViewTreeObserver
import androidx.activity.ComponentActivity
import androidx.activity.compose.ReportDrawnWhen
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.createSavedStateHandle
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.LocalNetworkPermission
import io.github.varitras.denoncontrol.settings.Brightness
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.ui.App
import io.github.varitras.denoncontrol.ui.SystemActions

class MainActivity : ComponentActivity() {
    private val app get() = application as DenonControlApplication
    private val connection get() = app.connection

    private val home: HomeModel by viewModels {
        viewModelFactory { initializer { app.homeModel(isNewStart) } }
    }

    private val music: MusicModel by viewModels {
        viewModelFactory { initializer { app.musicModel(createSavedStateHandle()) } }
    }

    /** The user opened the app, as opposed to coming back to where he was. */
    private var isNewStart = true
    private var number = 0

    /** The volume keys that went down for the receiver: their way up is not for the phone either. */
    private val receiverKeys = mutableSetOf<Int>()

    /** Until then Android's start screen stays, with the app's icon on it. */
    private var hasContent = false

    private val permissionQuestion = registerForActivityResult(ActivityResultContracts.RequestPermission()) {
        connection.setAccess(LocalNetworkPermission.access(this, wasAnswered = true))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        // What Android kept of an app it ended meanwhile is a place the user left long ago.
        val place = savedInstanceState.takeIf { hasRun }
        hasRun = true
        isNewStart = place == null
        super.onCreate(place)
        enableEdgeToEdge()
        val system = SystemActions(
            askForLocalNetwork = { permissionQuestion.launch(LocalNetworkPermission.NAME) },
            openAppSettings = {
                val app = Uri.fromParts("package", packageName, null)
                open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, app))
            },
            openWifiSettings = { open(Intent(Settings.ACTION_WIFI_SETTINGS)) },
            openLanguageSettings = languageSettings(),
            openLink = { open(Intent(Intent.ACTION_VIEW, it.toUri())) }
        )
        keepStartScreen()
        setContent {
            val state by connection.state.collectAsStateWithLifecycle()
            ReportDrawnWhen { state.volume.canSet }
            val pages by home.state.collectAsStateWithLifecycle()
            pages.settings?.let { settings -> LaunchedEffect(settings.brightness) { follow(settings.brightness) } }
            App(state, connection, pages, home, music, system)
            SideEffect {
                if (state.connection != ConnectionState.Starting && pages.settings != null) hasContent = true
            }
        }
    }

    /** Goes from the start screen to the page at once, not over an empty one. */
    private fun keepStartScreen() {
        // Without Android's own way out, which would hide the page for a moment longer.
        splashScreen.setOnExitAnimationListener { it.remove() }
        val content = findViewById<View>(android.R.id.content)
        content.viewTreeObserver.addOnPreDrawListener(
            object : ViewTreeObserver.OnPreDrawListener {
                override fun onPreDraw(): Boolean {
                    if (hasContent) content.viewTreeObserver.removeOnPreDrawListener(this)
                    return hasContent
                }
            }
        )
    }

    /** Android keeps it and lets the app start in it, too. */
    private fun follow(brightness: Brightness) = getSystemService(UiModeManager::class.java).setApplicationNightMode(
        when (brightness) {
            Brightness.System -> UiModeManager.MODE_NIGHT_AUTO
            Brightness.Light -> UiModeManager.MODE_NIGHT_NO
            Brightness.Dark -> UiModeManager.MODE_NIGHT_YES
        }
    )

    private fun languageSettings(): (() -> Unit)? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return null
        val app = Uri.fromParts("package", packageName, null)
        return { open(Intent(Settings.ACTION_APP_LOCALE_SETTINGS, app)) }
    }

    override fun onStart() {
        super.onStart()
        number = ++newest
        connection.enter(LocalNetworkPermission.access(this, wasAnswered = false))
    }

    override fun onStop() {
        if (isLeaving) connection.leave()
        super.onStop()
    }

    override fun onDestroy() {
        if (isLeaving) connection.leave(isForGood = true)
        super.onDestroy()
    }

    /**
     * A turned phone starts the screen anew without the user leaving, and an app closed and opened
     * again at once ends its old screen only after the new one is there.
     */
    private val isLeaving get() = !isChangingConfigurations && number == newest

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
        pressVolumeKey(keyCode, isHeld = event.repeatCount > 0) || super.onKeyDown(keyCode, event)

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean =
        receiverKeys.remove(keyCode) || super.onKeyUp(keyCode, event)

    private fun pressVolumeKey(keyCode: Int, isHeld: Boolean): Boolean {
        val isUp = keyCode == KeyEvent.KEYCODE_VOLUME_UP
        if (!isUp && keyCode != KeyEvent.KEYCODE_VOLUME_DOWN) return false
        // A key that began with the phone's volume stays there until it is let go.
        if (isHeld && keyCode !in receiverKeys) return false
        val isTaken = connection.pressVolumeKey(isUp, isHeld)
        if (isTaken) receiverKeys += keyCode
        return isTaken || isHeld
    }

    private fun open(intent: Intent) {
        try {
            startActivity(intent)
        } catch (_: ActivityNotFoundException) {
            // A phone without this settings page has nothing else to offer.
        }
    }

    private companion object {
        /** The number of the screen started last. */
        var newest = 0

        /** Since Android started the app's process. */
        var hasRun = false
    }
}

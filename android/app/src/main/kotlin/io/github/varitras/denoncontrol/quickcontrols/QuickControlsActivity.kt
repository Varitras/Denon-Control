package io.github.varitras.denoncontrol.quickcontrols

import android.app.KeyguardManager
import android.content.Intent
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.Color
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.varitras.denoncontrol.DenonControlApplication
import io.github.varitras.denoncontrol.MainActivity
import io.github.varitras.denoncontrol.receiver.Order
import io.github.varitras.denoncontrol.ui.theme.DenonControlTheme
import io.github.varitras.denoncontrol.ui.volumeActions

/**
 * The controls over the lock screen, which stays locked below them. They need the service that
 * shows the card they are opened from, and go with it.
 */
class QuickControlsActivity : ComponentActivity() {
    private val app get() = application as DenonControlApplication
    private val connection get() = app.connection
    private val keyguard get() = getSystemService(KeyguardManager::class.java)

    /** Android's own question for the code lies over this one and is no reason to close. */
    private var isUnlocking = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (!keyguard.isKeyguardLocked) return openApp()
        val overDimmed = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(overDimmed, overDimmed)
        setContent {
            val state by connection.state.collectAsStateWithLifecycle()
            val recent by produceState(emptyList<String>(), state.receiver) {
                value = app.recentSources(state.receiver)
            }
            LaunchedEffect(state.hasLockScreenControls) { if (!state.hasLockScreenControls) finish() }
            val actions = QuickActions(
                volumeActions(connection),
                selectSource = { connection.give(Order.ChooseSource(it)) },
                openApp = ::unlockAndOpenApp,
                close = ::finish
            )
            DenonControlTheme(background = Color.Transparent) { QuickControls(state, recent, actions) }
        }
    }

    /** The phone that is switched on again shows its lock screen, not what was open before. */
    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations && !isUnlocking) finish()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        val isUp = isVolumeKey(keyCode) ?: return super.onKeyDown(keyCode, event)
        if (!connection.state.value.volume.canSet) return super.onKeyDown(keyCode, event)
        connection.stepVolumeFromOutside(isUp)
        return true
    }

    /** Android would show its slider over the one that is here. */
    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean =
        (isVolumeKey(keyCode) != null && connection.state.value.volume.canSet) || super.onKeyUp(keyCode, event)

    /** Whether it is the one for louder, `null` for any other key. */
    private fun isVolumeKey(keyCode: Int): Boolean? = when (keyCode) {
        KeyEvent.KEYCODE_VOLUME_UP -> true
        KeyEvent.KEYCODE_VOLUME_DOWN -> false
        else -> null
    }

    private fun unlockAndOpenApp() {
        if (!keyguard.isKeyguardLocked) return openApp()
        isUnlocking = true
        keyguard.requestDismissKeyguard(
            this,
            object : KeyguardManager.KeyguardDismissCallback() {
                override fun onDismissSucceeded() = openApp()

                override fun onDismissCancelled() = stayLocked()

                override fun onDismissError() = stayLocked()
            }
        )
    }

    private fun stayLocked() {
        isUnlocking = false
        if (!lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) finish()
    }

    private fun openApp() {
        startActivity(Intent(this, MainActivity::class.java))
        finish()
    }
}

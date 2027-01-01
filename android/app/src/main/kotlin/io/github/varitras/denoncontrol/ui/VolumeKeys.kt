package io.github.varitras.denoncontrol.ui

import android.view.KeyEvent
import android.view.Window
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.window.DialogWindowProvider

/** Whose a volume key was when it went down stays true until it is let go. [press] tells whether it is the receiver's. */
class VolumeKeyPresses(private val press: (isUp: Boolean, isHeld: Boolean) -> Boolean) {
    private val taken = mutableSetOf<Int>()

    /** `false` for a key that is the phone's. */
    fun down(keyCode: Int, isHeld: Boolean): Boolean {
        val isUp = keyCode == KeyEvent.KEYCODE_VOLUME_UP
        if (!isUp && keyCode != KeyEvent.KEYCODE_VOLUME_DOWN) return false
        if (isHeld && keyCode !in taken) return false
        val isTaken = press(isUp, isHeld)
        if (isTaken) taken += keyCode
        return isTaken || isHeld
    }

    /** `false` for a key that is the phone's. */
    fun up(keyCode: Int): Boolean = taken.remove(keyCode)
}

/** A sheet or dialog is a window of its own, which would keep the volume keys from the receiver. */
@Composable
fun VolumeKeysReachActivity() {
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window ?: return
    val activity = LocalActivity.current ?: return
    DisposableEffect(window, activity) {
        val own = window.callback
        window.callback = object : Window.Callback by own {
            override fun dispatchKeyEvent(event: KeyEvent): Boolean = when (event.keyCode) {
                KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN -> activity.dispatchKeyEvent(event)
                else -> own.dispatchKeyEvent(event)
            }
        }
        onDispose { window.callback = own }
    }
}

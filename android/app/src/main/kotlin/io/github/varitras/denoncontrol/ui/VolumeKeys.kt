package io.github.varitras.denoncontrol.ui

import android.view.KeyEvent
import android.view.Window
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.window.DialogWindowProvider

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

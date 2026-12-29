package io.github.varitras.denoncontrol.receiver

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.pm.PackageManager
import android.os.Build

/** Whether Android lets the app reach devices in the home network. */
enum class LocalNetworkAccess {
    Allowed,

    /** Android would show its question. */
    Askable,

    /**
     * Refused, mostly for good, and then only Android's settings can change it. Android says the same
     * of a question that was only wiped away, and that one it would show again.
     */
    Refused
}

/** The permission exists since Android 17; before, every app may reach the home network. */
object LocalNetworkPermission {
    // An older Android has no such permission, and there it is never asked for.
    @SuppressLint("InlinedApi")
    const val NAME = Manifest.permission.ACCESS_LOCAL_NETWORK

    /**
     * [wasAnswered]: Android's question was just answered. Without that a permission never asked for
     * looks the same as a refused one.
     */
    fun access(activity: Activity, wasAnswered: Boolean): LocalNetworkAccess {
        val isNeeded = Build.VERSION.SDK_INT >= Build.VERSION_CODES.CINNAMON_BUN
        return when {
            !isNeeded || isGranted(activity) -> LocalNetworkAccess.Allowed
            wasAnswered && !activity.shouldShowRequestPermissionRationale(NAME) -> LocalNetworkAccess.Refused
            else -> LocalNetworkAccess.Askable
        }
    }

    private fun isGranted(activity: Activity) = activity.checkSelfPermission(NAME) == PackageManager.PERMISSION_GRANTED
}

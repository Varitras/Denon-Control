package io.github.varitras.denoncontrol

import android.content.Context

/** Hands the app's context to the certificate check of the receiver library. */
object CertificateCheck {
    init {
        System.loadLibrary("denon_mobile")
    }

    /** Has to run once before the first cover is loaded over https. */
    @JvmStatic
    external fun prepare(context: Context)
}

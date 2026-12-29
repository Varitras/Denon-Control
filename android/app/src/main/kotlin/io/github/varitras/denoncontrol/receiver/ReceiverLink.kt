package io.github.varitras.denoncontrol.receiver

import android.content.Context
import io.github.varitras.denoncontrol.CertificateCheck
import io.github.varitras.denoncontrol.core.Session
import io.github.varitras.denoncontrol.core.SessionInterface
import io.github.varitras.denoncontrol.core.minimumVolume
import io.github.varitras.denoncontrol.core.quietLimit

/** The volumes that are the same for every receiver, in decibels. */
data class VolumeLimits(val minimum: Float, val quiet: Float)

/** All the app needs of the receiver library, so that tests can do without it. */
interface ReceiverLink : SessionInterface {
    val volumeLimits: VolumeLimits
}

class LibraryReceiverLink private constructor(session: Session) :
    ReceiverLink,
    SessionInterface by session {
    override val volumeLimits = VolumeLimits(minimum = minimumVolume(), quiet = quietLimit())

    companion object {
        /** Loads the library, which takes a moment. */
        fun open(context: Context): ReceiverLink {
            CertificateCheck.prepare(context.applicationContext)
            return LibraryReceiverLink(Session(context.filesDir.path))
        }
    }
}

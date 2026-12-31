package io.github.varitras.denoncontrol.receiver

/** Who the connection to the receiver is there for. */
enum class ConnectionUser(
    /** Milliseconds the connection stays after this one has gone. */
    val stays: Long
) {
    /** The app on the screen. Long enough to look something up in another app. */
    Screen(stays = 10_000),

    /** The controls on the lock screen. */
    LockScreen(stays = 0),

    /** A tap on the widget or the quick setting, gone as soon as it is there. */
    Tap(stays = 30_000)
}

/** Knows how long the connection is needed. [clock] counts milliseconds. */
class ConnectionUsers(private val clock: () -> Long) {
    private val present = mutableSetOf<ConnectionUser>()

    /** Until when the connection stays for those who have gone. */
    private val until = mutableMapOf<ConnectionUser, Long>()

    fun isHere(user: ConnectionUser) = user in present

    /** Whether [user] is here or, after a tap, still waits to see what became of it. */
    fun isWatching(user: ConnectionUser) = isHere(user) || (user == ConnectionUser.Tap && isTapFresh)

    private val isTapFresh get() = (until[ConnectionUser.Tap] ?: 0) > clock()

    fun enter(user: ConnectionUser) {
        present += user
        until -= user
    }

    /** [isForGood]: will not be back in a moment, so the connection does not wait. */
    fun leave(user: ConnectionUser, isForGood: Boolean = false) {
        present -= user
        if (isForGood) until -= user else until[user] = clock() + user.stays
    }

    /** Milliseconds until nobody needs the connection any more, `null` while somebody is here. */
    fun remaining(): Long? {
        if (present.isNotEmpty()) return null
        return until.values.maxOfOrNull { it - clock() }?.coerceAtLeast(0) ?: 0
    }

    /**
     * Whether Android leaves the app its network. Some seconds after the screen has gone it does
     * not, unless the service runs, and then a silent receiver says nothing about the receiver.
     */
    val haveNetwork: Boolean
        get() = present.isNotEmpty() || isTapFresh

    val isNeeded: Boolean get() = remaining() != 0L
}

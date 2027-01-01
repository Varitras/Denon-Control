package io.github.varitras.denoncontrol.background

import android.content.Context
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.VolumeProvider
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import io.github.varitras.denoncontrol.receiver.VolumeSteps
import kotlin.math.roundToInt

/** The buttons that Android knows by itself and places on its own; the others are named by the app. */
private val KNOWN_ACTIONS = mapOf(
    CardButton.Previous to PlaybackState.ACTION_SKIP_TO_PREVIOUS,
    CardButton.Play to (PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PLAY_PAUSE),
    CardButton.Pause to (PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE),
    CardButton.Next to PlaybackState.ACTION_SKIP_TO_NEXT
)

/**
 * The receiver as something that plays, which is what Android shows on the lock screen and gives
 * the volume keys to. Android's bar for the place in a title shows the volume, one second for each
 * step: it is the only one a finger can move on the lock screen. All calls back are on the main thread.
 */
class ReceiverMediaSession(
    private val context: Context,
    private val press: (CardButton) -> Unit,
    private val step: (isUp: Boolean) -> Unit,
    private val slide: (toStep: Int) -> Unit
) {
    private val session = MediaSession(context, TAG)
    private var volume: VolumeProvider? = null
    private var shownCard: LockScreenCard? = null
    private var shownCover: Bitmap? = null
    private var shownBar: VolumeSteps? = null
    private val handler = Handler(Looper.getMainLooper())

    val token: MediaSession.Token get() = session.sessionToken

    init {
        session.setCallback(
            object : MediaSession.Callback() {
                override fun onPlay() = press(CardButton.Play)

                override fun onPause() = press(CardButton.Pause)

                override fun onSkipToNext() = press(CardButton.Next)

                override fun onSkipToPrevious() = press(CardButton.Previous)

                override fun onSeekTo(position: Long) {
                    slide((position.toFloat() / MILLISECONDS_PER_STEP).roundToInt())
                    // Android leaves the bar where the finger was, which may be louder than what was taken.
                    handler.post(::showState)
                }

                override fun onCustomAction(action: String, extras: Bundle?) {
                    CardButton.entries.find { it.name == action }?.let(press)
                }
            }
        )
        session.isActive = true
    }

    /** Without [bar] there is none. */
    fun show(card: LockScreenCard, cover: Bitmap, bar: VolumeSteps?) {
        val hasNewWords = card.title != shownCard?.title || card.detail != shownCard?.detail
        if (hasNewWords || cover !== shownCover || bar?.maximum != shownBar?.maximum) {
            session.setMetadata(metadata(card, cover, bar))
        }
        val isNewState = card != shownCard || bar != shownBar
        shownCard = card
        shownCover = cover
        shownBar = bar
        if (isNewState) showState()
    }

    private fun showState() {
        shownCard?.let { session.setPlaybackState(playbackState(it, shownBar)) }
    }

    /** Without [steps] the volume keys are the phone's. */
    fun setVolume(steps: VolumeSteps?) {
        val shown = volume
        when {
            steps == null -> if (shown != null) letKeysGo()

            shown?.maxVolume == steps.maximum -> if (shown.currentVolume !=
                steps.current
            ) {
                shown.currentVolume = steps.current
            }

            else -> volume = StepsOnly(steps).also(session::setPlaybackToRemote)
        }
    }

    private fun letKeysGo() {
        volume = null
        session.setPlaybackToLocal(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build())
    }

    fun release() {
        handler.removeCallbacksAndMessages(null)
        session.release()
    }

    /** Android's own volume slider moves nothing: nothing there keeps a finger from asking for any volume. */
    private inner class StepsOnly(steps: VolumeSteps) :
        VolumeProvider(VOLUME_CONTROL_RELATIVE, steps.maximum, steps.current) {
        override fun onAdjustVolume(direction: Int) {
            when (direction) {
                AudioManager.ADJUST_RAISE -> step(true)
                AudioManager.ADJUST_LOWER -> step(false)
            }
        }
    }

    private fun metadata(card: LockScreenCard, cover: Bitmap, bar: VolumeSteps?) = MediaMetadata.Builder()
        .putString(MediaMetadata.METADATA_KEY_TITLE, card.title)
        .putString(MediaMetadata.METADATA_KEY_ARTIST, card.detail)
        .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, cover)
        .apply { bar?.let { putLong(MediaMetadata.METADATA_KEY_DURATION, it.maximum * MILLISECONDS_PER_STEP) } }
        .build()

    private fun playbackState(card: LockScreenCard, bar: VolumeSteps?): PlaybackState {
        val state = PlaybackState.Builder()
        val position = bar?.let { it.current * MILLISECONDS_PER_STEP } ?: PlaybackState.PLAYBACK_POSITION_UNKNOWN
        state.setState(
            if (card.isPlaying) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
            position,
            STANDS_STILL
        )
        val moves = if (bar == null) 0L else PlaybackState.ACTION_SEEK_TO
        state.setActions(card.buttons.mapNotNull(KNOWN_ACTIONS::get).fold(moves, Long::or))
        card.buttons.filterNot(KNOWN_ACTIONS::containsKey).forEach {
            state.addCustomAction(it.name, context.getString(it.label), it.icon)
        }
        return state.build()
    }

    private companion object {
        const val TAG = "receiver"
        const val MILLISECONDS_PER_STEP = 1_000L
        const val STANDS_STILL = 0f
    }
}

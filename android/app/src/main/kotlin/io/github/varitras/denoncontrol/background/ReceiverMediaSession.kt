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
import android.os.SystemClock
import io.github.varitras.denoncontrol.receiver.VolumeSteps

/** The buttons that Android knows by itself and places on its own; the others are named by the app. */
private val KNOWN_ACTIONS = mapOf(
    CardButton.Previous to PlaybackState.ACTION_SKIP_TO_PREVIOUS,
    CardButton.Play to (PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PLAY_PAUSE),
    CardButton.Pause to (PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE),
    CardButton.Next to PlaybackState.ACTION_SKIP_TO_NEXT
)

/**
 * The receiver as something that plays, which is what Android shows on the lock screen and gives
 * the volume keys to. All calls back are on the main thread.
 */
class ReceiverMediaSession(
    private val context: Context,
    private val press: (CardButton) -> Unit,
    private val step: (isUp: Boolean) -> Unit,
    /** Takes the volume of Android's own slider, or as much of it as is allowed. */
    private val slide: (toStep: Int) -> Unit,
    /** The user let go of the knob on the card, which then shows no other place before [show]. */
    private val seek: (titleNumber: ULong?, positionMs: Long) -> Unit
) {
    private val session = MediaSession(context, TAG)
    private var volume: VolumeProvider? = null
    private var shownCard: LockScreenCard? = null
    private var shownCover: Bitmap? = null
    private var shownProgress: TitleProgress? = null

    /** Android leaves the knob where the finger was until it is told a place, be it the same as before. */
    private var isKnobMoved = false
    private val handler = Handler(Looper.getMainLooper())

    val token: MediaSession.Token get() = session.sessionToken

    init {
        session.setCallback(
            object : MediaSession.Callback() {
                override fun onPlay() = press(CardButton.Play)

                override fun onPause() = press(CardButton.Pause)

                override fun onSkipToNext() = press(CardButton.Next)

                override fun onSkipToPrevious() = press(CardButton.Previous)

                override fun onSeekTo(pos: Long) {
                    isKnobMoved = true
                    seek(shownProgress?.titleNumber, pos)
                }

                override fun onCustomAction(action: String, extras: Bundle?) {
                    CardButton.entries.find { it.name == action }?.let(press)
                }
            }
        )
        session.isActive = true
    }

    /** Without [progress] there is no bar for it. */
    fun show(card: LockScreenCard, cover: Bitmap, progress: TitleProgress?) {
        val hasNewWords = card.headline != shownCard?.headline || card.line != shownCard?.line
        if (hasNewWords || cover !== shownCover || progress?.duration != shownProgress?.duration) {
            session.setMetadata(metadata(card, cover, progress))
        }
        if (card != shownCard || progress != shownProgress || isKnobMoved) {
            session.setPlaybackState(playbackState(card, progress))
        }
        isKnobMoved = false
        shownCard = card
        shownCover = cover
        shownProgress = progress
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

            else -> volume = ReceiverVolume(steps).also(session::setPlaybackToRemote)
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

    private inner class ReceiverVolume(steps: VolumeSteps) :
        VolumeProvider(VOLUME_CONTROL_ABSOLUTE, steps.maximum, steps.current) {
        override fun onSetVolumeTo(volume: Int) {
            slide(volume)
            // Android leaves its slider where the finger was, which may be louder than what was taken.
            handler.post { currentVolume = currentVolume }
        }

        override fun onAdjustVolume(direction: Int) {
            when (direction) {
                AudioManager.ADJUST_RAISE -> step(true)
                AudioManager.ADJUST_LOWER -> step(false)
            }
        }
    }

    private fun metadata(card: LockScreenCard, cover: Bitmap, progress: TitleProgress?) = MediaMetadata.Builder()
        .putString(MediaMetadata.METADATA_KEY_TITLE, card.headline)
        .putString(MediaMetadata.METADATA_KEY_ARTIST, card.line)
        .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, cover)
        .apply { progress?.let { putLong(MediaMetadata.METADATA_KEY_DURATION, it.duration) } }
        .build()

    private fun playbackState(card: LockScreenCard, progress: TitleProgress?): PlaybackState {
        val state = PlaybackState.Builder()
        state.setState(
            if (card.isPlaying) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
            progress?.position ?: PlaybackState.PLAYBACK_POSITION_UNKNOWN,
            if (progress?.isRunning == true) GOES_ON else STANDS_STILL,
            progress?.at ?: SystemClock.elapsedRealtime()
        )
        val seek = if (progress?.titleNumber != null) PlaybackState.ACTION_SEEK_TO else 0L
        state.setActions(card.buttons.mapNotNull(KNOWN_ACTIONS::get).fold(seek, Long::or))
        card.buttons.filterNot(KNOWN_ACTIONS::containsKey).forEach {
            state.addCustomAction(it.name, context.getString(it.label), it.icon)
        }
        return state.build()
    }

    private companion object {
        const val TAG = "receiver"
        const val GOES_ON = 1f
        const val STANDS_STILL = 0f
    }
}

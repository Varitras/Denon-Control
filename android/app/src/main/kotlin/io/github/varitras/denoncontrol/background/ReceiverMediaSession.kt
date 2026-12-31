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
 * the volume keys to. [press] and [step] are called on the main thread.
 */
class ReceiverMediaSession(
    private val context: Context,
    private val press: (CardButton) -> Unit,
    private val step: (isUp: Boolean) -> Unit
) {
    private val session = MediaSession(context, TAG)
    private var volume: VolumeProvider? = null
    private var shownCard: LockScreenCard? = null
    private var shownCover: Bitmap? = null
    private var shownProgress: CardProgress? = null

    val token: MediaSession.Token get() = session.sessionToken

    init {
        session.setCallback(
            object : MediaSession.Callback() {
                override fun onPlay() = press(CardButton.Play)

                override fun onPause() = press(CardButton.Pause)

                override fun onSkipToNext() = press(CardButton.Next)

                override fun onSkipToPrevious() = press(CardButton.Previous)

                override fun onCustomAction(action: String, extras: Bundle?) {
                    CardButton.entries.find { it.name == action }?.let(press)
                }
            }
        )
        session.isActive = true
    }

    fun show(card: LockScreenCard, cover: Bitmap, progress: CardProgress?) {
        val hasNewWords = card.title != shownCard?.title || card.detail != shownCard?.detail
        if (hasNewWords || cover !== shownCover || progress?.duration != shownProgress?.duration) {
            session.setMetadata(metadata(card, cover, progress))
        }
        if (card != shownCard || progress != shownProgress) session.setPlaybackState(playbackState(card, progress))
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

            else -> volume = StepsOnly(steps).also(session::setPlaybackToRemote)
        }
    }

    private fun letKeysGo() {
        volume = null
        session.setPlaybackToLocal(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build())
    }

    fun release() = session.release()

    /** Android's own slider moves nothing: a finger on it could ask for any volume at once. */
    private inner class StepsOnly(steps: VolumeSteps) :
        VolumeProvider(VOLUME_CONTROL_RELATIVE, steps.maximum, steps.current) {
        override fun onAdjustVolume(direction: Int) {
            when (direction) {
                AudioManager.ADJUST_RAISE -> step(true)
                AudioManager.ADJUST_LOWER -> step(false)
            }
        }
    }

    private fun metadata(card: LockScreenCard, cover: Bitmap, progress: CardProgress?) = MediaMetadata.Builder()
        .putString(MediaMetadata.METADATA_KEY_TITLE, card.title)
        .putString(MediaMetadata.METADATA_KEY_ARTIST, card.detail)
        .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, cover)
        .apply { progress?.duration?.let { putLong(MediaMetadata.METADATA_KEY_DURATION, it) } }
        .build()

    private fun playbackState(card: LockScreenCard, progress: CardProgress?): PlaybackState {
        val state = PlaybackState.Builder()
        val position = progress?.position ?: PlaybackState.PLAYBACK_POSITION_UNKNOWN
        if (card.isPlaying) {
            state.setState(PlaybackState.STATE_PLAYING, position, 1f, progress?.at ?: 0)
        } else {
            state.setState(PlaybackState.STATE_PAUSED, position, 0f, progress?.at ?: 0)
        }
        state.setActions(card.buttons.mapNotNull(KNOWN_ACTIONS::get).fold(0L, Long::or))
        card.buttons.filterNot(KNOWN_ACTIONS::containsKey).forEach {
            state.addCustomAction(it.name, context.getString(it.label), it.icon)
        }
        return state.build()
    }

    private companion object {
        const val TAG = "receiver"
    }
}

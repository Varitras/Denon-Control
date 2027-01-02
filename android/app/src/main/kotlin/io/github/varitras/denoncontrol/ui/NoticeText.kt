package io.github.varitras.denoncontrol.ui

import android.content.res.Resources
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.DeviceException
import io.github.varitras.denoncontrol.core.MusicException
import io.github.varitras.denoncontrol.core.PlayHow
import io.github.varitras.denoncontrol.core.RefusalReason
import io.github.varitras.denoncontrol.receiver.Notice

/** `null` for what needs no words. */
fun noticeText(resources: Resources, notice: Notice): String? = when (notice) {
    is Notice.Command -> outcomeText(resources, notice.outcome)
    Notice.SwitchedOff -> resources.getString(R.string.switched_off)
    is Notice.Devices -> deviceProblemText(resources, notice.problem)
    Notice.SettingsReset -> resources.getString(R.string.settings_reset)
    Notice.SettingsNotSaved -> resources.getString(R.string.settings_not_saved)
    is Notice.MusicStarted -> resources.getString(startedText(notice.how), notice.title)
    Notice.StationSaved -> resources.getString(R.string.music_saved)
    is Notice.PlaylistSaved -> resources.getString(R.string.queue_saved, notice.name)
    is Notice.Music -> resources.getString(musicProblemText(notice.problem))
    is Notice.PlaybackStopped -> stoppedText(resources, notice.reason)
}

private fun stoppedText(resources: Resources, reason: String?): String =
    if (reason == null) resources.getString(R.string.stopped) else resources.getString(R.string.stopped_because, reason)

private fun outcomeText(resources: Resources, outcome: CommandOutcome): String? = when (outcome) {
    CommandOutcome.Confirmed, CommandOutcome.AlreadySet, CommandOutcome.Superseded -> null
    CommandOutcome.NotConfirmed -> resources.getString(R.string.not_confirmed)
    CommandOutcome.NotConnected -> resources.getString(R.string.not_connected)
    CommandOutcome.NeedsLoud -> resources.getString(R.string.loud_reason)
    is CommandOutcome.Refused -> refusalText(resources, outcome.reason)
}

private fun refusalText(resources: Resources, reason: RefusalReason): String = when (reason) {
    is RefusalReason.Blocked -> resources.getString(blockText(reason.block))
    is RefusalReason.ReportedByReceiver -> resources.getString(R.string.refused_by_receiver, reason.code)
    RefusalReason.OutOfRange -> resources.getString(R.string.refused_out_of_range)
    RefusalReason.NotSupported -> resources.getString(R.string.refused_not_supported)
    RefusalReason.ValueUnknown -> resources.getString(R.string.refused_value_unknown)
    RefusalReason.MainZoneOff -> resources.getString(R.string.receiver_off)
    RefusalReason.Zone2Off -> resources.getString(R.string.refused_zone2_off)
    RefusalReason.AllZoneStereoRuns -> resources.getString(R.string.refused_all_zone_stereo)
    RefusalReason.SoundModeNotReached -> resources.getString(R.string.refused_sound_mode)
    RefusalReason.NoDiracFilter -> resources.getString(R.string.refused_no_dirac_filter)
    RefusalReason.NotStreaming -> resources.getString(R.string.refused_not_streaming)
    RefusalReason.SignedOut -> resources.getString(R.string.refused_signed_out)
    RefusalReason.ServiceUnavailable -> resources.getString(R.string.refused_service)
    RefusalReason.ListChanged -> resources.getString(R.string.refused_list_changed)
    RefusalReason.CurvesChanged -> resources.getString(R.string.refused_curves_changed)
    is RefusalReason.Failed -> resources.getString(R.string.refused_failed)
}

private fun startedText(how: PlayHow): Int = when (how) {
    PlayHow.NOW, PlayHow.REPLACE_QUEUE -> R.string.music_plays
    PlayHow.NEXT -> R.string.music_plays_next
    PlayHow.AT_END -> R.string.music_appended
}

fun musicProblemText(problem: MusicException): Int = when (problem) {
    is MusicException.NotConnected -> R.string.not_connected
    is MusicException.NoAnswer -> R.string.music_no_answer
    is MusicException.SignedOut -> R.string.music_signed_out
    is MusicException.ServiceSignedOut -> R.string.music_service_signed_out
    is MusicException.ReceiverOff -> R.string.receiver_off
    is MusicException.Changed -> R.string.music_favourites_changed
    is MusicException.OtherSource -> R.string.refused_not_streaming
    is MusicException.Failed -> R.string.refused_failed
}

/** Why a control is greyed. */
fun blockText(reason: BlockReason): Int = when (reason) {
    BlockReason.NOT_OFFERED -> R.string.blocked_not_offered
    BlockReason.NOT_READ_YET -> R.string.refused_value_unknown
    BlockReason.DIRAC_ON -> R.string.blocked_dirac
    BlockReason.TONE_CONTROL_OFF -> R.string.blocked_tone_control
    BlockReason.NOT_FOR_THIS_SIGNAL -> R.string.blocked_signal
    BlockReason.NOT_CALIBRATED -> R.string.blocked_not_calibrated
    BlockReason.MULT_EQ_ON -> R.string.blocked_mult_eq
    BlockReason.DYNAMIC_EQ_OFF -> R.string.blocked_dynamic_eq
    BlockReason.BLUETOOTH_TRANSMITTER_OFF -> R.string.blocked_bluetooth
    BlockReason.HEADPHONES_MISSING -> R.string.blocked_headphones
    BlockReason.MAIN_ZONE_OFF -> R.string.blocked_main_zone
    BlockReason.OFFLINE -> R.string.not_connected
}

/** As [blockText], for the graphic EQ, whose other condition is worded alike. */
fun equalizerBlockText(reason: BlockReason): Int =
    if (reason == BlockReason.DIRAC_ON) R.string.blocked_equalizer_dirac else blockText(reason)

fun deviceProblemText(resources: Resources, problem: DeviceException): String = resources.getString(
    when (problem) {
        is DeviceException.NoSuchDevice -> R.string.device_missing
        is DeviceException.NameEmpty -> R.string.name_empty
        is DeviceException.NameReserved -> R.string.name_reserved
        is DeviceException.NameTaken -> R.string.name_taken
        is DeviceException.Damaged -> R.string.devices_damaged
        is DeviceException.ListChanged -> R.string.devices_changed
        is DeviceException.Storage -> R.string.devices_not_saved
    }
)

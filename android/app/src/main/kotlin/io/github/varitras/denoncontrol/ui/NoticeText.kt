package io.github.varitras.denoncontrol.ui

import android.content.res.Resources
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.DeviceException
import io.github.varitras.denoncontrol.core.RefusalReason
import io.github.varitras.denoncontrol.receiver.Notice

/** `null` for what needs no words. */
fun noticeText(resources: Resources, notice: Notice): String? = when (notice) {
    is Notice.Command -> outcomeText(resources, notice.outcome)
    Notice.SwitchedOff -> resources.getString(R.string.switched_off)
    is Notice.Devices -> deviceProblemText(resources, notice.problem)
    Notice.SettingsReset -> resources.getString(R.string.settings_reset)
    Notice.SettingsNotSaved -> resources.getString(R.string.settings_not_saved)
}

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
    is RefusalReason.Failed -> resources.getString(R.string.refused_failed)
}

/** Why a control is greyed. */
fun blockText(reason: BlockReason): Int = when (reason) {
    BlockReason.NOT_OFFERED -> R.string.blocked_not_offered
    BlockReason.NOT_READ_YET -> R.string.refused_value_unknown
    BlockReason.DIRAC_ON -> R.string.blocked_dirac
    BlockReason.TONE_CONTROL_OFF -> R.string.blocked_tone_control
    BlockReason.NOT_FOR_THIS_SIGNAL -> R.string.blocked_signal
    BlockReason.NOT_CALIBRATED -> R.string.blocked_not_calibrated
    BlockReason.ONLY_SHOWN -> R.string.blocked_only_shown
    BlockReason.OFFLINE -> R.string.not_connected
}

fun deviceProblemText(resources: Resources, problem: DeviceException): String = resources.getString(
    when (problem) {
        is DeviceException.NoSuchDevice -> R.string.device_missing
        is DeviceException.NameEmpty -> R.string.name_empty
        is DeviceException.NameReserved -> R.string.name_reserved
        is DeviceException.NameTaken -> R.string.name_taken
        is DeviceException.Damaged -> R.string.devices_damaged
        is DeviceException.Storage -> R.string.devices_not_saved
    }
)

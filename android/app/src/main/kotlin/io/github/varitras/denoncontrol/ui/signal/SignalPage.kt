package io.github.varitras.denoncontrol.ui.signal

import androidx.compose.runtime.Composable
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.ui.home.HomeContent

/**
 * Every value of picture, sound, receiver and TV in tables, channels and speakers as the receiver
 * lays them out, and what arrived before.
 */
@Composable
fun SignalValues(content: HomeContent, volume: VolumeState) {
    val view = content.view
    PictureTable(view.signal)
    SoundTable(view)
    ArrivingChannels(view.signal)
    ActiveSpeakers(view)
    ReceiverTable(view, volume)
    view.televisions.forEach { TelevisionTable(it) }
    HistoryTable(view.history)
}

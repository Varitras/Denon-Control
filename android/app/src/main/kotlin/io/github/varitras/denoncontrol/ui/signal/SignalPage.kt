package io.github.varitras.denoncontrol.ui.signal

import androidx.compose.runtime.Composable
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.ui.home.HomeContent

/** Every value of picture, sound, speakers, receiver and TV in tables. */
@Composable
fun SignalValues(content: HomeContent, volume: VolumeState) {
    val view = content.view
    PictureTable(view.signal)
    SoundTable(view)
    SpeakersTable(view)
    ReceiverTable(view, volume)
    view.televisions.forEach { TelevisionTable(it) }
}

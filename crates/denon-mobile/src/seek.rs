//! Jumping to another place of the title that plays.

use std::time::Duration;

use crate::commands::Link;
use crate::outcome::CommandOutcome;
use crate::session::Session;

#[uniffi::export]
impl Session {
    /// Jumps to `position_ms` in the title that `title_number`, a `PlayingView::title_number`,
    /// stands for; to be called once the place is chosen, not while a knob is dragged. A place
    /// behind the end becomes the end, and the receiver takes whole seconds.
    ///
    /// `Confirmed`: it plays from there, and `PlayingView::position_ms` starts there again with the
    /// next report. `Superseded`: that title or the streaming module does not play any more, and
    /// nothing was sent to the next one; there is nothing to tell. `NotSupported`: without
    /// `PlayingView::can_seek`. `ReportedByReceiver`: refused. After these and `NotConfirmed` the
    /// reports go on with the place that plays.
    pub async fn seek(&self, title_number: u64, position_ms: u64) -> CommandOutcome {
        let position = Duration::from_millis(position_ms);
        self.command(move |link| async move { link.seek(title_number, position).await })
            .await
    }
}

impl Link {
    pub(crate) async fn seek(&self, title_number: u64, position: Duration) -> CommandOutcome {
        match self.handle.seek(position, title_number).await {
            Ok(()) => CommandOutcome::Confirmed,
            Err(error) => error.into(),
        }
    }
}

#[cfg(test)]
mod tests;

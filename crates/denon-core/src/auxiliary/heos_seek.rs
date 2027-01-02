//! Jumping within the HEOS title that plays. HEOS has no command for it and does not tell whether
//! it is possible; the UPnP service of the same streaming module does both.

use std::time::Duration;

use denon_protocol::{
    AV_TRANSPORT_PATH, SEEK_ACTION, TRANSPORT_ACTIONS_ACTION, parse_seek_offered, seek_request,
    transport_actions_request,
};
use tokio::time::Instant;

use super::Auxiliary;
use crate::error::Error;

/// HEOS told the new place 1.3 s after a jump and tells one every 5 s (X3800H, 2027-01-02). Later
/// than this no report is from before the jump.
const JUMP_SETTLE: Duration = Duration::from_secs(3);
/// Names the jump where a command is named by its Telnet line.
const SEEK_NAME: &str = "Seek";

impl Auxiliary {
    /// Exempt from the turn like `read_headphones_searched`.
    pub(super) async fn read_seek_offered(&self) -> Result<bool, Error> {
        let http = self.http()?;
        let url = http.url(self.ports.upnp, AV_TRANSPORT_PATH);
        let answer = http
            .post_soap(&url, TRANSPORT_ACTIONS_ACTION, transport_actions_request())
            .await?;
        Ok(parse_seek_offered(&answer)?)
    }

    /// Without an answer the receiver may have jumped all the same; its HEOS connection is another
    /// one and not to blame.
    pub(super) async fn send_seek(&self, position: Duration) -> Result<(), Error> {
        let http = self.http()?;
        let url = http.url(self.ports.upnp, AV_TRANSPORT_PATH);
        let sent = http
            .post_soap(&url, SEEK_ACTION, seek_request(position))
            .await;
        match sent {
            Ok(_) => Ok(()),
            Err(Error::Connection(reason)) => {
                tracing::debug!(reason, "jump unanswered");
                Err(Error::Unconfirmed {
                    command: SEEK_NAME.to_owned(),
                })
            }
            Err(Error::DeviceReported(reason)) => {
                tracing::warn!(reason, "jump refused");
                Err(Error::DeviceReported(SEEK_NAME.to_owned()))
            }
            Err(error) => Err(error),
        }
    }
}

/// Where the title stood at one moment.
#[derive(Debug, Clone, Copy)]
struct Place {
    position: Duration,
    at: Instant,
    plays: bool,
}

impl Place {
    fn by(&self, now: Instant) -> Duration {
        let played = now.saturating_duration_since(self.at);
        self.position + if self.plays { played } else { Duration::ZERO }
    }
}

/// Tells a report of the place a jump left, which HEOS may still send, from one of the new place:
/// a report names no time, but it lies close to where one of them has got to by now.
#[derive(Debug, Default)]
pub(super) struct Places {
    shown: Option<Place>,
    left: Vec<Place>,
}

impl Places {
    /// Whether `position`, told by HEOS now, is where the title stands.
    pub(super) fn take(&mut self, position: Duration, plays: bool, now: Instant) -> bool {
        self.left
            .retain(|place| now.saturating_duration_since(place.at) < JUMP_SETTLE);
        let distance = |place: &Place| place.by(now).abs_diff(position);
        let to_left = self.left.iter().map(distance).min();
        let to_shown = self.shown.as_ref().map(distance);
        let is_outdated = to_left
            .zip(to_shown)
            .is_some_and(|(left, shown)| left < shown);
        if is_outdated {
            return false;
        }
        self.shown = Some(Place {
            position,
            at: now,
            plays,
        });
        true
    }

    pub(super) fn jump(&mut self, position: Duration, plays: bool, now: Instant) {
        let place = |position| Place {
            position,
            at: now,
            plays,
        };
        if let Some(left) = self.shown.replace(place(position)) {
            self.left.push(place(left.by(now)));
        }
    }
}

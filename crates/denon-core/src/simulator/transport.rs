//! The streaming module's UPnP service `AVTransport`: what it offers for the title that plays, and
//! the jump within it.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::heos::HeosSide;
use super::lock;

/// Recorded on the X3800H (2027-01-02) for a title of a music server and for a station.
const TITLE_ACTIONS: &str = "Play,Stop,Restart,Previous,Pause,Seek,X_DLNA_SeekTime,Next";
const STATION_ACTIONS: &str = "Play,Stop";
/// UPnP AVTransport: "Seek mode not supported". Synthetic, as the receiver refused none so far.
const REFUSAL: &str = "<errorCode>710</errorCode>\
    <errorDescription>Seek mode not supported</errorDescription>";
const SECONDS_PER_MINUTE: u64 = 60;

pub(super) enum TransportAnswer {
    Done(String),
    Refused(String),
    Unknown,
}

pub(super) struct Transport {
    heos: Arc<HeosSide>,
    /// Whether a title offers the jump.
    offers_seek: AtomicBool,
    refuses_seek: AtomicBool,
    answering: AtomicBool,
    delay: Mutex<Duration>,
    offer_reads: AtomicUsize,
    /// The target of every jump asked for, in order.
    seeks: Mutex<Vec<String>>,
}

impl Transport {
    pub(super) fn new(heos: Arc<HeosSide>) -> Self {
        Self {
            heos,
            offers_seek: AtomicBool::new(true),
            refuses_seek: AtomicBool::new(false),
            answering: AtomicBool::new(true),
            delay: Mutex::new(Duration::ZERO),
            offer_reads: AtomicUsize::new(0),
            seeks: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn set_offers_seek(&self, offers: bool) {
        self.offers_seek.store(offers, Ordering::SeqCst);
    }

    pub(super) fn set_refuses_seek(&self, refuses: bool) {
        self.refuses_seek.store(refuses, Ordering::SeqCst);
    }

    pub(super) fn set_answering(&self, answering: bool) {
        self.answering.store(answering, Ordering::SeqCst);
    }

    pub(super) fn set_delay(&self, delay: Duration) {
        *lock(&self.delay) = delay;
    }

    pub(super) fn delay(&self) -> Duration {
        *lock(&self.delay)
    }

    pub(super) fn offer_reads(&self) -> usize {
        self.offer_reads.load(Ordering::SeqCst)
    }

    pub(super) fn seeks(&self) -> Vec<String> {
        lock(&self.seeks).clone()
    }

    pub(super) fn answer(&self, body: &str) -> TransportAnswer {
        let asks_for_offer = body.contains("GetCurrentTransportActions");
        if asks_for_offer {
            self.offer_reads.fetch_add(1, Ordering::SeqCst);
        }
        if !self.answering.load(Ordering::SeqCst) {
            return TransportAnswer::Unknown;
        }
        if asks_for_offer {
            return TransportAnswer::Done(self.offer());
        }
        let Some(target) = target_of(body) else {
            return TransportAnswer::Unknown;
        };
        lock(&self.seeks).push(target.to_owned());
        if self.refuses_seek.load(Ordering::SeqCst) {
            return TransportAnswer::Refused(envelope(REFUSAL));
        }
        let Some(position) = position_of(target) else {
            return TransportAnswer::Refused(envelope(REFUSAL));
        };
        self.heos.jump(position);
        TransportAnswer::Done(envelope(
            "<u:SeekResponse xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">\
             </u:SeekResponse>",
        ))
    }

    fn offer(&self) -> String {
        let offers_seek = self.offers_seek.load(Ordering::SeqCst) && !self.heos.plays_station();
        let actions = if offers_seek {
            TITLE_ACTIONS
        } else {
            STATION_ACTIONS
        };
        envelope(&format!(
            "<u:GetCurrentTransportActionsResponse \
             xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">\r\n\
             <Actions>{actions}</Actions>\r\n</u:GetCurrentTransportActionsResponse>\r\n"
        ))
    }
}

fn envelope(body: &str) -> String {
    format!(
        "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\n\
         {body}</s:Body> </s:Envelope>"
    )
}

fn target_of(body: &str) -> Option<&str> {
    let in_title = body.contains("<Unit>REL_TIME</Unit>");
    let (_, rest) = body.split_once("<Target>").filter(|_| in_title)?;
    rest.split_once("</Target>").map(|(target, _)| target)
}

fn position_of(target: &str) -> Option<Duration> {
    let parts: Vec<u64> = target
        .split(':')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let [hours, minutes, seconds] = parts[..] else {
        return None;
    };
    let minutes = hours * SECONDS_PER_MINUTE + minutes;
    Some(Duration::from_secs(minutes * SECONDS_PER_MINUTE + seconds))
}

//! Tells the app when HEOS stops the music by itself: an event, nothing that stays in the reports.

use std::sync::{Arc, Mutex};

use crate::session::{Session, locked};

/// Told when HEOS stops playing because it cannot go on. Kotlin implements it.
#[uniffi::export(with_foreign)]
pub trait PlaybackFailureListener: Send + Sync {
    /// Once per failure: the same reason within ten seconds counts as one. `reason` is in the words
    /// of HEOS, in English, and `None` when it gave none. `session` is the number `Session::open`
    /// gave. What plays afterwards comes with the reports; nothing is started again by itself.
    /// Called on a thread of the library, and an exception thrown here is dropped.
    fn playback_failed(&self, session: u64, reason: Option<String>);
}

#[uniffi::export]
impl Session {
    /// Who is told of playback failures from now on, `None` for nobody, as while the app is not on
    /// the screen: one that nobody is told of is not told later. Stays set when another receiver is
    /// opened.
    pub fn watch_playback_failures(&self, listener: Option<Arc<dyn PlaybackFailureListener>>) {
        self.engine.playback_failures.watch(listener);
    }
}

#[derive(Clone, Default)]
pub(crate) struct PlaybackFailures(Arc<Mutex<Option<Arc<dyn PlaybackFailureListener>>>>);

impl PlaybackFailures {
    pub fn watch(&self, listener: Option<Arc<dyn PlaybackFailureListener>>) {
        *locked(&self.0) = listener;
    }

    pub fn tell(&self, session: u64, reason: Option<String>) {
        let Some(listener) = locked(&self.0).clone() else {
            return;
        };
        // On a thread of its own, as the reports: Kotlin may take its time or throw.
        tokio::task::spawn_blocking(move || listener.playback_failed(session, reason));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use denon_core::SimulatorProfile::X3800h;
    use denon_core::Zone;

    use super::*;
    use crate::test_bench::{BEDROOM, Bench};

    /// By then a failure is told, if it is at all.
    const TOLD: Duration = Duration::from_secs(1);

    #[derive(Default)]
    struct Heard(Mutex<Vec<(u64, Option<String>)>>);

    impl PlaybackFailureListener for Heard {
        fn playback_failed(&self, session: u64, reason: Option<String>) {
            locked(&self.0).push((session, reason));
        }
    }

    impl Heard {
        fn take(&self) -> Vec<(u64, Option<String>)> {
            std::mem::take(&mut locked(&self.0))
        }
    }

    async fn fail(bench: &Bench, reason: Option<&str>) {
        bench.receiver.inject_heos_playback_error(reason);
        tokio::time::sleep(TOLD).await;
    }

    async fn streaming() -> Bench {
        let bench = Bench::online(X3800h).await;
        let link = bench.engine.link().unwrap();
        link.select_source(Zone::Main, "NET").await;
        let plays = |view: &crate::types::ReceiverView| view.playing.is_some();
        bench.listener.wait_for(plays).await;
        tokio::time::sleep(TOLD).await;
        bench
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_is_told_once_with_the_words_of_heos() {
        let bench = streaming().await;
        let heard = Arc::new(Heard::default());
        let listener: Arc<dyn PlaybackFailureListener> = heard.clone();
        bench.engine.playback_failures.watch(Some(listener));
        let before = bench.view().playing;
        let words = "Could Not Download";
        fail(&bench, Some(words)).await;
        fail(&bench, Some(words)).await;
        fail(&bench, None).await;
        assert_eq!(heard.take(), [(1, Some(words.to_owned())), (1, None)]);
        assert_eq!(bench.view().playing, before, "no lasting state");
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_nobody_waits_for_is_not_told_later() {
        let bench = streaming().await;
        let heard = Arc::new(Heard::default());
        let listener: Arc<dyn PlaybackFailureListener> = heard.clone();
        bench.engine.playback_failures.watch(Some(listener.clone()));
        bench.engine.playback_failures.watch(None);
        fail(&bench, Some("Could Not Download")).await;
        bench.engine.playback_failures.watch(Some(listener));
        tokio::time::sleep(TOLD).await;
        assert!(heard.take().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn the_next_receiver_tells_the_same_listener_under_its_own_number() {
        let bench = streaming().await;
        let heard = Arc::new(Heard::default());
        let listener: Arc<dyn PlaybackFailureListener> = heard.clone();
        bench.engine.playback_failures.watch(Some(listener));
        let session = bench.open(BEDROOM, &bench.listener).await;
        let is_next =
            |view: &crate::types::ReceiverView| view.session == session && view.playing.is_some();
        bench.listener.wait_for(is_next).await;
        tokio::time::sleep(TOLD).await;
        fail(&bench, None).await;
        assert_eq!(heard.take(), [(session, None)]);
    }
}

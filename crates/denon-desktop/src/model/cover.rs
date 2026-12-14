//! The covers the player card shows, kept per device: what was asked for, what arrived and
//! what failed.

use std::sync::Arc;

use tracing::warn;

use crate::cover_image::CoverImage;

/// How many covers are kept; the oldest goes first.
pub const COVER_CACHE_SIZE: usize = 8;

#[derive(Debug, Clone)]
pub enum CoverState {
    Loading,
    Ready(Arc<CoverImage>),
    Failed,
}

/// Oldest entry first.
#[derive(Debug, Clone, Default)]
pub struct CoverCache {
    entries: Vec<(String, CoverState)>,
}

impl CoverCache {
    /// True once per web URL that is not known yet, and marks it as loading. A URL that
    /// failed is not asked for again while it stays the current one; asking for a different
    /// URL forgets the failures, so a URL that comes back is tried again.
    pub fn wants(&mut self, url: &str) -> bool {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return false;
        }
        if self.state(url).is_some() {
            return false;
        }
        self.entries
            .retain(|(_, state)| !matches!(state, CoverState::Failed));
        self.entries.push((url.to_string(), CoverState::Loading));
        self.drop_oldest();
        true
    }

    pub fn receive(&mut self, url: &str, result: Result<CoverImage, String>) {
        let state = match result {
            Ok(image) => CoverState::Ready(Arc::new(image)),
            Err(reason) => {
                // The address can carry a signed query; the log is shared with support material.
                warn!(reason, "the cover could not be loaded");
                CoverState::Failed
            }
        };
        match self.entries.iter_mut().find(|(known, _)| known == url) {
            Some((_, slot)) => *slot = state,
            None => {
                self.entries.push((url.to_string(), state));
                self.drop_oldest();
            }
        }
    }

    pub fn state(&self, url: &str) -> Option<&CoverState> {
        self.entries
            .iter()
            .find(|(known, _)| known == url)
            .map(|(_, state)| state)
    }

    fn drop_oldest(&mut self) {
        let excess = self.entries.len().saturating_sub(COVER_CACHE_SIZE);
        self.entries.drain(..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cover_image::CoverImage;

    fn cover() -> CoverImage {
        CoverImage {
            size: [1, 1],
            rgba: vec![0; 4],
        }
    }

    #[test]
    fn only_web_urls_are_wanted() {
        let mut cache = CoverCache::default();
        assert!(!cache.wants(""));
        assert!(!cache.wants("/x.jpg"));
        assert!(!cache.wants("file:///x"));
        assert!(cache.wants("https://a/b.jpg"));
        assert!(!cache.wants("https://a/b.jpg"));
    }

    #[test]
    fn a_late_cover_does_not_show_for_the_next_title() {
        let mut cache = CoverCache::default();
        assert!(cache.wants("http://a/1.jpg"));
        assert!(cache.wants("http://a/2.jpg"));
        cache.receive("http://a/1.jpg", Ok(cover()));
        assert!(matches!(
            cache.state("http://a/2.jpg"),
            Some(CoverState::Loading)
        ));
        assert!(matches!(
            cache.state("http://a/1.jpg"),
            Some(CoverState::Ready(_))
        ));
    }

    #[test]
    fn a_failed_cover_is_not_fetched_again_for_the_same_url() {
        let mut cache = CoverCache::default();
        assert!(cache.wants("http://a/1.jpg"));
        cache.receive("http://a/1.jpg", Err("gone".into()));
        assert!(!cache.wants("http://a/1.jpg"));
        assert!(cache.wants("http://a/2.jpg"));
        assert!(cache.wants("http://a/1.jpg"));
    }

    /// What the log received while `run` ran.
    fn logged(run: impl FnOnce()) -> String {
        let buffer = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let writer = std::sync::Arc::clone(&buffer);
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || LogBuffer(std::sync::Arc::clone(&writer)))
            .finish();
        tracing::subscriber::with_default(subscriber, run);
        let bytes = buffer.lock().expect("log buffer").clone();
        String::from_utf8(bytes).expect("log text")
    }

    struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for LogBuffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("log buffer").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The log is shared with support material; a cover address can carry a signed query.
    #[test]
    fn a_failed_cover_logs_no_address() {
        let url = "http://192.0.2.7/private-path/cover.jpg?token=private-marker";
        let mut cache = CoverCache::default();
        assert!(cache.wants(url));
        let log = logged(|| cache.receive(url, Err("refused".into())));
        assert!(log.contains("the cover could not be loaded"), "{log}");
        for part in ["private-marker", "private-path", "192.0.2.7"] {
            assert!(!log.contains(part), "{log}");
        }
    }

    #[test]
    fn the_cache_keeps_the_last_eight() {
        let mut cache = CoverCache::default();
        for index in 0..9 {
            let url = format!("http://a/{index}.jpg");
            assert!(cache.wants(&url));
            cache.receive(&url, Ok(cover()));
        }
        assert!(cache.state("http://a/0.jpg").is_none());
        assert!(cache.state("http://a/1.jpg").is_some());
        assert!(cache.state("http://a/8.jpg").is_some());
    }
}

//! The covers the player card shows, kept per device: what was asked for, what arrived and
//! what failed.

use std::sync::Arc;

use tracing::warn;

use crate::appearance::Rgb;
use crate::cover_image::CoverImage;

/// How many covers are kept; the oldest goes first.
pub const COVER_CACHE_SIZE: usize = 8;

#[derive(Debug, Clone)]
pub enum CoverState {
    Loading,
    Ready(Arc<CoverImage>),
    Failed,
}

/// What is known about the colour of a cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverColour {
    /// The picture is on its way.
    Awaited,
    /// `None` where there is no picture, or none with a colour that stands out.
    Known(Option<Rgb>),
}

pub(super) fn is_web_address(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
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
        if !is_web_address(url) {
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

    pub fn colour(&self, url: &str) -> CoverColour {
        match self.state(url) {
            Some(CoverState::Ready(image)) => CoverColour::Known(image.accent),
            Some(CoverState::Failed) => CoverColour::Known(None),
            Some(CoverState::Loading) => CoverColour::Awaited,
            None if is_web_address(url) => CoverColour::Awaited,
            None => CoverColour::Known(None),
        }
    }

    fn drop_oldest(&mut self) {
        let excess = self.entries.len().saturating_sub(COVER_CACHE_SIZE);
        self.entries.drain(..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captured_log::logged;
    use crate::cover_image::CoverImage;

    fn cover() -> CoverImage {
        CoverImage {
            size: [1, 1],
            rgba: vec![0; 4],
            accent: None,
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
    fn a_cover_tells_its_colour_once_it_is_there() {
        const URL: &str = "http://a/1.jpg";
        let colour = Some(Rgb([1, 2, 3]));
        let mut cache = CoverCache::default();
        assert_eq!(cache.colour(URL), CoverColour::Awaited, "not asked for yet");
        assert_eq!(cache.colour("/x.jpg"), CoverColour::Known(None));
        assert!(cache.wants(URL));
        assert_eq!(cache.colour(URL), CoverColour::Awaited);
        let picture = CoverImage {
            accent: colour,
            ..cover()
        };
        cache.receive(URL, Ok(picture));
        assert_eq!(cache.colour(URL), CoverColour::Known(colour));
        cache.receive(URL, Err("gone".into()));
        assert_eq!(cache.colour(URL), CoverColour::Known(None));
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

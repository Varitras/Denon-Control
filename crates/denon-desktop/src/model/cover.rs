//! The covers the player card shows, kept per device: what was asked for, what arrived and
//! what failed.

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

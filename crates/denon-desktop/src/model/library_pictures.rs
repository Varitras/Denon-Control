//! The small pictures beside the library's entries, kept per device apart from the playing
//! cover: only what is on screen is loaded, a few at a time.

use std::sync::Arc;

use tracing::debug;

use super::cover::{CoverState, is_web_address};
use crate::cover_image::CoverImage;

/// More than any window shows at once; a page of a list holds 100 entries.
pub const PICTURES_KEPT: usize = 160;
/// A list opened anew would otherwise ask for every row in the same moment.
pub const PARALLEL_DOWNLOADS: usize = 4;

/// Oldest entry first.
#[derive(Debug, Clone, Default)]
pub struct LibraryPictures {
    entries: Vec<(String, CoverState)>,
    /// The addresses of the rows on screen, top to bottom.
    on_screen: Vec<String>,
}

impl LibraryPictures {
    pub fn show(&mut self, _addresses: Vec<String>) {}

    pub fn next_download(&mut self) -> Option<String> {
        None
    }

    pub fn receive(&mut self, _url: &str, _result: Result<CoverImage, String>) {}

    pub fn state(&self, _url: &str) -> Option<&CoverState> {
        None
    }

    pub fn forget_failures(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(number: usize) -> String {
        format!("http://pictures.test/{number}.png")
    }

    fn picture() -> Result<CoverImage, String> {
        Ok(CoverImage {
            size: [1, 1],
            rgba: vec![u8::MAX; 4],
            accent: None,
        })
    }

    fn downloads(pictures: &mut LibraryPictures) -> Vec<String> {
        std::iter::from_fn(|| pictures.next_download()).collect()
    }

    #[test]
    fn a_long_list_loads_a_few_pictures_at_a_time() {
        let mut pictures = LibraryPictures::default();
        pictures.show((0..20).map(address).collect());
        let first: Vec<String> = (0..PARALLEL_DOWNLOADS).map(address).collect();
        assert_eq!(downloads(&mut pictures), first);
        pictures.receive(&address(1), picture());
        assert_eq!(downloads(&mut pictures), [address(PARALLEL_DOWNLOADS)]);
        assert!(matches!(
            pictures.state(&address(1)),
            Some(CoverState::Ready(_))
        ));
    }

    #[test]
    fn rows_scrolled_away_are_not_loaded_any_more() {
        let mut pictures = LibraryPictures::default();
        pictures.show((0..20).map(address).collect());
        downloads(&mut pictures);
        pictures.show(vec![address(50)]);
        pictures.receive(&address(0), picture());
        assert_eq!(downloads(&mut pictures), [address(50)]);
    }

    /// The cover's cache forgets a failure once another address is asked for: two dead pictures
    /// in one list would be loaded in turns without end.
    #[test]
    fn two_dead_pictures_are_not_asked_for_in_turns() {
        let mut pictures = LibraryPictures::default();
        pictures.show(vec![address(0), address(1)]);
        for url in downloads(&mut pictures) {
            pictures.receive(&url, Err("gone".to_owned()));
        }
        assert_eq!(downloads(&mut pictures), Vec::<String>::new());
        pictures.forget_failures();
        assert_eq!(downloads(&mut pictures), [address(0), address(1)]);
    }

    #[test]
    fn old_pictures_go_first_and_none_on_screen() {
        let mut pictures = LibraryPictures::default();
        for number in 0..PICTURES_KEPT {
            pictures.show(vec![address(number)]);
            let url = pictures.next_download().expect("a download");
            pictures.receive(&url, picture());
        }
        pictures.show(vec![address(0), address(PICTURES_KEPT)]);
        assert_eq!(downloads(&mut pictures), [address(PICTURES_KEPT)]);
        assert!(pictures.state(&address(0)).is_some(), "on screen");
        assert!(pictures.state(&address(1)).is_none(), "the oldest other");
        assert!(pictures.state(&address(2)).is_some());
    }

    #[test]
    fn only_web_addresses_are_loaded() {
        let mut pictures = LibraryPictures::default();
        pictures.show(vec!["file:///c:/secret.png".to_owned(), address(1)]);
        assert_eq!(downloads(&mut pictures), [address(1)]);
    }
}

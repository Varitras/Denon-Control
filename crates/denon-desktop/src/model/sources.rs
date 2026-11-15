//! The Sources tab of the library dialog: HEOS music sources browsed and searched on demand.

#[cfg(test)]
mod tests {
    use denon_core::{
        BrowseContainer, BrowseEntry, BrowseEntryKind, BrowseLocation, BrowsePage, LibraryIds,
        QueueMode,
    };

    use super::*;
    use crate::model::action::Action;
    use crate::model::library::LibraryQuestion;

    fn tunein() -> BrowseLocation {
        BrowseLocation::source(3, "TuneIn")
    }

    fn entry(name: &str, kind: BrowseEntryKind, container: bool, playable: bool) -> BrowseEntry {
        BrowseEntry {
            name: name.to_owned(),
            kind,
            ids: LibraryIds {
                source_id: 3,
                container_id: Some(format!("{name}-id")),
                media_id: Some("s1".to_owned()),
                preset: None,
            },
            playable,
            container,
        }
    }

    fn station() -> BrowseEntry {
        entry("CNBC", BrowseEntryKind::Station, false, true)
    }

    #[test]
    fn a_container_click_opens_it() {
        let folder = entry("Trending", BrowseEntryKind::Container, true, false);
        assert_eq!(
            SourcesClick::of(&tunein(), &folder, true),
            SourcesClick::Open(tunein().opened(BrowseContainer {
                id: "Trending-id".to_owned(),
                name: "Trending".to_owned(),
            }))
        );
    }

    /// Albums and folders both open and play (USB stick, 2026-11-15): a click opens, the menu plays.
    #[test]
    fn a_playable_container_opens_on_click() {
        let album = entry("Album 1", BrowseEntryKind::Album, true, true);
        assert!(matches!(
            SourcesClick::of(&tunein(), &album, true),
            SourcesClick::Open(_)
        ));
    }

    #[test]
    fn an_entry_off_net_asks_before_playing() {
        assert_eq!(
            SourcesClick::of(&tunein(), &station(), false),
            SourcesClick::Ask(LibraryQuestion::SwitchAndPlayEntry {
                entry: station(),
                mode: QueueMode::PlayNow,
            })
        );
        assert_eq!(
            SourcesClick::of(&tunein(), &station(), true),
            SourcesClick::Play(Action::PlayBrowseEntry {
                entry: station(),
                mode: QueueMode::PlayNow,
                switch_to_net: false,
            })
        );
    }

    #[test]
    fn a_menu_choice_queues_with_its_mode() {
        let song = entry("Song 1", BrowseEntryKind::Track, false, true);
        assert_eq!(
            SourcesClick::queue(&song, QueueMode::AddToEnd, true),
            SourcesClick::Play(Action::PlayBrowseEntry {
                entry: song.clone(),
                mode: QueueMode::AddToEnd,
                switch_to_net: false,
            })
        );
    }

    fn level_page(names: &[&str], start: usize, total: usize) -> BrowsePage {
        BrowsePage {
            entries: names
                .iter()
                .map(|name| entry(name, BrowseEntryKind::Station, false, true))
                .collect(),
            start,
            total,
        }
    }

    #[test]
    fn load_more_appends_the_next_page() {
        let read = SourcesRead::Level {
            location: tunein(),
            start: 0,
        };
        let mut view = Some(SourcesView::reading(&read));
        apply_answer(
            &mut view,
            &read,
            Ok(SourcesAnswer::Page(level_page(&["A", "B"], 0, 3))),
        );
        let more = SourcesRead::Level {
            location: tunein(),
            start: 2,
        };
        apply_answer(
            &mut view,
            &more,
            Ok(SourcesAnswer::Page(level_page(&["C"], 2, 3))),
        );
        let Some(SourcesView::Level { entries, total, .. }) = &view else {
            panic!("a level: {view:?}");
        };
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!((names, *total), (vec!["A", "B", "C"], 3));
    }

    #[test]
    fn a_late_answer_for_a_level_left_is_dropped() {
        let left = SourcesRead::Level {
            location: tunein().opened(BrowseContainer {
                id: "deep".to_owned(),
                name: "Deep".to_owned(),
            }),
            start: 0,
        };
        let shown = SourcesRead::Level {
            location: tunein(),
            start: 0,
        };
        let mut view = Some(SourcesView::reading(&shown));
        apply_answer(
            &mut view,
            &left,
            Ok(SourcesAnswer::Page(level_page(&["Late"], 0, 1))),
        );
        assert!(matches!(
            &view,
            Some(SourcesView::Level { state: ReadState::Reading, entries, .. }) if entries.is_empty()
        ));
    }

    #[test]
    fn a_refusing_service_shows_as_refused() {
        let read = SourcesRead::Level {
            location: BrowseLocation::source(13, "Amazon"),
            start: 0,
        };
        let mut view = Some(SourcesView::reading(&read));
        let refused = denon_core::Error::HeosServiceUnavailable("System error".to_owned());
        apply_answer(&mut view, &read, Err(refused));
        assert!(matches!(
            &view,
            Some(SourcesView::Level {
                state: ReadState::Failed(SourcesFailure::ServiceRefused),
                ..
            })
        ));
    }
}

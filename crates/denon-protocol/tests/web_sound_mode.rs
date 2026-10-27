use denon_protocol::{
    KnownSoundModeCategory, parse_web_sound_mode_list, web_category_number,
    web_sound_mode_category_query, web_sound_mode_entry_query,
};

/// `control` type 9 with a PCM 5.1 signal, Movie active (measured 2026-10-23).
const MOVIE_PAGE: &str = include_str!("fixtures/http/ajax_control_9_x3800h.xml");
/// The Pure category after `<Genre>4</Genre>` (probe 2026-10-27).
const PURE_PAGE: &str = include_str!("fixtures/http/ajax_control_9_pure_x3800h.xml");

#[test]
fn parses_the_movie_list() {
    let list = parse_web_sound_mode_list(MOVIE_PAGE).expect("page");
    assert_eq!(list.category, KnownSoundModeCategory::Movie);
    assert_eq!(list.entries.len(), 8);
    let active: Vec<&str> = list
        .entries
        .iter()
        .filter(|entry| entry.active)
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(active, ["Multi Ch In"]);
    assert_eq!(list.entries[1].index, 2);
    assert_eq!(list.entries[2].name, "Multi In + DSurr");
}

#[test]
fn parses_the_pure_list_with_auto() {
    let list = parse_web_sound_mode_list(PURE_PAGE).expect("page");
    assert_eq!(list.category, KnownSoundModeCategory::Pure);
    let names: Vec<&str> = list
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["Direct", "Pure Direct", "Auto"]);
}

/// the receiver's Web Control script sends `type=4&data=` + encodeURIComponent of the element.
#[test]
fn queries_encode_like_the_app() {
    assert_eq!(
        web_sound_mode_entry_query(2),
        "type=4&data=%3CSoundMode%3E2%3C%2FSoundMode%3E"
    );
    assert_eq!(
        web_sound_mode_category_query(KnownSoundModeCategory::Movie),
        "type=4&data=%3CGenre%3E1%3C%2FGenre%3E"
    );
}

/// Measured 2026-10-27: `SSSMG MOV/MUS/GAM/PUR` after `<Genre>1`-`4`.
#[test]
fn category_numbers_follow_the_measured_genres() {
    let numbers = [
        KnownSoundModeCategory::Movie,
        KnownSoundModeCategory::Music,
        KnownSoundModeCategory::Game,
        KnownSoundModeCategory::Pure,
    ]
    .map(web_category_number);
    assert_eq!(numbers, [1, 2, 3, 4]);
}

#[test]
fn page_without_genre_is_malformed() {
    let without_genre = "<SoundModeSettings><SoundMode><List/></SoundMode></SoundModeSettings>";
    assert!(parse_web_sound_mode_list(without_genre).is_err());
    let unknown_genre =
        "<SoundModeSettings><Genre>5</Genre><SoundMode><List/></SoundMode></SoundModeSettings>";
    assert!(parse_web_sound_mode_list(unknown_genre).is_err());
}

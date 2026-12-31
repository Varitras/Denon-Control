//! What HEOS puts into the name of a station.

/// A station's name and what HEOS adds to it in brackets, such as "Radio One (Jazz)". Only for
/// stations: a track's brackets belong to its title.
pub fn station_name_and_genre(name: &str) -> (&str, Option<&str>) {
    let parts = name
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        // Brackets within the brackets: no telling where the genre starts.
        .filter(|(station, genre)| {
            !station.trim().is_empty() && !genre.trim().is_empty() && !genre.contains(')')
        });
    match parts {
        Some((station, genre)) => (station, Some(genre)),
        None => (name, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stations_genre_is_what_its_last_brackets_hold() {
        for (name, parts) in [
            ("Radio One (Jazz)", ("Radio One", Some("Jazz"))),
            ("One (HD) (Jazz)", ("One (HD)", Some("Jazz"))),
            ("Radio One", ("Radio One", None)),
            ("(Jazz)", ("(Jazz)", None)),
            ("One ( )", ("One ( )", None)),
            ("One (A (B))", ("One (A (B))", None)),
        ] {
            assert_eq!(station_name_and_genre(name), parts, "{name}");
        }
    }
}

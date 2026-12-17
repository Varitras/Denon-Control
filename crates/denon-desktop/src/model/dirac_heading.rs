//! The receiver's titles of Dirac filters, taken apart for the headings of the overview's tables.

/// What every title of a Dirac column starts with, in any menu language.
const TITLE_START: &str = "Dirac Live : ";
const SLOT_START: &str = " (Slot";
const SLOT_END: &str = ") - ";
/// The receiver's full name of a filter type and the short one Dirac uses for it.
const SHORT_FILTER_TYPES: [(&str, &str); 1] = [("Active Room Treatment", "ART")];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColumnHeading<'title> {
    /// As the receiver prints it.
    Printed(&'title str),
    DiracOff,
    DiracSlot {
        number: &'title str,
        name: &'title str,
        filter_type: &'title str,
    },
}

fn slot_heading(title: &str) -> Option<ColumnHeading<'_>> {
    let (name, rest) = title.strip_prefix(TITLE_START)?.rsplit_once(SLOT_START)?;
    let (number, filter_type) = rest.split_once(SLOT_END)?;
    number.parse::<u8>().ok()?;
    let short = SHORT_FILTER_TYPES
        .iter()
        .find(|(full, _)| *full == filter_type);
    Some(ColumnHeading::DiracSlot {
        number,
        name,
        filter_type: short.map_or(filter_type, |(_, short)| short),
    })
}

/// The headings of one table. The word for "off" depends on the menu language, so that column is
/// known by the slots beside it.
pub fn column_headings(titles: &[String]) -> Vec<ColumnHeading<'_>> {
    let has_slots = titles.iter().any(|title| slot_heading(title).is_some());
    titles
        .iter()
        .map(|title| match slot_heading(title) {
            Some(slot) => slot,
            None if has_slots && title.starts_with(TITLE_START) => ColumnHeading::DiracOff,
            None => ColumnHeading::Printed(title),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headings_of(titles: &[&str], check: impl Fn(Vec<ColumnHeading<'_>>)) {
        let titles: Vec<String> = titles.iter().map(|title| (*title).to_owned()).collect();
        check(column_headings(&titles));
    }

    #[test]
    fn a_slot_keeps_brackets_in_its_name_and_an_unknown_filter_type() {
        let titles = [
            "Dirac Live : Off",
            "Dirac Live : Night (Slot2) (Slot3) - Some Filter",
        ];
        headings_of(&titles, |headings| {
            let slot = ColumnHeading::DiracSlot {
                number: "3",
                name: "Night (Slot2)",
                filter_type: "Some Filter",
            };
            assert_eq!(headings, [ColumnHeading::DiracOff, slot]);
        });
    }

    #[test]
    fn other_titles_stay_as_printed() {
        for title in [
            "Dirac Live : Off",
            "Preset 1",
            "Dirac Live : Night (Slotx) - Some Filter",
            "Night (Slot1) - Some Filter",
            "",
        ] {
            headings_of(&[title], |headings| {
                assert_eq!(headings, [ColumnHeading::Printed(title)]);
            });
        }
    }
}

//! The warning before `read setup` asks the older Web Control for a page it may not offer. That
//! Web Control (HTTPS, such as the AVR-X3600H) answered page types it does not know with errors,
//! and `advanced` 15 stopped its web interface for more than ten minutes (2026-12-17). An area's
//! menu page lists what it offers, but by names only its web script maps to page types; this
//! program does not do that mapping, so it asks about every page not known to be answered.

use std::io::{BufRead, Write};
use std::ops::RangeInclusive;

use crate::CliError;

/// Where a question gets its answer; `None` when no terminal can answer.
pub type Answers = Option<Box<dyn BufRead + Send>>;

/// The areas whose page `type=1` is their own menu, read on the X3600H.
const MENU_AREAS: [&str; 6] = ["inputs", "audio", "video", "speakers", "network", "general"];
const MENU_PAGE: u16 = 1;
/// `globals` has no menu; these of its pages the X3600H answered.
const GLOBALS_AREA: &str = "globals";
const ANSWERED_GLOBALS_PAGES: RangeInclusive<u16> = 2..=7;
const YES_ANSWERS: [&str; 2] = ["y", "yes"];

/// Whether reading page `area` / `kind` has to be confirmed first: on the older Web Control
/// (`overview_offered` false), unless it is a page known to be answered there.
pub fn needs_confirmation(overview_offered: bool, area: &str, kind: u16) -> bool {
    if overview_offered {
        return false;
    }
    let is_menu = kind == MENU_PAGE && MENU_AREAS.contains(&area);
    let is_answered_global = area == GLOBALS_AREA && ANSWERED_GLOBALS_PAGES.contains(&kind);
    !(is_menu || is_answered_global)
}

/// Warns and asks whether to read page `area` / `kind`; reading goes on only after a yes.
/// Without a terminal nothing is asked and the page stays unread.
pub async fn confirm(
    area: &str,
    kind: u16,
    answers: &mut Answers,
    stderr: &mut impl Write,
) -> Result<(), CliError> {
    let Some(reader) = answers.take() else {
        return Err(CliError::Refused(format!(
            "page {area} {kind} was not read: this receiver's older Web Control may not offer it, \
             and a page type it does not offer can stop its web interface for many minutes; \
             add --anyway to read it"
        )));
    };
    writeln!(
        stderr,
        "warning: this receiver's older Web Control may not offer page {area} {kind}; a page \
         type it does not offer can stop its web interface for many minutes."
    )?;
    write!(stderr, "Read it anyway? [y/N] ")?;
    stderr.flush()?;
    // The terminal may take long to answer, and the receiver's connection runs meanwhile.
    let (reader, answer) = tokio::task::spawn_blocking(move || {
        let mut reader = reader;
        let mut line = String::new();
        let answer = reader.read_line(&mut line).map(|_| line);
        (reader, answer)
    })
    .await
    .map_err(unreadable_answer)?;
    *answers = Some(reader);
    let answer = answer.map_err(unreadable_answer)?;
    let is_yes = YES_ANSWERS.contains(&answer.trim().to_lowercase().as_str());
    if !is_yes {
        return Err(CliError::Refused(format!(
            "page {area} {kind} was not read"
        )));
    }
    Ok(())
}

fn unreadable_answer(error: impl std::fmt::Display) -> CliError {
    CliError::Refused(format!("cannot read the answer: {error}"))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    const NEWER: bool = true;
    const OLDER: bool = false;

    fn answers(text: &str) -> Answers {
        Some(Box::new(Cursor::new(text.to_owned())))
    }

    #[test]
    fn the_newer_web_control_reads_every_page_without_asking() {
        assert!(!needs_confirmation(NEWER, "audio", 15));
        assert!(!needs_confirmation(NEWER, "advanced", 15));
    }

    #[test]
    fn the_older_web_control_reads_the_menus_and_measured_global_pages_without_asking() {
        assert!(!needs_confirmation(OLDER, "audio", 1));
        assert!(!needs_confirmation(OLDER, "speakers", 1));
        assert!(!needs_confirmation(OLDER, "globals", 4));
    }

    /// `advanced` 15 stopped the X3600H's web interface for more than ten minutes.
    #[test]
    fn the_older_web_control_asks_before_a_page_its_menu_may_not_offer() {
        assert!(needs_confirmation(OLDER, "advanced", 15));
        assert!(needs_confirmation(OLDER, "audio", 15));
        assert!(needs_confirmation(OLDER, "globals", 8));
        assert!(needs_confirmation(OLDER, "info", 1));
    }

    #[tokio::test]
    async fn a_yes_reads_the_page_after_the_warning() {
        let mut stderr = Vec::new();
        let mut yes = answers("y\n");
        assert!(confirm("audio", 15, &mut yes, &mut stderr).await.is_ok());
        let shown = String::from_utf8(stderr).unwrap();
        assert!(shown.contains("many minutes"), "{shown}");
        assert!(shown.contains("Read it anyway? [y/N]"), "{shown}");
        assert!(yes.is_some(), "the answers stay for a later question");
    }

    #[tokio::test]
    async fn anything_but_yes_leaves_the_page_unread() {
        for text in ["n\n", "\n", "", "maybe\n"] {
            let result = confirm("audio", 15, &mut answers(text), &mut Vec::new()).await;
            assert!(
                matches!(result, Err(CliError::Refused(_))),
                "{text:?}: {result:?}"
            );
        }
        let yes = confirm("audio", 15, &mut answers("YES\n"), &mut Vec::new()).await;
        assert!(yes.is_ok(), "{yes:?}");
    }

    #[tokio::test]
    async fn without_a_terminal_the_page_needs_anyway() {
        let result = confirm("audio", 15, &mut None, &mut Vec::new()).await;
        let Err(CliError::Refused(message)) = result else {
            panic!("expected a refusal: {result:?}");
        };
        assert!(message.contains("--anyway"), "{message}");
    }
}

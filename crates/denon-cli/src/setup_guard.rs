//! The warning before `read setup` asks the older Web Control for a page it may not offer.

use std::io::{BufRead, Write};

use crate::CliError;

/// Where a question gets its answer; `None` when no terminal can answer.
pub type Answers = Option<Box<dyn BufRead + Send>>;

/// Whether reading page `area` / `kind` has to be confirmed first.
pub fn needs_confirmation(_overview_offered: bool, _area: &str, _kind: u16) -> bool {
    false
}

/// Warns and asks whether to read page `area` / `kind`; reading goes on only after a yes.
pub async fn confirm(
    _area: &str,
    _kind: u16,
    _answers: &mut Answers,
    _stderr: &mut impl Write,
) -> Result<(), CliError> {
    Ok(())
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

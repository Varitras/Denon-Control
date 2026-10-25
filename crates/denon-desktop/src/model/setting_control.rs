//! The controls a detail row offers for a value the receiver takes a set for; the UI draws them.

use crate::model::action::Action;
use crate::text::Text;

/// On before Off, as the receiver's own menus list them.
pub const SWITCH_STATES: [bool; 2] = [true, false];

/// One selectable value. The current one is drawn as selected; its action is never sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice<T = Text> {
    pub text: T,
    pub action: Action,
    pub current: bool,
}

/// The neighbouring values of a stepped number; `None` at the ends of its range.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub down: Option<Action>,
    pub up: Option<Action>,
}

/// One choice per candidate, in candidate order, the one equal to `current` marked.
pub fn choices<V: Copy + PartialEq, T>(
    candidates: impl IntoIterator<Item = V>,
    current: V,
    text: impl Fn(V) -> T,
    action: impl Fn(V) -> Action,
) -> Vec<Choice<T>> {
    candidates
        .into_iter()
        .map(|candidate| Choice {
            text: text(candidate),
            action: action(candidate),
            current: candidate == current,
        })
        .collect()
}

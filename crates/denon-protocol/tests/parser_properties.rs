use denon_protocol::{ReceiverState, parse_line};
use proptest::prelude::*;

proptest! {
    #[test]
    fn parse_line_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let mut state = ReceiverState::default();
        state.apply(parse_line(&bytes));
    }
}

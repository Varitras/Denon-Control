use denon_protocol::{ReceiverState, parse_line};
use proptest::prelude::*;

proptest! {
    #[test]
    fn parse_line_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let mut state = ReceiverState::default();
        state.apply(parse_line(&bytes));
    }

    #[test]
    fn known_prefixes_with_arbitrary_values_never_panic(
        prefix in prop::sample::select(vec![
            "MV", "MVMAX ", "Z2", "SI", "MS", "MSQUICK", "SLP", "Z2SLP", "PSSWL", "CV", "OPDLSSL",
            "SSFUN", "SSSOD", "SSINFFRM", "SSINFSIGRES ", "VIALL", "PSBAS ", "PSLFE ", "PSREFLEV ",
        ]),
        value in r"\PC{0,20}",
    ) {
        let mut state = ReceiverState::default();
        state.apply(parse_line(format!("{prefix}{value}").as_bytes()));
    }
}

//! What the idle check asks of a state, field by field.

mod game {
    pub trait IdleState {
        fn is_idle(&self) -> bool;
    }

    impl<T> IdleState for Vec<T> {
        fn is_idle(&self) -> bool {
            self.is_empty()
        }
    }

    impl IdleState for bool {
        fn is_idle(&self) -> bool {
            !*self
        }
    }
}

#[derive(Default, dotaoss_derive::IdleState)]
struct Waves(Vec<u8>);

#[derive(Default, dotaoss_derive::IdleState)]
struct State {
    waves: Waves,
    channelling: bool,
    #[idle_state(skip = "a count of the whole match")]
    towers: u16,
}

#[test]
fn a_state_is_idle_only_while_every_field_is() {
    assert!(State::default().is_idle());
    let waves = State {
        waves: Waves(vec![1]),
        ..State::default()
    };
    assert!(!waves.is_idle());
    let channelling = State {
        channelling: true,
        ..State::default()
    };
    assert!(!channelling.is_idle());
}

#[test]
fn a_skipped_field_keeps_no_state_awake() {
    let state = State {
        towers: 3,
        ..State::default()
    };
    assert_eq!(state.towers, 3);
    assert!(state.is_idle());
}

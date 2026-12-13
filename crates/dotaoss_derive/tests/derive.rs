//! What the derives eat, byte for byte, against a fingerprint that records its bytes, and against the hand-written
//! encoding they replace.

mod engine {
    /// Records every byte instead of hashing, so a test can read the stream itself.
    #[derive(Default)]
    pub struct Fnv {
        pub bytes: Vec<u8>,
    }

    impl Fnv {
        pub fn u8(&mut self, value: u8) {
            self.bytes.push(value);
        }
    }

    pub trait StateHash {
        fn state_hash(&self, fnv: &mut Fnv);
    }

    pub trait Specimen: Sized {
        fn low() -> Self;
        fn high() -> Self;
    }

    impl StateHash for u8 {
        fn state_hash(&self, fnv: &mut Fnv) {
            fnv.u8(*self);
        }
    }

    impl StateHash for u16 {
        fn state_hash(&self, fnv: &mut Fnv) {
            for byte in self.to_le_bytes() {
                fnv.u8(byte);
            }
        }
    }

    impl StateHash for bool {
        fn state_hash(&self, fnv: &mut Fnv) {
            fnv.u8(u8::from(*self));
        }
    }

    impl<T: StateHash> StateHash for Option<T> {
        fn state_hash(&self, fnv: &mut Fnv) {
            fnv.u8(u8::from(self.is_some()));
            if let Some(held) = self {
                held.state_hash(fnv);
            }
        }
    }

    impl Specimen for u8 {
        fn low() -> Self {
            1
        }
        fn high() -> Self {
            2
        }
    }

    impl Specimen for u16 {
        fn low() -> Self {
            1
        }
        fn high() -> Self {
            2
        }
    }

    impl Specimen for bool {
        fn low() -> Self {
            false
        }
        fn high() -> Self {
            true
        }
    }

    impl<T: Specimen> Specimen for Option<T> {
        fn low() -> Self {
            None
        }
        fn high() -> Self {
            Some(T::high())
        }
    }
}

use dotaoss_derive::{Specimen, StateHash};
use engine::{Fnv, Specimen as _, StateHash as _};

fn bytes(value: &impl engine::StateHash) -> Vec<u8> {
    let mut fnv = Fnv::default();
    value.state_hash(&mut fnv);
    fnv.bytes
}

#[derive(Clone, Copy, Debug, PartialEq, Default, StateHash, Specimen)]
struct Plain {
    first: u8,
    second: u16,
    third: bool,
}

#[test]
fn a_struct_eats_its_fields_in_declaration_order() {
    let value = Plain {
        first: 7,
        second: 0x0102,
        third: true,
    };
    assert_eq!(bytes(&value), [7, 0x02, 0x01, 1]);
}

#[derive(Clone, Copy, Debug, PartialEq, StateHash, Specimen)]
struct Pair(u8, u16);

#[test]
fn a_tuple_struct_eats_its_fields_in_order() {
    assert_eq!(bytes(&Pair(9, 0x0304)), [9, 0x04, 0x03]);
}

#[derive(Clone, Copy, Debug, PartialEq, StateHash, Specimen)]
struct Extended {
    #[state_hash(ext = 0xB4, default = true)]
    active: bool,
    #[state_hash(ext = 0xB4, default = 0)]
    wait: u8,
    #[state_hash(ext = 0x5F)]
    tether: Option<u8>,
    mana: u8,
}

#[test]
fn extension_groups_at_their_defaults_add_no_bytes() {
    let value = Extended {
        active: true,
        wait: 0,
        tether: None,
        mana: 3,
    };
    assert_eq!(bytes(&value), [3]);
}

#[test]
fn an_extension_group_eats_its_tag_and_every_field_when_one_differs() {
    let value = Extended {
        active: true,
        wait: 5,
        tether: None,
        mana: 3,
    };
    assert_eq!(bytes(&value), [3, 0xB4, 1, 5]);
}

#[test]
fn extension_groups_follow_the_plain_fields_in_declaration_order() {
    let value = Extended {
        active: false,
        wait: 0,
        tether: Some(8),
        mana: 3,
    };
    assert_eq!(bytes(&value), [3, 0xB4, 0, 0, 0x5F, 1, 8]);
}

/// The encoding `state_hash!` wrote before the derive: plain fields as listed, then each `TAG => { field: default }`
/// group when it differs.
fn legacy_extended(value: &Extended, fnv: &mut Fnv) {
    let Extended {
        active,
        wait,
        tether,
        mana,
    } = value;
    mana.state_hash(fnv);
    if (*active, *wait) != (true, 0) {
        fnv.u8(0xB4);
        active.state_hash(fnv);
        wait.state_hash(fnv);
    }
    if (*tether,) != (None,) {
        fnv.u8(0x5F);
        tether.state_hash(fnv);
    }
}

#[test]
fn extension_fields_eat_the_bytes_state_hash_macro_ate() {
    for active in [false, true] {
        for wait in [0, 4] {
            for tether in [None, Some(0), Some(6)] {
                let value = Extended {
                    active,
                    wait,
                    tether,
                    mana: 2,
                };
                let mut legacy = Fnv::default();
                legacy_extended(&value, &mut legacy);
                assert_eq!(bytes(&value), legacy.bytes, "{value:?}");
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default, StateHash, Specimen)]
struct Cached {
    level: u8,
    #[state_hash(skip = "rebuilt from the level each tick")]
    cache: Vec<u8>,
}

#[test]
fn a_skipped_field_adds_no_bytes() {
    let value = Cached {
        level: 4,
        cache: vec![1, 2, 3],
    };
    assert_eq!(bytes(&value), [4]);
}

#[test]
fn a_skipped_field_holds_its_default_in_both_specimens() {
    assert_eq!(
        Cached::low(),
        Cached {
            level: 1,
            cache: Vec::new()
        }
    );
    assert_eq!(
        Cached::high(),
        Cached {
            level: 2,
            cache: Vec::new()
        }
    );
}

#[derive(Clone, Copy, Debug, PartialEq, StateHash, Specimen)]
#[specimen(low = Idle, high = Swing)]
enum Phase {
    #[state_hash(tag = 1)]
    Idle,
    #[state_hash(tag = 2)]
    Swing {
        left: u16,
        #[state_hash(ext = 0xB7)]
        slow: u8,
    },
    #[state_hash(tag = 0x37)]
    Recover(u8),
}

#[test]
fn a_variant_eats_its_tag_then_its_fields() {
    assert_eq!(bytes(&Phase::Idle), [1]);
    assert_eq!(bytes(&Phase::Recover(5)), [0x37, 5]);
    assert_eq!(
        bytes(&Phase::Swing {
            left: 0x0201,
            slow: 0
        }),
        [2, 0x01, 0x02]
    );
}

#[test]
fn a_variant_extension_field_eats_its_tag_when_it_differs() {
    assert_eq!(
        bytes(&Phase::Swing {
            left: 0x0201,
            slow: 9
        }),
        [2, 0x01, 0x02, 0xB7, 9]
    );
}

#[test]
fn an_enum_specimen_is_the_named_variant_with_its_fields_at_that_side() {
    assert_eq!(Phase::low(), Phase::Idle);
    assert_eq!(Phase::high(), Phase::Swing { left: 2, slow: 2 });
}

#[derive(Clone, Copy, Debug, PartialEq, StateHash, Specimen)]
#[state_hash(as_u8)]
enum Errand {
    None,
    ToOwner = 4,
    Home,
}

#[test]
fn an_as_u8_enum_eats_its_discriminant() {
    assert_eq!(bytes(&Errand::None), [0]);
    assert_eq!(bytes(&Errand::ToOwner), [4]);
    assert_eq!(bytes(&Errand::Home), [5]);
}

#[test]
fn an_enum_specimen_defaults_to_its_first_and_last_variant() {
    assert_eq!(Errand::low(), Errand::None);
    assert_eq!(Errand::high(), Errand::Home);
}

#[test]
fn a_struct_specimen_sets_every_field_to_that_side() {
    assert_eq!(
        Plain::low(),
        Plain {
            first: 1,
            second: 1,
            third: false
        }
    );
    assert_eq!(
        Plain::high(),
        Plain {
            first: 2,
            second: 2,
            third: true
        }
    );
    assert_eq!(
        Extended::high(),
        Extended {
            active: true,
            wait: 2,
            tether: Some(2),
            mana: 2
        }
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Default, StateHash, Specimen)]
#[state_hash(ext = 0xA2)]
struct Whole {
    gales: u8,
    #[state_hash(default = true)]
    armed: bool,
}

#[test]
fn a_whole_struct_group_at_its_defaults_adds_no_bytes() {
    assert_eq!(
        bytes(&Whole {
            gales: 0,
            armed: true
        }),
        Vec::<u8>::new()
    );
}

#[test]
fn a_whole_struct_group_eats_its_tag_and_every_field_when_one_differs() {
    assert_eq!(
        bytes(&Whole {
            gales: 0,
            armed: false
        }),
        [0xA2, 0, 0]
    );
    assert_eq!(
        bytes(&Whole {
            gales: 3,
            armed: true
        }),
        [0xA2, 3, 1]
    );
}

#[derive(Clone, Copy, Debug, PartialEq, StateHash, Specimen)]
struct Raw {
    r#type: u8,
    #[state_hash(ext = 0x51)]
    r#match: bool,
}

#[test]
fn raw_identifier_fields_eat_their_bytes() {
    assert_eq!(
        bytes(&Raw {
            r#type: 4,
            r#match: false
        }),
        [4]
    );
    assert_eq!(
        bytes(&Raw {
            r#type: 4,
            r#match: true
        }),
        [4, 0x51, 1]
    );
    assert_eq!(
        Raw::high(),
        Raw {
            r#type: 2,
            r#match: true
        }
    );
}

#[derive(Clone, Copy, Debug, PartialEq, StateHash, Specimen)]
enum Keyword {
    #[state_hash(tag = 3)]
    Of { r#type: u8 },
    #[state_hash(tag = 4)]
    Plain,
}

#[test]
fn a_raw_identifier_variant_field_eats_its_bytes() {
    assert_eq!(bytes(&Keyword::Of { r#type: 9 }), [3, 9]);
}

/// Not `Copy`: eaten through a match, not a copy of the value.
#[derive(Debug, PartialEq, StateHash, Specimen)]
#[state_hash(as_u8)]
enum Owned {
    First = 7,
    Last = 255,
}

#[test]
fn an_as_u8_enum_need_not_be_copy() {
    assert_eq!(bytes(&Owned::First), [7]);
    assert_eq!(bytes(&Owned::Last), [255]);
}

#[derive(StateHash)]
#[state_hash(as_u8)]
#[allow(dead_code, reason = "no value of an empty enum exists to eat")]
enum NothingAsU8 {}

#[derive(StateHash)]
#[allow(dead_code, reason = "no value of an empty enum exists to eat")]
enum NothingTagged {}

fn is_state_hash<T: engine::StateHash>() {}

#[test]
fn empty_enums_derive() {
    is_state_hash::<NothingAsU8>();
    is_state_hash::<NothingTagged>();
}

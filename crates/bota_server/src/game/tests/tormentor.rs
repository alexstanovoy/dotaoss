//! Internal `StateHash` invariant for `TormentorState`.

use bota_core::{TORMENTOR_DAY_CHASM, TORMENTOR_NIGHT_CHASM};
use bota_proto::{Fixed, Vec2};

use crate::engine::{Fnv, StateHash};
use crate::game::{AlleviationZone, TormentorState};

#[test]
fn state_hash_uses_0xb0_zero_default_and_covers_all_fields() {
    let hash_of = |s: &TormentorState| {
        let mut fnv = Fnv::new();
        s.state_hash(&mut fnv);
        fnv.done()
    };
    let empty_fnv = Fnv::new().done();
    assert_eq!(hash_of(&TormentorState::default()), empty_fnv);

    let active = TormentorState {
        spawned: true,
        unit: None,
        home: TORMENTOR_DAY_CHASM,
        pending_relocation: Some((TORMENTOR_NIGHT_CHASM, 27_102)),
        falls: 1,
        respawn_at: 36_000,
        last_cap: Fixed::from_int(4750),
        shield_frac: Fixed::from_ratio(1, 2),
        shining_left: 300,
        shining_pulse_in: 6,
        alleviations: [
            AlleviationZone {
                at: TORMENTOR_NIGHT_CHASM,
                ticks_left: 450,
            },
            AlleviationZone::default(),
        ],
    };
    let h0 = hash_of(&active);
    assert_ne!(h0, empty_fnv);
    let check = |mutate: fn(&mut TormentorState)| {
        let mut s = active;
        mutate(&mut s);
        assert_ne!(hash_of(&s), h0);
    };
    check(|s| s.spawned = false);
    check(|s| s.home = TORMENTOR_NIGHT_CHASM);
    check(|s| s.pending_relocation = None);
    check(|s| s.pending_relocation = Some((Vec2::ZERO, 27_102)));
    check(|s| s.pending_relocation = Some((TORMENTOR_NIGHT_CHASM, 27_103)));
    check(|s| s.falls = 2);
    check(|s| s.respawn_at = 36_001);
    check(|s| s.last_cap = Fixed::ZERO);
    check(|s| s.shield_frac = Fixed::ZERO);
    check(|s| s.shining_left = 299);
    check(|s| s.shining_pulse_in = 5);
    check(|s| s.alleviations[0].at = TORMENTOR_DAY_CHASM);
    check(|s| s.alleviations[0].ticks_left = 449);
}

//! What the client is told about Gyrocopter: his effect rows. `observe()` does not see them, so
//! every value below was read off live Dota 7029 (`GetStackCount`, `GetDuration`).

use dotaoss_scenarios::helpers::prelude::*;

fn gyrocopter_near_pudge() -> (TestServer, [SeatHandle; 2]) {
    arena_of([
        Seat::rad(Hero::GYROCOPTER)
            .level(20)
            .learn(Ab::ROCKET_BARRAGE, 4)
            .learn(Ab::FLAK_CANNON, 4)
            .held()
            .no_auto_attack(),
        dire(Hero::PUDGE, 300).level(20).held().no_auto_attack(),
    ])
}

#[test]
#[ignore = "pv3 RED: Flak Cannon does not tell how many attacks it has left: live stack count 7, \
            Rust None"]
fn flak_cannon_counts_its_seven_attacks() {
    let (mut s, [gyro, _]) = gyrocopter_near_pudge();
    s.hero(gyro).cast(Ab::FLAK_CANNON).until_cast();
    s.advance(100.ms());
    // Control: the row itself is there, with its 12 seconds.
    assert_eq!(s.view(gyro).effect_duration(Ef::FLAK_CANNON), Some(12.s()));
    assert_eq!(s.view(gyro).effect_stacks(Ef::FLAK_CANNON), Some(7));
}

#[test]
#[ignore = "pv3 RED: Afterburner is told as one timed effect: live a stack count (3 after 0.3 s of \
            Rocket Barrage) and no duration, Rust no count and 6.9 s left"]
fn afterburner_row_counts_its_stacks_and_does_not_run_out() {
    let (mut s, [gyro, _]) = gyrocopter_near_pudge();
    s.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.wait_effect(gyro, Ef::AFTERBURNER);
    let row = s.view(gyro).effect(Ef::AFTERBURNER).expect("on");
    assert!(row.stacks.is_some(), "live counts its stacks");
    assert_eq!(row.ticks_left, None);
}

#[test]
#[ignore = "pv3 RED: Rocket Barrage buff duration adds +1 tick; live 7029 dur=3.00s, dotaoss Some(3.033333333s)"]
fn rocket_barrage_duration_is_exact_three_seconds() {
    // Live Dota 7029: `modifier_gyrocopter_rocket_barrage` has `GetDuration() == 3.00` (90 ticks).
    // dotaoss adds +1 tick (91 ticks = 3.033s) to keep the 30th rocket alive past dt=90.
    let (mut s, [gyro, _]) = gyrocopter_near_pudge();
    s.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
    // Control: modifier row exists immediately on cast.
    assert!(s.view(gyro).has_effect(Ef::ROCKET_BARRAGE));
    assert_eq!(
        s.view(gyro).effect_duration(Ef::ROCKET_BARRAGE),
        Some(3.s())
    );
}

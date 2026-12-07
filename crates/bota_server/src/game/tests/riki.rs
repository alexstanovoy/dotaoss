//! Internal unit check for Riki's static cloak fade rank guard.
//! Behavioral hero tests live in `crates/bota_e2e/tests/heroes_o_s/riki.rs`.

#[test]
fn cloak_fade_accepts_an_untrained_rank() {
    assert_eq!(
        crate::game::World::cloak_fade(0),
        crate::game::World::cloak_fade(1)
    );
}

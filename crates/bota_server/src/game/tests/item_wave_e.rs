//! Internal Static Charge RNG draw-cache invariant for Item Wave E.
//! Behavioral Item Wave E tests live in `crates/bota_e2e/tests/items_shop/item_wave_e.rs`.

use bota_proto::HeroId;

use crate::game::World;

use super::support::HeroTestFixture;

/// Static Charge once keyed its roll by `tick % 251`, so a holder hit 251 ticks apart drew
/// the same number, and every blow of one tick drew the same number too.
#[test]
fn static_charge_rolls_never_repeat_across_ticks_251_apart_or_within_a_tick() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 500);
    let hero = fx.hero;
    let base = fx.world.tick;
    let window = |world: &mut World, start: u32| -> Vec<u32> {
        (0..64)
            .map(|offset| {
                world.tick = start + offset;
                world.roll_static_charge(hero)
            })
            .collect()
    };
    let first = window(&mut fx.world, base);
    let later = window(&mut fx.world, base + 251);
    assert_ne!(
        first, later,
        "rolls 251 ticks apart must come from different draws"
    );

    fx.world.tick = base + 1000;
    let same_tick: Vec<u32> = (0..8).map(|_| fx.world.roll_static_charge(hero)).collect();
    assert!(
        same_tick.iter().any(|&roll| roll != same_tick[0]),
        "blows of one tick take successive draws, got {same_tick:?}"
    );
    fx.world.tick = base + 1001;
    fx.world.roll_static_charge(hero);
    assert_eq!(
        fx.world.item_wave_e.static_charge_draws.len(),
        1,
        "only the latest tick's draw counts are kept"
    );
    fx.world.tick = base + 1000;
    assert_eq!(
        fx.world.roll_static_charge(hero),
        same_tick[0],
        "a tick's first roll is a pure function of holder and tick"
    );
}

//! Internal engine unit tests for Clinkz (`KEPT_INTERNAL`: white-box DoS capacity bounds
//! `MAX_BARRAGE_WAVES` and `MAX_BURNING_ARMIES`). Behavioral tests live in
//! `crates/bota_e2e/tests/heroes_a_d/clinkz.rs`.

use bota_proto::{HeroId, Target};

use super::support::{HeroTestFixture, grant_scepter, grant_shard};

#[test]
fn burning_barrage_drops_new_waves_at_capacity() {
    use crate::game::MAX_BARRAGE_WAVES;

    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 400);
    f.world.wtf = true;
    grant_shard(&mut f.world, f.hero);
    let target = Target::Pos(f.pos(f.foe));
    for _ in 0..=MAX_BARRAGE_WAVES {
        assert!(f.world.cast_burning_barrage(f.hero, 0, target));
        assert!(f.world.burning_barrage_holds(f.hero, target));
    }
    assert_eq!(f.world.clinkz.waves.len(), MAX_BARRAGE_WAVES);
}

#[test]
fn burning_army_refuses_new_spawn_sequences_at_capacity() {
    use crate::game::MAX_BURNING_ARMIES;

    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 400);
    f.world.wtf = true;
    grant_scepter(&mut f.world, f.hero);
    let target = Target::Pos(f.pos(f.foe));
    for _ in 0..MAX_BURNING_ARMIES {
        assert!(f.world.cast_burning_army(f.hero, 0, target));
    }
    assert!(!f.world.cast_burning_army(f.hero, 0, target));
    assert_eq!(f.world.clinkz.armies.len(), MAX_BURNING_ARMIES);
}

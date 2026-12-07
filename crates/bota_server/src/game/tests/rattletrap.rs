//! Internal draft-budget and rocket capacity invariant tests for Clockwerk.
//! Behavioral hero tests live in `crates/bota_e2e/tests/heroes_o_s/rattletrap.rs`.

use bota_proto::{AbilityId as Ab, DraftedKit, HeroId, Pick, SlotId, Target, Team};

use super::support::{HeroTestFixture, grant_scepter};
use crate::game::{DraftKitError, MAX_ROCKET_FLARES};

#[test]
fn draft_grants_cannot_reserve_more_than_eight_cast_buttons() {
    let slot = SlotId(0);
    let picks = [Pick {
        slot,
        team: Team::Radiant,
        hero: HeroId::SVEN,
    }];
    for ult in [Ab::HOOKSHOT, Ab::SKELETON_WALK] {
        let kit =
            DraftedKit::from_picks(slot, [Ab::RAZE_NEAR, Ab::FROSTBITE, Ab::DEATH_PULSE], ult);
        assert_eq!(
            crate::game::validate_drafted_kits(&picks, &[kit]),
            Err(DraftKitError::AbilitySlotBudget { slot, count: 10 })
        );
    }
}

#[test]
fn rocket_flare_requires_room_for_the_whole_overclocked_volley() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 400);
    f.world.wtf = true;
    grant_scepter(&mut f.world, f.hero);
    let target = Target::Pos(f.pos(f.foe));
    for _ in 0..MAX_ROCKET_FLARES - 2 {
        assert!(f.world.cast_rocket_flare(f.hero, 0, target).is_some());
    }

    assert!(f.world.cast_overclocking(f.hero));
    assert!(f.world.cast_rocket_flare(f.hero, 0, target).is_none());
    assert_eq!(f.world.rocket_count(), MAX_ROCKET_FLARES - 2);

    let rocket = f
        .world
        .ground_wave
        .iter()
        .find(|(_, wave)| wave.payload.ability() == Ab::ROCKET_FLARE)
        .expect("an in-flight rocket")
        .0;
    assert!(f.world.despawn(rocket));
    assert!(f.world.cast_rocket_flare(f.hero, 0, target).is_some());
    assert_eq!(f.world.rocket_count(), MAX_ROCKET_FLARES);
}

//! Internal engine unit test for Brewmaster (`KEPT_INTERNAL`: white-box kit-gate and carrier-index
//! idle check). Behavioral tests live in `crates/bota_e2e/tests/heroes_a_d/brewmaster.rs`.

use bota_proto::{AbilitySlot, HeroId, Target};

use crate::game::{Entity, HeroBodyRole};

use super::support::HeroTestFixture;

const THUNDER_CLAP: u8 = 0;
const CINDER_BREW: u8 = 1;
const PRIMAL_SPLIT: u8 = 4;

fn brewmaster(enemy_offset: i32, level: u8, skills: [u8; 5]) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::BREWMASTER, enemy_offset);
    f.set_level_and_skills(f.hero, level, skills);
    f
}

fn cast_hero(f: &mut HeroTestFixture, slot: u8, target: Target) -> bool {
    let went = f.world.begin_ability(f.hero, AbilitySlot(slot), target);
    f.step(1);
    went
}

fn split(f: &mut HeroTestFixture) -> [Entity; 3] {
    assert!(cast_hero(f, PRIMAL_SPLIT, Target::None));
    f.step(20);
    let brewlings: Vec<(u8, Entity)> = f
        .world
        .hero_body_role
        .iter()
        .filter_map(|(unit, role)| match *role {
            HeroBodyRole::PrimalSplitSpirit { main, priority, .. } if main == f.hero => {
                Some((priority, unit))
            }
            _ => None,
        })
        .collect();
    assert_eq!(brewlings.len(), 3, "three Brewlings and no Void");
    std::array::from_fn(|at| {
        brewlings
            .iter()
            .find(|(priority, _)| usize::from(*priority) == at)
            .expect("one Brewling a priority")
            .1
    })
}

#[test]
fn brewmaster_kit_gates_hold_and_the_state_returns_to_idle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut f = brewmaster(400, 18, [4, 4, 0, 1, 3]);
        let at = Target::Pos(f.pos(f.foe));
        assert!(cast_hero(&mut f, CINDER_BREW, at));
        assert!(cast_hero(&mut f, THUNDER_CLAP, Target::None));
        split(&mut f);
        f.step(25 * 30);
        assert!(!f.world.is_out_of_world(f.hero));
        f.world.assert_carrier_index();
        assert!(f.world.specialist.is_idle());
        assert!(f.world.brewmaster.barrels.is_empty() && f.world.brewmaster.splits.is_empty());
    });
}

//! Internal engine unit tests for Chen (`KEPT_INTERNAL`: white-box kit-gate/carrier-index check
//! and static `LANE_ZEALOTS` uniqueness table invariant). Behavioral tests live in
//! `crates/bota_e2e/tests/heroes_a_d/chen.rs`.

use bota_core::NeutralKind;
use bota_proto::{AbilitySlot, Fixed, HeroId, Target, Team, Vec2};

use crate::game::{Entity, wire_id};

use super::support::HeroTestFixture;

const PENITENCE: u8 = 0;
const HOLY_PERSUASION: u8 = 1;
const HAND_OF_GOD: u8 = 4;

fn chen(enemy_offset: i32, level: u8, skills: [u8; 5]) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::CHEN, enemy_offset);
    f.set_level_and_skills(f.hero, level, skills);
    f
}

fn neutral(f: &mut HeroTestFixture, kind: NeutralKind, x: i32) -> Entity {
    let unit = f
        .world
        .spawn_neutral(kind, f.mid + Vec2::from_ints(x, 0), 0, 0);
    f.world.settle();
    unit
}

fn cast(f: &mut HeroTestFixture, slot: u8, target: Target) -> bool {
    let went = f.world.begin_ability(f.hero, AbilitySlot(slot), target);
    f.step(20);
    went
}

fn persuade(f: &mut HeroTestFixture, creep: Entity) -> bool {
    f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(1000);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    book.slots[usize::from(HOLY_PERSUASION)].cooldown = 0;
    cast(f, HOLY_PERSUASION, Target::Unit(wire_id(creep)))
        && f.world.team.get(creep) == Some(&Team::Radiant)
}

#[test]
fn chen_kit_gates_hold_and_the_state_returns_to_idle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut f = chen(700, 12, [4, 4, 4, 1, 3]);
        let kobold = neutral(&mut f, NeutralKind::Kobold, 200);
        assert!(persuade(&mut f, kobold));
        let foe = Target::Unit(wire_id(f.foe));
        assert!(cast(&mut f, PENITENCE, foe));
        assert!(cast(&mut f, HAND_OF_GOD, Target::None));
        f.world.kill_by_hp_removal(f.foe, kobold);
        f.step(12 * 30);
        assert!(f.world.chen.is_idle());
        f.world.assert_carrier_index();
    });
}

#[test]
fn every_lane_zealot_is_named_by_its_own_kind_and_tier() {
    let lanes = crate::game::LANE_ZEALOTS;
    for (at, lane) in lanes.iter().enumerate() {
        assert!(bota_core::kind_def(lane.kind).lane_creep);
        for other in &lanes[..at] {
            assert_ne!((lane.kind, lane.tier), (other.kind, other.tier));
        }
    }
}

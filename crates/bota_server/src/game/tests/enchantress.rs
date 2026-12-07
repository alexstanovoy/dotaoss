//! Internal global summon-cap eviction test for Enchantress (`KEPT_INTERNAL`).
//! All behavioral Enchantress tests live in `crates/bota_e2e/tests/heroes_d_k/enchantress.rs`.

use bota_proto::{AbilityId as Ab, HeroId, Target, Team, Vec2};

use super::support::{HeroTestFixture, spawn_creep};
use crate::game::{UnitOrder, wire_id};

fn set_ench_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::IMPETUS => q,
                    Ab::ENCHANT => w,
                    Ab::NATURES_ATTENDANTS => e,
                    Ab::UNTOUCHABLE => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

#[test]
fn enchant_at_global_summon_cap_evicts_oldest_same_team_summon() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 600);
    set_ench_skills(&mut f, 7, 0, 4, 0, 0);
    f.world.set_order(f.foe, UnitOrder::Stand);

    let ally = spawn_creep(&mut f.world, Team::Radiant, f.mid);
    let neutral_owner = spawn_creep(&mut f.world, Team::Neutral, f.mid);
    let mut spawn = |owner, count| {
        (0..count)
            .map(|i| {
                f.world.spawn_timed_summon(
                    owner,
                    Ab::MASS_SERPENT_WARD,
                    &bota_core::MELEE_CREEP,
                    f.mid - Vec2::from_ints(600 + (i % 16) * 20, (i / 16) * 20),
                    1_200,
                    Some(2),
                    0,
                )
            })
            .collect::<Vec<_>>()
    };
    let dire = spawn(f.foe, 60);
    let radiant = spawn(ally, 60);
    let neutrals = spawn(neutral_owner, 8);
    let cap = crate::game::MAX_TIMED_SUMMONS;
    assert_eq!(f.world.timed_summons.len(), cap);
    assert_eq!(
        f.world
            .timed_summons
            .0
            .iter()
            .map(|s| s.entity)
            .collect::<Vec<_>>(),
        [&dire[..], &radiant, &neutrals].concat(),
        "the global FIFO starts with Dire, and each side is at its cap"
    );

    let neutral = f.world.spawn_neutral(
        bota_core::NeutralKind::Kobold,
        f.mid + Vec2::from_ints(250, 0),
        1,
        0,
    );
    f.world.settle();
    assert!(
        f.world
            .cast_enchant(f.hero, 3, Target::Unit(wire_id(neutral)))
    );
    assert!(!f.world.entities.contains(radiant[0]));
    assert!(
        dire.iter()
            .chain(&radiant[1..])
            .chain(&neutrals)
            .all(|&summon| f.world.alive(summon))
    );
    assert_eq!(f.world.timed_summons.len(), cap);
    assert_eq!(f.world.team.get(neutral), Some(&Team::Radiant));
}

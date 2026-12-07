//! Internal Ability Draft bash-exclusion unit test for Faceless Void (`KEPT_INTERNAL`).
//! All behavioral Faceless Void tests live in `crates/bota_e2e/tests/heroes_d_k/faceless_void.rs`.

use bota_proto::{AbilityId as Ab, HeroId, SlotId};

use super::support::HeroTestFixture;
use crate::game::World;

fn set_fv_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r_lvl: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::TIME_WALK => q,
                    Ab::TIME_DILATION => w,
                    Ab::TIME_LOCK => e,
                    Ab::CHRONOSPHERE => r_lvl,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

#[test]
fn time_lock_excludes_item_bash_in_normal_mode_and_allows_it_in_ability_draft() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
    set_fv_skills(&mut f, 15, 0, 0, 4, 0);
    super::support::give_item(
        &mut f.world,
        f.hero,
        SlotId(0),
        bota_proto::ItemId::SKULL_BASHER,
    );
    let attack = crate::game::InstantAttackSpec::with_procs(f.hero, f.foe);
    let bash_procs = |world: &mut World| {
        (0..20)
            .filter(|_| {
                world.perform_instant_attack(attack);
                world.hits.pop_back().unwrap().proc.is_some()
            })
            .count()
    };
    assert_eq!(bash_procs(&mut f.world), 0);
    f.world.drafted_kits.enabled = true;
    assert!(bash_procs(&mut f.world) > 0);
}

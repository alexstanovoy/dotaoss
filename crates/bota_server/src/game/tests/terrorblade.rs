//! Internal simulation tests for Terrorblade (`npc_dota_hero_terrorblade`).
//!
//! Behavioral gameplay coverage lives in `crates/bota_e2e/tests/heroes_s_z/terrorblade.rs`.
//! This file keeps only tests that assert internal dirty-tracking / modifier-renewal invariants
//! unreachable over the network protocol.

use bota_core::ModifierKind;
use bota_proto::{EffectId, HeroId, Target};

use super::support::{HeroTestFixture, stats_of};

const CONJURE_IMAGE: u8 = 1;

fn owned_illusions(fx: &HeroTestFixture) -> Vec<crate::engine::Entity> {
    fx.world
        .entities
        .iter()
        .filter(|&e| {
            fx.world.alive(e)
                && fx
                    .world
                    .illusion
                    .get(e)
                    .is_some_and(|ill| ill.owner() == fx.hero)
        })
        .collect()
}

#[test]
fn dark_unity_renews_a_held_aura_without_rederiving_the_illusion() {
    let mut fx = HeroTestFixture::new(HeroId::TERRORBLADE, 500);
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0, 0, 0, 1]);
    fx.cast(0, CONJURE_IMAGE, Target::None);
    fx.step(8);
    let ill = owned_illusions(&fx)[0];
    let held = *fx
        .world
        .modifiers
        .get(ill)
        .expect("illusion modifiers")
        .active()
        .find(|held| held.kind.effect_id() == EffectId::DARK_UNITY)
        .expect("Dark Unity on the nearby illusion");
    let full = held.ticks_left.expect("an aura's modifier lingers");
    let damage = stats_of(&fx.world, ill).damage;
    fx.world.flush_dirty_stats();

    // Unchanged but for its timer: only the timer is renewed.
    let fresh = held;
    fx.world
        .modifiers
        .get_mut_untracked(ill)
        .expect("illusion modifiers")
        .0
        .iter_mut()
        .filter(|on| on.kind.effect_id() == EffectId::DARK_UNITY)
        .for_each(|on| on.ticks_left = Some(1));
    fx.world.renew_or_put_stat_modifier(ill, fresh);
    assert!(
        !fx.world.modifiers.stat_changed(ill.index()),
        "renewing an unchanged aura must not mark the illusion's stats dirty"
    );
    let renewed: Vec<_> = fx
        .world
        .modifiers
        .get(ill)
        .unwrap()
        .active()
        .copied()
        .collect();
    let renewed: Vec<_> = renewed
        .iter()
        .filter(|on| on.kind.effect_id() == EffectId::DARK_UNITY)
        .collect();
    assert_eq!(renewed.len(), 1);
    assert_eq!(renewed[0].ticks_left, Some(full));
    assert_eq!(renewed[0].ticks_total, Some(full));

    // A changed bonus is put on again and re-derived.
    let ModifierKind::StatMod {
        effect,
        stackable,
        mut delta,
        flags,
    } = held.kind
    else {
        panic!("Dark Unity is a stat modifier");
    };
    delta.outgoing_damage_pct = 0;
    let weaker = crate::game::Modifier {
        kind: ModifierKind::StatMod {
            effect,
            stackable,
            delta,
            flags,
        },
        ..held
    };
    fx.world.renew_or_put_stat_modifier(ill, weaker);
    assert_eq!(stats_of(&fx.world, ill).damage * 160 / 100, damage);
}

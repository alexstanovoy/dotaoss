//! End-to-end simulation tests for Spirit Breaker (`npc_dota_hero_spirit_breaker`, Dota 7.42).

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, Fixed, HeroId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item_bash, grant_scepter, grant_shard, item_bash_procs, push_attack_hit,
    spawn_creep, stats_of,
};
use crate::game::{Dispel, DispelPower, Entity, Modifier, RemovalReason, World, wire_id};

/// The damage the events say `unit` took.
fn damage_taken(events: &[crate::game::Event], unit: Entity) -> i32 {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged { target, amount, .. } if target == wire_id(unit) => {
                Some(amount)
            }
            _ => None,
        })
        .sum()
}

/// The events of the next `ticks` ticks.
fn steps(f: &mut HeroTestFixture, ticks: u32) -> Vec<crate::game::Event> {
    (0..ticks).flat_map(|_| f.world.step()).collect()
}

fn reset_hero(world: &mut World, hero: Entity) {
    world.fill_pools(hero);
    if let Some(book) = world.abilities.get_mut(hero) {
        for slot in &mut book.slots {
            slot.cooldown = 0;
        }
    }
    world.remove_modifiers_where(hero, RemovalReason::Replaced, |_| true);
    world.refresh_stats();
}

#[test]
fn spirit_breaker_l1_stats_and_innate_match_742_vpk_and_replay() {
    let f = HeroTestFixture::new(HeroId::SPIRIT_BREAKER, 600);
    let st = stats_of(&f.world, f.hero);

    // STR 28, AGI 17, INT 14; Base HP 144 + 28*22 = 760; Base Mana 75 + 14*12 = 243;
    // Damage 34..44 + 28 = 62..72 (spread 10); MS 295; Range 170 (melee); BAT 1900ms.
    assert_eq!(st.attributes.strength, Fixed::from_int(28));
    assert_eq!(st.attributes.agility, Fixed::from_int(17));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(14));
    assert_eq!(st.max_hp, Fixed::from_int(760));
    assert_eq!(st.max_mana, Fixed::from_int(243));
    assert_eq!(st.damage, 62);
    assert_eq!(st.damage_spread, 10);
    assert_eq!(st.move_speed, Fixed::from_int(295));
    assert_eq!(st.attack_range, Fixed::from_int(170));
    assert_eq!(st.attack_time, 1900);
    assert!(st.projectile_speed.is_none());

    // Empowering Haste (`BULL_RUSH`) innate is granted at level 1.
    assert_eq!(f.world.carried_level(f.hero, AbilityId::BULL_RUSH), 1);
}

#[test]
fn charge_of_darkness_crosses_map_bashes_path_enemies_stuns_target_and_retargets_on_death() {
    let mut f = HeroTestFixture::new(HeroId::SPIRIT_BREAKER, 2000);
    f.set_level_and_skills(f.hero, 7, [4, 1, 2, 0, 1, 0]);
    f.set_level_and_skills(f.foe, 20, [0, 0, 0, 0]);

    // Place an intermediate enemy along the charge line between `f.mid` and `f.mid + (2000, 0)`,
    // far enough that Spirit Breaker has its full charge speed when he passes it.
    let mid_creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(1500, 0));
    let mid_hp_before = f.hp(mid_creep);
    let foe_hp_before = f.hp(f.foe);

    // Cast Charge of Darkness (slot 0) on `f.foe` 2000u away.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    // Cooldown must remain 0 while charging and start only when Charge ends or cancels.
    let cd_while_charging = f
        .world
        .abilities
        .get(f.hero)
        .and_then(|b| {
            b.slots
                .iter()
                .find(|s| s.id == AbilityId::CHARGE_OF_DARKNESS)
        })
        .map_or(999, |s| s.cooldown);
    assert_eq!(
        cd_while_charging, 0,
        "Charge of Darkness cooldown must stay 0 while charging"
    );

    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::CHARGE_OF_DARKNESS));
    assert!(f.has_effect(f.foe, EffectId::CHARGE_OF_DARKNESS_TARGET));

    // `CHARGE_OF_DARKNESS_TARGET` must NOT grant True Sight (`reveal_charge: 0` in 7.42) and must not be harmful.
    assert!(
        !bota_core::effect_def(EffectId::CHARGE_OF_DARKNESS_TARGET)
            .expect("effect")
            .harmful
    );

    // Casting Bulldoze (slot 1) mid-charge must NOT cancel Charge of Darkness, and raises MS above 550 cap.
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    f.step(44);
    assert!(
        f.has_effect(f.hero, EffectId::CHARGE_OF_DARKNESS),
        "Bulldoze must not interrupt Charge of Darkness"
    );
    assert!(f.has_effect(f.hero, EffectId::BULLDOZE));
    // The 1.5 s windup_time is over: movement_speed 425 of rank 4 on his 295, and Bulldoze rank 1's 8%.
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        Fixed::from_ratio((295 + 425) * 108, 100),
        "Charge of Darkness + Bulldoze go past the 550 movement speed cap"
    );

    // Step until Spirit Breaker arrives at `f.foe`.
    for _ in 0..100 {
        f.step(1);
        if !f.has_effect(f.hero, EffectId::CHARGE_OF_DARKNESS) {
            break;
        }
    }
    assert!(
        !f.has_effect(f.hero, EffectId::CHARGE_OF_DARKNESS),
        "Charge of Darkness must end on arrival"
    );
    let cd_after_charge = f
        .world
        .abilities
        .get(f.hero)
        .and_then(|b| {
            b.slots
                .iter()
                .find(|s| s.id == AbilityId::CHARGE_OF_DARKNESS)
        })
        .map_or(0, |s| s.cooldown);
    assert_eq!(
        cd_after_charge,
        13 * 30,
        "Charge of Darkness of rank 4 enters its 13 s cooldown when the charge ends"
    );
    assert!(
        f.hp(mid_creep) < mid_hp_before,
        "Intermediate enemy along charge path must be hit by Greater Bash"
    );
    assert!(
        f.hp(f.foe) < foe_hp_before && f.world.held(f.foe),
        "Primary target must take Greater Bash damage and be stunned on arrival"
    );
    // Arrival on 1 hero + pass-through on 1 creep = exactly 2 BULL_RUSH stacks (no double stack on arrival!).
    let bull_rush_count = f.world.modifiers.get(f.hero).map_or(0, |m| {
        m.active()
            .filter(|h| h.kind.effect_id() == EffectId::BULL_RUSH)
            .count()
    });
    assert_eq!(
        bull_rush_count, 2,
        "Arrival must trigger BULL_RUSH only once for the primary target plus once for the path creep"
    );
    // BULL_RUSH must be undispellable (`SPELL_DISPELLABLE_NO`).
    f.world.dispel(f.hero, Dispel::Buffs, DispelPower::Strong);
    assert!(
        f.has_effect(f.hero, EffectId::BULL_RUSH),
        "Empowering Haste (BULL_RUSH) must not be dispellable"
    );

    // Retargeting on primary target death + Hex/Cyclone cancel + CD start on cancel.
    reset_hero(&mut f.world, f.hero);
    if let Some(tr) = f.world.transform.get_mut(f.hero) {
        tr.pos = f.mid;
    }
    let doomed = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(1600, 0));
    if let Some(tr) = f.world.transform.get_mut(f.foe) {
        tr.pos = f.mid + Vec2::from_ints(1800, 100);
    }
    f.world.settle();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(doomed)))
    );
    f.step(5);
    assert!(f.has_effect(doomed, EffectId::CHARGE_OF_DARKNESS_TARGET));

    // Kill `mid_creep` and `doomed` while Spirit Breaker is charging so it retargets to `f.foe`.
    f.world.kill_by_hp_removal(f.hero, mid_creep);
    f.world.kill_by_hp_removal(f.hero, doomed);
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::CHARGE_OF_DARKNESS),
        "Charge of Darkness must continue when retargeting to a nearby enemy"
    );
    assert!(
        f.has_effect(f.foe, EffectId::CHARGE_OF_DARKNESS_TARGET),
        "Charge of Darkness must retarget to the nearest living enemy"
    );

    // Hexing Spirit Breaker mid-charge cancels Charge of Darkness and puts it on cooldown.
    f.world.apply_hex(
        f.foe,
        f.hero,
        bota_proto::Inflictor::Ability(AbilityId::HEX),
        EffectId::LION_VOODOO,
        140,
        60,
    );
    f.step(1);
    assert!(
        !f.has_effect(f.hero, EffectId::CHARGE_OF_DARKNESS),
        "Hex must cancel Charge of Darkness"
    );
    let cd_after_hex = f
        .world
        .abilities
        .get(f.hero)
        .and_then(|b| {
            b.slots
                .iter()
                .find(|s| s.id == AbilityId::CHARGE_OF_DARKNESS)
        })
        .map_or(0, |s| s.cooldown);
    assert_eq!(
        cd_after_hex,
        13 * 30,
        "a charge cancelled by Hex goes on its full 13 s cooldown of rank 4"
    );
}

#[test]
fn bulldoze_grants_speed_status_resistance_and_l20_universal_barrier() {
    let mut f = HeroTestFixture::new(HeroId::SPIRIT_BREAKER, 600);
    f.set_level_and_skills(f.hero, 20, [4, 4, 4, 0, 1, 3]);
    // Learn L20 left talent (slot 4): `special_bonus_unique_spirit_breaker_shield` (+375 damage_barrier).
    assert!(f.world.learn_talent(f.hero, TalentSlot(4)));
    f.world.refresh_stats();

    let base_ms = stats_of(&f.world, f.hero).move_speed;
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    f.step(1);

    let boosted = stats_of(&f.world, f.hero);
    // spirit_breaker_bulldoze bonus_movespeed_pct 20 at rank 4, on Spirit Breaker's 295.
    assert_eq!(base_ms, Fixed::from_int(295));
    assert_eq!(boosted.move_speed, Fixed::from_int(354));
    assert_eq!(boosted.status_resist_bp, 7_000); // 70% status resistance at L4 Bulldoze
    assert!(
        f.has_modifier(f.hero, |m| {
            matches!(
                m.kind,
                ModifierKind::Barrier {
                    effect: EffectId::BULLDOZE_BARRIER,
                    remaining: 375,
                    ..
                }
            )
        }),
        "L20 Bulldoze talent must grant a 375 all-damage barrier"
    );

    // Pure damage is absorbed by the universal Bulldoze barrier.
    let hp_before = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 200, DamageKind::Pure, None);
    f.step(1);
    assert_eq!(f.hp(f.hero), hp_before);
}

#[test]
fn greater_bash_procs_on_attacks_pierces_bkb_and_scepter_cascades_on_collision() {
    let mut f = HeroTestFixture::new(HeroId::SPIRIT_BREAKER, 150);
    f.set_level_and_skills(f.hero, 25, [4, 4, 4, 0, 1, 3]);
    f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);
    // Learn L25 right talent (slot 7): `special_bonus_unique_spirit_breaker_3` (+20% Greater Bash damage).
    assert!(f.world.learn_talent(f.hero, TalentSlot(7)));
    f.world.refresh_stats();

    // Disarm foe and give foe Debuff Immunity (BKB).
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(600)),
    );
    f.world.refresh_stats();

    // Land attacks on foe until Greater Bash procs through BKB.
    let mut bashed_bkb = false;
    for _ in 0..30 {
        push_attack_hit(&mut f.world, f.hero, f.foe, 40);
        if f.has_effect(f.foe, EffectId::GREATER_BASH_KNOCKBACK) {
            bashed_bkb = true;
            break;
        }
    }
    assert!(
        bashed_bkb && f.world.held(f.foe),
        "Greater Bash must proc on attacks and stun through Debuff Immunity"
    );

    // Verify Scepter cascading bash when knocked-back enemy collides with a second enemy behind it,
    // and verify the collided enemy is also knocked back!
    grant_scepter(&mut f.world, f.hero);
    if let Some(tr) = f.world.transform.get_mut(f.hero) {
        tr.pos = f.mid;
    }
    if let Some(tr) = f.world.transform.get_mut(f.foe) {
        tr.pos = f.mid + Vec2::from_ints(100, 0);
    }
    let second_pos_before = f.mid + Vec2::from_ints(200, 0);
    let second_enemy = spawn_creep(&mut f.world, Team::Dire, second_pos_before);
    let second_hp_before = f.hp(second_enemy);

    f.world.apply_greater_bash(f.hero, f.foe, 4, 1);
    f.step(12);
    assert!(
        f.hp(second_enemy) < second_hp_before
            && f.has_effect(second_enemy, EffectId::GREATER_BASH_KNOCKBACK)
            && f.pos(second_enemy).x > second_pos_before.x,
        "Aghanim's Scepter Greater Bash knockback must cascade onto a collided enemy and knock it back"
    );
}

#[test]
fn planar_pocket_redirects_enemy_offensive_spells_ignores_enemy_friendly_spells_and_cleans_up_on_death()
 {
    let mut f = HeroTestFixture::new(HeroId::SPIRIT_BREAKER, 400);
    f.set_level_and_skills(f.hero, 12, [4, 4, 4, 1, 1, 2]);
    grant_shard(&mut f.world, f.hero);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::PLANAR_POCKET), 1);

    // Place `ally` 450u away from Spirit Breaker (within 700 Planar Pocket cast range, outside 255 Storm Hammer AoE).
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::CRYSTAL_MAIDEN, (0, 450));
    f.world.settle();
    let base_mr = stats_of(&f.world, f.hero).magic_resist_bp;

    // Cast Planar Pocket (slot 3) on `ally`.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Unit(wire_id(ally)))
    );
    f.world.refresh_stats();
    // spirit_breaker_planar_pocket magic_resistance 50 stacks multiplicatively with his own.
    assert_eq!(
        stats_of(&f.world, f.hero).magic_resist_bp - base_mr,
        (10_000 - base_mr) * 50 / 100,
        "Planar Pocket adds its 50% magic resistance to Spirit Breaker"
    );
    assert!(f.has_effect(ally, EffectId::PLANAR_POCKET_AURA));

    // Enemy Dazzle casting a friendly spell (Shallow Grave, slot 1) on an enemy ally near `ally`
    // must NEVER be redirected to Spirit Breaker!
    let enemy_dazzle = f.spawn_seated(3, Team::Dire, HeroId::DAZZLE, (150, 450));
    let enemy_sven = f.spawn_seated(4, Team::Dire, HeroId::SVEN, (250, 350));
    f.set_level_and_skills(enemy_dazzle, 7, [1, 4, 1, 0, 1, 1, 1]);
    f.set_level_and_skills(enemy_sven, 7, [4, 0, 0, 0]);
    for u in [f.hero, f.foe, ally, enemy_dazzle, enemy_sven] {
        f.world.put_modifier(
            u,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
    }
    f.world.settle();
    assert!(f.world.begin_ability(
        enemy_dazzle,
        AbilitySlot(1),
        Target::Unit(wire_id(enemy_sven)),
    ));
    assert!(
        f.has_effect(enemy_sven, EffectId::SHALLOW_GRAVE)
            && !f.has_effect(f.hero, EffectId::SHALLOW_GRAVE),
        "Planar Pocket must never redirect an enemy's friendly spell onto Spirit Breaker"
    );

    // Enemy Sven casts Storm Hammer (slot 0) on `ally` -> Planar Pocket redirects it to Spirit Breaker (`f.hero`).
    let sb_hp_before = f.hp(f.hero);
    assert!(
        f.world
            .begin_ability(enemy_sven, AbilitySlot(0), Target::Unit(wire_id(ally)))
    );
    let events = steps(&mut f, 40);
    assert_eq!(
        damage_taken(&events, ally),
        0,
        "Planar Pocket must protect the pocketed ally from enemy unit-targeted spells"
    );
    assert!(
        f.hp(f.hero) < sb_hp_before,
        "Redirected spell must hit Spirit Breaker instead"
    );

    // Killing Spirit Breaker while Planar Pocket is active must immediately clean up `PLANAR_POCKET_AURA` on `ally`.
    f.world.kill_by_hp_removal(enemy_sven, f.hero);
    assert!(
        !f.has_effect(ally, EffectId::PLANAR_POCKET_AURA),
        "PLANAR_POCKET_AURA must be cleaned up when Spirit Breaker dies"
    );
}

#[test]
fn nether_strike_teleports_to_far_side_bashes_with_double_or_scepter_triple_knockback_and_pierces_bkb()
 {
    let mut f = HeroTestFixture::new(HeroId::SPIRIT_BREAKER, 400);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 0, 1, 3]);

    // Give foe Debuff Immunity (BKB).
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(600)),
    );
    f.world.refresh_stats();

    let foe_pos_before = f.pos(f.foe);

    // Cast Nether Strike (slot 5) on BKB'd `f.foe` (base 2x knockback = 162 * 2 = 324).
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(5), Target::Unit(wire_id(f.foe)))
    );
    let base_kb = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::GREATER_BASH_KNOCKBACK)
                .and_then(|h| f.world.modifiers.cached_radius(h))
        })
        .unwrap_or(0);
    assert_eq!(
        base_kb, 324,
        "Base Nether Strike must apply 2x Greater Bash knockback distance (162 * 2 = 324)"
    );
    let sb_pos_after = f.pos(f.hero);
    assert!(
        sb_pos_after.x > foe_pos_before.x,
        "Nether Strike must teleport Spirit Breaker to the far side of the target"
    );
    // Rank-three Nether Strike deals 350 Magical through 27% resistance and Avatar’s 60%.
    assert_eq!(
        f.step_hits_of(
            2,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::NETHER_STRIKE)
        ),
        [103]
    );
    assert!(f.world.held(f.foe), "Nether Strike stuns through Avatar");

    // With Aghanim's Scepter, Nether Strike knockback multiplier is 3x ((162 + 50) * 3 = 636).
    grant_scepter(&mut f.world, f.hero);
    reset_hero(&mut f.world, f.hero);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(5), Target::Unit(wire_id(f.foe)))
    );
    let scepter_kb = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::GREATER_BASH_KNOCKBACK)
                .and_then(|h| f.world.modifiers.cached_radius(h))
        })
        .unwrap_or(0);
    assert_eq!(
        scepter_kb, 636,
        "Scepter Nether Strike must apply 3x Greater Bash knockback distance ((162 + 50) * 3 = 636)"
    );
}

#[test]
fn spirit_breaker_standard_kit_never_bashes_with_skull_basher() {
    let mut fx = HeroTestFixture::new(HeroId::SPIRIT_BREAKER, 150);
    give_item_bash(&mut fx);
    // Build 6997: Greater Bash excludes item Bash even while it is unlearned.
    assert_eq!(item_bash_procs(&mut fx), 0);
    fx.world.drafted_kits.enabled = true;
    assert!(item_bash_procs(&mut fx) > 0, "drafted kits keep item Bash");
}

#[test]
fn charge_of_darkness_continues_through_brief_banish() {
    let mut f = HeroTestFixture::new(HeroId::SPIRIT_BREAKER, 1800);
    f.set_level_and_skills(f.hero, 7, [4, 1, 2, 0, 1, 0]);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    f.step(5);
    assert!(
        f.has_effect(f.hero, EffectId::CHARGE_OF_DARKNESS),
        "Spirit Breaker is charging"
    );

    // Briefly banish the target (e.g., Astral Imprisonment / Manta Phase).
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::MantaPhase, Some(f.foe), None, Some(20)),
    );
    f.world.refresh_stats();
    assert!(f.world.is_out_of_world(f.foe));
    f.step(10);
    assert!(
        f.has_effect(f.hero, EffectId::CHARGE_OF_DARKNESS),
        "Charge of Darkness must continue through brief target banish"
    );
}

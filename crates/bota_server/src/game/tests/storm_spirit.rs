//! End-to-end simulation tests for Storm Spirit (`npc_dota_hero_storm_spirit`, Dota 7.42).

use bota_core::{ModifierKind, rules, ticks_of_ms};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, spawn_creep, stats_of,
};
use crate::game::{Modifier, RemovalReason, UnitOrder, wire_id};

#[test]
fn storm_spirit_l1_stats_and_innate_match_742_vpk() {
    let f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 500);
    let st = stats_of(&f.world, f.hero);

    // STR 21, AGI 22, INT 24; Base HP 200 + 21*20 = 620; Base Mana 75 + 24*12 = 363;
    // MS 285; Attack range 480; Projectile speed 1100; BAT 1600ms.
    assert_eq!(st.attributes.strength, Fixed::from_int(21));
    assert_eq!(st.attributes.agility, Fixed::from_int(22));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(24));
    assert_eq!(st.max_hp, Fixed::from_int(620));
    assert_eq!(st.max_mana, Fixed::from_int(363));
    assert_eq!(st.move_speed, Fixed::from_int(285));
    assert_eq!(st.attack_range, Fixed::from_int(480));
    assert_eq!(st.attack_time, 1600);
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(1100)));
    assert_eq!(f.world.carried_level(f.hero, AbilityId::GALVANIZED), 1);
}

#[test]
fn static_remnant_arms_explodes_on_enemy_and_hits_bkb_magical() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 150);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    f.set_level_and_skills(f.foe, 10, [0, 0, 0, 0]);

    // Give foe BKB (Debuff Immunity + 60% MR): 7.42 Magical damage still damages BKB'd enemies.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(180)),
    );
    f.world.refresh_stats();
    let hp_before = f.hp(f.foe);

    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    assert_eq!(f.world.storm_spirit.remnants.len(), 1);
    // Advance past 0.75s arm delay (23 ticks) + 2 ticks.
    f.step(26);
    assert_eq!(f.world.storm_spirit.remnants.len(), 0);
    assert!(
        f.hp(f.foe) < hp_before,
        "Static Remnant must deal Magical damage through 7.42 BKB"
    );
}

#[test]
fn point_cast_static_remnant_arms_then_walks_until_it_can_trigger() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 650);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let target = f.pos(f.foe);
    let origin = f.pos(f.hero);
    f.cast(0, 0, Target::Pos(target));
    for _ in 0..10 {
        if !f.world.storm_spirit.remnants.is_empty() {
            break;
        }
        f.step(1);
    }
    assert_eq!(f.world.storm_spirit.remnants[0].pos, origin);
    assert_eq!(f.world.storm_spirit.remnants[0].destination, target);
    f.step(ticks_of_ms(750) + 4);
    let remnant = &f.world.storm_spirit.remnants[0];
    assert!(remnant.pos.x > origin.x && remnant.pos.x < target.x);
    let hp = f.hp(f.foe);
    f.step(45);
    assert!(f.world.storm_spirit.remnants.is_empty());
    assert!(f.hp(f.foe) < hp);
}

#[test]
fn electric_vortex_stuns_pulls_and_scepter_hits_aoe() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 250);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1]);
    f.set_level_and_skills(f.foe, 10, [0, 0, 0, 0]);

    let foe_start = f.world.pos(f.foe).expect("foe pos");
    let hero_pos = f.world.pos(f.hero).expect("hero pos");
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::ELECTRIC_VORTEX_PULL));
    assert!(f.world.held(f.foe));

    f.step(30);
    let foe_after = f.world.pos(f.foe).expect("foe pos");
    assert!(
        foe_after.distance_squared(hero_pos) < foe_start.distance_squared(hero_pos),
        "Electric Vortex must pull enemy closer to Storm Spirit"
    );

    // Scepter: AoE no-target Electric Vortex pulls multiple enemies within 475u.
    grant_scepter(&mut f.world, f.hero);
    f.step(40);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
    }
    f.world.fill_pools(f.hero);
    let creep = spawn_creep(&mut f.world, Team::Dire, hero_pos + Vec2::from_ints(0, 300));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    assert!(f.has_effect(f.foe, EffectId::ELECTRIC_VORTEX_PULL));
    assert!(f.has_effect(creep, EffectId::ELECTRIC_VORTEX_PULL));
}

#[test]
fn vortex_attaches_under_bkb_and_scepter_ignores_linkens_and_lotus() {
    for scepter in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 300);
        f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1]);
        f.world.set_order(f.foe, UnitOrder::Stand);
        if scepter {
            grant_scepter(&mut f.world, f.hero);
            give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
            f.world.put_modifier(
                f.foe,
                Modifier::new(ModifierKind::EchoShell, Some(f.foe), None, Some(120)),
            );
        }
        f.world.put_modifier(
            f.foe,
            Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(6)),
        );
        f.world.refresh_stats();
        let start = f.pos(f.foe);
        assert!(
            f.world
                .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
        );
        assert!(f.has_effect(f.foe, EffectId::ELECTRIC_VORTEX_PULL));
        assert!(!f.has_effect(f.hero, EffectId::ELECTRIC_VORTEX_PULL));
        if scepter {
            let bag = f.world.inventory.get(f.foe).expect("foe inventory");
            assert_eq!(bag.slots[0].expect("Linken's Sphere").cooldown, 0);
        }
        f.step(4);
        assert_eq!(f.pos(f.foe), start);
        assert!(!f.world.held(f.foe));
        f.step(3);
        assert!(f.world.held(f.foe));
        assert!(f.pos(f.foe).x < start.x);
    }
}

#[test]
fn overload_slow_activates_when_debuff_immunity_ends() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 500);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 1]);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(6)),
    );
    f.world.refresh_stats();
    let speed = stats_of(&f.world, f.foe).move_speed;
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    push_attack_hit(&mut f.world, f.hero, f.foe, 50);
    f.step(1);
    assert!(f.has_effect(f.foe, EffectId::OVERLOAD_DEBUFF));
    assert_eq!(stats_of(&f.world, f.foe).move_speed, speed);
    f.step(5);
    // Overload's `overload_move_slow` -80 meets Dota's floor of 100 movement speed.
    assert_eq!(stats_of(&f.world, f.foe).move_speed, Fixed::from_int(100));
}

#[test]
fn overload_triggers_on_cast_and_shard_electric_rave_grants_as_and_charges() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 350);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 1]);
    f.set_level_and_skills(f.foe, 10, [0, 0, 0, 0]);

    // Casting Static Remnant grants an Overload charge.
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    assert!(f.has_effect(f.hero, EffectId::OVERLOAD));

    // Landing an attack consumes Overload, deals Magical damage, and applies Overload slow debuff.
    let hp_before = f.hp(f.foe);
    push_attack_hit(&mut f.world, f.hero, f.foe, 50);
    f.step(2);
    assert!(!f.has_effect(f.hero, EffectId::OVERLOAD));
    assert!(f.has_effect(f.foe, EffectId::OVERLOAD_DEBUFF));
    assert!(
        hp_before - f.hp(f.foe) > Fixed::from_int(50),
        "Overload must deal bonus Magical AoE damage on attack"
    );

    let passive = |f: &HeroTestFixture| {
        f.world
            .view_full()
            .units
            .iter()
            .find(|unit| unit.id == wire_id(f.hero))
            .expect("Storm Spirit view")
            .abilities[2]
            .passive
    };
    assert!(passive(&f));
    // Shard: Overload becomes castable as Electric Rave (+40 AS, 3 charges).
    grant_shard(&mut f.world, f.hero);
    assert!(!passive(&f));
    f.world.fill_pools(f.hero);
    let as_before = stats_of(&f.world, f.hero).attack_speed;
    assert!(f.world.begin_ability(f.hero, AbilitySlot(2), Target::None));
    assert!(f.has_effect(f.hero, EffectId::ELECTRIC_RAVE));
    assert_eq!(
        stats_of(&f.world, f.hero).attack_speed,
        as_before + Fixed::from_int(40),
        "Electric Rave must grant +40 attack speed"
    );
}

#[test]
fn ball_lightning_zips_invulnerably_drains_mana_and_damages_enemies() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 600);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3, 1]);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);
    f.world.fill_pools(f.hero);

    let mana_before = f.world.mana.get(f.hero).expect("mana").mana.to_int();
    let hp_before = f.hp(f.foe);
    let dest = f.world.pos(f.foe).expect("foe pos") + Vec2::from_ints(200, 0);

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Pos(dest))
    );
    assert!(f.has_effect(f.hero, EffectId::BALL_LIGHTNING));
    assert!(stats_of(&f.world, f.hero).invulnerable);

    f.step(20);
    assert!(!f.has_effect(f.hero, EffectId::BALL_LIGHTNING));
    assert!(
        f.world.mana.get(f.hero).expect("mana").mana.to_int() < mana_before,
        "Ball Lightning must drain initial + travel mana"
    );
    assert!(
        f.hp(f.foe) < hp_before,
        "Ball Lightning must deal distance-scaled Magical damage along zip path"
    );
}

#[test]
fn storm_can_attack_mid_zip() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 300);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3, 1]);
    f.world.fill_pools(f.hero);
    let east = bota_core::facing_towards(f.pos(f.hero), f.pos(f.foe));
    f.world.transform.get_mut(f.hero).unwrap().facing = east;
    let dest = f.pos(f.hero) + Vec2::from_ints(1500, 0);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Pos(dest))
    );
    f.order(
        0,
        bota_proto::Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    let mut swung = false;
    while f.world.is_ball_lightning_active(f.hero) {
        if matches!(
            f.world.action.get(f.hero).map(|action| action.state),
            Some(crate::game::ActionState::Attack { .. })
        ) {
            swung = true;
        }
        f.step(1);
    }
    assert!(swung, "Storm must still be able to start a swing mid-zip");
}

#[test]
fn ball_lightning_rejects_an_invulnerable_unit_target() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 500);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1, 1]);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::FountainInvulnerable,
            Some(f.foe),
            None,
            Some(60),
        ),
    );
    f.world.refresh_stats();
    assert!(
        !f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Unit(wire_id(f.foe)))
    );
    assert!(!f.world.is_ball_lightning_active(f.hero));
}

#[test]
fn galvanized_ignores_creep_deaths_and_gains_charges_every_three_levels() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 300);
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(200, 0));
    f.world
        .push_hit(Some(f.hero), creep, 10000, DamageKind::Pure, None);
    f.step(1);
    assert!(!f.world.alive(creep));
    assert!(f.world.storm_spirit.galvanized.is_empty());

    let grant_to_level = |f: &mut HeroTestFixture, level: usize| {
        let amount = rules::XP_THRESHOLDS[level - 1] - f.world.seats[0].xp;
        f.world.grant_xp(0, amount, &mut Vec::new());
        assert_eq!(usize::from(f.world.seats[0].level), level);
    };
    grant_to_level(&mut f, 3);
    assert_eq!(f.world.storm_spirit.galvanized[0].temp, 1);
    assert_eq!(f.world.storm_spirit.galvanized[0].permanent, 1);
    grant_to_level(&mut f, 5);
    assert_eq!(f.world.storm_spirit.galvanized[0].temp, 1);
    grant_to_level(&mut f, 6);
    assert_eq!(f.world.storm_spirit.galvanized[0].temp, 2);
    assert_eq!(f.world.storm_spirit.galvanized[0].permanent, 2);

    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    grant_to_level(&mut f, 9);
    // The KV level divisor is three. Break leaves the level-nine charge intact.
    assert_eq!(f.world.storm_spirit.galvanized[0].temp, 3);
    assert_eq!(f.world.storm_spirit.galvanized[0].permanent, 3);
    let fall = f
        .world
        .fallen_body(f.foe, f.foe, None, crate::game::DeathCause::Killed);
    f.world.on_hero_death_storm_spirit(&fall, Some(f.hero), 0);
    assert_eq!(f.world.storm_spirit.galvanized[0].temp, 3);
    assert_eq!(f.world.storm_spirit.galvanized[0].permanent, 3);
}

#[test]
fn galvanized_keeps_earned_regen_through_break_and_loses_temp_stacks_on_death() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 300);
    f.set_level_and_skills(f.hero, 10, [4, 1, 4, 1, 1]);
    let regen_base = stats_of(&f.world, f.hero).mana_regen;

    // Trigger kill credit on foe death.
    let fall = f
        .world
        .fallen_body(f.foe, f.foe, None, crate::game::DeathCause::Killed);
    f.world.on_hero_death_storm_spirit(&fall, Some(f.hero), 0);
    let regen_after_kill = stats_of(&f.world, f.hero).mana_regen;
    assert!(
        regen_after_kill > regen_base,
        "Galvanized must grant mana regen on enemy hero kill"
    );

    // Break only prevents the gain of new stacks.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.hero).mana_regen,
        regen_after_kill,
        "Break preserves Galvanized mana regen from earned stacks"
    );
    f.world
        .remove_modifiers_where(f.hero, RemovalReason::Replaced, |m| {
            m.kind.effect_id() == EffectId::BROKEN
        });
    f.world.refresh_stats();

    // Death removes temporary Galvanized charges while keeping permanent charges.
    let fall = f
        .world
        .fallen_body(f.hero, f.hero, None, crate::game::DeathCause::Killed);
    f.world.on_hero_death_storm_spirit(&fall, Some(f.foe), 0);
    let regen_after_death = stats_of(&f.world, f.hero).mana_regen;
    assert!(
        regen_after_death > regen_base && regen_after_death < regen_after_kill,
        "Death must drop temporary Galvanized charges while keeping permanent regen"
    );
}

#[test]
fn storm_spirit_talents_and_reset_teardown_work_cleanly() {
    let mut f = HeroTestFixture::new(HeroId::STORM_SPIRIT, 300);
    f.set_level_and_skills(f.hero, 25, [4, 4, 4, 3, 1]);
    let cd_before = f
        .world
        .ability_cooldown(f.hero, AbilityId::STATIC_REMNANT, 4);
    // L20L (`special_bonus_unique_storm_spirit_8`, slot 4): -1.25s Static Remnant cooldown.
    let book = f.world.abilities.get_mut(f.hero).expect("book");
    book.talents = book.talents.with(TalentSlot(4));
    let cd_after = f
        .world
        .ability_cooldown(f.hero, AbilityId::STATIC_REMNANT, 4);
    assert!(
        cd_after < cd_before,
        "L20L talent must reduce Static Remnant cooldown ({cd_before} -> {cd_after})"
    );
    assert_eq!(
        cd_after,
        ticks_of_ms(2250),
        "L20L Static Remnant cooldown should be 2.25s"
    );

    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    assert!(!f.world.storm_spirit.remnants.is_empty());
    f.world.teardown_storm_spirit(f.hero, true);
    assert!(f.world.storm_spirit.remnants.is_empty());
}

#[test]
fn drafted_galvanized_loses_main_heros_temporary_charge_when_clone_dies() {
    use AbilityId as Ab;
    let mut f = HeroTestFixture::draft(
        HeroId::STORM_SPIRIT,
        [Ab::STATIC_REMNANT, Ab::ELECTRIC_VORTEX, Ab::OVERLOAD],
        Ab::DIVIDED_WE_STAND,
    );
    let (main, foe) = (f.hero, f.foe);
    f.set_level_and_skills(main, 12, [1, 1, 1, 1]);
    f.step(1);
    let clone = f.world.linked_members(main).next().expect("drafted clone");
    f.world.kill_by_hp_removal(main, foe);
    let charges = |f: &HeroTestFixture| {
        let record = f
            .world
            .storm_spirit
            .galvanized
            .iter()
            .find(|row| row.unit == main)
            .unwrap();
        (record.temp, record.permanent)
    };
    assert_eq!(charges(&f), (1, 1));
    f.world.seats[1].respawn_left = 1;
    f.world.tick_respawns();

    f.world.kill_by_hp_removal(foe, clone);
    assert!(!f.world.alive(main));
    assert_eq!(charges(&f), (0, 1));
}

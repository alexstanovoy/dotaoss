//! Night Stalker (`npc_dota_hero_night_stalker`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target,
    Team, Vec2,
};

use crate::game::{Dispel, DispelPower, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};
use bota_core::heroes::night_stalker::data::NIGHT_STALKER_CRIPPLING_FEAR_V;

const VOID: u8 = 0;
const CRIPPLING_FEAR: u8 = 1;
const MIDNIGHT_FEAST: u8 = 2;
const DARK_ASCENSION: u8 = 4;

fn ns_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::NIGHT_STALKER, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

/// Fixed-point arithmetic of a percent bonus lands within a few raw units of the exact value.
#[track_caller]
fn assert_near(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual.raw - expected.raw).abs() <= 8,
        "{what}: {} vs expected {} (raw)",
        actual.raw,
        expected.raw
    );
}

fn set_daytime(fx: &mut HeroTestFixture) {
    fx.world.clock_shift.day = 2 * 60 * rules::TICKS_PER_SECOND;
    fx.world.refresh_stats();
    assert!(!fx.world.time_of_day().night, "precondition: daytime");
}

fn set_nighttime(fx: &mut HeroTestFixture) {
    fx.world.clock_shift.day = 0;
    fx.world.refresh_stats();
    assert!(fx.world.time_of_day().night, "precondition: nighttime");
}

#[test]
fn night_stalker_l1_stats_and_hunter_in_the_night_day_vs_night_break_scepter_talent() {
    let mut fx = ns_fixture(200);
    set_daytime(&mut fx);

    let s_day = stats_of(&fx.world, fx.hero);
    assert_eq!(s_day.damage, 63);
    assert_eq!(s_day.damage_spread, 4);
    assert_eq!(s_day.move_speed, Fixed::from_int(295));
    assert_eq!(s_day.vision, Fixed::from_int(800));
    assert_eq!(s_day.attack_range, Fixed::from_int(150));

    // At Night, Hunter in the Night grants MS%, AS, and 1800 night vision.
    set_nighttime(&mut fx);
    let s_night = stats_of(&fx.world, fx.hero);
    assert_eq!(s_night.vision, Fixed::from_int(1800));
    // bonus_movement_speed_pct_night 24 of the 295 base; bonus_attack_speed_night 38.
    assert_near(
        s_night.move_speed,
        Fixed::from_ratio(3658, 10),
        "night MS is 295 * 1.24",
    );
    // `bonus_attack_speed_night` 38 and its `hero_levelup` 2 a level (the movement speed's comes
    // every `levelup_interval` 3 levels, none yet): 40 at level 1, as real Dota shows.
    assert_eq!(
        s_night.attack_speed - s_day.attack_speed,
        Fixed::from_int(40),
        "night AS bonus"
    );

    // Break suppresses Hunter in the Night bonuses.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.world.refresh_stats();
    let s_broken = stats_of(&fx.world, fx.hero);
    assert_eq!(s_broken.move_speed, s_day.move_speed);
    assert_eq!(s_broken.attack_speed, s_day.attack_speed);
    fx.world
        .dispel(fx.hero, Dispel::Debuffs, DispelPower::Strong);
    fx.world.refresh_stats();

    // Scepter increases night MS% and AS; L15 Left talent (slot 2) grants +20% night status resist.
    let s_pre_scepter = stats_of(&fx.world, fx.hero);
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.refresh_stats();
    let s_scepter = stats_of(&fx.world, fx.hero);
    // Scepter: bonus_movement_speed_pct_night 24 + 15, bonus_attack_speed_night 38 + 70.
    assert_near(
        s_scepter.move_speed,
        Fixed::from_ratio(41005, 100),
        "scepter night MS is 295 * 1.39",
    );
    assert_eq!(
        s_scepter.attack_speed - s_pre_scepter.attack_speed,
        Fixed::from_int(70),
        "scepter adds 70 night AS"
    );

    fx.set_level_and_skills(fx.hero, 15, [4, 4, 4, 1, 2]);
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(2)));
    fx.world.refresh_stats();
    let s_sr = stats_of(&fx.world, fx.hero);
    assert_eq!(
        s_sr.status_resist_bp, 2000,
        "talent: bonus_status_resist_night 20%"
    );
}

fn assert_shard_void_bkb_and_lotus(fx: &mut HeroTestFixture) {
    grant_shard(&mut fx.world, fx.hero);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[VOID as usize].cooldown = 0;
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.refresh_stats();
    fx.use_item(1, 1, Target::None);
    fx.step(1);
    assert!(fx.world.is_debuff_immune(fx.foe));

    let bkb_stats = stats_of(&fx.world, fx.foe);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(VOID), Target::Unit(wire_id(fx.foe)))
    );
    // Linken’s adds 17 INT to Pudge’s 16. Avatar cuts the remaining 70.875% by 60%.
    assert_eq!(
        fx.step_hits_of(1, fx.foe, bota_proto::Inflictor::Ability(AbilityId::VOID)),
        [91]
    );
    let after = stats_of(&fx.world, fx.foe);
    assert_eq!(
        (after.move_speed, after.attack_speed),
        (bkb_stats.move_speed, bkb_stats.attack_speed),
        "BKB must suppress Void movement and attack slow debuffs"
    );
    assert!(!fx.world.held(fx.foe), "BKB must suppress Void ministun");

    fx.world.abilities.get_mut(fx.hero).unwrap().slots[VOID as usize].cooldown = 0;
    fx.world.mana.get_mut(fx.hero).unwrap().mana = stats_of(&fx.world, fx.hero).max_mana;
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LOTUS_ORB);
    fx.world.refresh_stats();
    fx.use_item_on(1, 2, fx.foe);
    fx.step(1);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(VOID), Target::Unit(wire_id(fx.foe)))
    );
    assert_eq!(
        fx.step_hits(1, fx.hero),
        Vec::<i32>::new(),
        "Shard AoE Void must NOT trigger Lotus Orb reflection"
    );
    assert!(!fx.has_effect(fx.hero, EffectId::NIGHT_STALKER_VOID));
}

#[test]
fn void_day_vs_night_ministun_slow_bkb_linkens_shard_aoe_and_talent() {
    let mut fx = ns_fixture(300);
    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 1, 0]);

    // Daytime: deals Magical damage, applies slow for 1.25s, NO ministun.
    set_daytime(&mut fx);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(VOID), Target::Unit(wire_id(fx.foe)))
    );
    // Rank-four Void deals 320 Magical through 27% resistance.
    assert_eq!(
        fx.step_hits_of(1, fx.foe, bota_proto::Inflictor::Ability(AbilityId::VOID)),
        [234]
    );
    assert!(fx.has_effect(fx.foe, EffectId::NIGHT_STALKER_VOID));
    assert!(
        !fx.has_effect(fx.foe, EffectId::STUNNED),
        "Daytime Void must not ministun"
    );

    // Linken's Sphere blocks single-target Void.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[VOID as usize].cooldown = 0;
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx.world.refresh_stats();
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(VOID), Target::Unit(wire_id(fx.foe)))
    );
    assert_eq!(
        fx.step_hits(1, fx.foe),
        Vec::<i32>::new(),
        "Linken's must block Void"
    );
    assert!(!fx.has_effect(fx.foe, EffectId::NIGHT_STALKER_VOID));

    // Nighttime: applies 0.1s ministun + longer slow.
    set_nighttime(&mut fx);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[VOID as usize].cooldown = 0;
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(VOID), Target::Unit(wire_id(fx.foe)))
    );
    fx.step(1);
    assert!(fx.has_effect(fx.foe, EffectId::NIGHT_STALKER_VOID));
    assert!(
        fx.has_effect(fx.foe, EffectId::STUNNED),
        "Nighttime Void must ministun"
    );

    // L10 Right talent (slot 1): -1s Void cooldown (8s -> 7s = 210 ticks).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(1)));
    let cd = fx.world.ability_cooldown(fx.hero, AbilityId::VOID, 4);
    assert_eq!(cd, 7 * rules::TICKS_PER_SECOND);

    assert_shard_void_bkb_and_lotus(&mut fx);
}

#[test]
fn crippling_fear_aura_silence_bkb_magical_dps_and_talents() {
    let mut fx = ns_fixture(200);
    fx.set_level_and_skills(fx.hero, 20, [0, 4, 0, 1, 0]);
    set_nighttime(&mut fx);

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(CRIPPLING_FEAR), Target::None)
    );
    fx.step(1);
    assert!(fx.has_effect(fx.hero, EffectId::CRIPPLING_FEAR_AURA));
    assert!(fx.has_effect(fx.foe, EffectId::CRIPPLING_FEAR));
    assert!(fx.world.silenced(fx.foe));

    // Rank-four Crippling Fear deals 40 Magical per second at 0.1 s intervals.
    assert_eq!(
        fx.step_hits_of(
            30,
            fx.foe,
            bota_proto::Inflictor::Ability(AbilityId::CRIPPLING_FEAR)
        ),
        [3; 10]
    );

    // 7.42 BKB: BKB blocks the silence debuff, but magical DPS still hits!
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.refresh_stats();
    fx.use_item(1, 0, Target::None);
    fx.step(1);
    // Avatar reduces each 4 Magical pulse by another 60% after 27% resistance.
    assert_eq!(
        fx.step_hits_of(
            30,
            fx.foe,
            bota_proto::Inflictor::Ability(AbilityId::CRIPPLING_FEAR)
        ),
        [2; 10]
    );
    assert!(
        !fx.world.silenced(fx.foe),
        "BKB must block Crippling Fear silence"
    );

    // L10 Left talent (+15 DPS, slot 0) and L20 Right talent (+75 radius, slot 5).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(5)));
    let dps = fx
        .world
        .lv_int(fx.hero, &NIGHT_STALKER_CRIPPLING_FEAR_V.dps, 3);
    let rad = fx
        .world
        .lv_int(fx.hero, &NIGHT_STALKER_CRIPPLING_FEAR_V.radius, 3);
    assert_eq!(dps, 55);
    assert_eq!(rad, 425);
}

#[test]
fn crippling_fear_silence_lingers_dormant_under_avatar_and_resumes_outside_the_aura() {
    let mut fx = ns_fixture(200);
    fx.set_level_and_skills(fx.hero, 1, [0, 1, 0, 0, 0]);
    set_nighttime(&mut fx);
    fx.world.put_modifier(
        fx.foe,
        crate::game::Modifier::new(ModifierKind::SpellImmunity, Some(fx.foe), None, None),
    );
    fx.world.refresh_stats();
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(CRIPPLING_FEAR), Target::None)
    );
    fx.step(1);
    assert!(
        fx.has_effect(fx.foe, EffectId::CRIPPLING_FEAR),
        "the aura keeps refreshing its silence on an immune enemy"
    );
    assert!(
        !fx.world.silenced(fx.foe),
        "Avatar keeps the silence dormant"
    );

    // Build 6997: the target leaves the aura under Avatar, Avatar ends a
    // tick later, and the lingering silence takes hold outside the radius.
    let outside = fx.pos(fx.hero) + Vec2::from_ints(1200, 0);
    fx.world.transform.get_mut(fx.foe).expect("foe").pos = outside;
    fx.step(1);
    fx.world
        .take_modifier(fx.foe, ModifierKind::SpellImmunity, Some(fx.foe));
    fx.step(1);
    assert!(
        fx.world.silenced(fx.foe),
        "the lingering silence resumes after Avatar"
    );
    fx.step(15);
    assert!(
        !fx.world.silenced(fx.foe),
        "the silence ends with its 0.5 s linger"
    );
}

#[test]
fn midnight_feast_devours_creep_heals_on_attack_and_respects_break() {
    let mut fx = ns_fixture(200);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 4, 1, 0]);

    // Hurt Night Stalker and drain mana.
    let max_hp = stats_of(&fx.world, fx.hero).max_hp;
    let max_mp = stats_of(&fx.world, fx.hero).max_mana;
    fx.world.health.get_mut(fx.hero).unwrap().hp = max_hp * Fixed::from_ratio(40, 100);
    fx.world.mana.get_mut(fx.hero).unwrap().mana = max_mp * Fixed::from_ratio(40, 100);

    // Passive attack heal on attack landed.
    let hp_before_atk = fx.hp(fx.hero);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(
        fx.hp(fx.hero) > hp_before_atk,
        "Midnight Feast passive must heal on attack landed"
    );

    // Break suppresses passive attack heal.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.world.refresh_stats();
    let hp_broken = fx.hp(fx.hero).to_int();
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(
        fx.hp(fx.hero).to_int() <= hp_broken + 2,
        "Break must suppress Midnight Feast passive attack heal"
    );
    fx.world
        .dispel(fx.hero, Dispel::Debuffs, DispelPower::Strong);
    fx.world.refresh_stats();

    // Active devour on enemy lane creep: blocked during Daytime, rejects Ancient creeps,
    // and succeeds during Night (killing it and restoring HP & Mana).
    let hero_pos = fx.pos(fx.hero);
    let creep = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: hero_pos.x + rules::units(100),
            y: hero_pos.y,
        },
    );
    let ancient_creep = fx.world.spawn_unit(
        &bota_core::heroes::warlock::WARLOCK_GOLEM_UNITS[0],
        Team::Dire,
        Vec2 {
            x: hero_pos.x - rules::units(100),
            y: hero_pos.y,
        },
    );
    fx.world.refresh_stats();
    fx.world.refresh_sight();

    set_daytime(&mut fx);
    assert!(
        !fx.world.begin_ability(
            fx.hero,
            AbilitySlot(MIDNIGHT_FEAST),
            Target::Unit(wire_id(creep)),
        ),
        "Midnight Feast active devour must only work at Night"
    );

    set_nighttime(&mut fx);
    assert!(
        !fx.world.begin_ability(
            fx.hero,
            AbilitySlot(MIDNIGHT_FEAST),
            Target::Unit(wire_id(ancient_creep)),
        ),
        "Midnight Feast must reject Ancient creeps"
    );

    let hp_pre_eat = fx.hp(fx.hero).to_int();
    let mp_pre_eat = fx.world.mana.get(fx.hero).unwrap().mana.to_int();
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(MIDNIGHT_FEAST),
        Target::Unit(wire_id(creep)),
    ));
    fx.step(1);
    assert!(
        !fx.world.alive(creep),
        "Midnight Feast must kill target creep"
    );
    assert!(
        fx.hp(fx.hero).to_int() > hp_pre_eat + 50,
        "Midnight Feast must restore HP"
    );
    assert!(
        fx.world.mana.get(fx.hero).unwrap().mana.to_int() > mp_pre_eat + 20,
        "Midnight Feast must restore Mana"
    );
}

#[test]
fn dark_ascension_forces_night_flying_bonus_damage_scepter_refresh_and_reset_teardown() {
    let mut fx = ns_fixture(250);
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 1, 3]);
    set_daytime(&mut fx);

    let dmg_before = stats_of(&fx.world, fx.hero).damage;
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[VOID as usize].cooldown = 200;
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[CRIPPLING_FEAR as usize].cooldown = 200;

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(DARK_ASCENSION), Target::None)
    );
    fx.step(1);
    assert!(
        fx.world.time_of_day().night,
        "Dark Ascension must force artificial Night during Daytime"
    );
    assert!(fx.has_effect(fx.hero, EffectId::DARK_ASCENSION));
    let s_dark = stats_of(&fx.world, fx.hero);
    assert_eq!(
        s_dark.damage,
        dmg_before + 150,
        "Dark Ascension must grant bonus_damage 150 at level 3"
    );
    assert!(
        s_dark.flies,
        "Dark Ascension must grant flying movement/vision"
    );
    // Dota 7.42a: Scepter resets basic cooldowns on hero kill, NOT on Dark Ascension cast.
    assert!(
        fx.world.abilities.get(fx.hero).unwrap().slots[VOID as usize].cooldown > 150,
        "Scepter Dark Ascension cast must NOT reset Void cooldown"
    );
    assert!(
        fx.world.abilities.get(fx.hero).unwrap().slots[CRIPPLING_FEAR as usize].cooldown > 150,
        "Scepter Dark Ascension cast must NOT reset Crippling Fear cooldown"
    );
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[DARK_ASCENSION as usize].cooldown = 500;
    fx.world.immortal_heroes = false;
    fx.world.health.get_mut(fx.foe).unwrap().hp = Fixed::from_int(10);
    fx.world.push_hit(
        Some(fx.hero),
        fx.foe,
        100,
        bota_proto::DamageKind::Pure,
        None,
    );
    fx.step(1);
    assert_eq!(
        fx.world.abilities.get(fx.hero).unwrap().slots[VOID as usize].cooldown,
        0,
        "Scepter hero kill must reset Void cooldown"
    );
    assert_eq!(
        fx.world.abilities.get(fx.hero).unwrap().slots[CRIPPLING_FEAR as usize].cooldown,
        0,
        "Scepter hero kill must reset Crippling Fear cooldown"
    );
    assert!(
        fx.world.abilities.get(fx.hero).unwrap().slots[DARK_ASCENSION as usize].cooldown > 400,
        "Scepter hero kill must NOT reset Dark Ascension ultimate cooldown"
    );

    // L25 Left talent (slot 6): -35s Dark Ascension cooldown (130s -> 95s).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(6)));
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, AbilityId::DARK_ASCENSION, 3),
        95 * rules::TICKS_PER_SECOND
    );

    // ResetHero cleanly tears down Dark Ascension and reverts forced Night back to Daytime.
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    fx.world.refresh_stats();
    assert!(
        !fx.world.time_of_day().night,
        "ResetHero must clear Dark Ascension forced Night"
    );
}

#[test]
fn night_stalker_abilities_work_in_ability_draft_on_another_hero() {
    // Draft Hunter in the Night + Void onto Axe's hero body (no HeroId::NIGHT_STALKER!).
    let mut fx = HeroTestFixture::new(HeroId::AXE, 250);
    set_daytime(&mut fx);
    let ms_day = stats_of(&fx.world, fx.hero).move_speed;
    {
        let book = fx.world.abilities.get_mut(fx.hero).unwrap();
        book.slots[0].id = AbilityId::VOID;
        book.slots[0].level = 4;
        book.slots[1].id = AbilityId::HUNTER_IN_THE_NIGHT;
        book.slots[1].level = 1;
    }
    set_nighttime(&mut fx);
    let ms_night = stats_of(&fx.world, fx.hero).move_speed;
    // Axe moves at 315; Hunter in the Night adds 24% of it.
    assert_eq!(ms_day, Fixed::from_int(315));
    assert_near(
        ms_night,
        Fixed::from_ratio(3906, 10),
        "Hunter in the Night must work on any hero body in Ability Draft",
    );

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(0), Target::Unit(wire_id(fx.foe)),)
    );
    // Drafted rank-four Void still deals 320 Magical through 27% resistance.
    assert_eq!(
        fx.step_hits_of(1, fx.foe, bota_proto::Inflictor::Ability(AbilityId::VOID)),
        [234]
    );
    assert!(fx.has_effect(fx.foe, EffectId::STUNNED));
}

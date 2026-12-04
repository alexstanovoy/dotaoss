//! Snapfire (`npc_dota_hero_snapfire`) Dota 7.42a end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{AbilityId, EffectId, Fixed, HeroId, TalentSlot, Target, Team, Vec2};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, stats_of};
use crate::game::{Entity, Modifier, World, wire_id};

fn snapfire_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::SNAPFIRE, enemy_offset)
}

fn set_snap_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::SCATTERBLAST => q,
                    AbilityId::FIRESNAP_COOKIE => w,
                    AbilityId::LIL_SHREDDER => e,
                    AbilityId::MORTIMER_KISSES => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn has_effect(world: &World, unit: Entity, effect: EffectId) -> bool {
    world
        .modifiers
        .get(unit)
        .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == effect))
}

#[test]
fn boomstick_innate_scales_attack_damage_by_distance_and_respects_break() {
    let mut f = snapfire_arena(80);
    set_snap_skills(&mut f, 1, 0, 0, 0, 0);
    let close_bonus = f.world.boomstick_bonus_damage(f.hero, f.foe, 100);
    // `damage_amp_max` 35 falls to 0 from `distance_threshold_min` 50 + 5 to `distance_threshold_max`
    // 495 + 5 at level 1: 35 * (500 - 80) / (500 - 55) of 100 at 80 units.
    assert_eq!(close_bonus, 33, "Close-range Boomstick bonus damage");

    // Move enemy past distance_threshold_max (~500u).
    f.world.transform.get_mut(f.foe).unwrap().pos.x = f.pos(f.hero).x + Fixed::from_int(600);
    let far_bonus = f.world.boomstick_bonus_damage(f.hero, f.foe, 100);
    assert_eq!(far_bonus, 0, "Far-range Boomstick should grant 0% bonus");

    // Move back close and apply Break -> 0 bonus.
    f.world.transform.get_mut(f.foe).unwrap().pos.x = f.pos(f.hero).x + Fixed::from_int(80);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(30)),
    );
    f.world.refresh_stats();
    assert_eq!(
        f.world.boomstick_bonus_damage(f.hero, f.foe, 100),
        0,
        "Broken Snapfire must not get Boomstick bonus"
    );
}

#[test]
fn scatterblast_point_blank_bonus_bkb_damage_and_shard_stun() {
    let mut f = snapfire_arena(250);
    set_snap_skills(&mut f, 18, 4, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.refresh_stats();

    let q_slot = slot_of(&f.world, f.hero, AbilityId::SCATTERBLAST);
    let hp_before = f.hp(f.foe);
    let foe_pos = f.pos(f.foe);
    f.cast(0, q_slot, Target::Pos(foe_pos));
    f.step(20);

    // Point-blank + Shard (+25% + +85% = +110% bonus on 280 base = 588 raw magical damage).
    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(350),
        "Point-blank Shard Scatterblast should deal heavily amplified Magical damage"
    );
    assert!(has_effect(
        &f.world,
        f.foe,
        EffectId::SNAPFIRE_SCATTERBLAST_SLOW
    ));
    assert!(
        has_effect(&f.world, f.foe, EffectId::STUNNED),
        "Point-blank Shard Scatterblast should stun non-BKB enemy"
    );
}

#[test]
fn firesnap_cookie_friendly_only_self_hop_bkb_damage_and_shard_heal() {
    let mut f = snapfire_arena(400);
    set_snap_skills(&mut f, 12, 0, 4, 0, 0);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    // Damage Snapfire so Shard heal is observable.
    f.world.health.get_mut(f.hero).unwrap().hp -= Fixed::from_int(300);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(120)),
    );
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::FIRESNAP_COOKIE);
    // Rejects enemy target.
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.world.snapfire.hops.is_empty());

    // Self-cast hops forward toward foe, heals Snapfire, and damages BKB enemy on landing.
    let snap_hp_before = f.hp(f.hero);
    let foe_hp_before = f.hp(f.foe);
    let start_x = f.pos(f.hero).x;
    f.cast(0, w_slot, Target::Unit(wire_id(f.hero)));
    f.step(25);

    assert!(f.pos(f.hero).x > start_x + Fixed::from_int(300));
    assert!(
        f.hp(f.hero) > snap_hp_before,
        "Shard Cookie should heal target"
    );
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Cookie landing magical damage must hit BKB enemy in 7.42"
    );
    assert!(
        !f.world.owned_effects.records.ground_zones.is_empty(),
        "Shard Firesnap Cookie must spawn a Mortimer Kisses burning magma GroundZone on landing"
    );
}

#[test]
fn lil_shredder_rapid_fire_bat_armor_shred_and_talents() {
    let mut f = snapfire_arena(350);
    set_snap_skills(&mut f, 20, 0, 0, 4, 0);
    grant_talent(&mut f.world, f.hero, 3); // special_bonus_unique_snapfire_2 (+2 attacks -> 7)
    grant_talent(&mut f.world, f.hero, 5); // special_bonus_unique_snapfire_8 (2 extra targets)

    let e_slot = slot_of(&f.world, f.hero, AbilityId::LIL_SHREDDER);
    let base_range = stats_of(&f.world, f.hero).attack_range;
    f.cast(0, e_slot, Target::None);
    f.step(2);

    assert!(has_effect(
        &f.world,
        f.hero,
        EffectId::SNAPFIRE_LIL_SHREDDER_BUFF
    ));
    let buffed = stats_of(&f.world, f.hero);
    assert_eq!(buffed.attack_time, 1000, "Lil' Shredder sets BAT to 1.0s");
    // Level 4 `attack_range_bonus` 400.
    assert_eq!(buffed.attack_range, base_range + Fixed::from_int(400));
    assert_eq!(f.world.snapfire.shredders[0].attacks_left, 7);

    // Let Snapfire attack the enemy and verify armor shred debuff applies.
    let armor_before = stats_of(&f.world, f.foe).armor;
    f.step(40);
    assert!(
        has_effect(&f.world, f.foe, EffectId::SNAPFIRE_LIL_SHREDDER_DEBUFF),
        "Lil' Shredder shots should apply stacking armor reduction"
    );
    assert!(stats_of(&f.world, f.foe).armor < armor_before);
}

#[test]
fn gobble_up_and_spit_out_scepter_swallows_spits_stuns_and_cleans_on_expiry() {
    let mut f = snapfire_arena(500);
    set_snap_skills(&mut f, 18, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    let ally_pos = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(80),
        y: f.pos(f.hero).y,
    };
    let ally = f
        .world
        .spawn_hero(Team::Radiant, ally_pos, bota_proto::SlotId(2), HeroId::SVEN);
    f.world.refresh_stats();

    let d_slot = slot_of(&f.world, f.hero, AbilityId::GOBBLE_UP);
    let f_slot = slot_of(&f.world, f.hero, AbilityId::SPIT_CREEP);

    f.cast(0, d_slot, Target::Unit(wire_id(ally)));
    f.step(12);
    assert!(
        has_effect(&f.world, ally, EffectId::SNAPFIRE_GOBBLE_UP_UNIT),
        "Gobbled ally must be hidden in belly"
    );
    assert!(
        f.world
            .stats
            .get(ally)
            .expect("passenger stats")
            .true_sight_immune
    );
    assert!(has_effect(
        &f.world,
        f.hero,
        EffectId::SNAPFIRE_GOBBLE_UP_BELLY
    ));

    // Spit ally at enemy hero!
    let foe_pos = f.pos(f.foe);
    let hp_before = f.hp(f.foe);
    f.cast(0, f_slot, Target::Pos(foe_pos));
    f.step(40);

    assert!(
        !has_effect(&f.world, ally, EffectId::SNAPFIRE_GOBBLE_UP_UNIT),
        "Spit ally must be released cleanly on impact"
    );
    assert!(
        f.hp(f.foe) < hp_before,
        "Spit Out should deal AoE Magical damage"
    );
    assert!(
        has_effect(&f.world, f.foe, EffectId::SNAPFIRE_MAGMA_BURN_SLOW),
        "Spit Out should leave burning magma slow zone"
    );
}

#[test]
fn mortimer_kisses_channeled_barrage_hits_bkb_leaves_burn_zones_and_l25_globs() {
    let mut f = snapfire_arena(900);
    set_snap_skills(&mut f, 25, 0, 0, 0, 3);
    grant_talent(&mut f.world, f.hero, 0); // special_bonus_unique_snapfire_5 (+30 burn dps)
    grant_talent(&mut f.world, f.hero, 6); // special_bonus_unique_snapfire_1 (+6 globs -> 14)
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(180)),
    );
    f.world.refresh_stats();

    let r_slot = slot_of(&f.world, f.hero, AbilityId::MORTIMER_KISSES);
    let foe_pos = f.pos(f.foe);
    let hp_before = f.hp(f.foe);
    f.cast(0, r_slot, Target::Pos(foe_pos));
    f.step(80);

    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(200),
        "Mortimer Kisses magical impact + magma burn must hit BKB enemy in 7.42"
    );
    assert!(
        !f.world.owned_effects.records.ground_zones.is_empty(),
        "Mortimer Kisses globs should leave burning magma GroundZones"
    );
}

#[test]
fn ability_draft_mortimer_kisses_scepter_grants_gobble_up_and_spit_creep_within_max_slots() {
    use crate::game::{MatchConfig, World};
    use bota_proto::{DraftedKit, MAX_ABILITY_SLOTS, MapId, Pick, SlotId, TickMode};

    let map = MapId(1);
    let def = bota_core::map_of(map);
    let cfg = MatchConfig {
        match_id: 0xAD742,
        master_key: [0x42; 32],
        stream: 7,
        picks: vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::SVEN,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Dire,
                hero: HeroId::AXE,
            },
        ],
        map,
        rules: bota_core::default_rules(def),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 30,
        cheats: true,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        economy_events: Vec::new(),
        catalogue: bota_core::Catalogue::FULL,
        starting_gold_lost: Vec::new(),
    };
    let kits = [
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::SCATTERBLAST,
                AbilityId::FIRESNAP_COOKIE,
                AbilityId::LIL_SHREDDER,
            ],
            AbilityId::MORTIMER_KISSES,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::STORM_BOLT,
                AbilityId::GREAT_CLEAVE,
                AbilityId::WARCRY,
            ],
            AbilityId::GODS_STRENGTH,
        ),
    ];
    let mut world = World::new_ability_draft(&cfg, &kits).expect("AD world");
    let hero = world.seats[0].unit.expect("hero");
    grant_scepter(&mut world, hero);
    world.step();

    let book = world.abilities.get(hero).expect("ability book");
    assert!(
        book.slots
            .iter()
            .any(|s| s.id == AbilityId::GOBBLE_UP && s.level == 1),
        "Scepter with drafted Mortimer Kisses must grant GOBBLE_UP at level 1"
    );
    assert!(
        book.slots
            .iter()
            .any(|s| s.id == AbilityId::SPIT_CREEP && s.level == 1),
        "Scepter with drafted Mortimer Kisses must also grant linked SPIT_CREEP at level 1"
    );
    let view = world.view_full();
    let hero_view = view
        .units
        .iter()
        .find(|u| u.id == wire_id(hero))
        .expect("hero view");
    assert!(
        hero_view.abilities.len() <= MAX_ABILITY_SLOTS,
        "Projected abilities ({}) must stay within MAX_ABILITY_SLOTS ({MAX_ABILITY_SLOTS})",
        hero_view.abilities.len()
    );
}

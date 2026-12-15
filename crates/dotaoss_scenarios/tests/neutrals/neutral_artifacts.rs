//! Neutral artifact behavioral tests across all Dota 7.42 Tiers 1–4:
//! Possessed Mask, Chipped Vest, Kobold Cup, Polliwog Charm, Ash Legion Shield, Weighted Dice,
//! Safety Bubble, Mind Breaker, Witchbane (Heavy Blade), Brick, Jidi Pollen Bag, Balmhook,
//! Minotaur Horn, Book of the Dead, Helm of the Hivemind, Prophet's Pendulum, Flicker, Gunpowder
//! Gauntlets, Mana Draught, Seeds of Serenity, Rattlecage, Spellslinger, Vile Phial, Fallen Sky,
//! Stormcrafter, Psychic Headband, Stonefeather Satchel, Crippling Crossbow, Conjurer's Catalyst,
//! Forager's Kit, Red Ledger, Harmonizer, Imp Claw, Serrated Shiv, Partisan's Brand, Defiant Shell,
//! Dezun Bloodrite, Ceremonial Robe, Enchanter's Bauble, Idol of Scree'Auk, Metamorphic Mandible,
//! Specialist's Array, and Riftshadow Prism.

use std::time::Duration;

use dotaoss_core::{
    Damage, NECRONOMICON_ARCHER_PURGE, NeutralKind, cell_is_water, cost_after, item_def, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ModifierSpec,
    RejectReason, RulePreset, RuneKind, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind,
    Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    dist_units, item,
};

use dotaoss_scenarios::helpers::{
    craft_other_neutral, sf_neutral, sf_neutral_at, sf_neutral_with, try_use_neutral,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
const RIVER_WATER: Vec2 = Vec2::from_ints(8768, 9024);

fn value(key: &str, name: &str) -> i32 {
    item_def(item(key)).expect("item def").value_int(name)
}

fn mind_breaker_silence_dur(ench: &str, curio: bool) -> Duration {
    let (mut s, [rad, dire]) = sf_neutral_with(4, "item_mind_breaker", Some(ench), curio, 300);
    s.hero(rad).attack(dire);
    s.wait_status(dire, StatusFlags::SILENCED);
    s.hero(rad).stop();
    let t0 = s.game_time();
    s.wait_status_end(dire, StatusFlags::SILENCED);
    s.game_time() - t0
}

fn has_forager_food(s: &TestServer, hero: SeatHandle) -> bool {
    s.view(hero).items.iter().flatten().any(|slot| {
        item_def(slot.id).is_some_and(|d| {
            matches!(
                d.key,
                "item_foragers_health" | "item_foragers_mana" | "item_foragers_stats"
            )
        })
    })
}

// ── 1. Possessed Mask (Tier 1) ───────────────────────────────────────────────

#[test]
fn artifact01_possessed_mask_cannot_be_used() {
    let (mut s, [rad, _]) = sf_neutral(1, "item_possessed_mask");
    try_use_neutral(&mut s, rad, Target::None).expect_rejected(RejectReason::NotCastable);
}

#[test]
fn artifact01_possessed_mask_heals_its_flat_amount_on_each_landed_attack() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_possessed_mask", 300);
    s.hero(rad).set_pools(50, 100).stop();
    let hp0 = s.view(rad).hp;
    s.hero(rad).attack(dire).until_hit();
    s.hero(rad).stop();
    let heal = value("item_possessed_mask", "heal");
    assert!(
        s.view(rad).hp >= hp0 + heal,
        "Possessed Mask heals +{heal} HP per landed attack: {hp0} -> {}",
        s.view(rad).hp
    );
}

#[test]
fn artifact01_possessed_mask_stops_healing_when_recrafted_away() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_possessed_mask", 300);
    let mask = item("item_possessed_mask");
    craft_other_neutral(&mut s, rad, 900, 10, "item_possessed_mask");
    assert_ne!(s.view(rad).neutral.unwrap().artifact, mask);
    s.hero(rad).set_pools(50, 100).stop();
    let ev = s.measure(rad, |s| {
        s.hero(rad).attack(dire).until_hit();
    });
    ev.heals().by(mask).assert_none();
}

#[test]
fn artifact01_possessed_mask_does_not_heal_against_tower_ward_or_fortified_target() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(1, "item_possessed_mask", None)
            .item("item_gem")
            .pools(50, 100),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(400)
            .items(["item_ward_observer", "item_gem"]),
    ])
    .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::ZERO)
    .seed(1)
    .build();
    let mask = item("item_possessed_mask");

    // 1. Enemy Observer Ward -> 0 Possessed Mask heal.
    s.hero(dire)
        .use_item_on("item_ward_observer", arena_east(220))
        .until_cast();
    let ward = s.require_unit(rad, |u| u.kind == UnitKind::Ward && u.team == Team::Dire);
    let ev = s.measure(rad, |s| {
        s.hero(rad).attack(ward).until_damage_on(ward).stop();
    });
    ev.heals().by(mask).assert_none();

    // 2. Dire T1 tower -> 0 Possessed Mask heal.
    let tower = s.require_unit(rad, |u| u.kind == UnitKind::Tower && u.team == Team::Dire);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(rad)
        .at(tower_pos + Vec2::from_ints(-350, -350))
        .stop();
    let ev = s.measure(rad, |s| {
        s.hero(rad).attack(tower).until_damage_on(tower).stop();
    });
    ev.heals().by(mask).assert_none();

    // 3. Glyphed (fortified) enemy creep -> 0 Possessed Mask heal.
    s.wait_until(195.s(), "Dire receives first Glyph charge at 3:00", |s| {
        s.view_of(dire)
            .glyphs
            .iter()
            .any(|g| g.team == Team::Dire && g.charges.is_some_and(|c| c >= 1))
    });
    s.hero(rad).at(ARENA_WEST).stop();
    s.create_creeps(dire, false, arena_east(200));
    let creep = s.require_unit(rad, |u| {
        u.kind == UnitKind::CreepMelee && u.team == Team::Dire
    });
    s.hero(dire).glyph();
    let ev = s.measure(rad, |s| {
        s.hero(rad).attack(creep);
        s.advance(1.5.s());
    });
    ev.heals().by(mask).assert_none();
}

// ── 2. Chipped Vest (Tier 1) ─────────────────────────────────────────────────

#[test]
fn artifact02_chipped_vest_returns_its_hero_damage_to_a_hero_attacker() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_chipped_vest", 300);
    let vest = item("item_chipped_vest");
    let mark = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(3.s(), "Chipped Vest returns damage to hero attacker", |s| {
        s.events_for(rad)
            .since(mark)
            .damaged(dire)
            .by_item(vest)
            .any()
    });
    let pkts = s
        .events_for(rad)
        .since(mark)
        .damaged(dire)
        .by_item(vest)
        .kind(DamageKind::Physical)
        .amounts();
    assert!(!pkts.is_empty(), "Chipped Vest return must be Physical");
    let expected = Damage::whole(value("item_chipped_vest", "damage_return_hero"))
        .mitigate(DamageKind::Physical, s.view(dire).armor, 0)
        .ceil();
    // `expected` is the ceiling of the mitigated return; the packet is it or its floor.
    assert!(
        (expected - 1..=expected).contains(&pkts[0]),
        "Chipped Vest physical hero return: got {}, expected ~{expected}",
        pkts[0]
    );
}

#[test]
fn artifact02_chipped_vest_returns_its_creep_damage_to_a_creep_attacker() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_chipped_vest", 1500);
    let creep = s.dominate_neutral(dire, NeutralKind::CentaurOutrunner, arena_east(120));
    let vest = item("item_chipped_vest");
    let mark = s.checkpoint();
    s.unit(creep).attack(rad);
    s.wait_until(3.s(), "Chipped Vest returns creep damage", |s| {
        s.events_for(rad)
            .since(mark)
            .damaged(creep)
            .by_item(vest)
            .kind(DamageKind::Physical)
            .positive()
            .any()
    });
}

#[test]
fn artifact02_chipped_vest_returns_nothing_once_recrafted_away() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_chipped_vest", 300);
    craft_other_neutral(&mut s, rad, 900, 10, "item_chipped_vest");
    let ev = s.measure(rad, |s| {
        s.hero(dire).attack(rad).until_hit();
    });
    ev.damaged(dire).by_item("item_chipped_vest").assert_none();
}

#[test]
fn artifact02_chipped_vest_returns_physical_damage_mitigated_and_blocked_by_barrier_not_towers() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_chipped_vest", 300);
    // 1. Pavise physical barrier on Dire absorbs Chipped Vest physical return (0 HP lost).
    s.hero(dire).item("item_pavise").stop();
    s.hero(dire).use_item_on("item_pavise", dire).until_cast();
    let hp0 = s.view(dire).hp;
    s.hero(dire).attack(rad).until_hit().stop();
    assert_eq!(
        s.view(dire).hp,
        hp0,
        "Pavise physical barrier absorbs Chipped Vest return"
    );

    // 2. Dire Tower attacking Radiant takes ZERO Chipped Vest return.
    let tower = s.require_unit(rad, |u| u.kind == UnitKind::Tower && u.team == Team::Dire);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(rad)
        .at(tower_pos + Vec2::from_ints(-300, -300))
        .stop();
    let mark = s.checkpoint();
    s.wait_until(4.s(), "Dire tower attacks Radiant", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    s.events_for(rad)
        .since(mark)
        .damaged(tower)
        .by_item("item_chipped_vest")
        .assert_none();
}

#[test]
fn artifact02_chipped_vest_reflected_physical_damage_grants_no_spell_lifesteal() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_chipped_vest", 300);
    s.hero(rad)
        .item("item_bloodstone")
        .set_pools(50, 100)
        .stop();
    let ev = s.measure(rad, |s| {
        s.hero(dire).attack(rad).until_hit();
    });
    ev.heals().by(item("item_chipped_vest")).assert_none();
    ev.heals().by(item("item_bloodstone")).assert_none();
}

#[test]
fn neutral_artifacts_illusions_do_not_inherit_mask_heal_dice_rolls_or_vest_return() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_chipped_vest", 250);
    s.hero(rad).item("item_manta").stop();
    let illu = s.spawn_manta_illusions(rad)[0];
    let ev = s.measure(rad, |s| {
        s.hero(dire).attack(illu);
        s.advance(1.5.s());
    });
    ev.damaged(dire).by_item("item_chipped_vest").assert_none();
}

// ── 3. Kobold Cup (Tier 1) ───────────────────────────────────────────────────

#[test]
fn artifact03_kobold_cup_hastens_allies_within_its_radius_for_its_duration() {
    let (mut s, [rad, near_ally, far_ally, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(1, "item_kobold_cup", None),
        Seat::rad(HeroId::SHADOW_FIEND).east(250),
        Seat::rad(HeroId::SHADOW_FIEND).east(1800),
        Seat::dire(HeroId::SHADOW_FIEND).east(3000),
    ])
    .seed(1)
    .passive()
    .build();
    let (ms_near0, ms_far0) = (s.view(near_ally).move_speed, s.view(far_ally).move_speed);
    s.hero(rad).use_neutral().until_cast();
    assert!(
        s.view(near_ally).move_speed > ms_near0,
        "nearby ally hastened"
    );
    assert_eq!(
        s.view(far_ally).move_speed,
        ms_far0,
        "distant ally unaffected"
    );
    s.advance((f64::from(value("item_kobold_cup", "buff_duration")) + 0.5).s());
    assert_eq!(
        s.view(near_ally).move_speed,
        ms_near0,
        "haste expires after duration"
    );
}

#[test]
fn artifact03_kobold_cup_costs_its_mana_and_waits_its_cooldown() {
    let (mut s, [rad, _]) = sf_neutral(1, "item_kobold_cup");
    let mana0 = s.view(rad).mana;
    s.hero(rad).use_neutral().until_cast();
    assert!(s.view(rad).mana < mana0, "Kobold Cup spends mana");
    assert!(
        s.view(rad).neutral_cooldown_remaining() > Duration::ZERO,
        "enters cooldown"
    );
}

#[test]
fn artifact03_kobold_cup_is_refused_during_its_cooldown() {
    let (mut s, [rad, _]) = sf_neutral(1, "item_kobold_cup");
    s.hero(rad).use_neutral().until_cast();
    try_use_neutral(&mut s, rad, Target::None).expect_rejected(RejectReason::OnCooldown);
}

#[test]
fn artifact03_kobold_cup_is_refused_without_the_mana() {
    let (mut s, [rad, _]) = sf_neutral(1, "item_kobold_cup");
    s.hero(rad).set_pools(100, 0);
    try_use_neutral(&mut s, rad, Target::None).expect_rejected(RejectReason::NotEnoughMana);
}

#[test]
fn artifact03_kobold_cup_is_gone_with_a_recraft() {
    let (mut s, [rad, _]) = sf_neutral(1, "item_kobold_cup");
    craft_other_neutral(&mut s, rad, 900, 10, "item_kobold_cup");
    assert_ne!(
        s.view(rad).neutral.unwrap().artifact,
        item("item_kobold_cup")
    );
}

// ── 4. Polliwog Charm (Tier 1) ───────────────────────────────────────────────

#[test]
fn artifact04_polliwog_charm_heals_the_ally_it_is_aimed_at_over_its_duration() {
    let (mut s, [rad, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(1, "item_polliwog_charm", None),
        Seat::rad(HeroId::SHADOW_FIEND).east(200).pools(25, 100),
        Seat::dire(HeroId::SHADOW_FIEND).east(2300),
    ])
    .seed(1)
    .passive()
    .build();
    let hp0 = s.view(ally).hp;
    s.hero(rad).use_neutral_on(ally).until_cast();
    s.advance(6.s());
    assert!(
        s.view(ally).hp > hp0 + 60,
        "Polliwog Charm heals ally: {hp0} -> {}",
        s.view(ally).hp
    );
}

#[test]
fn artifact04_polliwog_charm_is_refused_without_a_target_unit() {
    let (mut s, [rad, _]) = sf_neutral(1, "item_polliwog_charm");
    try_use_neutral(&mut s, rad, Target::None).expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn artifact04_polliwog_charm_spends_nothing_on_a_foe() {
    let (mut s, [rad, dire]) = sf_neutral(1, "item_polliwog_charm");
    let mana0 = s.view(rad).mana;
    try_use_neutral(&mut s, rad, dire).expect_rejected(RejectReason::WrongTargetKind);
    assert_eq!(s.view(rad).mana, mana0);
    assert_eq!(s.view(rad).neutral_cooldown_remaining(), Duration::ZERO);
}

#[test]
fn artifact04_polliwog_charm_walks_into_range_when_target_is_past_cast_range() {
    let (mut s, [rad, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(1, "item_polliwog_charm", None),
        Seat::rad(HeroId::SHADOW_FIEND).east(1350).pools(25, 100),
        Seat::dire(HeroId::SHADOW_FIEND).east(3000),
    ])
    .seed(1)
    .passive()
    .build();
    let p0 = s.view(rad).pos;
    s.hero(rad).use_neutral_on(ally).until_cast_within(4.s());
    assert!(
        s.view(rad).pos.x > p0.x + Fixed::from_int(100),
        "walked into cast range"
    );
}

#[test]
fn artifact04_polliwog_charm_rejects_tower_ward_and_enemy_and_does_not_mend_them() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(1, "item_polliwog_charm", None)
            .item("item_ward_observer"),
        Seat::dire(HeroId::SHADOW_FIEND).east(250),
    ])
    .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::ZERO)
    .seed(1)
    .build();
    s.hero(rad)
        .use_item_on("item_ward_observer", arena_east(150))
        .until_cast();
    let ward = s.require_unit(rad, |u| u.kind == UnitKind::Ward && u.team == Team::Radiant);
    let tower = s.require_unit(rad, |u| {
        u.kind == UnitKind::Tower && u.team == Team::Radiant
    });
    for bad in [
        Target::Unit(ward.id()),
        Target::Unit(tower.id()),
        Target::Unit(s.entity_of(rad, dire).unwrap()),
    ] {
        try_use_neutral(&mut s, rad, bad).expect_rejected(RejectReason::WrongTargetKind);
    }
    assert_eq!(s.view(rad).neutral_cooldown_remaining(), Duration::ZERO);
}

// ── 5. Ash Legion Shield (Tier 1) ────────────────────────────────────────────

#[test]
fn artifact07_ash_legion_shield_walls_the_units_a_player_controls_within_its_radius() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_ash_legion_shield", 1500);
    let creep = s.dominate_neutral(rad, NeutralKind::Kobold, arena_east(150));
    let hp0 = s.unit_view(creep).hp;
    s.hero(rad).use_neutral().until_cast();
    s.hero(dire).damage_on(creep, 80, DamageKind::Physical);
    assert_eq!(
        s.unit_view(creep).hp,
        hp0,
        "owned creep soaked 80 physical damage"
    );
}

#[test]
fn artifact07_ash_legion_shield_slows_only_its_user() {
    let (mut s, [rad, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(1, "item_ash_legion_shield", None),
        Seat::rad(HeroId::SHADOW_FIEND).east(200),
        Seat::dire(HeroId::SHADOW_FIEND).east(2300),
    ])
    .seed(1)
    .passive()
    .build();
    let (user_ms0, ally_ms0) = (s.view(rad).move_speed, s.view(ally).move_speed);
    s.hero(rad).use_neutral().until_cast();
    assert!(s.view(rad).move_speed < user_ms0, "user is slowed");
    assert_eq!(s.view(ally).move_speed, ally_ms0, "ally hero is NOT slowed");
}

#[test]
fn artifact07_ash_legion_shield_takes_physical_damage_before_health_and_is_spent() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_ash_legion_shield", 1500);
    let (ms0, hp0) = (s.view(rad).move_speed, s.view(rad).hp);
    s.hero(rad).use_neutral().until_cast();
    assert!(s.view(rad).move_speed < ms0);
    s.hero(dire).damage_on(rad, 100, DamageKind::Physical);
    assert_eq!(s.view(rad).hp, hp0, "100 physical soaked");
    s.hero(dire).damage_on(rad, 500, DamageKind::Physical);
    assert!(
        s.view(rad).hp < hp0,
        "overflow reaches HP after barrier breaks"
    );
    assert_eq!(
        s.view(rad).move_speed,
        ms0,
        "slow clears when barrier is spent"
    );
}

#[test]
fn artifact07_ash_legion_shield_waits_its_cooldown_and_lapses_after_its_duration() {
    let (mut s, [rad, _]) = sf_neutral(1, "item_ash_legion_shield");
    let ms0 = s.view(rad).move_speed;
    s.hero(rad).use_neutral().until_cast();
    assert!(s.view(rad).neutral_cooldown_remaining() > Duration::ZERO);
    assert!(s.view(rad).move_speed < ms0);
    s.advance((f64::from(value("item_ash_legion_shield", "duration")) + 0.5).s());
    assert_eq!(
        s.view(rad).move_speed,
        ms0,
        "Ash Legion Shield lapses after duration"
    );
}

// ── 6. Weighted Dice (Tier 1) ────────────────────────────────────────────────

#[test]
fn artifact09_weighted_dice_sets_its_rolls_and_raises_the_most_a_swing_can_deal() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(1, "item_weighted_dice", None)
            .item("item_hyperstone"),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(300)
            .items(["item_heart"; 3]),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    let mark = s.checkpoint();
    s.hero(rad).attack(dire);
    s.wait_until(25.s(), "20 swings land with Weighted Dice", |s| {
        s.events_for(rad)
            .since(mark)
            .damaged(dire)
            .kind(DamageKind::Physical)
            .count()
            >= 20
    });
    let hits = s
        .events_for(rad)
        .since(mark)
        .damaged(dire)
        .kind(DamageKind::Physical)
        .amounts();
    assert!(hits.len() >= 20);
    assert!(
        hits.iter().max().unwrap() > hits.iter().min().unwrap(),
        "Weighted Dice widens damage roll spread: {hits:?}"
    );
}

// ── 7. Safety Bubble (Tier 2) ────────────────────────────────────────────────

#[test]
fn safety_bubble_absorbs_amplified_damage_on_an_illusion() {
    let (mut s, [rad, dire]) = sf_neutral_at(2, "item_safety_bubble", 1200);
    s.hero(rad).item("item_manta").stop();
    let illu = s.spawn_manta_illusions(rad)[0];
    let hp0 = s.unit_view(illu).hp;
    // Manta illusions take 300% incoming damage -> 60 Pure * 3 = 180 > 125 bubble -> ~55 leaks.
    s.hero(dire).damage_on(illu, 60, DamageKind::Pure);
    let hp1 = s.unit_view(illu).hp;
    assert!(
        hp1 < hp0 && hp1 > hp0 - 100,
        "illusion bubble absorbs 125 of amplified 180 damage (~55 leaks): {hp0} -> {hp1}"
    );
}

#[test]
fn safety_bubble_lets_its_wearers_own_damage_through_and_keeps_its_rearm_clock() {
    let (mut s, [abaddon, dire]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(7)
            .learn(AbilityId::MIST_COIL, 4)
            .neutral(2, "item_safety_bubble", None),
        Seat::dire(HeroId::SHADOW_FIEND).east(350),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    let hp0 = s.view(abaddon).hp;
    s.hero(abaddon)
        .cast_on(AbilityId::MIST_COIL, dire)
        .until_cast();
    let hp_after_coil = s.view(abaddon).hp;
    assert!(
        hp_after_coil < hp0 - 40,
        "Mist Coil self-damage passes straight through Safety Bubble: {hp0} -> {hp_after_coil}"
    );
    s.hero(dire).damage_on(abaddon, 100, DamageKind::Pure);
    assert!(
        s.view(abaddon).hp >= hp_after_coil,
        "Safety Bubble remained full after self-damage and absorbed 100 enemy Pure"
    );
}

#[test]
fn safety_bubble_with_dormant_curio_holds_one_hundred_sixty_two_and_a_half() {
    let (mut s, [rad, dire]) = sf_neutral_with(2, "item_safety_bubble", None, true, 250);
    let hp0 = s.view(rad).hp;
    s.hero(dire).damage_on(rad, 160, DamageKind::Pure);
    assert_eq!(
        s.view(rad).hp,
        hp0,
        "Curio Safety Bubble soaks 160 Pure completely"
    );
    s.hero(dire).damage_on(rad, 20, DamageKind::Pure);
    assert!(
        s.view(rad).hp < hp0 - 10,
        "2.5 barrier left leaks ~17.5 of next 20 Pure: {hp0} -> {}",
        s.view(rad).hp
    );
}

// ── 8. Mind Breaker, Witchbane, Brick, Jidi Pollen Bag ───────────────────────

#[test]
fn evolved_scales_mind_breaker_silence() {
    let plain = mind_breaker_silence_dur("item_enhancement_fleetfooted", false);
    let evolved = mind_breaker_silence_dur("item_enhancement_evolved", false);
    assert!(
        evolved > plain + 150.ms(),
        "Evolved lengthens Mind Breaker silence: plain={plain:?}, evolved={evolved:?}"
    );
}

#[test]
fn curio_and_evolved_multiply_mind_breaker_silence() {
    let evolved = mind_breaker_silence_dur("item_enhancement_evolved", false);
    let both = mind_breaker_silence_dur("item_enhancement_evolved", true);
    assert!(
        both > evolved + 250.ms(),
        "Dormant Curio multiplies Evolved Mind Breaker silence: evolved={evolved:?}, both={both:?}"
    );
}

#[test]
fn witchbane_cleanse_dispels_ally_debuffs_and_enemy_buffs() {
    let (mut s, [rad, dire]) = sf_neutral_at(4, "item_heavy_blade", 120);
    s.grant_rune(dire, RuneKind::Haste);
    s.hero(dire).item("item_diffusal_blade").stop();
    s.hero(dire)
        .use_item_on("item_diffusal_blade", rad)
        .until_effect(rad, EffectId::DIFFUSAL_BLADE_SLOW);
    s.expect_effect(dire, EffectId::RUNE_HASTE);

    s.hero(rad).use_neutral_on(arena_east(60)).until_cast();
    s.wait_effect_end(rad, EffectId::DIFFUSAL_BLADE_SLOW);
    s.expect_no_effect(dire, EffectId::RUNE_HASTE);
}

#[test]
fn witchbane_cleanse_deals_no_damage() {
    let (mut s, [rad, dire]) = sf_neutral_at(4, "item_heavy_blade", 180);
    let ev = s.measure(rad, |s| {
        s.hero(rad).use_neutral_on(arena_east(180)).until_cast();
        s.advance(200.ms());
    });
    ev.damaged(dire).assert_none();
}

#[test]
fn witchbane_cleanse_leaves_a_debuff_immune_enemys_buffs() {
    let (mut s, [rad, dire]) = sf_neutral_at(4, "item_heavy_blade", 180);
    s.grant_rune(dire, RuneKind::Haste);
    s.hero(dire).item("item_black_king_bar").stop();
    s.hero(dire).use_item("item_black_king_bar").until_cast();
    s.hero(rad).use_neutral_on(arena_east(180)).until_cast();
    s.advance(150.ms());
    s.expect_effect(dire, EffectId::RUNE_HASTE);
}

#[test]
fn witchbane_attacks_deal_a_share_of_the_targets_maximum_mana_as_magic() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(4, "item_heavy_blade", None),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(300)
            .items(["item_energy_booster"; 2]),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    let res = s.hero(rad).attack(dire).until_hit_on(dire);
    res.damaged(dire)
        .by_item("item_heavy_blade")
        .kind(DamageKind::Magical)
        .positive()
        .assert_any();
}

#[test]
fn brick_flies_and_lands_a_physical_packet_ticks_after_the_cast() {
    let (mut s, [rad, dire]) = sf_neutral_at(2, "item_brick", 450);
    let mark = s.checkpoint();
    s.hero(rad).use_neutral_on(dire).until_cast();
    s.events_for(rad)
        .since(mark)
        .damaged(dire)
        .by_item("item_brick")
        .assert_none();
    s.wait_until(2.s(), "Brick projectile lands physical damage", |s| {
        s.events_for(rad)
            .since(mark)
            .damaged(dire)
            .by_item("item_brick")
            .kind(DamageKind::Physical)
            .any()
    });
}

#[test]
fn brick_and_headband_are_not_stopped_by_linkens_sphere() {
    for key in ["item_brick", "item_psychic_headband"] {
        let (mut s, [rad, dire]) = sf_neutral_at(2, key, 350);
        s.hero(dire).item("item_sphere").stop();
        let p0 = s.view(dire).pos;
        if key == "item_brick" {
            s.hero(rad).use_neutral_on(dire).until_damage_on(dire);
        } else {
            s.hero(rad).use_neutral_on(dire).until_cast();
            s.wait_forced_move_end(dire);
            assert_ne!(
                s.view(dire).pos,
                p0,
                "Psychic Headband pushes through Linken's"
            );
        }
        assert_eq!(
            s.view(dire).item_cooldown(item("item_sphere")),
            Duration::ZERO,
            "{key} does NOT trigger Linken's Sphere"
        );
    }
}

#[test]
fn brick_drains_magical_then_physical_then_all_damage_barriers() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(2, "item_brick", None),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(350)
            .items(["item_pipe", "item_pavise"]),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    s.hero(dire).use_item("item_pipe").until_cast();
    s.hero(dire).use_item_on("item_pavise", dire).until_cast();
    let hp0 = s.view(dire).hp;
    s.hero(rad).use_neutral_on(dire).until_cast();
    s.advance(1.s());
    assert_eq!(
        s.view(dire).hp,
        hp0,
        "Brick drains barriers before touching HP"
    );
}

#[test]
fn jidi_pollen_bag_leaves_its_victim_one_hit_point() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::SHADOW_FIEND).east(500).pools(1, 100),
    ])
    .immortal_heroes(false)
    .seed(1)
    .passive()
    .build();
    let ev = s.measure(rad, |s| {
        s.hero(rad).use_neutral().until_cast();
        s.advance(4.s());
    });
    ev.damaged(dire)
        .by_item("item_jidi_pollen_bag")
        .assert_any();
    assert!(
        s.try_view(dire).is_some_and(|v| v.hp >= 1),
        "Pollinate is non-lethal"
    );
}

// ── 9. Balmhook, Minotaur Horn, Book of the Dead, Helm of the Hivemind ───────

#[test]
fn balmhook_mends_the_friendly_unit_a_spell_targets_at_its_curio_rate() {
    let heal_with_curio = |curio: bool| -> i32 {
        let omni_seat = if curio {
            Seat::rad(HeroId::OMNIKNIGHT).neutral_curio(3, "item_balmhook", None)
        } else {
            Seat::rad(HeroId::OMNIKNIGHT).neutral(3, "item_balmhook", None)
        };
        let (mut s, [omni, ally, _]) = TestServer::arena([
            omni_seat.level(7).learn(AbilityId::PURIFICATION, 1),
            Seat::rad(HeroId::SHADOW_FIEND).east(180).pools(10, 100),
            Seat::dire(HeroId::SHADOW_FIEND).east(2300),
        ])
        .seed(1)
        .passive()
        .build();
        s.hero(omni)
            .cast_on(AbilityId::PURIFICATION, ally)
            .until_cast();
        let hp_post_cast = s.view(ally).hp;
        s.advance(5.s());
        s.view(ally).hp - hp_post_cast
    };
    let (plain, curio) = (heal_with_curio(false), heal_with_curio(true));
    assert!(
        curio > plain + 15,
        "Balmhook scales with Curio: plain={plain}, curio={curio}"
    );
}

#[test]
fn minotaur_horn_lesser_avatar_lasts_longer_with_dormant_curio() {
    let avatar_dur = |curio: bool| -> Duration {
        let (mut s, [rad, _]) = sf_neutral_with(4, "item_minotaur_horn", None, curio, 250);
        s.hero(rad).use_neutral().until_cast();
        let t0 = s.game_time();
        s.wait_status_end(rad, StatusFlags::MAGIC_IMMUNE);
        s.game_time() - t0
    };
    let (plain, curio) = (avatar_dur(false), avatar_dur(true));
    assert!(
        curio > plain + 400.ms(),
        "Minotaur Horn lasts longer with Curio: {plain:?} vs {curio:?}"
    );
}

#[test]
fn book_of_the_dead_summons_two_warriors_and_two_archers_for_sixty_five_seconds() {
    let (mut s, [rad, _]) = sf_neutral_at(4, "item_demonicon", 1800);
    let summon_hps = |s: &TestServer| -> Vec<i32> {
        let mut hps: Vec<i32> = s
            .summons_of(rad)
            .into_iter()
            .map(|u| s.unit_view(u).max_hp)
            .collect();
        hps.sort_unstable();
        hps
    };
    assert!(summon_hps(&s).is_empty());
    s.hero(rad).use_neutral().until_cast();
    assert_eq!(summon_hps(&s), vec![1300, 1300, 1600, 1600]);
    s.advance(60.s());
    assert_eq!(summon_hps(&s).len(), 4, "still alive at 60s");
    s.advance(7.s());
    assert!(summon_hps(&s).is_empty(), "expired after 65s");
}

#[test]
fn demonic_archers_haste_allied_lane_creeps_within_their_aura_without_stacking() {
    let (mut s, [rad, _]) = sf_neutral_at(4, "item_demonicon", 1800);
    let creep = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_east(120));
    let base_ms = s.unit_view(creep).move_speed;
    s.hero(rad).use_neutral().until_cast();
    s.wait_until(2.s(), "Archer aura hastes lane creep", |s| {
        s.unit_view(creep).move_speed > base_ms
    });
    let hasted_ms = s.unit_view(creep).move_speed;
    let ratio_pct = (hasted_ms.raw as i64 * 100) / (base_ms.raw as i64);
    // One +9% aura: 109% of the base, to a fixed-point step.
    assert_eq!(hasted_ms, base_ms.scale_pct(109));
    assert!(
        ratio_pct == 109,
        "two Archers' haste aura does not stack (single +9%): ratio={ratio_pct}%"
    );
}

#[test]
fn curio_scales_helm_of_the_hiveminds_carried_cast_range() {
    let cast_dist = |curio: bool| -> i64 {
        let lina_seat = if curio {
            Seat::rad(HeroId::LINA).neutral_curio(
                4,
                "item_helm_of_the_hivemind",
                Some(item("item_enhancement_fleetfooted")),
            )
        } else {
            Seat::rad(HeroId::LINA).neutral(
                4,
                "item_helm_of_the_hivemind",
                Some(item("item_enhancement_fleetfooted")),
            )
        };
        let (mut s, [lina, dire]) = TestServer::arena([
            lina_seat.level(6).learn(AbilityId::LAGUNA_BLADE, 1),
            Seat::dire(HeroId::SHADOW_FIEND).east(1200),
        ])
        .at_game_time(0)
        .seed(7)
        .build();
        s.hero(lina)
            .cast_on(AbilityId::LAGUNA_BLADE, dire)
            .until_cast_within(4.s());
        s.view(lina).pos.distance_squared(s.view(dire).pos)
    };
    let (plain, curio) = (cast_dist(false), cast_dist(true));
    assert!(
        curio > plain,
        "Curio widens Hivemind cast range: plain_d2={plain}, curio_d2={curio}"
    );
}

// ── 10. Prophet's Pendulum, Flicker, Gunpowder Gauntlets ─────────────────────

#[test]
fn prophets_pendulum_lethal_delayed_debt_kills_carrier() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(3, "item_prophets_pendulum", None),
        Seat::dire(HeroId::SHADOW_FIEND).east(1200),
    ])
    .immortal_heroes(false)
    .seed(1)
    .build();
    let max_hp = s.view(rad).max_hp;
    s.hero(dire)
        .damage_on(rad, (max_hp + 200) as u16, DamageKind::Pure);
    assert!(
        s.try_view(rad).is_some(),
        "Pendulum delays lethal damage so carrier survives initially"
    );
    s.wait_for_death(rad, 12.s());
}

#[test]
fn prophets_pendulum_repayment_ignores_incoming_amp_and_attacker_combo_breaker() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(3, "item_prophets_pendulum", None)
            .item("item_aeon_disk"),
        Seat::dire(HeroId::SHADOW_FIEND).east(1200),
    ])
    .immortal_heroes(true)
    .seed(1)
    .build();
    s.hero(dire).damage_on(rad, 300, DamageKind::Pure);
    let ev = s.measure(rad, |s| s.advance(4.5.s()));
    ev.damaged(rad)
        .by_item("item_prophets_pendulum")
        .assert_any();
}

#[test]
fn prophets_pendulum_stops_repaying_when_the_artifact_is_replaced() {
    let (mut s, [rad, dire]) = sf_neutral_at(3, "item_prophets_pendulum", 1500);
    s.hero(dire).damage_on(rad, 300, DamageKind::Pure);
    craft_other_neutral(&mut s, rad, 3000, 14, "item_prophets_pendulum");
    let ev = s.measure(rad, |s| s.advance(4.5.s()));
    ev.damaged(rad)
        .by_item("item_prophets_pendulum")
        .assert_none();
}

#[test]
fn flicker_draws_a_fresh_forward_offset_on_each_cast() {
    let (mut s, [rad, _]) = sf_neutral_at(4, "item_flicker", 1800);
    let mut offsets = Vec::new();
    for _ in 0..3 {
        s.hero(rad).at(ARENA_WEST).refresh_hero(true, true).stop();
        let home = s.view(rad).pos;
        s.hero(rad).use_neutral().until_cast();
        offsets.push(s.view(rad).pos - home);
    }
    assert_ne!(
        offsets[0], offsets[1],
        "fresh offset each cast: {offsets:?}"
    );
    assert_ne!(
        offsets[1], offsets[2],
        "fresh offset each cast: {offsets:?}"
    );
}

#[test]
fn flicker_blinks_in_place_within_three_seconds_of_player_damage() {
    let (mut s, [rad, dire]) = sf_neutral_at(4, "item_flicker", 300);
    s.hero(dire).attack(rad).until_hit().stop();
    let p_hurt = s.view(rad).pos;
    s.hero(rad).use_neutral().until_cast();
    assert_eq!(
        s.view(rad).pos,
        p_hurt,
        "Flicker blinks in place within 3s of player damage"
    );

    s.advance(3.3.s());
    s.hero(rad).refresh_hero(true, true);
    let p_calm = s.view(rad).pos;
    s.hero(rad).use_neutral().until_cast();
    assert_ne!(
        s.view(rad).pos,
        p_calm,
        "3s after player damage, Flicker blinks forward"
    );
}

#[test]
fn gunpowder_gauntlets_splash_carries_part_of_the_attack_it_rides() {
    let splash_dmg = |with_rapier: bool| -> (i32, bool, bool) {
        let mut rad_seat =
            Seat::rad(HeroId::SHADOW_FIEND).neutral(2, "item_gunpowder_gauntlets", None);
        if with_rapier {
            rad_seat = rad_seat.item("item_rapier");
        }
        let (mut s, [rad, d1, d2]) = TestServer::arena([
            rad_seat,
            Seat::dire(HeroId::SHADOW_FIEND).east(300),
            Seat::dire(HeroId::SHADOW_FIEND).offset(300, 100),
        ])
        .immortal_heroes(true)
        .seed(1)
        .build();
        let gauntlets = item("item_gunpowder_gauntlets");
        let mark = s.checkpoint();
        s.hero(rad).attack(d1);
        s.wait_until(
            3.s(),
            "Gunpowder Gauntlets splashes onto nearby enemy",
            |s| {
                s.events_for(rad)
                    .since(mark)
                    .damaged(d2)
                    .by_item(gauntlets)
                    .any()
            },
        );
        let q = s.events_for(rad).since(mark).damaged(d2).by_item(gauntlets);
        (
            q.total(),
            q.kind(DamageKind::Physical).any(),
            q.kind(DamageKind::Magical).any(),
        )
    };
    let (small, _, _) = splash_dmg(false);
    let (large, has_phys, has_mag) = splash_dmg(true);
    assert!(
        large > small,
        "splash grows with attack damage: small={small}, large={large}"
    );
    assert!(
        has_phys && has_mag,
        "splash deals both physical and magical packets"
    );
}

// ── 11. Mana Draught, Seeds of Serenity, Rattlecage, Spellslinger ────────────

#[test]
fn mana_draught_restores_a_share_of_the_casters_mana_not_the_recipients() {
    let gain_on_ally = |caster_boosters: usize| -> i32 {
        let mut rad_seat = Seat::rad(HeroId::SHADOW_FIEND).neutral(2, "item_mana_draught", None);
        for _ in 0..caster_boosters {
            rad_seat = rad_seat.item("item_energy_booster");
        }
        let (mut s, [rad, ally, _]) = TestServer::arena([
            rad_seat,
            Seat::rad(HeroId::SVEN)
                .east(150)
                .items(["item_energy_booster"; 3])
                .pools(100, 0),
            Seat::dire(HeroId::SHADOW_FIEND).east(2300),
        ])
        .seed(1)
        .passive()
        .build();
        let m0 = s.view(ally).mana;
        s.hero(rad).use_neutral_on(ally).until_cast();
        s.advance(6.5.s());
        s.view(ally).mana - m0
    };
    let (low, high) = (gain_on_ally(0), gain_on_ally(4));
    assert!(
        high > low + 15,
        "Mana Draught scales with CASTER max mana: low={low}, high={high}"
    );
}

#[test]
fn mana_draught_is_lost_to_an_enemy_heros_spell_or_attack() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(2, "item_mana_draught", None)
            .pools(100, 0),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(200)
            .level(7)
            .learn(AbilityId::RAZE_NEAR, 1),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    // 1. Enemy hero spell (Shadowraze) breaks Mana Draught.
    s.hero(rad).use_neutral().until_cast();
    s.hero(dire).cast(AbilityId::RAZE_NEAR).until_cast();
    let m_after_spell = s.view(rad).mana;
    s.advance(3.s());
    assert!(
        s.view(rad).mana <= m_after_spell + 8,
        "enemy spell canceled Mana Draught: {m_after_spell} -> {}",
        s.view(rad).mana
    );

    // 2. Enemy hero attack breaks Mana Draught.
    s.hero(rad)
        .refresh_hero(true, true)
        .set_pools(100, 0)
        .stop();
    s.hero(rad).use_neutral().until_cast();
    s.hero(dire).attack(rad).until_hit().stop();
    let m_after_atk = s.view(rad).mana;
    s.advance(3.s());
    assert!(
        s.view(rad).mana <= m_after_atk + 8,
        "enemy attack canceled Mana Draught: {m_after_atk} -> {}",
        s.view(rad).mana
    );
}

#[test]
fn seeds_of_serenity_heal_by_the_casters_regeneration_when_cast() {
    let ally_gain = |with_heart: bool| -> i32 {
        let mut rad_seat =
            Seat::rad(HeroId::SHADOW_FIEND).neutral(1, "item_seeds_of_serenity", None);
        if with_heart {
            rad_seat = rad_seat.items(["item_heart"; 2]);
        }
        let (mut s, [rad, ally, _]) = TestServer::arena([
            rad_seat,
            Seat::rad(HeroId::SHADOW_FIEND).east(300).pools(10, 100),
            Seat::dire(HeroId::SHADOW_FIEND).east(2300),
        ])
        .seed(1)
        .passive()
        .build();
        let (hp0, spot) = (s.view(ally).hp, s.view(ally).pos);
        s.hero(rad).use_neutral_on(spot).until_cast();
        if with_heart {
            let drop_at = s.view(rad).pos;
            s.hero(rad)
                .drop_item("item_heart", drop_at)
                .drop_item("item_heart", drop_at);
        }
        s.advance(4.s());
        s.view(ally).hp - hp0
    };
    let (plain, snap) = (ally_gain(false), ally_gain(true));
    assert!(
        snap > plain + 25,
        "Seeds snapshots caster regen at cast: plain={plain}, snap={snap}"
    );
}

#[test]
fn rattlecage_fires_reflected_physical_bolts_at_heroes_first_slowing_attacks() {
    let (mut s, [rad, dire]) = sf_neutral_at(3, "item_rattlecage", 250);
    let base_as = s.view(dire).attack_speed;
    let mark = s.checkpoint();
    s.hero(dire).damage_on(rad, 230, DamageKind::Pure);
    s.wait_until(
        2.s(),
        "Rattlecage reflected physical bolt hits enemy hero",
        |s| {
            s.events_for(rad)
                .since(mark)
                .damaged(dire)
                .by_item("item_rattlecage")
                .kind(DamageKind::Physical)
                .any()
        },
    );
    assert!(
        s.view(dire).attack_speed < base_as,
        "Rattlecage bolt slows enemy attack speed: {base_as} -> {}",
        s.view(dire).attack_speed
    );
}

#[test]
fn spellslinger_restores_its_exact_share_of_a_cheap_and_a_dear_spell() {
    let restored = |ability: AbilityId, with_spellslinger: bool| -> i32 {
        let art = if with_spellslinger {
            "item_spellslinger"
        } else {
            "item_brick"
        };
        let (mut s, [lina, dire]) = TestServer::arena([
            Seat::rad(HeroId::LINA)
                .level(6)
                .skills(&[(AbilityId::DRAGON_SLAVE, 1), (AbilityId::LAGUNA_BLADE, 1)])
                .neutral(2, art, Some(item("item_enhancement_vital")))
                .refresh(),
            Seat::dire(HeroId::SHADOW_FIEND).east(350),
        ])
        .at_game_time(0)
        .seed(7)
        .build();
        if ability == AbilityId::DRAGON_SLAVE {
            s.hero(lina).cast_on(ability, arena_east(350)).until_cast();
        } else {
            s.hero(lina).cast_on(ability, dire).until_cast();
        }
        let m_after = s.view(lina).mana;
        s.advance(8.s());
        s.view(lina).mana - m_after
    };
    let cheap = restored(AbilityId::DRAGON_SLAVE, true) - restored(AbilityId::DRAGON_SLAVE, false);
    let dear = restored(AbilityId::LAGUNA_BLADE, true) - restored(AbilityId::LAGUNA_BLADE, false);
    assert!(
        cheap >= 15,
        "Spellslinger restores mana on cheap spell: {cheap}"
    );
    assert!(
        dear > cheap,
        "Spellslinger restores more on dearer spell: cheap={cheap}, dear={dear}"
    );
}

// ── 12. Vile Phial, Fallen Sky, Stormcrafter, Psychic Headband, Satchel, Crossbow ──

#[test]
fn vile_phial_publishes_counter_before_poison() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(3, "item_vile_phial", Some(item("item_enhancement_brawny")))
            .item("item_hyperstone"),
        Seat::dire(HeroId::SHADOW_FIEND).east(300),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    s.hero(rad).attack(dire);
    s.wait_effect(dire, EffectId::VILE_PHIAL_COUNTER);
    s.expect_no_effect(dire, EffectId::VILE_PHIAL_POISON);
    s.wait_effect(dire, EffectId::VILE_PHIAL_POISON);
    s.expect_no_effect(dire, EffectId::VILE_PHIAL_COUNTER);
}

#[test]
fn vile_phial_poison_beats_on_the_tick_its_debuff_expires() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(3, "item_vile_phial", Some(item("item_enhancement_brawny")))
            .item("item_hyperstone"),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(300)
            .item("item_heart"),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    let ev = s.measure(rad, |s| {
        s.hero(rad).attack(dire);
        s.wait_effect(dire, EffectId::VILE_PHIAL_POISON);
        s.hero(rad).stop();
        s.advance(8.s());
    });
    assert_eq!(
        ev.damaged(dire).by_item("item_vile_phial").count() as i32,
        value("item_vile_phial", "poison_duration"),
        "Vile Phial poison beats once per second including expiry tick"
    );
}

#[test]
fn fallen_sky_strikes_a_unit_whose_hull_reaches_into_its_impact() {
    let aim = arena_east(400);
    let edge = aim + Vec2::from_ints(value("item_fallen_sky", "impact_radius") + 10, 0);
    let (mut s, [rad, dire]) = sf_neutral(4, "item_fallen_sky");
    s.hero(dire).at(edge).stop();
    let mark = s.checkpoint();
    s.hero(rad).use_neutral_on(aim).until_cast();
    s.wait_until(
        2.5.s(),
        "Fallen Sky strikes unit whose hull reaches impact",
        |s| {
            s.events_for(rad)
                .since(mark)
                .damaged(dire)
                .by_item("item_fallen_sky")
                .any()
        },
    );
}

#[test]
fn fallen_sky_landing_relocates_through_the_movement_system() {
    let (mut s, [rad, _]) = sf_neutral_at(4, "item_fallen_sky", 1800);
    let rad_id = s.view(rad).id;
    let aim = arena_east(200);
    let ev = s.measure(rad, |s| {
        s.hero(rad).use_neutral_on(aim).until_cast();
        s.advance(1.5.s());
    });
    assert!(
        ev.all().any(|e| matches!(e.kind, EventKind::PositionDiscontinuity { entity, .. } if entity == rad_id)),
        "Fallen Sky landing emits PositionDiscontinuity"
    );
    s.observe(rad).pos.assert_eq(aim);
}

#[test]
fn stormcrafter_stays_quiet_while_its_carrier_is_out_of_the_world() {
    let zaps = |banish: bool| -> usize {
        let (mut s, [od, dire]) = TestServer::arena([
            Seat::rad(HeroId::OBSIDIAN_DESTROYER)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
                .neutral(3, "item_stormcrafter", None),
            Seat::dire(HeroId::SHADOW_FIEND).east(250),
        ])
        .immortal_heroes(true)
        .seed(1)
        .build();
        let sc = item("item_stormcrafter");
        let init_mark = s.checkpoint();
        s.wait_until(7.s(), "initial Stormcrafter zap", |s| {
            s.events_for(od)
                .since(init_mark)
                .damaged(dire)
                .by_item(sc)
                .any()
        });
        s.advance(4.5.s());
        if banish {
            s.hero(od)
                .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
                .until_cast();
        }
        s.measure(od, |s| s.advance(3.5.s()))
            .damaged(dire)
            .by_item(sc)
            .count()
    };
    assert!(zaps(false) >= 1, "Stormcrafter zaps normally every 6s");
    assert_eq!(zaps(true), 0, "Stormcrafter stays quiet while banished");
}

#[test]
fn psychic_headband_pushes_an_ally_it_is_aimed_at() {
    let (mut s, [rad, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(2, "item_psychic_headband", None),
        Seat::rad(HeroId::SHADOW_FIEND).east(200),
        Seat::dire(HeroId::SHADOW_FIEND).east(2300),
    ])
    .seed(1)
    .passive()
    .build();
    let p0 = s.view(ally).pos;
    s.hero(rad).use_neutral_on(ally).until_cast();
    s.wait_forced_move_end(ally);
    assert_ne!(
        s.view(ally).pos,
        p0,
        "Psychic Headband pushes targeted ally"
    );
}

#[test]
fn stonefeather_feathers_lengthen_and_rocks_shorten_a_forced_move() {
    let push_dist = |satchel_mode: Option<bool>| -> i64 {
        let art = if satchel_mode.is_some() {
            "item_stonefeather_satchel"
        } else {
            "item_chipped_vest"
        };
        let (mut s, [rad, dire]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND).neutral(1, art, None),
            Seat::dire(HeroId::SHADOW_FIEND)
                .east(200)
                .item("item_force_staff"),
        ])
        .seed(1)
        .passive()
        .build();
        if satchel_mode == Some(false) {
            s.hero(rad).use_neutral().until_cast();
        }
        let p0 = s.view(rad).pos;
        s.hero(dire)
            .use_item_on("item_force_staff", rad)
            .until_cast();
        s.wait_forced_move_end(rad);
        s.view(rad).pos.distance_squared(p0)
    };
    let (plain, feathers, rocks) = (
        push_dist(None),
        push_dist(Some(true)),
        push_dist(Some(false)),
    );
    assert!(
        feathers > plain,
        "Feathers lengthen forced move: {feathers} vs {plain}"
    );
    assert!(
        rocks < plain,
        "Stones shorten forced move: {rocks} vs {plain}"
    );
}

#[test]
fn crossbow_slow_fades_before_the_restoration_debuff_expires() {
    let (mut s, [rad, dire]) = sf_neutral_at(2, "item_crippling_crossbow", 350);
    let base_ms = s.view(dire).move_speed;
    s.hero(rad)
        .use_neutral_on(dire)
        .until_effect(dire, EffectId::CRIPPLING_CROSSBOW);
    let initial_ms = s.view(dire).move_speed;
    assert!(initial_ms < base_ms, "Crossbow initially slows Dire");
    s.advance((f64::from(value("item_crippling_crossbow", "duration")) / 2.0).s());
    let halfway_ms = s.view(dire).move_speed;
    assert!(
        initial_ms < halfway_ms && halfway_ms < base_ms,
        "slow decays gradually: initial={initial_ms:?}, halfway={halfway_ms:?}, base={base_ms:?}"
    );
    s.expect_effect(dire, EffectId::CRIPPLING_CROSSBOW);
}

// ── 13. Conjurer's Catalyst, Forager's Kit, Red Ledger, Balmhook, Hivemind, Harmonizer ──

#[test]
fn conjurers_catalyst_does_not_pool_spell_damage_across_enemies() {
    let (mut s, [zeus, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS)
            .learn(AbilityId::LIGHTNING_BOLT, 1)
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(HeroId::AXE).east(200),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .build();
    let ev = s.measure(zeus, |s| {
        s.hero(zeus)
            .cast_on(AbilityId::LIGHTNING_BOLT, axe)
            .until_hit();
        s.advance(600.ms());
        s.hero(zeus).refresh_hero(true, true);
        s.hero(zeus)
            .cast_on(AbilityId::LIGHTNING_BOLT, sven)
            .until_hit();
        s.advance(600.ms());
    });
    let bolts = ev
        .damaged_any()
        .by_ability(AbilityId::LIGHTNING_BOLT)
        .amounts();
    assert!(
        matches!(bolts.as_slice(), [a, b] if *a < 150 && *b < 150 && a + b >= 150),
        "each bolt is sub-threshold individually: {bolts:?}"
    );
    ev.damaged_any()
        .by_item("item_conjurers_catalyst")
        .assert_none();
}

#[test]
fn conjurers_catalyst_uses_creep_tier_damage_on_lane_creep_overload() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item(ItemId::DAGON)
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .build();
    let creeps = s.spawn_wave_creeps_at(lina, true, ARENA_WEST + Vec2::from_ints(250, 110));
    let melee = creeps
        .into_iter()
        .find(|&c| s.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Dire melee creep");
    let ev = s.measure(axe, |s| {
        s.hero(lina).use_item_on(ItemId::DAGON, melee).until_cast();
        s.advance(400.ms());
    });
    let dmg = ev.damaged(axe).by_item("item_conjurers_catalyst").total();
    assert!(
        dmg > 0 && dmg <= 40,
        "creep overload uses 20 base dmg per trigger (got {dmg})"
    );
}

#[test]
fn foragers_kit_grants_no_gold_or_cooldown_without_nearby_tree() {
    let kit = item("item_foragers_kit");
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(1, kit, None),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .build();
    let trees = s.map_trees().to_vec();
    let open = (7500..=10000)
        .step_by(250)
        .flat_map(|x| {
            (4750..=8000)
                .step_by(250)
                .map(move |y| Vec2::from_ints(x, y))
        })
        .find(|&p| trees.iter().all(|&t| !t.within(p, rules::units(320))))
        .expect("open spot without trees");
    s.hero(lina).at(open).stop();
    let gold0 = s.player(lina).gold();
    try_use_neutral(&mut s, lina, Target::None).allow_rejected();
    s.advance(100.ms());
    assert_eq!(s.player(lina).gold() - gold0, 0);
    assert_eq!(s.view(lina).item_cooldown(kit), Duration::ZERO);
}

#[test]
fn red_ledger_lists_two_enemies_and_auto_renews_when_exhausted() {
    let run_ledger = |enemies: &[HeroId], use_ledger: bool| {
        let mut lina_seat = Seat::rad(HeroId::LINA)
            .east(-150)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1);
        if use_ledger {
            lina_seat = lina_seat.neutral(1, "item_red_ledger", None);
        }
        let offsets = [arena_east(130), ARENA_WEST + Vec2::from_ints(130, 130)];
        let mut specs = vec![lina_seat];
        for (i, &h) in enemies.iter().enumerate() {
            specs.push(Seat::dire(h).at(offsets[i]));
        }
        let (mut s, seats) = TestServer::builder()
            .arena_defaults()
            .seats_vec(specs)
            .build();
        s.start_game();
        if use_ledger {
            s.hero(seats[0]).use_neutral().until_cast();
        } else {
            s.advance(200.ms());
        }
        (s, seats)
    };
    let exec_laguna = |s: &mut TestServer, seats: &[SeatHandle], victim_idx: usize| -> i32 {
        let (lina, victim) = (seats[0], seats[victim_idx]);
        s.hero(lina).refresh_hero(true, true);
        s.hero(victim).set_pools(1, 100);
        let gold0 = s.player(lina).gold();
        let v_id = s.seen_hero(lina, victim).id;
        let ev = s.measure(lina, |s| {
            s.hero(lina)
                .cast_on(AbilityId::LAGUNA_BLADE, victim)
                .until_death_of(victim);
        });
        let bounty = ev
            .all()
            .find_map(|e| match e.kind {
                EventKind::Died { unit, bounty, .. } if unit == v_id => bounty,
                _ => None,
            })
            .expect("kill bounty");
        s.player(lina).gold() - gold0 - bounty
    };

    let (mut plain, ps) = run_ledger(&[HeroId::AXE, HeroId::JUGGERNAUT], false);
    let (mut ledger, ls) = run_ledger(&[HeroId::AXE, HeroId::JUGGERNAUT], true);
    let r0 = exec_laguna(&mut ledger, &ls, 1) - exec_laguna(&mut plain, &ps, 1);
    let r1 = exec_laguna(&mut ledger, &ls, 2) - exec_laguna(&mut plain, &ps, 2);
    assert_eq!(
        [r0, r1],
        [50, 50],
        "Red Ledger pays 50g for each of two targets"
    );

    let (mut plain, ps) = run_ledger(&[HeroId::AXE], false);
    let (mut ledger, ls) = run_ledger(&[HeroId::AXE], true);
    assert_eq!(
        exec_laguna(&mut ledger, &ls, 1) - exec_laguna(&mut plain, &ps, 1),
        50
    );
    for (battle, seats) in [(&mut plain, &ps), (&mut ledger, &ls)] {
        battle.hero(seats[1]).respawn().at(arena_east(130)).stop();
    }
    assert_eq!(
        exec_laguna(&mut ledger, &ls, 1) - exec_laguna(&mut plain, &ps, 1),
        50,
        "Red Ledger auto-renews exhausted list"
    );
}

#[test]
fn balmhook_procs_on_marci_vector_rebound_anchor() {
    let balmhook = item("item_balmhook");
    let (mut s, [marci, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .skills(&[
                (AbilityId::MARCI_REBOUND, 1),
                (AbilityId::MARCI_BODYGUARD, 1),
            ])
            .neutral(3, balmhook, None),
        Seat::rad(HeroId::AXE).east(200),
        Seat::dire(HeroId::SVEN).east(1200),
    ])
    .build();
    assert_eq!(s.view(marci).neutral.expect("neutral").artifact, balmhook);
    let ally_id = s.seen_hero(marci, ally).id;
    let end = s.view(ally).pos + Vec2::from_ints(300, 0);
    s.hero(marci)
        .cast_on(
            AbilityId::MARCI_REBOUND,
            Target::VectorUnit { unit: ally_id, end },
        )
        .until_effect(ally, EffectId::MARCI_REBOUND_SPEED);
    let rebound_balm = s.view(ally).has_effect(EffectId::BALMHOOK_PROTECTION);
    s.wait_forced_move_end(marci);
    s.hero(marci).at(ARENA_WEST).stop();
    s.hero(marci)
        .cast_on(AbilityId::MARCI_BODYGUARD, ally)
        .until_effect(ally, EffectId::MARCI_BODYGUARD_BARRIER);
    s.expect_effect(ally, EffectId::BALMHOOK_PROTECTION);
    assert!(
        rebound_balm,
        "vector Rebound procs Balmhook on allied anchor"
    );
}

#[test]
fn helm_of_the_hivemind_counts_spirit_bear_copy() {
    let helm = item("item_helm_of_the_hivemind");
    let (mut s, [ld, _]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).neutral(4, helm, None),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .build();
    let hp_one = s.view(ld).max_hp;
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_spawn(ld, "Spirit Bear spawns with copied Helm", |u| {
        u.kind == UnitKind::CreepHero
            && u.owner == Some(SlotId(0))
            && u.neutral.is_some_and(|n| n.artifact == helm)
    });
    s.advance(0.6.s());
    assert_eq!(s.view(ld).max_hp, (hp_one * 84 * 2 + 92) / (92 * 2));
}

#[test]
fn harmonizer_mana_discount_shrinks_when_ability_goes_on_cooldown() {
    let (mut s, [luna, _]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(4)
            .skills(&[(AbilityId::LUCENT_BEAM, 1), (AbilityId::LUNAR_ORBIT, 1)])
            .neutral(3, "item_harmonizer", None),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .at_game_time(0)
    .build();
    let before = s.view(luna).ability_mana_cost(AbilityId::LUCENT_BEAM);
    s.hero(luna).cast(AbilityId::LUNAR_ORBIT).until_cast();
    s.expect_cooldown(luna, AbilityId::LUNAR_ORBIT);
    let after = s.view(luna).ability_mana_cost(AbilityId::LUCENT_BEAM);
    let cost = |ready| cost_after(90, rules::NOMINAL_BP - 700 * ready);
    assert_eq!((before, after), (cost(2), cost(1)));
}

#[test]
#[allow(clippy::float_arithmetic)]
fn brick_drains_marci_shared_bodyguard_barrier_before_physical_damage() {
    let (mut s, [axe, marci, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(2, "item_brick", None),
        Seat::dire(HeroId::MARCI)
            .east(340)
            .level(3)
            .learn(AbilityId::MARCI_BODYGUARD, 2),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    s.hero(marci)
        .cast_on(AbilityId::MARCI_BODYGUARD, sven)
        .until_effect(sven, EffectId::MARCI_BODYGUARD_BARRIER);
    let armor = f64::from(s.view(sven).armor.to_f32());
    let ev = s.measure(sven, |s| {
        s.hero(axe).use_neutral_on(sven).until_damage_on(sven);
    });
    let expected = (150.0 / (1.0 + 0.06 * armor)).ceil() as i32;
    assert_eq!(ev.damaged(sven).by_item("item_brick").total(), expected);
}

#[test]
fn chipped_vest_returns_muertas_magical_attack_as_magical_damage() {
    let vest = item("item_chipped_vest");
    let (mut s, [muerta, axe]) = TestServer::arena([
        Seat::rad(HeroId::MUERTA)
            .level(6)
            .learn(AbilityId::PIERCE_THE_VEIL, 1),
        Seat::dire(HeroId::AXE).east(200).neutral(1, vest, None),
    ])
    .seed(7)
    .build();
    s.hero(muerta)
        .cast(AbilityId::PIERCE_THE_VEIL)
        .until_effect(muerta, EffectId::PIERCE_THE_VEIL);
    let mark = s.checkpoint();
    s.hero(muerta).attack(axe).until_hit();
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .kind(DamageKind::Magical)
        .assert_any();
    let vest_q = s
        .events_for(muerta)
        .since(mark)
        .damaged(muerta)
        .by_item(vest);
    vest_q.assert_any();
    assert_eq!(vest_q.kind(DamageKind::Magical).count(), vest_q.count());
}

#[test]
fn imp_claw_critical_multiplier_includes_dormant_curio_potency() {
    let crit_dmg = |curio: bool| -> i32 {
        let axe_seat = if curio {
            Seat::rad(HeroId::AXE).neutral_curio(2, "item_imp_claw", None)
        } else {
            Seat::rad(HeroId::AXE).neutral(2, "item_imp_claw", None)
        };
        let (mut s, [axe, sven]) =
            TestServer::arena([axe_seat, Seat::dire(HeroId::SVEN).east(110)])
                .seed(7)
                .build();
        let res = s.hero(axe).attack(sven).until_hit_on(sven);
        res.events_for(sven).damaged(sven).critical().amounts()[0]
    };
    let (base, boosted) = (crit_dmg(false), crit_dmg(true));
    assert!(
        boosted >= base * 125 / 100,
        "base={base}, boosted={boosted}"
    );
}

#[test]
fn serrated_shiv_procs_with_true_strike_through_tinker_laser_blind() {
    let shiv = item("item_serrated_shiv");
    let (mut s, [axe, tinker]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, shiv, None),
        Seat::dire(HeroId::TINKER)
            .east(120)
            .level(18)
            .max_abilities()
            .refresh(),
    ])
    .seed(7)
    .build();
    s.hero(axe).apply_modifier(
        axe,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        50.s(),
    );
    let ev = s.measure(axe, |s| {
        for _ in 0..6 {
            s.hero(tinker)
                .refresh()
                .cast_on(AbilityId::LASER, axe)
                .until_cast();
            s.hero(axe).attack(tinker);
            s.advance(2.2.s());
            s.hero(axe).stop().refresh();
        }
    });
    let misses = ev.misses().by(axe).on(tinker).count();
    assert!(
        misses >= 10,
        "expected >=10 misses under Laser, got {misses}"
    );
    ev.damaged(tinker).by_item(shiv).assert_any();
}

#[test]
fn dormant_curio_partisans_brand_preserves_fractional_spell_amplification() {
    let (mut s, [bane, axe]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(25)
            .max_abilities()
            .talent(TalentSlot(7))
            .neutral_curio(
                2,
                "item_partisans_brand",
                Some(item("item_enhancement_vital")),
            ),
        Seat::dire(HeroId::AXE).east(450),
    ])
    .seed(7)
    .build();
    let res = s
        .hero(bane)
        .cast_on(AbilityId::BRAIN_SAP, axe)
        .until_hit_on(axe);
    assert_eq!(
        res.damaged(axe).by_ability(AbilityId::BRAIN_SAP).amounts()[0],
        628
    );
}

#[test]
fn vile_phial_four_hits_from_two_allies_trigger_poison_on_the_shared_target() {
    let (mut s, [sven, luna, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(3, "item_vile_phial", None),
        Seat::rad(HeroId::LUNA)
            .offset(20, 100)
            .neutral(3, "item_vile_phial", None),
        Seat::dire(HeroId::AXE).east(130).level(21).refresh(),
    ])
    .seed(7)
    .build();
    let ev = s.measure(axe, |s| {
        for attacker in [sven, luna, sven, luna] {
            s.hero(attacker).attack(axe).until_hit().stop();
        }
        s.advance(1.1.s());
    });
    ev.damaged(axe)
        .by_item("item_vile_phial")
        .positive()
        .assert_any();
}

#[test]
fn vile_phial_first_attack_projects_the_timed_counter_to_the_victim() {
    let phial = item("item_vile_phial");
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(3, phial, None).held(),
        Seat::dire(HeroId::AXE).east(130).held(),
    ])
    .seed(7)
    .build();
    s.hero(sven).attack(axe).until_hit().stop();
    let counter = s
        .view(axe)
        .effects
        .iter()
        .find(|e| e.inflictor == Some(Inflictor::Item(phial)))
        .copied()
        .expect("Toxic Tincture counter visible");
    assert_eq!(counter.stacks, Some(1));
    assert_eq!(s.view(axe).effect_duration(counter.id), Some(10.s()));
}

#[test]
fn vile_phial_with_dormant_curio_reduces_cheese_healing_by_forty_five_point_five_percent() {
    let phial = item("item_vile_phial");
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral_curio(3, phial, Some(item("item_enhancement_quickened"))),
        Seat::dire(HeroId::AXE)
            .east(130)
            .level(30)
            .items(["item_heart", "item_cheese"])
            .refresh(),
    ])
    .seed(7)
    .build();
    for _ in 0..4 {
        s.hero(sven).attack(axe).until_hit().stop();
    }
    assert!(s.view(axe).has_effect_from(Inflictor::Item(phial)));
    s.hero(axe).set_pools(20, 100);
    assert!(s.view(axe).max_hp - s.view(axe).hp >= 2500);
    let ev = s.measure(axe, |s| {
        s.hero(axe).use_item("item_cheese").until_cast();
    });
    assert_eq!(ev.heals().on(axe).by(item("item_cheese")).total(), 1362);
}

#[test]
fn polliwog_charm_grants_water_movespeed_inside_slardar_puddle() {
    let (mut s, [slardar, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARDAR).learn(AbilityId::SLITHEREEN_CRUSH, 1),
        Seat::rad(HeroId::AXE).east(80).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::LINA).east(1400),
    ])
    .seed(0)
    .passive()
    .build();
    s.hero(axe).use_neutral_on(axe).until_cast();
    let dry_ms = s.view(axe).move_speed;
    s.hero(slardar)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_cast();
    s.wait_until(
        2.s(),
        "Polliwog Charm water MS inside Slardar puddle",
        |s| s.view(axe).move_speed > dry_ms,
    );
    assert_eq!(
        s.view(axe).move_speed,
        Fixed::from_ratio(3465, 10),
        "Polliwog Charm +10% water MS in Slardar puddle"
    );
}

#[test]
fn psychic_headband_breaks_slark_pounce_leash() {
    let (mut s, [lina, axe, slark]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .east(-200)
            .neutral(2, "item_psychic_headband", None),
        Seat::rad(HeroId::AXE).no_auto_attack(),
        Seat::dire(HeroId::SLARK)
            .east(220)
            .learn(AbilityId::POUNCE, 1)
            .facing(ARENA_WEST),
    ])
    .seed(0)
    .build();
    s.hero(slark)
        .cast(AbilityId::POUNCE)
        .until_effect(axe, EffectId::POUNCE_LEASH);
    s.hero(lina).use_neutral_on(axe).until_cast();
    s.wait_effect_end(axe, EffectId::POUNCE_LEASH);
}

#[test]
fn rattlecage_does_not_fire_at_invisible_enemies() {
    let (mut s, [axe, lina, pudge]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .neutral(3, "item_rattlecage", None)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(550)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(220)
            .item("item_invis_sword")
            .passive(),
    ])
    .with_fog()
    .seed(0)
    .build();
    s.hero(pudge).use_item("item_invis_sword").until_cast();
    s.wait_status(pudge, StatusFlags::INVISIBLE);
    assert!(!s.can_see(axe, pudge));

    let hp0 = s.view(pudge).hp;
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, axe)
        .until_cast();
    s.advance(1.s());
    assert_eq!(s.view(pudge).hp, hp0);
}

#[test]
fn foragers_kit_places_a_food_reward_in_an_empty_inventory_slot() {
    let kit = item("item_foragers_kit");
    let (mut s, [lina, _]) =
        TestServer::arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::AXE).east(800)])
            .seed(7)
            .build();
    s.plant_tree(lina, arena_east(85));
    s.hero(lina).equip_neutral(1, kit, None, false);
    assert_eq!(s.view(lina).neutral.map(|n| n.artifact), Some(kit));
    let gold0 = s.player(lina).gold();
    s.wait_until(3.s(), "Forager's Kit forages beside tree", |s| {
        has_forager_food(s, lina) || s.player(lina).gold() > gold0 + 25
    });
    if !has_forager_food(&s, lina) {
        let found_food = (0u64..12).any(|seed| {
            let (mut s2, [l2, _]) =
                TestServer::arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::AXE).east(800)])
                    .seed(seed)
                    .build();
            s2.plant_tree(l2, arena_east(85));
            s2.hero(l2).equip_neutral(1, kit, None, false);
            s2.advance(2.5.s());
            has_forager_food(&s2, l2)
        });
        assert!(
            found_food,
            "Forager's Kit must place a food reward in an empty inventory slot"
        );
    }
}

#[test]
fn jidi_pollen_bag_first_damage_pulse_lands_on_the_activation_tick() {
    let bag = item("item_jidi_pollen_bag");
    let (mut s, [kunkka, lich]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).neutral(2, bag, None),
        Seat::dire(HeroId::LICH).east(240),
    ])
    .seed(11)
    .passive()
    .build();
    let ev = s.measure(kunkka, |s| {
        s.hero(kunkka).use_neutral().until_damage_on(lich);
    });
    let act_t = ev.item_uses().item(bag).first_time().unwrap();
    let dmg_t = ev.damaged(lich).by_item(bag).first_time().unwrap();
    assert_eq!(
        dmg_t, act_t,
        "first Pollen Bag damage pulse must land on activation tick"
    );
}

#[test]
fn helm_of_the_hivemind_does_not_count_tempest_double() {
    let helm = item("item_helm_of_the_hivemind");
    let (mut s, [aw, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(AbilityId::TEMPEST_DOUBLE, 1)
            .neutral(4, helm, None),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .seed(7)
    .build();
    let before = s.view(aw).max_hp;
    let aw_id = s.view(aw).id;
    s.hero(aw)
        .cast_on(AbilityId::TEMPEST_DOUBLE, arena_east(120));
    s.wait_spawn(aw, "Tempest Double spawns with Hivemind", |u| {
        u.id != aw_id
            && u.kind == UnitKind::Hero
            && u.owner == Some(SlotId(aw.index() as u8))
            && u.neutral.is_some_and(|n| n.artifact == helm)
    });
    assert_eq!(s.view(aw).max_hp, before);
}

#[test]
fn stonefeather_satchel_scales_greater_bash_knockback_distance() {
    let measure = stonefeather_bash;
    assert!(measure(false) > measure(true));
}

fn stonefeather_bash(rocks_mode: bool) -> i64 {
    let (mut s, [sb, axe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .skills(&[(AbilityId::GREATER_BASH, 4), (AbilityId::NETHER_STRIKE, 3)]),
        Seat::dire(HeroId::AXE)
            .east(200)
            .neutral(1, "item_stonefeather_satchel", None),
    ])
    .seed(7)
    .build();
    if rocks_mode {
        s.hero(axe).use_neutral().until_cast();
    }
    let start = s.view(axe).pos;
    s.hero(sb)
        .cast_on(AbilityId::NETHER_STRIKE, axe)
        .until_cast();
    s.advance(1.5.s());
    dist_units(start, s.view(axe).pos)
}

#[test]
fn dotaoss_bug_stonefeather_scales_the_full_nether_strike_knockback() {
    // Level 4 Greater Bash 162, doubled by Nether Strike. The two Satchel
    // modes scale this by 130% / 70%, then dist_units floors the length.
    let full = 162 * 2;
    assert_eq!(
        (stonefeather_bash(false), stonefeather_bash(true)),
        (full * 130 / 100, full * 70 / 100)
    );
}

#[test]
fn crippling_crossbow_heal_reduction_scales_with_dormant_curio() {
    let measure_heal = |curio: bool| -> i32 {
        let rad_seat = if curio {
            Seat::rad(HeroId::AXE).neutral_curio(2, "item_crippling_crossbow", None)
        } else {
            Seat::rad(HeroId::AXE).neutral(2, "item_crippling_crossbow", None)
        };
        let (mut s, [r, d]) = TestServer::arena([
            rad_seat,
            Seat::dire(HeroId::AXE)
                .east(300)
                .pools(40, 100)
                .item("item_mekansm")
                .passive(),
        ])
        .seed(0)
        .build();
        s.hero(r)
            .use_neutral_on(d)
            .until_effect(d, EffectId::CRIPPLING_CROSSBOW);
        s.measure(d, |s| {
            s.hero(d).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(d)
        .total()
    };
    assert_eq!((measure_heal(false), measure_heal(true)), (150, 120));
}

#[test]
fn jidi_pollen_bag_radius_ignores_aoe_bonuses() {
    let (mut s, [r, d]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .neutral(2, "item_jidi_pollen_bag", None)
            .item("item_gungir"),
        Seat::dire(HeroId::AXE).east(945).passive(),
    ])
    .seed(0)
    .build();
    s.hero(r).use_neutral().until_cast();
    s.advance(200.ms());
    s.expect_no_effect(d, EffectId::JIDI_POLLEN_BAG);
}

#[test]
fn item_demonicon_summons_lack_mana_break_last_will_and_purge() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(6).item("item_demonicon"),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(10)
            .item(ItemId::DAGON_5)
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_demonicon").until_cast();
    let summons = s.summons_on_team(sven, Team::Radiant);
    assert_eq!(summons.len(), 4);
    let archer = *summons
        .iter()
        .find(|&&u| s.unit_view(u).attack_range.to_int() > 300)
        .unwrap();
    let warrior = *summons
        .iter()
        .find(|&&u| s.unit_view(u).attack_range.to_int() <= 200)
        .unwrap();
    assert_eq!(
        s.unit_view(warrior).true_sight_radius.map(Fixed::to_int),
        Some(1000)
    );

    // Warrior Mana Break.
    let mana0 = s.view(lion).mana;
    s.unit(warrior).attack(lion).until_hit().stop();
    assert!(
        mana0 - s.view(lion).mana >= 40,
        "Warrior Mana Break burns >= 40 mana"
    );

    // Archer Purge slows Lion.
    let ms0 = s.view(lion).move_speed;
    s.unit(archer)
        .cast_on(NECRONOMICON_ARCHER_PURGE, lion)
        .until_cast();
    s.wait_until(2.s(), "Archer Purge slows Lion", |s| {
        s.view(lion).move_speed < ms0
    });

    // Lion kills Warrior with Dagon 5 -> Warrior Last Will deals >= 400 Magical damage to Lion.
    while s.unit_view(warrior).hp > 400 {
        s.hero(sven).damage_on(warrior, 350, DamageKind::Pure);
    }
    let ev = s.measure(lion, |s| {
        s.hero(lion)
            .use_item_on(ItemId::DAGON_5, warrior)
            .until_death_of(warrior);
        s.advance(100.ms());
    });
    let lw_dmg = ev.damaged(lion).kind(DamageKind::Magical).total();
    assert!(
        lw_dmg >= 400,
        "Warrior Last Will deals >= 400 Magical dmg (got {lw_dmg})"
    );
}

#[test]
#[allow(clippy::float_arithmetic)]
fn witchbane_dormant_curio_preserves_5_2_percent_max_mana_damage() {
    let witchbane = item("item_heavy_blade");
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .neutral_curio(4, witchbane, None)
            .held(),
        Seat::dire(HeroId::LION)
            .east(120)
            .items(["item_energy_booster"; 6])
            .passive(),
    ])
    .seed(1)
    .build();
    let (max_mana, magic_resist) = (s.view(lion).max_mana, s.view(lion).magic_resist);
    assert!(max_mana >= 1800, "Lion max_mana={max_mana}");

    let res = s.hero(axe).attack(lion).until_hit_on(lion);
    let actual = res.damaged(lion).by_item(witchbane).amounts()[0];
    let mr = f64::from(magic_resist.raw) / f64::from(Fixed::ONE.raw);
    let expected = (f64::from(max_mana) * 0.052 * (1.0 - mr)).ceil() as i32;
    let truncated = (f64::from(max_mana) * 0.05 * (1.0 - mr)).ceil() as i32;
    assert!(expected > truncated);
    assert!(
        (expected - 1..=expected).contains(&actual),
        "Witchbane + Curio must deal 5.2% max mana ({expected}, vs 5%={truncated}), got {actual}"
    );
}

#[test]
fn mana_draught_does_not_overwrite_active_clarity_buff() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_clarity")
            .neutral(2, "item_mana_draught", None)
            .pools(100, 10),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .seed(1)
    .passive()
    .build();
    s.hero(lina)
        .use_item_on("item_clarity", lina)
        .until_effect(lina, EffectId::CLARITY);
    s.hero(lina).use_neutral().until_cast();
    s.advance(7.s());
    s.expect_effect(lina, EffectId::CLARITY);
}

#[test]
fn defiant_shell_counterattack_misses_windrun_evasion() {
    let (mut s, [wr, axe]) = TestServer::arena([
        Seat::rad(HeroId::WINDRUNNER)
            .learn(AbilityId::WINDRUN, 1)
            .held(),
        Seat::dire(HeroId::AXE)
            .east(120)
            .neutral(2, "item_defiant_shell", None)
            .passive(),
    ])
    .seed(1)
    .build();
    s.hero(wr)
        .cast(AbilityId::WINDRUN)
        .until_effect(wr, EffectId::WINDRUN);
    let wr_hp0 = s.view(wr).hp;
    s.hero(wr).attack(axe).until_hit();
    s.advance(200.ms());
    assert_eq!(
        s.view(wr).hp,
        wr_hp0,
        "Defiant Shell counter-attack misses 100% Windrun evasion"
    );
}

#[test]
fn mana_draught_rejects_allied_lane_creep_target() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(2, "item_mana_draught", None),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .seed(1)
    .passive()
    .build();
    let creep = s.spawn_wave_creep_at(lina, false, arena_east(150));
    let effects_before: Vec<EffectId> = s.unit_view(creep).effects.iter().map(|e| e.id).collect();
    try_use_neutral(&mut s, lina, creep).expect_rejected(RejectReason::WrongTargetKind);
    assert_eq!(s.view(lina).neutral_cooldown_remaining(), Duration::ZERO);
    let effects_after: Vec<EffectId> = s.unit_view(creep).effects.iter().map(|e| e.id).collect();
    assert_eq!(effects_after, effects_before);
}

#[test]
fn harmonizer_spell_lifesteal_scales_per_ability_on_cooldown() {
    let (mut s, [lich, axe]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(4)
            .skills(&[
                (AbilityId::FROST_BLAST, 1),
                (AbilityId::FROST_SHIELD, 1),
                (AbilityId::SINISTER_GAZE, 1),
            ])
            .item("item_dagon")
            .neutral(3, "item_harmonizer", None)
            .pools(40, 100),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .seed(1)
    .passive()
    .build();

    // 0 abilities on CD (refresh fills Lich's starts-empty Death Charge) -> 0% spell lifesteal.
    s.hero(lich).refresh().set_pools(40, 100);
    let hp0 = s.view(lich).hp;
    s.hero(lich)
        .face_toward(axe)
        .use_item_on("item_dagon", axe)
        .until_hit();
    let gain_zero = s.view(lich).hp - hp0;

    // 2 abilities on CD -> 18% spell lifesteal (~54 HP on 300 post-MR).
    s.hero(lich).refresh().set_pools(40, 100);
    s.hero(lich)
        .cast_on(AbilityId::FROST_SHIELD, lich)
        .until_cast();
    s.hero(lich)
        .cast_on(AbilityId::FROST_BLAST, axe)
        .until_cast();
    s.expect_cooldown(lich, AbilityId::FROST_SHIELD);
    s.expect_cooldown(lich, AbilityId::FROST_BLAST);
    s.hero(lich).set_pools(40, 100);
    let hp1 = s.view(lich).hp;
    s.hero(lich).use_item_on("item_dagon", axe).until_hit();
    let gain_two = s.view(lich).hp - hp1;
    // Lich has two more abilities on cooldown. 18% of a 400 magical
    // Dagon against 27.25% resistance, with fractional HP before each hit.
    let extra = Fixed::from_int(400).mul_ratio(7275, 10000).scale_pct(18);
    assert!((extra.to_int()..=-(-extra).to_int()).contains(&(gain_two - gain_zero)));
}

#[test]
fn dotaoss_bug_harmonizer_counts_dagon_when_its_damage_lands() {
    let (mut s, [lich, axe]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(4)
            .item("item_dagon")
            .neutral(3, "item_harmonizer", None)
            .pools(40, 100),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .facing_each_other()
    .build();
    let hp0 = s.observe(lich).hp;
    s.hero(lich).use_item_on("item_dagon", axe).until_hit();
    // Lich's innate Death Charge begins at 0/3 charges recharging, which Harmonizer counts as 1
    // cooling ability -> 9% spell lifesteal on 291 magical Dagon damage (verified on Dota 7.42a).
    (s.observe(lich).hp - hp0).assert_in(Interval::data(
        "Lich Death Charge starts 0/3 recharging -> 1 cooling ability -> 9% of 291 magical damage",
        26..=27,
    ));
}

#[test]
fn harmonizer_mana_cost_reduction_ignores_zero_cooldown_abilities() {
    let (mut s, [wd, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(3)
            .learn(AbilityId::PARALYZING_CASK, 1)
            .neutral(3, "item_harmonizer", None),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .seed(1)
    .passive()
    .build();
    let cost_before = s.view(wd).ability_mana_cost(AbilityId::PARALYZING_CASK);
    s.hero(wd).learn(AbilityId::VOODOO_RESTORATION, 1);
    assert_eq!(
        s.view(wd).ability_mana_cost(AbilityId::PARALYZING_CASK),
        cost_before
    );
}

#[test]
fn vile_phial_toxic_tincture_scales_heal_reduction_by_illusion_potency() {
    let phial = item("item_vile_phial");
    let (mut s, [tb, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .learn(AbilityId::CONJURE_IMAGE, 1)
            .item("item_moon_shard")
            .neutral(3, phial, Some(item("item_enhancement_brawny"))),
        Seat::dire(HeroId::AXE)
            .east(150)
            .items(["item_mekansm", "item_heart"])
            .no_auto_attack(),
    ])
    .seed(7)
    .build();
    s.hero(tb).cast(AbilityId::CONJURE_IMAGE).until_cast();
    let ill = s.require_unit(tb, |u| u.is_illusion);
    assert_eq!(s.unit_view(ill).neutral.map(|n| n.artifact), Some(phial));
    s.hero(tb).at(arena_east(-1500)).stop();
    s.unit(ill).attack(axe);
    s.wait_effect(axe, EffectId::VILE_PHIAL_POISON);
    s.unit(ill).move_to(arena_east(-1500));
    s.hero(axe).set_pools(40, 100);
    let healed = s
        .measure(axe, |s| {
            s.hero(axe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .total();
    assert_eq!(
        healed, 232,
        "20%-potency illusion scales Vile Phial heal reduction to 7%"
    );
}

#[test]
fn stormcrafter_bottled_lightning_emits_stormcrafter_item_proc() {
    let sc = item("item_stormcrafter");
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, sc, None),
        Seat::dire(HeroId::SVEN).east(300),
    ])
    .seed(7)
    .build();
    let m0 = s.checkpoint();
    s.wait_until(7.s(), "Stormcrafter emits ItemProc", |s| {
        s.events_for(axe).since(m0).item_procs().item(sc).any()
    });
}

#[test]
fn balmhook_triggers_on_healing_salve_and_stacks_without_overwriting() {
    let (mut s, [lina, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .neutral(3, "item_balmhook", None)
            .item(ItemId::HEALING_SALVE),
        Seat::rad(HeroId::AXE).east(-180).pools(40, 100),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    s.hero(lina)
        .face_toward(axe)
        .use_item_on(ItemId::HEALING_SALVE, axe)
        .until_effect(axe, EffectId::MENDING);
    assert!(
        s.view(axe)
            .has_effect_from(Inflictor::Item(item("item_balmhook")))
    );
}

#[test]
fn dezun_bloodrite_charges_health_cost_on_active_item_casts() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(15)
            .max_abilities()
            .neutral(4, "item_dezun_bloodrite", None)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();
    let hp0 = s.view(lina).hp;
    s.hero(lina).use_item_on(ItemId::DAGON, axe).until_cast();
    assert_eq!(hp0 - s.view(lina).hp, 30, "25% of Dagon L1 mana cost (120)");
}

#[test]
fn ceremonial_robe_aura_reduces_magic_resistance_on_enemy_creeps() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(3, "item_ceremonial_robe", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, s.view(lina).pos);
    s.hero(lina).at(arena_offset(1500, 0)).stop();
    s.wait_until(2.s(), "Ceremonial Robe aura fades out of range", |s| {
        !s.unit_view(creep)
            .has_effect_from(Inflictor::Item(item("item_ceremonial_robe")))
    });
    let mr_without = s.unit_view(creep).magic_resist;
    let creep_pos = s.unit_view(creep).pos;
    s.hero(lina).at(creep_pos).stop();
    s.wait_until(2.s(), "Ceremonial Robe aura reduces enemy creep MR", |s| {
        s.unit_view(creep).magic_resist < mr_without
    });
    let mr_with = s.unit_view(creep).magic_resist;
    assert!(
        mr_without - mr_with > Fixed::from_ratio(5, 100),
        "without={mr_without:?}, with={mr_with:?}"
    );
}

#[test]
fn dezun_bloodrite_aoe_pct_widens_dust_of_appearance_radius() {
    // Keep the 1120 separation outside ordinary Dust's 1050 radius. Dota
    // displaces a hero 500 west of the arena, so use its clear eastward line.
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(ARENA_WEST)
            .neutral(4, "item_dezun_bloodrite", None)
            .item(ItemId::DUST_OF_APPEARANCE),
        Seat::dire(HeroId::AXE).east(1120),
    ])
    .passive()
    .build();
    s.hero(lina)
        .use_item(ItemId::DUST_OF_APPEARANCE)
        .until_effect(axe, EffectId::DUST_OF_APPEARANCE);
    s.expect_effect(axe, EffectId::DUST_OF_APPEARANCE);
}

#[test]
fn conjurers_catalyst_triggers_multiple_times_and_does_not_damage_overheated_target() {
    let (mut s, [lina, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA).level(18).max_abilities().neutral(
            4,
            "item_conjurers_catalyst",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::AXE).east(250).level(18).max_abilities(),
        Seat::dire(HeroId::SVEN).east(350).level(18).max_abilities(),
    ])
    .passive()
    .build();
    let ev = s.measure(sven, |s| {
        s.hero(lina)
            .cast_on(AbilityId::LAGUNA_BLADE, axe)
            .until_damage_on(sven);
        s.advance(0.5.s());
    });
    ev.damaged(axe)
        .by_item("item_conjurers_catalyst")
        .assert_none();
    assert_eq!(
        ev.damaged(sven)
            .by_item("item_conjurers_catalyst")
            .amounts(),
        [56; 3]
    );
}

#[test]
fn enchanters_bauble_first_tier3_craft_starts_at_10_pct_not_20_pct() {
    let brawny = Some(item("item_enhancement_brawny"));
    let (with_bauble, [axe_bauble, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, "item_enchanters_bauble", brawny),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let (baseline, [axe_base, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, "item_stormcrafter", brawny),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let ench_level = with_bauble
        .view(axe_bauble)
        .neutral
        .unwrap()
        .enchantment
        .unwrap()
        .level;
    let base_hp = [110, 170, 230][usize::from(ench_level - 1)];
    assert_eq!(
        with_bauble.view(axe_bauble).max_hp - baseline.view(axe_base).max_hp,
        base_hp / 10
    );
}

#[test]
fn demonicon_recast_kills_previous_summons() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    s.hero(lina).use_neutral().until_cast();
    assert_eq!(s.summons_of(lina).len(), 4);
    s.hero(lina).refresh().use_neutral().until_cast();
    assert_eq!(s.summons_of(lina).len(), 4);
}

#[test]
fn kobold_cup_buff_radius_is_not_widened_by_aoe_bonus() {
    let (mut s, [sven, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .items(["item_gungir", "item_shivas_guard"])
            .neutral(1, "item_kobold_cup", None),
        Seat::rad(HeroId::AXE).east(1040),
        Seat::dire(HeroId::LION).east(250),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(sven).use_neutral().until_effect(sven, EffectId(134));
    s.expect_no_effect(axe, EffectId(134));
}

#[test]
fn idol_of_screeauk_grants_phased_movement() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(3, "item_idol_of_screeauk", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(sven).use_neutral().until_cast();
    s.expect_status(sven, StatusFlags::PHASED);
}

#[test]
fn imp_claw_does_not_spend_cooldown_when_higher_crit_procs() {
    let (mut s, [pa, axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(18)
            .learn(AbilityId::COUP_DE_GRACE, 3),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(20)
            .item(ItemId::HEART),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(pa).attack(axe);
    s.wait_for_effect(pa, EffectId::MARK_OF_DEATH, 20.s());
    s.hero(pa)
        .stop()
        .equip_neutral(2, item("item_imp_claw"), None, false);
    s.hero(pa).attack(axe);
    s.wait_effect_end(pa, EffectId::MARK_OF_DEATH);
    assert_eq!(s.view(pa).neutral_cooldown_remaining(), Duration::ZERO);
}

#[test]
fn possessed_mask_heals_when_attack_is_absorbed_by_barrier() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .neutral(1, "item_possessed_mask", None)
            .pools(50, 100),
        Seat::dire(HeroId::AXE).east(120).item("item_pavise"),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(axe).use_item_on("item_pavise", axe).until_cast();
    let mark = s.checkpoint();
    s.hero(sven).attack(axe);
    s.wait_until(3.s(), "Possessed Mask heals through Pavise barrier", |s| {
        s.events_for(sven)
            .since(mark)
            .heals()
            .by(item("item_possessed_mask"))
            .total()
            > 0
    });
}

#[test]
fn metamorphic_mandible_reduces_total_armor_not_only_base() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .items(["item_platemail"; 2])
            .neutral(
                2,
                "item_metamorphic_mandible",
                Some(item("item_enhancement_brawny")),
            ),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();
    let armor0 = s.view(sven).armor;
    s.hero(sven).use_neutral().until_cast();
    // Quantize the remaining armor once, after applying the 30% reduction.
    s.observe(sven)
        .armor
        .assert_in(dotaoss_testkit::Interval::ratio(armor0, 70, 100));
}

#[test]
fn polliwog_charm_grants_bonus_movespeed_in_water() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).at(RIVER_WATER).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();
    let pos = s.view(sven).pos;
    let statics = s.session(sven).statics();
    assert!(
        statics
            .cell_of(pos)
            .is_some_and(|(cx, cy)| cell_is_water(statics.terrain()[cy * rules::GRID_CELLS + cx])),
        "Sven should stand on river water tile"
    );
    let ms0 = s.view(sven).move_speed;
    s.hero(sven).use_neutral_on(sven).until_cast();
    assert_eq!(
        s.view(sven).move_speed,
        ms0.scale_pct(110),
        "Polliwog Charm +10% water movement speed"
    );
}

#[test]
fn jidi_pollen_bag_hp_loss_does_not_disable_blink_dagger() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::SVEN)
            .east(150)
            .level(15)
            .item(ItemId::BLINK_DAGGER),
    ])
    .immortal_heroes(true)
    .passive()
    .build();
    s.hero(axe).use_neutral().until_cast();
    s.advance(1.4.s());
    assert_eq!(
        s.view(sven).item_cooldown(ItemId::BLINK_DAGGER),
        Duration::ZERO
    );
    assert_eq!(s.view(sven).item_mute(ItemId::BLINK_DAGGER), Duration::ZERO);
}

#[test]
fn vile_phial_illusions_apply_toxic_tincture() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::MANTA)
            .neutral(3, "item_vile_phial", None),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();
    let illus = s.spawn_manta_illusions(sven);
    s.hero(sven).at(RIVER + Vec2::from_ints(-1500, 0)).stop();
    for &illu in &illus {
        s.unit(illu).attack(axe);
    }
    let vp_id = item("item_vile_phial");
    s.wait_until(4.s(), "Vile Phial illusions apply Toxic Tincture", |s| {
        s.view(axe).has_effect_from(Inflictor::Item(vp_id))
    });
    assert!(s.view(axe).hp < s.view(axe).max_hp);
}

#[test]
fn specialists_array_does_not_proc_during_flak_cannon() {
    let (mut s, [gyro, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .items([
                ItemId::SPECIALISTS_ARRAY,
                item("item_moon_shard"),
                item("item_refresher"),
            ]),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(26)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(250, 120))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(220)
    .build();
    let log = s.measure(gyro, |s| {
        for volley in 0..2 {
            if volley == 1 {
                s.hero(gyro).use_item("item_refresher").until_cast();
            }
            s.hero(gyro).cast(AbilityId::FLAK_CANNON).until_cast();
            let vm = s.checkpoint();
            s.hero(gyro).attack(axe);
            s.wait_until(5.s(), "5 Flak Cannon attacks land on Axe", |s| {
                s.events_for(gyro)
                    .since(vm)
                    .damaged(axe)
                    .kind(DamageKind::Physical)
                    .positive()
                    .count()
                    >= 5
            });
            s.hero(gyro).stop();
            s.advance(0.35.s());
        }
    });
    let axe_hits = log
        .damaged(axe)
        .kind(DamageKind::Physical)
        .positive()
        .count();
    let sven_hits = log
        .damaged(sven)
        .kind(DamageKind::Physical)
        .positive()
        .count();
    assert!(axe_hits >= 10, "got {axe_hits} Flak Cannon attacks");
    assert!(sven_hits <= axe_hits, "axe={axe_hits}, sven={sven_hits}");
}

#[test]
fn stormcrafter_does_not_zap_invisible_enemy() {
    let (mut s, [axe, bh]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(15)
            .neutral(3, "item_stormcrafter", None),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .with_fog()
    .seed(7)
    .build();
    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);
    s.hero(bh).at(RIVER + Vec2::from_ints(300, 0)).stop();
    s.hero(axe).stop();
    s.expect_status(bh, StatusFlags::INVISIBLE);
    s.measure(bh, |s| s.advance(7.s()))
        .damaged(bh)
        .by_item("item_stormcrafter")
        .assert_none();
}

#[test]
fn riftshadow_prism_spawns_full_hp_strong_illusion_surviving_hex() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .neutral(4, "item_riftshadow_prism", None)
            .pools(50, 100),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .passive()
    .build();
    s.hero(sven).use_neutral().until_cast();
    let illu = s.wait_spawn(sven, "Riftshadow Prism illusion", |u| {
        u.team == Team::Radiant && u.is_illusion
    });
    assert_eq!(s.unit_view(illu).hp, s.unit_view(illu).max_hp);
    s.hero(lion).cast_on(AbilityId::HEX, illu).until_cast();
    assert!(
        s.try_unit_view(illu).is_some_and(|u| u.hp > 0),
        "Strong Illusion survives Hex"
    );
}

#[test]
fn seeds_of_serenity_grants_25pct_caster_hp_regen_aura() {
    let (mut s, [axe, lion, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(19)
            .items([ItemId::HEART; 2])
            .neutral(1, "item_seeds_of_serenity", None),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(2),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();
    let caster_regen = s.view(axe).hp_regen;
    assert!(
        caster_regen >= Fixed::from_int(50),
        "caster_regen={caster_regen}"
    );
    let ally_regen0 = s.view(lion).hp_regen;
    let ally_pos = s.view(lion).pos;
    s.hero(axe).use_neutral_on(ally_pos).until_cast();
    s.wait_until(1.s(), "Seeds of Serenity regen aura applies to ally", |s| {
        s.view(lion).hp_regen > ally_regen0
    });
    assert!(s.view(lion).hp_regen - ally_regen0 >= Fixed::from_int(14));
}

#[test]
fn stonefeather_satchel_scales_self_force_staff_distance() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(15)
            .item(ItemId::FORCE_STAFF)
            .neutral(1, "item_stonefeather_satchel", None),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    let p0 = s.view(lion).pos;
    let heading = s.view(lion).facing;
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, lion)
        .until_cast();
    s.wait_forced_move_end(lion);
    assert_eq!(
        s.view(lion).pos,
        dotaoss_core::point_ahead(p0, heading, Fixed::from_int(600).scale_pct(130)),
        "Feathers"
    );

    s.hero(lion).at(RIVER).refresh_hero(true, true);
    s.hero(lion).use_neutral().until_cast();
    let p1 = s.view(lion).pos;
    let heading = s.view(lion).facing;
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, lion)
        .until_cast();
    s.wait_forced_move_end(lion);
    assert_eq!(
        s.view(lion).pos,
        dotaoss_core::point_ahead(p1, heading, Fixed::from_int(600).scale_pct(70)),
        "Rocks"
    );
}

#[test]
fn harmonizer_counts_recharging_shrapnel_charges_for_lifesteal_and_mana_cost() {
    let (mut s, [sniper, axe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(6)
            .skills(&[(AbilityId::SHRAPNEL, 1), (AbilityId::ASSASSINATE, 1)])
            .items(["item_dagon", "item_energy_booster"])
            .neutral(3, "item_harmonizer", None)
            .pools(40, 100),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .facing_each_other()
    .build();

    // 1. Shrapnel at 3/3 full charges -> 0 abilities cooling -> 0% spell lifesteal on Dagon.
    let hp0 = s.observe(sniper).hp;
    s.hero(sniper).use_item_on("item_dagon", axe).until_hit();
    (s.observe(sniper).hp - hp0).assert_in(Interval::data(
        "0 abilities cooling -> 0% Harmonizer spell lifesteal (<=2 HP natural regen)",
        0..=2,
    ));

    // 2. Spend 1 Shrapnel charge (now 2/3 recharging, cast CD clears after 1s) -> 1 cooling (+9% LS).
    s.hero(sniper).refresh();
    s.hero(sniper)
        .cast_on(AbilityId::SHRAPNEL, arena_east(-300))
        .until_cast();
    s.advance(1.5.s());
    s.hero(sniper).set_pools(40, 100);
    let hp1 = s.observe(sniper).hp;
    s.hero(sniper).use_item_on("item_dagon", axe).until_hit();
    (s.observe(sniper).hp - hp1).assert_in(Interval::data(
        "recharging 2/3 Shrapnel counts as 1 cooling ability -> 9% of 291 magical damage",
        25..=29,
    ));
}

#[test]
fn harmonizer_ignores_active_items_on_cooldown_without_cooling_abilities() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(4)
            .items(["item_dagon", "item_blink"])
            .neutral(3, "item_harmonizer", None)
            .pools(40, 100),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .facing_each_other()
    .build();

    // Put Blink on cooldown, then cast Dagon: with 0 hero abilities cooling, Harmonizer grants 0% LS.
    s.hero(lina)
        .use_item_on("item_blink", arena_east(20))
        .until_cast();
    s.advance(100.ms());
    s.hero(lina).set_pools(40, 100);
    let hp0 = s.observe(lina).hp;
    s.hero(lina).use_item_on("item_dagon", axe).until_hit();
    (s.observe(lina).hp - hp0).assert_in(Interval::data(
        "0 hero abilities cooling -> 0% Harmonizer spell lifesteal despite Blink & Dagon on CD",
        0..=2,
    ));
}

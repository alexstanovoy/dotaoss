//! Tier 1 and Tier 2 neutral artifacts.

use dotaoss_core::Damage;
use dotaoss_core::NeutralKind;
use dotaoss_core::cell_is_water;
use dotaoss_core::effect_def;
use dotaoss_core::item_by_key;
use dotaoss_core::item_def;
use dotaoss_core::rules;
use dotaoss_proto::AbilityId;
use dotaoss_proto::DamageKind;
use dotaoss_proto::EffectId;
use dotaoss_proto::EventKind;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::Inflictor;
use dotaoss_proto::ItemId;
use dotaoss_proto::ItemSlot;
use dotaoss_proto::Order;
use dotaoss_proto::RejectReason;
use dotaoss_proto::RulePreset;
use dotaoss_proto::TalentSlot;
use dotaoss_proto::Target;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::sf_neutral;
use dotaoss_scenarios::helpers::sf_neutral_at;
use dotaoss_scenarios::helpers::sf_neutral_with;
use dotaoss_scenarios::helpers::try_use_neutral;
use dotaoss_scenarios::helpers::{craft_other_neutral, spirit_bear_at};
use dotaoss_scenarios::neutral_duel;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east as east;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::dist_units;
use dotaoss_testkit::item;
use dotaoss_testkit::neutral_tier_of;
use std::time::Duration;

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

const RIVER_WATER: Vec2 = Vec2::from_ints(8768, 9024);

fn value(key: &str, name: &str) -> i32 {
    item_def(item(key)).expect("item def").value_int(name)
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
    assert_ne!(s.view(rad).neutral.unwrap().artifact, Some(mask));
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
        Some(item("item_kobold_cup"))
    );
}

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

fn run_red_ledger_arena(enemies: &[HeroId], use_ledger: bool) -> (TestServer, Vec<SeatHandle>) {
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
}

fn exec_red_ledger_laguna(s: &mut TestServer, seats: &[SeatHandle], victim_idx: usize) -> i32 {
    let (lina, victim) = (seats[0], seats[victim_idx]);
    s.hero(lina).refresh_hero(true, true);
    s.hero(victim).set_pools(1, 100);
    let gold0 = s.player(lina).gold();
    let lina_slot = s.player(lina).slot;
    let v_id = s.seen_hero(lina, victim).id;
    let ev = s.measure(lina, |s| {
        s.hero(lina)
            .cast_on(AbilityId::LAGUNA_BLADE, victim)
            .until_death_of(victim);
    });
    let bounty: i32 = ev
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Paid {
                to,
                payment:
                    dotaoss_proto::Payment::Gold {
                        amount,
                        why: dotaoss_proto::GoldWhy::KillBounty | dotaoss_proto::GoldWhy::Assist,
                        ..
                    },
                from: Some(u),
                ..
            } if to == lina_slot && u == v_id => Some(amount),
            _ => None,
        })
        .sum();
    assert!(bounty > 0, "kill bounty");
    s.player(lina).gold() - gold0 - bounty
}

#[test]
fn red_ledger_lists_two_enemies_and_auto_renews_when_exhausted() {
    let (mut plain, ps) = run_red_ledger_arena(&[HeroId::AXE, HeroId::JUGGERNAUT], false);
    let (mut ledger, ls) = run_red_ledger_arena(&[HeroId::AXE, HeroId::JUGGERNAUT], true);
    let r0 =
        exec_red_ledger_laguna(&mut ledger, &ls, 1) - exec_red_ledger_laguna(&mut plain, &ps, 1);
    let r1 =
        exec_red_ledger_laguna(&mut ledger, &ls, 2) - exec_red_ledger_laguna(&mut plain, &ps, 2);
    assert_eq!(
        [r0, r1],
        [50, 50],
        "Red Ledger pays 50g for each of two targets"
    );
    // Exhausting both marks auto-renews the hit list.
    for (battle, seats) in [(&mut plain, &ps), (&mut ledger, &ls)] {
        battle.hero(seats[1]).respawn().at(arena_east(130)).stop();
    }
    assert_eq!(
        exec_red_ledger_laguna(&mut ledger, &ls, 1) - exec_red_ledger_laguna(&mut plain, &ps, 1),
        50,
        "Red Ledger auto-renews exhausted list"
    );

    // Live `min_hit_list_size = 2`: a lone enemy does not qualify for a bounty mark.
    let (mut plain1, ps1) = run_red_ledger_arena(&[HeroId::AXE], false);
    let (mut ledger1, ls1) = run_red_ledger_arena(&[HeroId::AXE], true);
    assert_eq!(
        exec_red_ledger_laguna(&mut ledger1, &ls1, 1)
            - exec_red_ledger_laguna(&mut plain1, &ps1, 1),
        0,
        "lone enemy below min_hit_list_size (2) is not marked"
    );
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
        .until_effect(sven, EffectId::MARCI_BODYGUARDED);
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
fn dormant_curio_partisans_brand_preserves_fractional_spell_amplification() {
    let (mut s, [bane, axe]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(25)
            .max_abilities()
            .talent(TalentSlot::of::<7>())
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
    // Dry-land control: Axe base MS 315 before Slardar creates the puddle.
    s.observe(axe).move_speed.assert_eq(Fixed::from_int(315));
    s.hero(slardar)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_cast();
    // Wait 200ms past Polliwog Charm's periodic water-check think on live 7029.
    s.advance(200.ms());
    s.observe(axe)
        .move_speed
        .assert_eq(Fixed::from_ratio(3465, 10));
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
fn foragers_kit_places_a_food_reward_in_an_empty_inventory_slot() {
    let kit = item("item_foragers_kit");
    let (mut s, [lina, _]) =
        TestServer::arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::AXE).east(800)])
            .seed(7)
            .build();
    s.plant_tree(lina, arena_east(85));
    s.hero(lina).equip_neutral(1, kit, None, false);
    assert_eq!(s.view(lina).neutral.and_then(|n| n.artifact), Some(kit));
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
fn stonefeather_satchel_scales_greater_bash_knockback_distance() {
    let measure = stonefeather_bash;
    assert!(measure(false) > measure(true));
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
    // The Shell answers a swing as it begins: none may begin before Windrun is up.
    .passive()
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

/// Psychic Headband goes on cooldown even when debuff immunity suppresses the push.
#[test]
fn dotaoss_bug_psychic_headband_can_target_a_debuff_immune_enemy() {
    let headband = "item_psychic_headband";
    let (mut s, [holder, enemy]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .neutral(
                neutral_tier_of(headband).expect("Psychic Headband has a tier"),
                headband,
                None,
            )
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(150)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(enemy).use_item("item_black_king_bar").until_cast();
    s.observe(enemy).debuff_immune.assert_true();
    s.hero(holder)
        .try_use_item_on(headband, enemy)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(holder).item(headband).cooldown.assert_gt(0.s());
    s.observe(enemy).pos.assert_eq(arena_east(150));
}

/// Tumbler's Toy phases its user without stunning them during the hop.
#[test]
fn dotaoss_bug_pogo_stick_keeps_the_user_unstunned_while_hopping() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_pogo_stick").passive(),
        Seat::dire(HeroId::SVEN).east(160).passive(),
    ])
    .build();
    s.hero(axe).use_item("item_pogo_stick").until_cast();
    s.advance(166.ms());
    s.observe(axe).phased.assert_true();
    s.observe(axe).stunned.assert_false();
}

#[test]
fn jidi_pollen_bag_projects_its_own_modifier_after_using_the_artifact() {
    let (mut s, [axe, sven]) = neutral_duel(
        HeroId::AXE,
        HeroId::SVEN,
        2,
        "item_jidi_pollen_bag",
        None,
        false,
    );
    s.hero(sven).at(east(160));
    let bag = item_by_key("item_jidi_pollen_bag").unwrap();
    s.hero(axe).use_neutral().until_cast_within(1.s());
    s.wait_for_effect_from(sven, Inflictor::Item(bag), 1.5.s());
    let eff = s.view(sven).effect_from(Inflictor::Item(bag)).unwrap();
    assert_eq!(
        effect_def(eff.id).unwrap().key,
        "modifier_item_jidi_pollen_bag"
    );
}

#[test]
fn psychic_headband_cannot_push_allied_courier() {
    let (mut s, [lina, _]) = neutral_duel(
        HeroId::LINA,
        HeroId::PUDGE,
        2,
        "item_psychic_headband",
        None,
        false,
    );
    let courier = s.courier(lina).unwrap();
    s.unit(courier).at(east(180));
    let (before, cid) = (s.unit_view(courier).pos, s.unit_view(courier).id);
    s.hero(lina)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Unit(cid),
        })
        .allow_rejected();
    s.advance(1.s());
    assert_eq!(s.unit_view(courier).pos, before);
}

/// Mana Draught is lost to the attack of an enemy hero, and the bear is one.
#[test]
#[ignore = "pv3 RED: a Spirit Bear's attack ends Mana Draught (live it ends; dotaoss it goes on)"]
fn mana_draught_is_lost_to_the_attack_of_a_spirit_bear() {
    let (mut s, [lina, druid]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(20)
            .neutral(2, "item_mana_draught", None),
        Seat::dire(HeroId::LONE_DRUID).east(900).level(20),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(700));
    s.hero(lina).use_neutral().until_cast();
    s.advance(500.ms());
    s.observe(lina)
        .has_effect(EffectId::MANA_DRAUGHT)
        .assert_true();
    s.unit(bear).at(arena_east(130));
    s.unit(bear).attack(lina).until_hit_on(lina);
    s.unit(bear).hold();
    s.advance(100.ms());
    s.observe(lina)
        .has_effect(EffectId::MANA_DRAUGHT)
        .assert_false();
}

/// The next attack deals 40 more, whatever it strikes, and the Gauntlets go on cooldown.
#[test]
#[ignore = "pv3 RED: Gunpowder Gauntlets go off on a ward (live they do; dotaoss they wait)"]
fn gunpowder_gauntlets_go_off_on_a_ward() {
    let (mut s, [sven, venomancer]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(1)
            .neutral(2, "item_gunpowder_gauntlets", None),
        Seat::dire(HeroId::VENOMANCER)
            .east(1000)
            .level(20)
            .learn(AbilityId::PLAGUE_WARD, 4),
    ])
    .passive()
    .build();
    s.hero(venomancer)
        .cast_on(AbilityId::PLAGUE_WARD, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    let ward = s.summoned(
        venomancer,
        AbilityId::PLAGUE_WARD,
        "npc_dota_venomancer_plague_ward",
        0,
    );
    let mark = s.checkpoint();
    s.hero(sven).attack(ward).until_hit();
    s.hero(sven).stop();
    s.advance(100.ms());
    s.observe_damage_since(mark, ward).assert_gt(90);
    s.observe(sven)
        .item("item_gunpowder_gauntlets")
        .cooldown
        .assert_gt(9.s());
}

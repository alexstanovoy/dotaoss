//! Warlock (`npc_dota_hero_warlock`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use crate::game::systems::{MAX_WARLOCK_GOLEMS_PER_OWNER, MAX_WARLOCK_IMPS_PER_OWNER};
use crate::game::{Dispel, DispelPower, wire_id};

use super::hero_harness::{
    HeroTestFixture, attack_hit_events, give_item, grant_scepter, grant_shard, hits_on,
    push_attack_hit, stats_of,
};

const FATAL_BONDS: u8 = 0;
const SHADOW_WORD: u8 = 1;
const UPHEAVAL: u8 = 2;
const CHAOTIC_OFFERING: u8 = 4;

fn warlock_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::WARLOCK, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

#[test]
fn warlock_l1_stats_match_replay_and_fatal_bonds_shares_damage_without_recursion() {
    let mut fx = warlock_fixture(400);
    let s1 = stats_of(&fx.world, fx.hero);
    assert_eq!(s1.damage, 52);
    assert_eq!(s1.damage_spread, 10);
    assert_eq!(s1.move_speed, Fixed::from_int(300));
    assert_eq!(s1.attack_range, Fixed::from_int(600));
    assert_eq!(s1.vision, Fixed::from_int(800)); // pregame is night

    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 1, 0]);
    let foe_pos = fx.pos(fx.foe);
    let creep = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + rules::units(200),
            y: foe_pos.y,
        },
    );
    fx.world.refresh_stats();

    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(FATAL_BONDS),
        Target::Unit(wire_id(fx.foe)),
    ));
    fx.step(1);
    assert!(fx.has_effect(fx.foe, EffectId::FATAL_BONDS));
    assert!(fx.has_effect(creep, EffectId::FATAL_BONDS));

    // Dealing 200 Pure damage to primary foe shares 24% (48 damage) to bonded creep,
    // without triggering recursive damage back onto foe!
    let foe_hp0 = fx.hp(fx.foe).to_int();
    fx.world
        .push_hit(Some(fx.hero), fx.foe, 200, DamageKind::Pure, None);
    let events = fx.world.advance_trusted(&[]);
    assert_eq!(
        foe_hp0 - fx.hp(fx.foe).to_int(),
        200,
        "Fatal Bonds must not infinitely recurse back onto the damaged unit"
    );
    assert_eq!(
        hits_on(&events, creep).collect::<Vec<_>>(),
        [48],
        "24% of 200 shared (L4 `damage_share_percentage`)"
    );

    // Linken's Sphere blocks Fatal Bonds cast.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[FATAL_BONDS as usize].cooldown = 0;
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx.world.refresh_stats();
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(FATAL_BONDS),
        Target::Unit(wire_id(fx.foe)),
    ));
    fx.step(1);
    assert!(
        !fx.has_effect(fx.foe, EffectId::FATAL_BONDS),
        "Linken's must block Fatal Bonds"
    );
}

#[test]
fn shadow_word_heals_ally_damages_enemy_in_aoe_and_talents() {
    let mut fx = warlock_fixture(600);
    fx.set_level_and_skills(fx.hero, 15, [0, 4, 0, 1, 0]);
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0))); // +8% MS
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(2))); // +15 dmg/heal

    // Hurt Warlock and cast Shadow Word on self (ally target, no Linken's!).
    let max_hp = stats_of(&fx.world, fx.hero).max_hp;
    fx.world.health.get_mut(fx.hero).unwrap().hp = max_hp * Fixed::from_ratio(50, 100);
    let ms_base = stats_of(&fx.world, fx.hero).move_speed;
    let hp_before = fx.hp(fx.hero).to_int();
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(SHADOW_WORD),
        Target::Unit(wire_id(fx.hero)),
    ));
    fx.step(30); // 1 second
    assert!(fx.has_effect(fx.hero, EffectId::SHADOW_WORD));
    assert!(
        fx.hp(fx.hero).to_int() > hp_before + 30,
        "Shadow Word must heal ally"
    );
    assert!(
        stats_of(&fx.world, fx.hero).move_speed > ms_base,
        "L10 Left talent must grant ally MS bonus"
    );

    // Cast Shadow Word on enemy: deals periodic Magical damage and slows with L10 talent.
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[SHADOW_WORD as usize].cooldown = 0;
    let foe_hp0 = fx.hp(fx.foe);
    let foe_ms0 = stats_of(&fx.world, fx.foe).move_speed;
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(SHADOW_WORD),
        Target::Unit(wire_id(fx.foe)),
    ));
    fx.step(30);
    assert!(fx.has_effect(fx.foe, EffectId::SHADOW_WORD));
    assert!(fx.hp(fx.foe) < foe_hp0, "Shadow Word must damage enemy");
    assert!(
        stats_of(&fx.world, fx.foe).move_speed < foe_ms0,
        "L10 Left talent must slow enemy"
    );

    // P0 #1: 7.42 BKB — Shadow Word AoE Magical DoT hits a BKB'd enemy while L10 slow is suppressed.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    let foe_pos = fx.pos(fx.foe);
    let creep = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + rules::units(100),
            y: foe_pos.y,
        },
    );
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.refresh_stats();
    fx.world.refresh_sight();
    fx.use_item(1, 0, Target::None);
    fx.step(1);
    assert!(fx.world.is_debuff_immune(fx.foe));

    fx.world.abilities.get_mut(fx.hero).unwrap().slots[SHADOW_WORD as usize].cooldown = 0;
    let bkb_hp0 = fx.hp(fx.foe);
    let bkb_ms0 = stats_of(&fx.world, fx.foe).move_speed;
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(SHADOW_WORD),
        Target::Unit(wire_id(creep)),
    ));
    fx.step(30);
    assert!(
        fx.hp(fx.foe) < bkb_hp0,
        "7.42 BKB: Shadow Word AoE Magical DoT must damage BKB'd enemy"
    );
    assert_eq!(
        stats_of(&fx.world, fx.foe).move_speed,
        bkb_ms0,
        "BKB must dormantly suppress Shadow Word L10 movement slow"
    );
}

#[test]
fn upheaval_channel_ramping_slow_bkb_magical_dot_shard_imps_and_teardown() {
    let mut fx = warlock_fixture(300);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 4, 1, 0]);
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(3))); // L15 Right: ally AS
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(4))); // L20 Left: +50 base/max dmg
    grant_shard(&mut fx.world, fx.hero);

    let foe_pos = fx.pos(fx.foe);
    let hp0 = fx.hp(fx.foe);
    fx.cast(0, UPHEAVAL, Target::Pos(foe_pos));
    // Step 2.6s (78 ticks, includes 0.4s cast point): ramping slow, Magical DoT, and 1 Shard Imp!
    fx.step(78);
    assert!(fx.has_effect(fx.foe, EffectId::UPHEAVAL));
    assert!(fx.hp(fx.foe) < hp0, "Upheaval must deal Magical DoT");
    let imp = fx
        .world
        .timed_summons
        .0
        .iter()
        .find(|s| s.owner == fx.hero && s.ability == AbilityId::ELDRITCH_SUMMONING)
        .map(|s| s.entity)
        .expect("Shard Upheaval must spawn Minor Imps every 2s");
    // P1 #3: Upheaval L15 ally AS buff must NOT overwrite Minor Imp's WARLOCK_IMP_SPEED modifier.
    assert!(
        fx.has_effect(imp, EffectId::WARLOCK_IMP_SPEED),
        "Minor Imp must keep its dedicated WARLOCK_IMP_SPEED modifier during Upheaval"
    );

    // 7.42 BKB: BKB'd enemy still takes Upheaval Magical DoT, while slow is blocked!
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.refresh_stats();
    fx.use_item(1, 0, Target::None);
    fx.step(1);
    let hp_bkb = fx.hp(fx.foe);
    fx.step(30);
    assert!(
        fx.hp(fx.foe) < hp_bkb,
        "7.42 BKB: Upheaval magical DoT must hit BKB'd enemy"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::UPHEAVAL),
        "the debuff attaches while immunity is active"
    );

    // ResetHero cleans up Upheaval zone and all spawned Imps.
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    assert!(
        !fx.world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::UPHEAVAL),
        "ResetHero must remove Upheaval GroundZone"
    );
    assert!(
        !fx.world
            .timed_summons
            .0
            .iter()
            .any(|s| s.owner == fx.hero && s.ability == AbilityId::ELDRITCH_SUMMONING),
        "ResetHero must despawn Warlock Imps"
    );
}

#[test]
fn chaotic_offering_bkb_stun_golem_immolation_splash_scepter_cap_and_death_talent() {
    let mut fx = warlock_fixture(300);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 1, 3]);

    // Give enemy BKB and activate it: Chaotic Offering stun must PIERCE BKB!
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.refresh_stats();
    fx.use_item(1, 0, Target::None);
    fx.step(1);
    assert!(fx.world.is_debuff_immune(fx.foe));

    let foe_pos = fx.pos(fx.foe);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(CHAOTIC_OFFERING), Target::Pos(foe_pos),)
    );
    fx.step(1);
    assert!(
        !fx.has_effect(fx.foe, EffectId::STUNNED),
        "Chaotic Offering has a 0.5s meteor landing delay before stunning"
    );
    fx.step(15);
    assert!(
        fx.has_effect(fx.foe, EffectId::STUNNED),
        "Chaotic Offering stun must pierce BKB after the 0.5s delay"
    );

    let golem = fx
        .world
        .timed_summons
        .0
        .iter()
        .find(|s| s.owner == fx.hero && s.ability == AbilityId::CHAOTIC_OFFERING)
        .map(|s| s.entity)
        .expect("Golem summoned");
    assert!(fx.has_effect(golem, EffectId::WARLOCK_GOLEM_IMMOLATION));
    assert!(
        fx.world.def.get(golem).is_some_and(|d| d.0.ancient),
        "Warlock Golem must have ancient = true"
    );
    assert_eq!(
        stats_of(&fx.world, golem).slow_resist_bp,
        6000,
        "Warlock Golem must have 60% slow resistance"
    );

    // Permanent Immolation damages nearby BKB'd enemy on 1s tick (60 DPS at L3).
    let hp_imm = fx.hp(fx.foe);
    fx.step(30);
    assert!(
        fx.hp(fx.foe) < hp_imm,
        "Golem Permanent Immolation must damage nearby BKB'd enemy"
    );

    // Flaming Fists deals 60 Pure AoE damage (piercing BKB) to nearby enemies.
    let creep = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + rules::units(120),
            y: foe_pos.y,
        },
    );
    fx.world.refresh_stats();
    let mut events = attack_hit_events(&mut fx.world, golem, fx.foe, 200);
    events.extend(fx.world.advance_trusted(&[]));
    assert_eq!(
        hits_on(&events, creep).collect::<Vec<_>>(),
        [60],
        "Golem L3 Flaming Fists must deal 60 Pure AoE damage to nearby enemies"
    );

    // P1 #4: Break disables both Flaming Fists and Permanent Immolation on the Golem.
    super::support::put_from(&mut fx.world, golem, ModifierKind::Broken, fx.foe, 60);
    fx.world.refresh_stats();
    let creep_hp_brk = fx.hp(creep).to_int();
    push_attack_hit(&mut fx.world, golem, fx.foe, 200);
    fx.step(1);
    assert!(
        fx.hp(creep).to_int() >= creep_hp_brk,
        "Break must disable Golem Flaming Fists"
    );

    // Scepter spawns 2 Golems, and repeated casts obey MAX_WARLOCK_GOLEMS_PER_OWNER cap.
    grant_scepter(&mut fx.world, fx.hero);
    for _ in 0..3 {
        fx.world.abilities.get_mut(fx.hero).unwrap().slots[CHAOTIC_OFFERING as usize].cooldown = 0;
        fx.world.mana.get_mut(fx.hero).unwrap().mana = stats_of(&fx.world, fx.hero).max_mana;
        assert!(fx.world.begin_ability(
            fx.hero,
            AbilitySlot(CHAOTIC_OFFERING),
            Target::Pos(foe_pos),
        ));
    }
    fx.step(16);
    let golem_count = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| {
            s.owner == fx.hero
                && s.ability == AbilityId::CHAOTIC_OFFERING
                && fx.world.alive(s.entity)
        })
        .count();
    assert_eq!(
        golem_count, MAX_WARLOCK_GOLEMS_PER_OWNER,
        "Active Golems must be capped at MAX_WARLOCK_GOLEMS_PER_OWNER"
    );

    // L25 Right talent (slot 7): spawns a Golem on Warlock's death!
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(7)));
    fx.world.kill_by_hp_removal(fx.foe, fx.hero);
    assert!(!fx.world.alive(fx.hero));
    let post_death_golems = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| {
            s.owner == fx.hero
                && s.ability == AbilityId::CHAOTIC_OFFERING
                && fx.world.alive(s.entity)
        })
        .count();
    assert!(
        post_death_golems >= 1,
        "L25 talent must spawn Golem on death"
    );
}

#[test]
fn eldritch_summoning_innate_spawns_bounded_exploding_imps_and_respects_break() {
    let mut fx = warlock_fixture(300);
    fx.set_level_and_skills(fx.hero, 12, [4, 4, 0, 1, 0]);
    let foe_pos = fx.pos(fx.foe);

    // Enemy creep dying under Fatal Bonds spawns a Minor Imp.
    let creep = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + rules::units(200),
            y: foe_pos.y,
        },
    );
    fx.world.refresh_stats();
    fx.world.refresh_sight();
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(FATAL_BONDS),
        Target::Unit(wire_id(creep)),
    ));
    fx.step(1);
    assert!(fx.has_effect(creep, EffectId::FATAL_BONDS));
    fx.world.kill_by_hp_removal(fx.hero, creep);

    let imp = fx
        .world
        .timed_summons
        .0
        .iter()
        .find(|s| {
            s.owner == fx.hero
                && s.ability == AbilityId::ELDRITCH_SUMMONING
                && fx.world.alive(s.entity)
        })
        .map(|s| s.entity)
        .expect("Eldritch Summoning must spawn Minor Imp when bonded enemy dies");

    // Killing the Imp explodes for Magical damage in 400u radius, with 50% reduction on creeps.
    let bystander = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + rules::units(180),
            y: foe_pos.y,
        },
    );
    fx.world.refresh_stats();
    let hero_hp0 = fx.hp(fx.foe).to_int();
    let creep_hp0 = fx.hp(bystander).to_int();
    fx.world.kill_by_hp_removal(fx.foe, imp);
    fx.step(1);
    let hero_dmg = hero_hp0 - fx.hp(fx.foe).to_int();
    let creep_dmg = creep_hp0 - fx.hp(bystander).to_int();
    assert!(
        hero_dmg > 0,
        "Minor Imp death explosion must damage nearby enemies"
    );
    assert!(
        creep_dmg > 0 && creep_dmg < hero_dmg,
        "Minor Imp explosion must deal 50% reduced damage to creeps (hero={hero_dmg}, creep={creep_dmg})"
    );

    // P1 #1: Minor Imp TimedLife expiry also triggers its explosion!
    let timed_imp = fx.world.spawn_warlock_imp(fx.hero, foe_pos);
    if let Some(mods) = fx.world.modifiers.get_mut(timed_imp) {
        for m in &mut mods.0 {
            if m.kind == ModifierKind::TimedLife {
                m.ticks_left = Some(1);
            }
        }
    }
    let hero_hp_exp = fx.hp(fx.foe);
    fx.step(2);
    assert!(
        !fx.world.alive(timed_imp),
        "Minor Imp must despawn when TimedLife expires"
    );
    assert!(
        fx.hp(fx.foe) < hero_hp_exp,
        "Minor Imp TimedLife expiry must trigger its explosion"
    );

    // Cap enforcement: spawning more than MAX_WARLOCK_IMPS_PER_OWNER evicts oldest FIFO.
    for _ in 0..(MAX_WARLOCK_IMPS_PER_OWNER + 4) {
        fx.world.spawn_warlock_imp(fx.hero, foe_pos);
    }
    let imp_count = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| {
            s.owner == fx.hero
                && s.ability == AbilityId::ELDRITCH_SUMMONING
                && fx.world.alive(s.entity)
        })
        .count();
    assert_eq!(imp_count, MAX_WARLOCK_IMPS_PER_OWNER);

    // Break suppresses Eldritch Summoning innate.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.world.refresh_stats();
    let creep2 = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + rules::units(250),
            y: foe_pos.y,
        },
    );
    fx.world.refresh_stats();
    fx.world.refresh_sight();
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[FATAL_BONDS as usize].cooldown = 0;
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(FATAL_BONDS),
        Target::Unit(wire_id(creep2)),
    ));
    fx.step(1);
    let before_ids: Vec<_> = fx.world.timed_summons.0.iter().map(|s| s.entity).collect();
    fx.world.kill_by_hp_removal(fx.hero, creep2);
    let after_ids: Vec<_> = fx.world.timed_summons.0.iter().map(|s| s.entity).collect();
    assert_eq!(
        before_ids, after_ids,
        "Break must suppress Eldritch Summoning"
    );
}

#[test]
fn shadow_word_dispels_by_heal_or_damage_polarity() {
    let mut f = warlock_fixture(400);
    f.set_level_and_skills(f.hero, 7, [0, 4, 0, 1, 0]);
    assert!(
        f.world
            .cast_shadow_word(f.hero, 3, Target::Unit(wire_id(f.hero)))
    );
    f.world.dispel(f.hero, Dispel::Debuffs, DispelPower::Basic);
    assert!(f.has_effect(f.hero, EffectId::SHADOW_WORD));
    f.world.dispel(f.hero, Dispel::Buffs, DispelPower::Basic);
    assert!(!f.has_effect(f.hero, EffectId::SHADOW_WORD));

    assert!(
        f.world
            .cast_shadow_word(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    f.world.dispel(f.foe, Dispel::Buffs, DispelPower::Basic);
    assert!(f.has_effect(f.foe, EffectId::SHADOW_WORD));
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!f.has_effect(f.foe, EffectId::SHADOW_WORD));
}

#[test]
fn warlock_golem_last_hit_credits_warlock_gold_and_cs() {
    let mut f = HeroTestFixture::new(HeroId::WARLOCK, 2000);
    f.set_level_and_skills(f.hero, 6, [0, 0, 0, 0, 1]);
    assert!(f.world.begin_ability(
        f.hero,
        AbilitySlot(CHAOTIC_OFFERING),
        Target::Pos(f.mid + Vec2::from_ints(200, 0))
    ));
    // Chaotic Offering meteor lands after its 0.5s (15-tick) stun_delay.
    f.step(20);
    let golem = f
        .world
        .timed_summons
        .0
        .iter()
        .find(|s| s.owner == f.hero)
        .expect("Warlock Golem spawned")
        .entity;
    let golem_pos = f.pos(golem);
    let creep = super::hero_harness::spawn_creep(
        &mut f.world,
        Team::Dire,
        golem_pos + Vec2::from_ints(120, 0),
    );
    f.world.refresh_sight();
    let gold_before = f.world.seats[0].gold;
    let cs_before = f.world.seats[0].last_hits;
    push_attack_hit(&mut f.world, golem, creep, 2500);
    f.step(1);
    assert!(!f.world.alive(creep));
    assert!(
        f.world.seats[0].gold > gold_before,
        "Warlock Golem last hit must award gold to Warlock's seat"
    );
    assert_eq!(
        f.world.seats[0].last_hits,
        cs_before + 1,
        "Warlock Golem last hit must increment Warlock's last-hit counter"
    );
}

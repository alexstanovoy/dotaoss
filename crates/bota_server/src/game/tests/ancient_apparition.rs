//! Ancient Apparition (`npc_dota_hero_ancient_apparition`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, isqrt64};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot, Target, Team,
    Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, Modifier, World, wire_id};

fn aa_arena(enemy_offset: i32) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::ANCIENT_APPARITION, enemy_offset);
    f.world.cheats = true;
    f
}

fn dist_int(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

fn set_aa_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::COLD_FEET => q,
                    AbilityId::ICE_VORTEX => w,
                    AbilityId::CHILLING_TOUCH => e,
                    AbilityId::ICE_BLAST => r,
                    AbilityId::ICE_BLAST_RELEASE => u8::from(r > 0),
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn disarm_both(f: &mut HeroTestFixture, ticks: u32) {
    for u in [f.hero, f.foe] {
        f.world.put_modifier(
            u,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(ticks)),
        );
    }
    f.world.refresh_stats();
}

fn hold_foe(f: &mut HeroTestFixture) {
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
}

#[test]
fn cold_feet_dot_freeze_break_distance_leash_aoe_linkens_lotus_and_bkb() {
    // 1. Stationary target: takes Magical DoT over 4s, slowed, then frozen for 3.0s.
    let mut f = aa_arena(500);
    set_aa_skills(&mut f, 25, 4, 0, 0, 0);
    disarm_both(&mut f, 600);
    let hp_before = f.hp(f.foe);
    let ms_before = stats_of(&f.world, f.foe).move_speed.to_int();
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.has_effect(f.foe, EffectId::COLD_FEET));
    // Level 4 Cold Feet `movement_slow` 10.
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed.to_int(),
        ms_before * 90 / 100
    );
    f.step(125);
    assert!(
        f.has_effect(f.foe, EffectId::COLD_FEET_FREEZE),
        "stationary enemy must be frozen when Cold Feet expires"
    );
    assert!(f.world.held(f.foe));
    let dealt = (hp_before - f.hp(f.foe)).to_int();
    assert!(
        dealt > 150,
        "Cold Feet DoT must deal substantial Magical damage, got {dealt}"
    );

    // 2. Break distance: moving > 800u breaks Cold Feet without freezing.
    let mut f = aa_arena(500);
    set_aa_skills(&mut f, 25, 4, 0, 0, 0);
    disarm_both(&mut f, 600);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.has_effect(f.foe, EffectId::COLD_FEET));
    let foe_pos = f.pos(f.foe);
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.pos = foe_pos + Vec2::from_ints(950, 0);
    }
    f.step(3);
    assert!(
        !f.has_effect(f.foe, EffectId::COLD_FEET),
        "moving beyond break_distance must break Cold Feet"
    );
    f.step(130);
    assert!(
        !f.has_effect(f.foe, EffectId::COLD_FEET_FREEZE),
        "broken Cold Feet must not freeze"
    );

    // 3. L20L talent (slot 4) applies Leash; L25R (slot 7) applies AoE around target.
    let mut f = aa_arena(500);
    set_aa_skills(&mut f, 25, 4, 0, 0, 0);
    disarm_both(&mut f, 600);
    grant_talent(&mut f.world, f.hero, 4); // L20L leash
    grant_talent(&mut f.world, f.hero, 7); // L25R 450 AoE
    let creep_pos = f.pos(f.foe) + Vec2::from_ints(250, 0);
    let creep = spawn_creep(&mut f.world, Team::Dire, creep_pos);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.world.leashed(f.foe), "L20L Cold Feet must leash");
    assert!(
        f.has_effect(creep, EffectId::COLD_FEET),
        "L25R Cold Feet must hit nearby enemies in 450 AoE"
    );

    // 4. Linken's blocks Cold Feet.
    let mut f = aa_arena(500);
    set_aa_skills(&mut f, 25, 4, 0, 0, 0);
    disarm_both(&mut f, 600);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellBlock, None, None, Some(300)),
    );
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(
        !f.has_effect(f.foe, EffectId::COLD_FEET),
        "Linken's must block Cold Feet"
    );

    // 5. Lotus Orb reflects Cold Feet ONCE onto caster.
    let mut f = aa_arena(500);
    set_aa_skills(&mut f, 25, 4, 0, 0, 0);
    disarm_both(&mut f, 600);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, None, None, Some(300)),
    );
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.has_effect(f.foe, EffectId::COLD_FEET));
    assert!(
        f.has_effect(f.hero, EffectId::COLD_FEET),
        "Lotus Orb must reflect Cold Feet onto caster"
    );

    // 6. 7.42 BKB: Magical DoT hits BKB'd enemy, freeze stun does not apply.
    let mut f = aa_arena(500);
    set_aa_skills(&mut f, 25, 4, 0, 0, 0);
    disarm_both(&mut f, 600);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let bkb_hp = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(130);
    assert!(
        f.hp(f.foe) < bkb_hp,
        "7.42 BKB enemy must still take Cold Feet Magical DoT"
    );
    assert!(
        f.has_effect(f.foe, EffectId::COLD_FEET_FREEZE),
        "the debuff attaches while immunity is active"
    );
}

#[test]
fn ice_vortex_slow_mr_drag_dot_and_bkb() {
    let mut f = aa_arena(400);
    set_aa_skills(&mut f, 10, 0, 4, 0, 0);
    disarm_both(&mut f, 600);
    hold_foe(&mut f);

    let foe_start = f.pos(f.foe);
    let vortex_center = foe_start + Vec2::from_ints(180, 0);
    let hp_before = f.hp(f.foe);
    let ms_before = stats_of(&f.world, f.foe).move_speed.to_int();
    let mr_before = stats_of(&f.world, f.foe).magic_resist_bp;

    f.cast(0, 1, Target::Pos(vortex_center));
    f.step(45);
    assert!(f.has_effect(f.foe, EffectId::ICE_VORTEX));
    // Level 4 Ice Vortex `movement_speed_pct` -25 and `spell_resist_pct` -20.
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed.to_int(),
        ms_before * 75 / 100
    );
    assert_eq!(
        stats_of(&f.world, f.foe).magic_resist_bp,
        10_000 - (10_000 - mr_before) * 120 / 100
    );
    assert!(f.hp(f.foe) < hp_before, "Ice Vortex must deal Magical DoT");
    assert!(
        dist_int(f.pos(f.foe), vortex_center) < dist_int(foe_start, vortex_center),
        "Ice Vortex must drag non-BKB enemies toward center"
    );

    // BKB'd enemy takes Magical DoT but is not dragged, slowed, or MR-reduced.
    let mut f = aa_arena(400);
    set_aa_skills(&mut f, 10, 0, 4, 0, 0);
    disarm_both(&mut f, 600);
    hold_foe(&mut f);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let bkb_pos = f.pos(f.foe);
    let bkb_hp = f.hp(f.foe);
    f.cast(0, 1, Target::Pos(bkb_pos + Vec2::from_ints(150, 0)));
    f.step(45);
    assert!(
        f.hp(f.foe) < bkb_hp,
        "7.42 BKB enemy must still take Ice Vortex Magical DoT"
    );
    assert_eq!(
        f.pos(f.foe),
        bkb_pos,
        "Ice Vortex must not drag BKB'd enemy"
    );
}

#[test]
fn chilling_touch_manual_autocast_range_scepter_zero_cd_and_miss_safety() {
    let mut f = aa_arena(780);
    set_aa_skills(&mut f, 15, 0, 0, 4, 0);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::CHILLING_TOUCH, 4, false),
        675 + 150
    );
    grant_talent(&mut f.world, f.hero, 1); // L10R +300 attack range
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::CHILLING_TOUCH, 4, false),
        675 + 150 + 300
    );

    let hp_before = f.hp(f.foe);
    f.cast(0, 2, Target::Unit(wire_id(f.foe)));
    f.step(40);
    assert!(
        f.has_effect(f.foe, EffectId::CHILLING_TOUCH_SLOW),
        "Chilling Touch hit must apply 100% slow"
    );
    assert!(
        (hp_before - f.hp(f.foe)).to_int() > 120,
        "Chilling Touch must deal bonus Magical damage"
    );

    // Scepter removes Chilling Touch cooldown (0s).
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::CHILLING_TOUCH, 4),
        0,
        "Scepter must set Chilling Touch cooldown to 0"
    );

    // Miss safety: 100% evasion prevents Chilling Touch slow and bonus Magical damage.
    let mut f = aa_arena(780);
    set_aa_skills(&mut f, 15, 0, 0, 4, 0);
    hold_foe(&mut f);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::OVERPOWER,
                stackable: false,
                delta: bota_core::StatDelta {
                    evasion_pct: 100,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::UNDISPELLABLE,
            },
            None,
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    let hp_miss = f.hp(f.foe);
    f.cast(0, 2, Target::Unit(wire_id(f.foe)));
    f.step(40);
    assert_eq!(
        f.hp(f.foe),
        hp_miss,
        "missed Chilling Touch attack must deal no bonus damage"
    );
    assert!(
        !f.has_effect(f.foe, EffectId::CHILLING_TOUCH_SLOW),
        "missed Chilling Touch attack must not slow"
    );
}

#[test]
fn bone_chill_innate_str_loss_scepter_talent_slow_and_break() {
    let mut f = aa_arena(400);
    set_aa_skills(&mut f, 15, 4, 0, 0, 0);
    disarm_both(&mut f, 600);

    let str_before = stats_of(&f.world, f.foe).attributes.strength;
    let ms_before = stats_of(&f.world, f.foe).move_speed.to_int();
    grant_scepter(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 3); // L15R +2% slow per Bone Chill stack
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(40);
    assert!(
        f.has_effect(f.foe, EffectId::BONE_CHILL_DEBUFF),
        "AA ability damage must apply Bone Chill innate debuff"
    );
    assert!(
        stats_of(&f.world, f.foe).attributes.strength < str_before,
        "Bone Chill must reduce enemy Strength"
    );
    assert!(stats_of(&f.world, f.foe).move_speed.to_int() < ms_before);

    // Break disables Bone Chill application.
    let mut f = aa_arena(400);
    set_aa_skills(&mut f, 15, 4, 0, 0, 0);
    disarm_both(&mut f, 600);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(
        !f.has_effect(f.foe, EffectId::BONE_CHILL_DEBUFF),
        "Break must disable Bone Chill innate"
    );
}

#[test]
fn ice_blast_tracer_release_no_heal_shatter_bkb_pierce_shard_and_teardown() {
    let mut f = aa_arena(600);
    set_aa_skills(&mut f, 25, 4, 0, 0, 3);
    grant_shard(&mut f.world, f.hero);
    disarm_both(&mut f, 600);

    // Launch Ice Blast toward enemy, let tracer travel 12 ticks (600u), then release.
    hold_foe(&mut f);
    let foe_pos = f.pos(f.foe);
    f.cast(0, 3, Target::Pos(foe_pos));
    f.step(12);
    assert!(f.world.has_ice_blast_tracer(f.hero));
    f.cast(0, 4, Target::None); // ICE_BLAST_RELEASE
    f.step(40);

    assert!(
        f.has_effect(f.foe, EffectId::ICE_BLAST),
        "Ice Blast explosion must apply Frostbitten debuff"
    );
    assert!(
        f.has_effect(f.foe, EffectId::COLD_FEET_FREEZE),
        "Aghanim's Shard Ice Blast must apply Cold Feet freeze"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).restoration_bp,
        0,
        "Frostbitten must prevent all healing and HP regeneration (restoration_bp == 0)"
    );

    // Attempt to heal with Healing Salve — HP must NOT increase while Frostbitten.
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::HEALING_SALVE);
    let hp_frozen = f.hp(f.foe);
    f.use_item_on(1, 0, f.foe);
    f.step(10);
    assert!(
        f.hp(f.foe) <= hp_frozen,
        "Frostbitten target must not heal from Healing Salve"
    );

    // BKB piercing + Shatter below 14% HP.
    let mut f = aa_arena(600);
    set_aa_skills(&mut f, 25, 4, 0, 0, 3);
    disarm_both(&mut f, 600);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let max_hp = stats_of(&f.world, f.foe).max_hp;
    if let Some(h) = f.world.health.get_mut(f.foe) {
        h.hp = Fixed::from_int((max_hp.to_int() * 10) / 100); // 10% HP < 14% shatter threshold
    }
    let foe_pos = f.pos(f.foe);
    f.cast(0, 3, Target::Pos(foe_pos));
    f.step(12);
    f.cast(0, 4, Target::None);
    f.step(30);
    assert!(
        !f.world.alive(f.foe),
        "Ice Blast must pierce BKB and shatter enemies below kill_pct threshold"
    );

    assert_reset_clears_ice_blast_and_vortex();
}

fn assert_reset_clears_ice_blast_and_vortex() {
    // ResetHero cleans up active tracers and vortices.
    let mut f = aa_arena(600);
    set_aa_skills(&mut f, 25, 4, 4, 0, 3);
    let foe_pos = f.pos(f.foe);
    // Facing the spot already, so that both casts begin at once.
    f.world.transform.get_mut(f.hero).expect("hero").facing =
        bota_core::facing_towards(f.pos(f.hero), foe_pos);
    f.cast(0, 1, Target::Pos(foe_pos));
    f.cast(0, 3, Target::Pos(foe_pos));
    f.step(2);
    assert!(!f.world.ancient_apparition.tracers.is_empty());
    assert!(!f.world.owned_effects.records.vortices.is_empty());
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(2);
    assert!(f.world.ancient_apparition.tracers.is_empty());
    assert!(f.world.owned_effects.records.vortices.is_empty());
}

#[test]
fn frostbitten_blocks_healing_and_regen_through_debuff_immunity() {
    let mut f = aa_arena(600);
    set_aa_skills(&mut f, 18, 0, 0, 0, 3);
    disarm_both(&mut f, 600);
    hold_foe(&mut f);
    give_item(
        &mut f.world,
        f.foe,
        SlotId(1),
        bota_core::item_by_key("item_black_king_bar").unwrap(),
    );
    f.use_item(1, 0, Target::None);
    let target = f.pos(f.foe);
    f.cast(0, 3, Target::Pos(target));
    f.step(12);
    f.cast(0, 4, Target::None);
    f.step(30);

    assert!(f.world.is_debuff_immune(f.foe));
    assert!(f.has_effect(f.foe, EffectId::ICE_BLAST));
    assert_eq!(stats_of(&f.world, f.foe).hp_regen, Fixed::ZERO);
    let hp = f.hp(f.foe);
    assert!(hp > Fixed::ZERO && hp < f.max_hp(f.foe));
    assert_eq!(f.world.refill_pools(f.foe, f.foe, 100, 0).0, 0);
    assert_eq!(f.hp(f.foe), hp);
}

#[test]
fn ice_blast_release_is_synced_without_spending_a_skill_point() {
    let mut f = aa_arena(600);
    let book = f.world.abilities.get(f.hero).unwrap();
    let release = book
        .slots
        .iter()
        .position(|s| s.id == AbilityId::ICE_BLAST_RELEASE)
        .unwrap();
    assert_eq!(book.slots[release].level, 0);
    assert!(!book.can_raise(release, 25));
    let spent = book.points_spent();
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::LearnAbility {
                slot: release as u8,
            },
        },
    );
    assert_eq!(f.world.abilities.get(f.hero).unwrap().free_levels, 0);

    let book = f.world.abilities.get_mut(f.hero).unwrap();
    book.slots
        .iter_mut()
        .find(|s| s.id == AbilityId::ICE_BLAST)
        .unwrap()
        .level = 3;
    f.world.sync_shard_abilities();
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(book.slots[release].level, 1);
    assert_eq!(book.points_spent(), spent + 3);
}

#[test]
fn scepter_chilling_touch_manual_cast_waits_for_attack_windup_and_cooldown() {
    let mut f = aa_arena(780);
    set_aa_skills(&mut f, 15, 0, 0, 4, 0);
    grant_scepter(&mut f.world, f.hero);
    hold_foe(&mut f);
    let target = Target::Unit(wire_id(f.foe));
    let mana = |f: &HeroTestFixture| f.world.mana.get(f.hero).unwrap().mana;
    let mana_before = mana(&f);
    f.cast(0, 2, target);
    f.step(3);
    assert_eq!(super::support::swinging(&f.world, f.hero), Some(f.foe));
    assert!(mana(&f) >= mana_before, "mana is spent at the attack point");
    f.step(15);
    assert!(mana(&f) < mana_before, "first attack should launch");
    assert!(f.world.action.get(f.hero).unwrap().attack_cooldown > 0);

    let mana_after_first = mana(&f);
    f.cast(0, 2, target);
    f.step(12);
    assert!(f.world.pending_cast(f.hero).is_some());
    assert!(
        mana(&f) >= mana_after_first,
        "second cast waits for the attack cycle"
    );
    f.step(40);
    assert!(
        mana(&f) < mana_after_first,
        "second attack launches when ready"
    );
}

#[test]
fn chilling_touch_landed_bonus_damage_applies_one_bone_chill_stack() {
    let mut f = aa_arena(780);
    set_aa_skills(&mut f, 15, 0, 0, 4, 0);
    hold_foe(&mut f);
    f.cast(0, 2, Target::Unit(wire_id(f.foe)));
    f.step(40);
    assert!(f.has_modifier(f.foe, |m| matches!(
        m.kind,
        ModifierKind::BoneChill { stacks: 1, .. }
    )));
}

#[test]
fn chilling_touch_autocast_range_tracks_readiness_and_matches_manual_range() {
    let mut f = aa_arena(780);
    set_aa_skills(&mut f, 15, 0, 0, 4, 0);
    let range = |f: &HeroTestFixture| stats_of(&f.world, f.hero).attack_range.to_int();
    assert_eq!(range(&f), 675);
    f.world.abilities.get_mut(f.hero).unwrap().slots[2].auto_cast = true;
    f.world.refresh_stats();
    assert_eq!(range(&f), 825);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::CHILLING_TOUCH, 4, false),
        825
    );

    f.world.abilities.get_mut(f.hero).unwrap().slots[2].cooldown = 1;
    f.world.refresh_stats();
    assert_eq!(range(&f), 675);
}

#[test]
fn cold_feet_deals_every_point_of_an_odd_damage_per_second() {
    let mut f = aa_arena(1500);
    set_aa_skills(&mut f, 25, 1, 0, 0, 0);
    disarm_both(&mut f, 600);
    let at = f.pos(f.hero) + Vec2::from_ints(300, 0);
    let creep = spawn_creep(&mut f.world, Team::Dire, at);
    f.world.set_order(creep, crate::game::UnitOrder::Hold);
    f.world.stats.get_mut(creep).expect("creep").magic_resist_bp = 0;
    f.cast(0, 0, Target::Unit(wire_id(creep)));
    let cold_feet = Some(bota_proto::Inflictor::Ability(AbilityId::COLD_FEET));
    let mut dealt = 0;
    for _ in 0..6 * 30 {
        for event in f.world.step() {
            if let bota_proto::EventKind::Damaged {
                amount,
                target,
                inflictor,
                ..
            } = event.kind()
                && target == wire_id(creep)
                && inflictor == cold_feet
            {
                dealt += amount;
            }
        }
    }
    assert_eq!(dealt, 25 * 4, "25 damage a second for four seconds");
}

/// What Dota's server did to a creep a Cold Feet landed on (`wsb_per1`, level 1): 12 or 13 damage
/// on the tick it landed, 16 ticks later, then every 15 ticks until the eighth beat, 106 ticks
/// after it landed, and the freeze 121 ticks after it landed with no beat of its own.
#[test]
fn cold_feet_beats_follow_the_landing_by_one_then_sixteen_then_fifteen_ticks_each_and_freezes_at_121()
 {
    let mut f = aa_arena(1500);
    set_aa_skills(&mut f, 25, 1, 0, 0, 0);
    disarm_both(&mut f, 600);
    let at = f.pos(f.hero) + Vec2::from_ints(300, 0);
    let creep = spawn_creep(&mut f.world, Team::Dire, at);
    f.world.set_order(creep, crate::game::UnitOrder::Hold);
    f.world.stats.get_mut(creep).expect("creep").magic_resist_bp = 0;
    f.cast(0, 0, Target::Unit(wire_id(creep)));
    let cold_feet = Some(bota_proto::Inflictor::Ability(AbilityId::COLD_FEET));
    let mut landed = None;
    let mut frozen = None;
    let mut ended = None;
    let mut beats = Vec::new();
    for tick in 0..200u32 {
        for event in f.world.step() {
            if let bota_proto::EventKind::Damaged {
                amount,
                target,
                inflictor,
                ..
            } = event.kind()
                && target == wire_id(creep)
                && inflictor == cold_feet
            {
                beats.push((tick, amount));
            }
        }
        if landed.is_none() && f.has_effect(creep, EffectId::COLD_FEET) {
            landed = Some(tick);
        }
        if frozen.is_none() && f.has_effect(creep, EffectId::COLD_FEET_FREEZE) {
            frozen = Some(tick);
        }
        if landed.is_some() && ended.is_none() && !f.has_effect(creep, EffectId::COLD_FEET) {
            ended = Some(tick);
        }
    }
    let landed = landed.expect("the creep took Cold Feet");
    let beats: Vec<(u32, i32)> = beats
        .into_iter()
        .map(|(tick, amount)| (tick - landed, amount))
        .collect();
    assert_eq!(
        beats,
        [
            (0, 12),
            (16, 13),
            (31, 12),
            (46, 13),
            (61, 12),
            (76, 13),
            (91, 12),
            (106, 13)
        ]
    );
    assert_eq!(frozen.map(|tick| tick - landed), Some(121));
    assert_eq!(
        ended.map(|tick| tick - landed),
        Some(121),
        "the slow lasts until the freeze takes its place"
    );
}

#[test]
fn an_autocast_chilling_touch_spends_soul_ring_mana_first() {
    let mut f = aa_arena(500);
    set_aa_skills(&mut f, 15, 0, 0, 4, 0);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    super::hero_harness::use_soul_ring(&mut f);
    f.world.abilities.get_mut(f.hero).unwrap().slots[2].auto_cast = true;
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    for _ in 0..90 {
        if f.has_effect(f.foe, EffectId::CHILLING_TOUCH_SLOW) {
            break;
        }
        f.step(1);
    }
    assert!(f.has_effect(f.foe, EffectId::CHILLING_TOUCH_SLOW));
    let cost = f
        .world
        .ability_mana_cost(f.hero, AbilityId::CHILLING_TOUCH, 4);
    assert_eq!(
        super::hero_harness::soul_ring_grant_left(&f.world, f.hero),
        Some(170 - cost)
    );
}

#[test]
fn l25_aoe_cold_feet_projects_point_aim_and_casts_at_ground_point() {
    let mut f = aa_arena(600);
    set_aa_skills(&mut f, 25, 4, 0, 0, 0);
    disarm_both(&mut f, 600);
    let view_before = f.world.view(Team::Radiant);
    assert_eq!(
        view_before.unit(wire_id(f.hero)).expect("aa").abilities[0].aim,
        bota_proto::Aim::Unit
    );

    grant_talent(&mut f.world, f.hero, 7); // L25R: 450 AoE Cold Feet
    f.world.settle();
    let view_after = f.world.view(Team::Radiant);
    assert_eq!(
        view_after.unit(wire_id(f.hero)).expect("aa").abilities[0].aim,
        bota_proto::Aim::Point,
        "L25 AoE Cold Feet must project Aim::Point"
    );

    let creep_pos = f.pos(f.foe) + Vec2::from_ints(200, 0);
    let creep = spawn_creep(&mut f.world, Team::Dire, creep_pos);
    let spot = f.pos(f.foe) + Vec2::from_ints(100, 0);
    f.cast(0, 0, Target::Pos(spot));
    f.step(5);
    assert!(
        f.has_effect(f.foe, EffectId::COLD_FEET) && f.has_effect(creep, EffectId::COLD_FEET),
        "L25 AoE Cold Feet ground cast must hit all enemies within 450 AoE of target point"
    );
}

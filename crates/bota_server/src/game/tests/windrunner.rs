//! Windranger (`npc_dota_hero_windrunner`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, InstantAttackSpec, Modifier, World, wire_id};

fn wr_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::WINDRUNNER, enemy_offset)
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn set_wr_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::SHACKLESHOT => q,
                    AbilityId::POWERSHOT => w,
                    AbilityId::WINDRUN => e,
                    AbilityId::FOCUSFIRE => r,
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

fn give_bkb_buff(world: &mut World, unit: Entity) {
    world.put_modifier(
        unit,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::RAGE,
                stackable: false,
                delta: StatDelta {
                    magic_resist_pct: 60,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::DEBUFF_IMMUNE,
            },
            Some(unit),
            None,
            Some(300),
        ),
    );
    world.refresh_stats();
}

#[test]
fn shackleshot_latches_unit_behind_and_fails_to_ministun_when_isolated() {
    // 1. Unit latch behind primary target + L20R (+0.75s) -> 4.0s stun on both!
    let mut f = wr_arena(400);
    set_wr_skills(&mut f, 20, 4, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, 5); // L20R: special_bonus_unique_windranger_6 (+0.75s)
    let foe_pos = f.pos(f.foe);
    let behind_pos = Vec2 {
        x: foe_pos.x + rules::units(250),
        y: foe_pos.y,
    };
    let behind_creep = spawn_creep(&mut f.world, Team::Dire, behind_pos);

    let q = slot_of(&f.world, f.hero, AbilityId::SHACKLESHOT);
    f.cast(0, q, Target::Unit(wire_id(f.foe)));
    f.step(30);

    assert!(f.has_effect(f.foe, EffectId::SHACKLESHOT));
    assert!(f.has_effect(behind_creep, EffectId::SHACKLESHOT));
    assert!(f.world.held(f.foe));
    assert!(f.world.held(behind_creep));

    // 2. Isolated target -> 0.6s fail ministun (`STUNNED`), not full shackle.
    let mut f2 = wr_arena(400);
    set_wr_skills(&mut f2, 10, 4, 0, 0, 0);
    let q2 = slot_of(&f2.world, f2.hero, AbilityId::SHACKLESHOT);
    f2.cast(0, q2, Target::Unit(wire_id(f2.foe)));
    f2.step(15);
    assert!(!f2.has_effect(f2.foe, EffectId::SHACKLESHOT));
    assert!(f2.has_effect(f2.foe, EffectId::STUNNED));
}

#[test]
fn shackleshot_latches_through_bkb_and_respects_spell_block() {
    let mut f = wr_arena(400);
    set_wr_skills(&mut f, 10, 4, 0, 0, 0);
    give_bkb_buff(&mut f.world, f.foe);
    let behind = spawn_creep(&mut f.world, Team::Dire, Vec2::from_ints(9650, 9000));
    let q = slot_of(&f.world, f.hero, AbilityId::SHACKLESHOT);
    f.cast(0, q, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(f.has_effect(f.foe, EffectId::SHACKLESHOT));
    assert!(!f.world.held(f.foe));
    assert!(f.world.held(behind));
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Expired, |m| {
            m.kind.effect_id() == EffectId::RAGE
        });
    assert!(f.world.held(f.foe));

    // Linken's / Spell Block absorbs Shackleshot on impact.
    let mut f2 = wr_arena(400);
    set_wr_skills(&mut f2, 10, 4, 0, 0, 0);
    give_spell_block(&mut f2.world, f2.foe);
    let q2 = slot_of(&f2.world, f2.hero, AbilityId::SHACKLESHOT);
    f2.cast(0, q2, Target::Unit(wire_id(f2.foe)));
    f2.step(30);
    assert!(!f2.has_effect(f2.foe, EffectId::SHACKLESHOT));
    assert!(!f2.has_effect(f2.foe, EffectId::STUNNED));
}

#[test]
fn powershot_channel_scaling_decay_bkb_magical_damage_and_l25_execute() {
    let mut f = wr_arena(450);
    set_wr_skills(&mut f, 18, 0, 4, 0, 0);
    let foe_pos = f.pos(f.foe);
    let hp_before = f.hp(f.foe).to_int();

    let w = slot_of(&f.world, f.hero, AbilityId::POWERSHOT);
    f.cast(0, w, Target::Pos(foe_pos));
    f.step(45);
    let dmg_taken = hp_before - f.hp(f.foe).to_int();
    assert!(
        dmg_taken >= 300,
        "full Powershot should deal ~352 post-MR damage, got {dmg_taken}"
    );
    assert!(f.has_effect(f.foe, EffectId::POWERSHOT_SLOW));

    // 7.42 BKB: Magical damage still damages BKB'd enemies (mitigated by +60% MR), and the slow is dormant.
    let mut f_bkb = wr_arena(450);
    set_wr_skills(&mut f_bkb, 18, 0, 4, 0, 0);
    give_bkb_buff(&mut f_bkb.world, f_bkb.foe);
    let bkb_hp_before = f_bkb.hp(f_bkb.foe).to_int();
    let bkb_pos = f_bkb.pos(f_bkb.foe);
    let w_bkb = slot_of(&f_bkb.world, f_bkb.hero, AbilityId::POWERSHOT);
    f_bkb.cast(0, w_bkb, Target::Pos(bkb_pos));
    f_bkb.step(45);
    assert!(
        f_bkb.hp(f_bkb.foe).to_int() < bkb_hp_before,
        "7.42 Powershot Magical damage must hit BKB'd targets"
    );
    assert!(f_bkb.has_effect(f_bkb.foe, EffectId::POWERSHOT_SLOW));
    let normal_pace = stats_of(&f_bkb.world, f_bkb.foe).move_speed;
    f_bkb
        .world
        .remove_modifiers_where(f_bkb.foe, crate::game::RemovalReason::Expired, |m| {
            m.kind.effect_id() == EffectId::RAGE
        });
    f_bkb.world.refresh_stats();
    // Level 4 Powershot `slow` 40.
    assert_eq!(
        stats_of(&f_bkb.world, f_bkb.foe).move_speed,
        normal_pace.mul_ratio(60, 100)
    );

    // L25R execute threshold (16% max HP on full channel) kills a low-HP enemy hero.
    let mut f_exec = wr_arena(450);
    set_wr_skills(&mut f_exec, 25, 0, 4, 0, 0);
    grant_talent(&mut f_exec.world, f_exec.hero, 7); // L25R: special_bonus_unique_windranger_7
    if let Some(h) = f_exec.world.health.get_mut(f_exec.foe) {
        h.hp = Fixed::from_int(380);
    }
    let exec_pos = f_exec.pos(f_exec.foe);
    let w_exec = slot_of(&f_exec.world, f_exec.hero, AbilityId::POWERSHOT);
    f_exec.cast(0, w_exec, Target::Pos(exec_pos));
    f_exec.step(45);
    assert!(
        !f_exec.world.alive(f_exec.foe),
        "L25R Powershot execute must kill hero below 16% max HP"
    );
}

#[test]
fn windrun_evasion_haste_and_tailwind_innate_with_scepter_and_l15_cap() {
    let mut f = wr_arena(500);
    set_wr_skills(&mut f, 15, 0, 0, 4, 0);
    let ms_base = stats_of(&f.world, f.hero).move_speed;

    // Windrun adds 50% MS, and patch 7.41 defines Tailwind's 35% per stack.
    // Build 6997's tooltip keeps the full bonus until halfway through the duration.
    let e = slot_of(&f.world, f.hero, AbilityId::WINDRUN);
    f.cast(0, e, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::WINDRUN));
    assert!(f.has_effect(f.hero, EffectId::TAILWIND));
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.move_speed, ms_base.scale_pct(185));
    assert_ne!(
        st.evasion,
        bota_core::Odds::NEVER,
        "Windrun grants 100% evasion"
    );

    let timed = f
        .world
        .modifiers
        .get(f.hero)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::TAILWIND)
        .expect("Tailwind holds");
    let (total, left) = timed.ticks_total.zip(timed.ticks_left).expect("timed");
    assert_eq!(total, 75, "Tailwind's 2.5-second KV duration");
    f.step(45 - (total - left));
    // At age 45, 30 of the fade's 37.5 ticks remain: 35% × 4/5 = 28%.
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        ms_base.scale_pct(178)
    );

    // Scepter Tailwind applies on attack and raises cap with L15R to 640.
    grant_scepter(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 3); // L15R: special_bonus_unique_windranger_5 (+40 max MS)
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::TAILWIND
        });
    f.world.refresh_stats();
    assert!(!f.has_effect(f.hero, EffectId::TAILWIND));
    let spec = InstantAttackSpec::with_procs(f.hero, f.foe);
    f.world.perform_instant_attack(spec);
    f.step(30);
    assert!(
        f.has_effect(f.hero, EffectId::TAILWIND),
        "Scepter Tailwind must proc on attack"
    );
}

#[test]
fn gale_force_shard_pushes_non_bkb_enemies_and_respects_bkb() {
    let mut f = wr_arena(400);
    set_wr_skills(&mut f, 12, 1, 1, 1, 1);
    grant_shard(&mut f.world, f.hero);
    // Keep enemy standing still so auto-attack walk does not oppose the wind push.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Rooted, None, None, Some(120)),
    );
    f.world.refresh_stats();
    let start_pos = f.pos(f.foe);

    let d = slot_of(&f.world, f.hero, AbilityId::GALE_FORCE);
    f.cast(
        0,
        d,
        Target::Vector {
            start: start_pos,
            end: Vec2 {
                x: start_pos.x + rules::units(200),
                y: start_pos.y,
            },
        },
    );
    f.step(30);
    let pushed_pos = f.pos(f.foe);
    assert!(
        pushed_pos.x > start_pos.x + rules::units(150),
        "Gale Force must push non-BKB enemy along wind direction: start={start_pos:?}, pushed={pushed_pos:?}, zones={}",
        f.world.owned_effects.records.gale_zones.len()
    );

    // BKB prevents Gale Force push (spawn at 1000u, outside enemy auto-acquisition range).
    let mut f_bkb = wr_arena(1000);
    set_wr_skills(&mut f_bkb, 12, 1, 1, 1, 1);
    grant_shard(&mut f_bkb.world, f_bkb.hero);
    give_bkb_buff(&mut f_bkb.world, f_bkb.foe);
    let bkb_start = f_bkb.pos(f_bkb.foe);
    let d_bkb = slot_of(&f_bkb.world, f_bkb.hero, AbilityId::GALE_FORCE);
    f_bkb.cast(
        0,
        d_bkb,
        Target::Vector {
            start: bkb_start,
            end: Vec2 {
                x: bkb_start.x + rules::units(200),
                y: bkb_start.y,
            },
        },
    );
    f_bkb.step(30);
    let bkb_end = f_bkb.pos(f_bkb.foe);
    assert!(
        bkb_end.x <= bkb_start.x,
        "Gale Force must not push BKB'd enemy east: start={bkb_start:?}, end={bkb_end:?}"
    );
}

#[test]
fn focusfire_rapid_attacks_cancel_l25_cd_reduction_and_reset_teardown() {
    let mut f = wr_arena(400);
    set_wr_skills(&mut f, 25, 1, 1, 1, 3);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);
    grant_talent(&mut f.world, f.hero, 6); // L25L: -16s Focus Fire CD on target kill
    let hp_before = f.hp(f.foe).to_int();

    let r = slot_of(&f.world, f.hero, AbilityId::FOCUSFIRE);
    let cancel = slot_of(&f.world, f.hero, AbilityId::FOCUSFIRE_CANCEL);
    f.cast(0, r, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(f.has_effect(f.hero, EffectId::FOCUSFIRE));
    assert!(
        f.hp(f.foe).to_int() < hp_before - 100,
        "Focus Fire must rapidly attack target"
    );

    // Cancel Focus Fire stops it cleanly.
    f.cast(0, cancel, Target::None);
    f.step(2);
    assert!(!f.has_effect(f.hero, EffectId::FOCUSFIRE));
    assert!(f.world.windrunner.focus_fires.is_empty());

    // Re-cast Focus Fire on low-HP target -> kill triggers L25L -16s CD reduction.
    f.world.refresh_cooldowns(f.hero, false);
    if let Some(h) = f.world.health.get_mut(f.foe) {
        h.hp = Fixed::from_int(50);
    }
    f.cast(0, r, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(!f.world.alive(f.foe));
    let cd_left = f
        .world
        .abilities
        .get(f.hero)
        .and_then(|b| b.slots.iter().find(|s| s.id == AbilityId::FOCUSFIRE))
        .map_or(9999, |s| s.cooldown);
    // Base L3 CD is 30s (900 ticks); -16s (480 ticks) -> <= 420 ticks.
    assert!(
        cd_left <= 420,
        "L25L must reduce Focus Fire CD by 16s on target kill, left={cd_left}"
    );

    // ResetHero cleans all Windrunner state.
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(2);
    assert!(f.world.windrunner.focus_fires.is_empty());
    assert!(f.world.windrunner.powershot_channels.is_empty());
    assert!(f.world.owned_effects.records.gale_zones.is_empty());
}

#[test]
fn gale_force_rejects_remote_casts_and_keeps_pushes_on_the_map() {
    let mut f = wr_arena(400);
    set_wr_skills(&mut f, 12, 0, 0, 1, 1);
    grant_shard(&mut f.world, f.hero);
    let remote = f.pos(f.hero) + Vec2::from_ints(1201, 0);
    assert!(!f.world.cast_gale_force(f.hero, 0, Target::Pos(remote)));

    let edge = Vec2::from_ints(rules::MAP_SIZE - 40, 9000);
    f.world.transform.get_mut(f.hero).expect("caster").pos = edge - Vec2::from_ints(200, 0);
    f.world.transform.get_mut(f.foe).expect("enemy").pos = edge;
    let pit = edge + Vec2::from_ints(-80, 100);
    let roshan = f.world.spawn_unit(&bota_core::ROSHAN, Team::Neutral, pit);
    f.world.refresh_stats();
    assert!(f.world.cast_gale_force(f.hero, 0, Target::Pos(edge)));
    for _ in 0..20 {
        f.world.tick_windrunner();
    }
    assert_ne!(f.pos(f.foe), edge);
    assert!(f.world.landing_clear(f.foe, f.pos(f.foe)));
    assert_eq!(f.pos(roshan), pit);
}

#[test]
fn focus_fire_cancel_tracks_the_ultimate_and_despawn_clears_focus_fire() {
    let mut f = wr_arena(400);
    set_wr_skills(&mut f, 18, 0, 0, 0, 0);
    let ultimate = usize::from(slot_of(&f.world, f.hero, AbilityId::FOCUSFIRE));
    let cancel = usize::from(slot_of(&f.world, f.hero, AbilityId::FOCUSFIRE_CANCEL));
    for level in 0..=3 {
        let book = f.world.abilities.get(f.hero).expect("book");
        assert_eq!(book.slots[cancel].level, level.min(1));
        assert!(!book.can_raise(cancel, 18));
        assert_eq!(book.points_spent(), level);
        assert_eq!(f.world.learn(f.hero, ultimate), level < 3);
    }
    let target = Target::Unit(wire_id(f.foe));
    assert!(f.world.cast_focusfire(f.hero, 2, target));
    f.order(0, Order::Attack { target });
    f.step(5);
    assert!(f.world.focus_fire_replaces_swing(f.hero, f.foe));
    assert!(!matches!(
        f.world.action.get(f.hero).expect("action").state,
        crate::game::ActionState::Attack { .. }
    ));

    assert!(f.world.despawn(f.foe));
    assert!(f.world.windrunner.focus_fires.is_empty());
    assert!(!f.has_effect(f.hero, EffectId::FOCUSFIRE));
}

#[test]
fn shackleshot_clears_in_flight_origins_on_disjoint_and_reset() {
    let mut f = wr_arena(400);
    set_wr_skills(&mut f, 10, 4, 0, 0, 0);
    let target = Target::Unit(wire_id(f.foe));
    assert!(f.world.cast_shackleshot(f.hero, 3, target));
    let missile = f.world.windrunner.shackles[0].missile;
    f.world.disjoint(f.foe);
    assert!(!f.world.entities.contains(missile));
    assert!(f.world.windrunner.shackles.is_empty());

    assert!(f.world.cast_shackleshot(f.hero, 3, target));
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(1);
    assert!(f.world.windrunner.shackles.is_empty());
}

#[test]
fn shackleshot_triggers_counterspell_shard_on_reflection() {
    let mut f = wr_arena(1000);
    set_wr_skills(&mut f, 10, 4, 0, 0, 0);
    let antimage = f.spawn_seated(2, Team::Dire, HeroId::ANTIMAGE, (400, 0));
    grant_shard(&mut f.world, antimage);
    f.world.refresh_sight();
    assert!(f.world.cast_counterspell(antimage, 0));
    assert!(
        f.world
            .cast_shackleshot(f.hero, 3, Target::Unit(wire_id(antimage)))
    );
    f.step(30);
    assert!(f.world.entities.iter().any(|entity| {
        f.world
            .illusion
            .get(entity)
            .is_some_and(|illusion| illusion.of == antimage)
    }));
    assert!(!f.world.held(antimage));
}

#[test]
fn shackleshot_latches_an_immune_secondary_and_its_stun_resumes_after_bkb() {
    let mut f = wr_arena(400);
    set_wr_skills(&mut f, 10, 4, 0, 0, 0);
    let secondary = spawn_creep(&mut f.world, Team::Dire, Vec2::from_ints(9650, 9000));
    give_bkb_buff(&mut f.world, secondary);
    let slot = slot_of(&f.world, f.hero, AbilityId::SHACKLESHOT);
    f.cast(0, slot, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(f.world.held(f.foe));
    assert!(f.has_effect(secondary, EffectId::SHACKLESHOT));
    assert!(!f.world.held(secondary));

    f.world
        .remove_modifiers_where(secondary, crate::game::RemovalReason::Expired, |modifier| {
            modifier.kind.effect_id() == EffectId::RAGE
        });
    assert!(f.world.held(secondary));
}

#[test]
fn powershot_execute_kills_without_a_giant_blow_for_dispersion_to_return() {
    let mut f = wr_arena(3000);
    set_wr_skills(&mut f, 25, 0, 4, 0, 0);
    grant_talent(&mut f.world, f.hero, 7); // L25R: special_bonus_unique_windranger_7
    let spectre = f.spawn_seated(2, Team::Dire, HeroId::SPECTRE, (450, 0));
    let book = f.world.abilities.get_mut(spectre).expect("book");
    book.slots
        .iter_mut()
        .find(|slot| slot.id == AbilityId::DISPERSION)
        .expect("Dispersion slot")
        .level = 4;
    f.world.refresh_stats();
    f.world.health.get_mut(spectre).expect("health").hp = Fixed::from_int(300);
    let wr_hp = f.hp(f.hero);
    let at = f.pos(spectre);
    let w = slot_of(&f.world, f.hero, AbilityId::POWERSHOT);
    f.cast(0, w, Target::Pos(at));
    f.step(45);
    assert!(!f.world.alive(spectre), "Powershot executes the low hero");
    assert!(
        f.hp(f.hero) < wr_hp,
        "Dispersion returns the arrow's damage"
    );
    assert!(
        f.hp(f.hero) + Fixed::from_int(150) > wr_hp,
        "Dispersion must not return a share of an inflated execute blow ({} -> {})",
        wr_hp.to_int(),
        f.hp(f.hero).to_int()
    );
}

#[test]
fn powershot_kill_shot_respects_grave_and_battle_trance() {
    for protection in [EffectId::SHALLOW_GRAVE, EffectId::BATTLE_TRANCE] {
        let mut f = wr_arena(350);
        set_wr_skills(&mut f, 25, 0, 4, 0, 0);
        grant_talent(&mut f.world, f.hero, 7);
        f.world.health.get_mut(f.foe).expect("health").hp = Fixed::from_int(130);
        f.world.put_modifier(
            f.foe,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: protection,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(f.foe),
                None,
                Some(180),
            ),
        );
        let at = f.pos(f.foe);
        let slot = slot_of(&f.world, f.hero, AbilityId::POWERSHOT);
        f.cast(0, slot, Target::Pos(at));
        f.step(45);
        assert!(f.world.alive(f.foe), "Kill Shot respects {protection:?}");
        assert!(
            f.hp(f.foe) < Fixed::from_int(100),
            "ordinary damage still lands"
        );
    }
}

#[test]
fn powershot_kill_shot_reads_health_after_mana_shield() {
    let mut f = wr_arena(3000);
    set_wr_skills(&mut f, 25, 0, 1, 0, 0);
    grant_talent(&mut f.world, f.hero, 7);
    let medusa = f.spawn_seated(2, Team::Dire, HeroId::MEDUSA, (450, 0));
    f.world.refresh_stats();
    f.world.health.get_mut(medusa).expect("health").hp = Fixed::from_int(44);
    let at = f.pos(medusa);
    let slot = slot_of(&f.world, f.hero, AbilityId::POWERSHOT);
    f.cast(0, slot, Target::Pos(at));
    f.step(45);
    assert!(
        f.world.alive(medusa),
        "the shield keeps Medusa above 16% health"
    );
    assert!(
        f.hp(medusa) < Fixed::from_int(44),
        "ordinary damage still lands"
    );
}

/// A spell shield a Shackleshot's victim may hold.
#[derive(Clone, Copy, Debug)]
enum Shield {
    CarriedLinkens,
    TransferredLinkens,
    Counterspell,
}

/// Whether a Shackleshot cast at an Anti-Mage holding `shield` latches on it.
fn shackleshot_latches_through(shield: Shield) -> (bool, HeroTestFixture) {
    let mut f = HeroTestFixture::with_foe(HeroId::WINDRUNNER, HeroId::ANTIMAGE, 400);
    set_wr_skills(&mut f, 10, 4, 0, 0, 0);
    f.set_level_and_skills(f.foe, 10, [0, 0, 4, 0, 0]);
    match shield {
        Shield::CarriedLinkens => {
            super::hero_harness::give_item_key(&mut f.world, f.foe, 0, "item_sphere");
        }
        Shield::TransferredLinkens => f.world.put_modifier(
            f.foe,
            Modifier::new(ModifierKind::SpellBlock, Some(f.foe), None, Some(300)),
        ),
        Shield::Counterspell => {
            assert!(
                f.world
                    .begin_ability(f.foe, bota_proto::AbilitySlot(2), Target::None)
            );
            f.step(1);
            assert!(f.has_effect(f.foe, EffectId::COUNTERSPELL));
        }
    }
    // A unit behind the victim it would be shackled to.
    spawn_creep(&mut f.world, Team::Dire, Vec2::from_ints(9650, 9000));
    let q = slot_of(&f.world, f.hero, AbilityId::SHACKLESHOT);
    f.cast(0, q, Target::Unit(wire_id(f.foe)));
    f.step(30);
    (f.has_effect(f.foe, EffectId::SHACKLESHOT), f)
}

#[test]
fn an_unshielded_anti_mage_with_a_unit_behind_is_shackled() {
    let mut f = HeroTestFixture::with_foe(HeroId::WINDRUNNER, HeroId::ANTIMAGE, 400);
    set_wr_skills(&mut f, 10, 4, 0, 0, 0);
    spawn_creep(&mut f.world, Team::Dire, Vec2::from_ints(9650, 9000));
    let q = slot_of(&f.world, f.hero, AbilityId::SHACKLESHOT);
    f.cast(0, q, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(f.has_effect(f.foe, EffectId::SHACKLESHOT));
}

#[test]
fn shackleshot_is_absorbed_by_every_spell_shield_at_impact() {
    for shield in [
        Shield::CarriedLinkens,
        Shield::TransferredLinkens,
        Shield::Counterspell,
    ] {
        let (latched, f) = shackleshot_latches_through(shield);
        assert!(!latched, "{shield:?} absorbs Shackleshot");
        assert!(
            !f.world.held(f.foe),
            "{shield:?} leaves its holder unstunned"
        );
        match shield {
            Shield::CarriedLinkens => {
                let sphere = f.world.inventory.get(f.foe).expect("bag").slots[0]
                    .as_ref()
                    .expect("Linken's Sphere");
                assert!(sphere.cooldown > 0, "the carried sphere goes on cooldown");
            }
            Shield::TransferredLinkens => assert!(
                !f.wears(f.foe, ModifierKind::SpellBlock),
                "the transferred block is spent"
            ),
            Shield::Counterspell => {}
        }
    }
}

//! End-to-end tests for Faceless Void (`npc_dota_hero_faceless_void`).

use bota_core::{ModifierKind as Mk, rules as r};
use bota_proto::{
    AbilityId as Ab, Cheat, DamageKind as Dk, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard};
use crate::game::{Entity, UnitOrder, World};
use bota_core::heroes::faceless_void::data::FACELESS_VOID_TIME_DILATION_V;

fn set_fv_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r_lvl: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::TIME_WALK => q,
                    Ab::TIME_DILATION => w,
                    Ab::TIME_LOCK => e,
                    Ab::CHRONOSPHERE => r_lvl,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

/// Steps `ticks` ticks and returns every event they told.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<crate::game::Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Every health loss `target` suffered in `events`, as `(inflictor, amount)`.
fn losses_of(events: &[crate::game::Event], target: Entity) -> Vec<(Option<Inflictor>, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: on,
                amount,
                inflictor,
                ..
            } if on == crate::game::wire_id(target) => Some((inflictor, amount)),
            _ => None,
        })
        .collect()
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn faceless_void_spawn_stats_and_distortion_field_innate() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 400);
    let st = f.world.stats.get(f.hero).copied().expect("fv stats");
    assert_eq!(st.attributes.strength, Fixed::from_int(20));
    assert_eq!(st.attributes.agility, Fixed::from_int(24));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(15));
    assert_eq!(st.max_hp, Fixed::from_int(600));
    assert_eq!(st.max_mana, Fixed::from_int(255));
    assert_eq!(st.damage, 58);
    assert_eq!(st.damage_spread, 6);
    assert_eq!(st.move_speed, Fixed::from_int(300));
    assert!(st.projectile_speed.is_none());
    assert_eq!(f.world.carried_level(f.hero, Ab::DISTORTION_FIELD), 1);

    // Distortion Field slows enemy ranged attack projectiles within 500u by 40%.
    let ranged_foe = f.spawn_seated(2, Team::Dire, HeroId::SNIPER, (400, 0));
    let mut f_broken = HeroTestFixture::new(HeroId::FACELESS_VOID, 400);
    let ranged_foe_b = f_broken.spawn_seated(2, Team::Dire, HeroId::SNIPER, (400, 0));
    f_broken.world.apply_ability_mod(
        f_broken.hero,
        Mk::Broken,
        Some(ranged_foe_b),
        Ab::TIME_WALK,
        Some(300),
    );
    f_broken.world.ensure_stats(f_broken.hero);

    let fv_hp_a = f.hp(f.hero);
    let fv_hp_b = f_broken.hp(f_broken.hero);
    let fv_pos_a = f.pos(f.hero);
    let fv_pos_b = f_broken.pos(f_broken.hero);
    f.world.set_order(
        ranged_foe,
        UnitOrder::Attack {
            target: f.hero,
            last_seen: fv_pos_a,
        },
    );
    f_broken.world.set_order(
        ranged_foe_b,
        UnitOrder::Attack {
            target: f_broken.hero,
            last_seen: fv_pos_b,
        },
    );

    let mut hit_tick_normal = None;
    let mut hit_tick_broken = None;
    for t in 1..=60 {
        f.step(1);
        f_broken.step(1);
        if hit_tick_normal.is_none() && f.hp(f.hero) < fv_hp_a {
            hit_tick_normal = Some(t);
        }
        if hit_tick_broken.is_none() && f_broken.hp(f_broken.hero) < fv_hp_b {
            hit_tick_broken = Some(t);
        }
    }
    let normal_t = hit_tick_normal.expect("normal projectile lands");
    let broken_t = hit_tick_broken.expect("broken projectile lands");
    // Projectile flight takes whole ticks, so only the order of the two landings is data: the
    // 40% slower projectile lands later.
    assert!(
        normal_t > broken_t,
        "Distortion Field must delay enemy attack projectile (normal={normal_t}, broken={broken_t})"
    );
}

#[test]
fn time_walk_moves_without_backtracking_hp_under_ice_blast() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 1500);
    set_fv_skills(&mut f, 1, 1, 0, 0, 0);
    f.world.apply_ability_mod(
        f.hero,
        Mk::IceBlast {
            dps: 0,
            kill_pct: 12,
            since: 0,
            damage_amp_bp: 10_000,
        },
        Some(f.foe),
        bota_proto::AbilityId::ICE_BLAST,
        Some(300),
    );
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.push_hit(Some(f.foe), f.hero, 200, Dk::Pure, None);
    f.step(1);
    let before = f.hp(f.hero);
    let start = f.pos(f.hero);
    let aim = start + Vec2::from_ints(400, 0);
    f.cast(0, 0, Target::Pos(aim));
    let mut dashed = false;
    for _ in 0..60 {
        f.step(1);
        if f.world.faceless_void.dashes.is_empty() {
            if dashed {
                break;
            }
        } else {
            dashed = true;
        }
    }
    assert_eq!(f.hp(f.hero), before);
    assert!(dashed && f.world.faceless_void.dashes.is_empty());
    assert_eq!(f.pos(f.hero), aim);
}

#[test]
fn time_walk_dash_backtrack_scepter_reverse_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 600);
    set_fv_skills(&mut f, 15, 4, 0, 4, 0);
    f.step(1);
    let start_pos = f.pos(f.hero);
    let max_hp = f.hp(f.hero);

    // Deal 200 spell damage to Faceless Void, then cast Time Walk within 2.0s to backtrack it.
    f.world.push_piercing_spell_hit(
        Some(f.foe),
        Ab::TIME_DILATION,
        f.hero,
        200,
        bota_proto::DamageKind::Pure,
        r::NOMINAL_BP,
    );
    let events = run(&mut f, 2);
    assert_eq!(
        losses_of(&events, f.hero),
        [(Some(Inflictor::Ability(Ab::TIME_DILATION)), 200)]
    );

    let dest_aim = start_pos + Vec2::from_ints(700, 0);
    f.cast(0, 0, Target::Pos(dest_aim));
    f.step(25);
    assert_eq!(
        f.hp(f.hero),
        max_hp,
        "Time Walk must backtrack recent damage"
    );
    // Level 4 reaches 800, so the 700 aimed at is walked in full.
    assert_eq!(
        f.pos(f.hero),
        start_pos + Vec2::from_ints(700, 0),
        "Time Walk must dash to the aimed point"
    );

    // L20L talent reduces Time Walk cooldown by 1s (6s -> 5s = 150 ticks).
    let cd_base = f.world.ability_cooldown(f.hero, Ab::TIME_WALK, 4);
    learn_slot(&mut f.world, f.hero, 4); // L20L: special_bonus_unique_faceless_void_5
    let cd_talented = f.world.ability_cooldown(f.hero, Ab::TIME_WALK, 4);
    assert_eq!(cd_base - cd_talented, r::TICKS_PER_SECOND);

    // Scepter: Time Walk applies Time Lock in 325 AoE on landing and unlocks Reverse Time Walk.
    grant_scepter(&mut f.world, f.hero);
    f.step(1);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        for slot in &mut book.slots {
            slot.cooldown = 0;
        }
    }
    f.world.fill_pools(f.hero);
    // Place foe 400u ahead so Scepter Time Walk dashes 400u into foe and Reverse returns 400u.
    let origin_before = f.pos(f.hero);
    let foe_pos = origin_before + Vec2::from_ints(400, 0);
    if let Some(tr) = f.world.transform.get_mut(f.foe) {
        tr.pos = foe_pos;
    }

    f.cast(0, 0, Target::Pos(foe_pos));
    let events = run(&mut f, 20);
    // L4 Time Lock 30 Magical through Pudge's 27 %: 21.9, reported 22.
    let locks: Vec<i32> = losses_of(&events, f.foe)
        .iter()
        .map(|loss| loss.1)
        .collect();
    assert_eq!(
        locks,
        [22],
        "Scepter Time Walk landing must apply Time Lock damage to nearby enemies"
    );
    assert!(
        f.has_effect(f.hero, Ef::TIME_WALK_REVERSE_READY),
        "Scepter Time Walk must open Reverse Time Walk window"
    );

    // Cast Reverse Time Walk (slot 3) to return to origin.
    f.cast(0, 3, Target::None);
    f.step(20);
    assert!(
        f.pos(f.hero).within(origin_before, Fixed::from_int(60)),
        "Reverse Time Walk must return Faceless Void to origin"
    );
}

#[test]
fn time_dilation_cooldown_slowdown_dot_bkb_and_shard_self_buff() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
    set_fv_skills(&mut f, 10, 0, 4, 0, 0);
    grant_shard(&mut f.world, f.hero);
    f.step(1);

    // Put 2 abilities on cooldown on foe.
    if let Some(book) = f.world.abilities.get_mut(f.foe) {
        for slot in book.slots.iter_mut().take(2) {
            slot.level = 1;
            slot.cooldown = 300;
        }
    }
    let fv_ms_before = f.world.stats.get(f.hero).unwrap().move_speed;

    f.cast(0, 1, Target::None);
    let events = run(&mut f, 35);

    assert!(f.has_effect(f.foe, Ef::TIME_DILATION_SLOW));
    assert!(
        losses_of(&events, f.foe)
            .iter()
            .any(|loss| loss.0 == Some(Inflictor::Ability(Ab::TIME_DILATION))),
        "Time Dilation must deal DoT"
    );
    assert!(
        f.world.stats.get(f.foe).unwrap().move_speed < Fixed::from_int(280),
        "Time Dilation must slow foe MS"
    );
    assert!(
        f.has_effect(f.hero, Ef::TIME_DILATION_SELFBUFF),
        "Shard Time Dilation must grant self buff"
    );
    assert!(
        f.world.stats.get(f.hero).unwrap().move_speed > fv_ms_before,
        "Shard Time Dilation self buff must increase Faceless Void MS"
    );

    let cd_left = f.world.abilities.get(f.foe).unwrap().slots[0].cooldown;
    // 60% slower recovery at L4: 3 ticks of cast point at full speed, then 32 at 40%.
    assert_eq!(cd_left, 284, "Time Dilation must slow cooldown recovery");
}

#[test]
fn time_lock_prng_bash_pierces_bkb_delayed_attack_and_break() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 120);
    set_fv_skills(&mut f, 15, 0, 0, 4, 0);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    learn_slot(&mut f.world, f.hero, 3); // L15R: +35 Time Lock Damage

    // Apply BKB to foe — Time Lock stun must still pierce debuff immunity!
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::TIME_LOCK,
        Some(300),
    );
    f.world.ensure_stats(f.foe);

    let mut procced = false;
    for _ in 0..20 {
        f.world.on_attack_landed_faceless_void(f.hero, f.foe, 0);
        if f.has_effect(f.foe, Ef::TIME_LOCK_FREEZE) {
            procced = true;
            break;
        }
    }
    assert!(procced, "Time Lock must deterministically proc via PRNG");
    assert!(f.world.held(f.foe), "Time Lock bash stun must pierce BKB");
    assert!(
        !f.world.faceless_void.delayed_locks.is_empty(),
        "Time Lock must schedule a delayed second instant attack"
    );

    let mut capped = f.world.faceless_void.delayed_locks[0];
    let proc_tick = f.world.tick;
    let target = f.world.stats.get(f.foe).unwrap();
    let magic =
        super::hero_harness::reported_damage(65, Dk::Magical, target.armor, target.magic_resist_bp);
    let next_physical = |f: &HeroTestFixture| {
        let attacker = f.world.stats.get(f.hero).unwrap();
        let target = f.world.stats.get(f.foe).unwrap();
        let block = super::support::next_innate_block(&f.world, f.foe);
        super::hero_harness::reported_damage(attacker.damage - block, Dk::Physical, target.armor, 0)
    };
    let physical = next_physical(&f);
    let mut damage = Vec::new();
    for offset in 1..=12 {
        for event in f.world.step() {
            if let EventKind::Damaged {
                source: Some(source),
                target,
                kind,
                amount,
                inflictor,
                ..
            } = event.kind()
                && source == crate::game::wire_id(f.hero)
                && target == crate::game::wire_id(f.foe)
            {
                damage.push((proc_tick + offset, kind, amount, inflictor));
            }
        }
    }
    assert_eq!(
        damage,
        [
            (
                proc_tick + 1,
                Dk::Magical,
                magic,
                Some(Inflictor::Ability(Ab::TIME_LOCK))
            ),
            (proc_tick + 12, Dk::Physical, physical, None),
            (
                proc_tick + 12,
                Dk::Magical,
                magic,
                Some(Inflictor::Ability(Ab::TIME_LOCK)),
            ),
        ]
    );
    assert_eq!(f.world.faceless_void.delayed_locks[0].depth, 2);
    assert_eq!(
        f.world.faceless_void.delayed_locks[0].trigger_tick,
        proc_tick + 24
    );

    // A follow-up at the chain cap still attacks, and its landing must skip the proc roll.
    capped.depth = 4;
    capped.trigger_tick = f.world.tick + 1;
    f.world.faceless_void.delayed_locks.clear();
    f.world.faceless_void.delayed_locks.push(capped);
    let proc_state = |world: &World| {
        world.prd.get(f.hero).unwrap().crit.sources()[242]
            .as_ref()
            .unwrap()
            .state()
    };
    let before = proc_state(&f.world);
    let physical = next_physical(&f);
    assert!(f.world.step().iter().any(|event| matches!(event.kind(), EventKind::Damaged {
        source: Some(source), target, kind: Dk::Physical, amount, ..
    } if source == crate::game::wire_id(f.hero) && target == crate::game::wire_id(f.foe) && amount == physical)));
    assert_eq!(proc_state(&f.world), before);

    // Break suppresses Time Lock.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Replaced, |_| true);
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::TIME_LOCK, Some(300));
    f.world.ensure_stats(f.hero);
    for _ in 0..30 {
        f.world.on_attack_landed_faceless_void(f.hero, f.foe, 0);
    }
    assert!(
        !f.has_effect(f.foe, Ef::TIME_LOCK_FREEZE),
        "Break must disable Time Lock"
    );
}

#[test]
fn chronosphere_freezes_allies_and_bkb_enemies_hastens_caster_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 250);
    set_fv_skills(&mut f, 25, 0, 0, 0, 3);
    learn_slot(&mut f.world, f.hero, 5); // L20R: +80 AS during Chronosphere
    learn_slot(&mut f.world, f.hero, 6); // L25L: +125 Chronosphere AoE

    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::CHRONOSPHERE,
        Some(300),
    );
    f.world.ensure_stats(f.foe);

    let fv_as_before = f.world.stats.get(f.hero).unwrap().attack_speed;
    let center = f.pos(f.hero) + Vec2::from_ints(150, 0);
    f.cast(0, 5, Target::Pos(center));
    f.step(15);

    assert!(
        f.has_effect(f.foe, Ef::CHRONOSPHERE_FREEZE) && f.world.held(f.foe),
        "Chronosphere must freeze BKB'd enemies"
    );
    assert!(
        f.has_effect(ally, Ef::CHRONOSPHERE_FREEZE) && f.world.held(ally),
        "Chronosphere must freeze allies too"
    );
    assert!(
        f.has_effect(f.hero, Ef::CHRONOSPHERE_SELFBUFF) && !f.world.held(f.hero),
        "Chronosphere must exempt and buff caster"
    );
    let fv_stats = f.world.stats.get(f.hero).unwrap();
    assert!(
        fv_stats.move_speed >= Fixed::from_int(1000),
        "Chronosphere must grant uncapped high MS inside dome"
    );
    assert_eq!(
        fv_stats.attack_speed,
        fv_as_before + Fixed::from_int(80),
        "L20R talent must grant +80 AS inside Chronosphere"
    );

    // ResetHero cleans up active Chronosphere domes and all Faceless Void state.
    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert!(
        f.world.faceless_void.is_empty(),
        "ResetHero must clear all FacelessVoidState"
    );
}

#[test]
fn faceless_void_l25_backtrack_negates_damage_deterministically() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
    set_fv_skills(&mut f, 25, 4, 0, 0, 0);
    learn_slot(&mut f.world, f.hero, 7); // L25R: 20% Backtrack

    let mut negated = 0;
    for _ in 0..30 {
        f.world.fill_pools(f.hero);
        let hp_before = f.hp(f.hero);
        f.world.push_piercing_spell_hit(
            Some(f.foe),
            Ab::TIME_DILATION,
            f.hero,
            100,
            bota_proto::DamageKind::Pure,
            r::NOMINAL_BP,
        );
        f.step(1);
        if f.hp(f.hero) == hp_before {
            negated += 1;
        }
    }
    assert!(
        negated > 0 && negated < 30,
        "L25R Backtrack must negate ~20% of hits deterministically (negated={negated}/30)"
    );
}

fn dilation_on(world: &World, unit: Entity) -> (i32, u32) {
    world
        .modifiers
        .get(unit)
        .unwrap()
        .active()
        .find_map(|held| {
            if let Mk::Periodic {
                effect: Ef::TIME_DILATION_SLOW,
                amount,
                ..
            } = held.kind
            {
                Some((amount, held.ticks_left.unwrap()))
            } else {
                None
            }
        })
        .expect("active dilation")
}

#[test]
fn time_dilation_uses_742a_damage_and_live_cooldowns_and_pauses_in_chronosphere() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
    let data = &FACELESS_VOID_TIME_DILATION_V;
    assert_eq!(
        [0, 1, 2, 3].map(|level| f.world.lv_int(f.hero, &data.damage_per_stack, level)),
        [9, 10, 11, 12],
    );

    assert!(f.world.cast_time_dilation(f.hero, 0));
    assert_eq!(dilation_on(&f.world, f.foe), (9, 180));
    let foe = f.foe;
    let cooldown = |world: &mut World, ticks| {
        let slot = &mut world.abilities.get_mut(foe).unwrap().slots[0];
        slot.level = 1;
        slot.cooldown = ticks;
    };
    cooldown(&mut f.world, 3);
    f.step(1);
    assert_eq!(dilation_on(&f.world, f.foe), (18, 179));
    f.step(4);
    assert_eq!(dilation_on(&f.world, f.foe), (9, 175));

    let center = f.pos(f.foe);
    assert!(f.world.cast_chronosphere(f.hero, 0, Target::Pos(center)));
    let events = run(&mut f, 32);
    assert_eq!(dilation_on(&f.world, f.foe), (9, 175));
    assert!(
        losses_of(&events, f.foe)
            .iter()
            .any(|loss| loss.0 == Some(Inflictor::Ability(Ab::TIME_DILATION))),
        "the periodic damage continues while the duration is paused"
    );
    f.world
        .owned_effects
        .records
        .ground_zones
        .iter_mut()
        .find(|zone| zone.ability == Ab::CHRONOSPHERE)
        .expect("the active chronosphere")
        .remaining_ticks = 1;
    f.step(1);
    assert_eq!(
        dilation_on(&f.world, f.foe),
        (9, 174),
        "the dilation countdown resumes on the tick the chronosphere expires"
    );

    cooldown(&mut f.world, 100);
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::TIME_DILATION,
        Some(5),
    );
    f.step(2);
    assert_eq!(f.world.abilities.get(f.foe).unwrap().slots[0].cooldown, 98);
    assert!(f.has_effect(f.foe, Ef::TIME_DILATION_SLOW));
    f.step(3);
    assert_eq!(f.world.abilities.get(f.foe).unwrap().slots[0].cooldown, 95);
    f.step(10);
    assert_eq!(f.world.abilities.get(f.foe).unwrap().slots[0].cooldown, 88);

    f.world.dispel(
        f.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert!(!f.has_effect(f.foe, Ef::TIME_DILATION_SLOW));
    f.step(3);
    assert_eq!(f.world.abilities.get(f.foe).unwrap().slots[0].cooldown, 85);
}

#[test]
fn time_dilation_shard_bonus_fades_over_its_duration() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
    grant_shard(&mut f.world, f.hero);
    let base_as = f.world.stats.get(f.hero).unwrap().attack_speed;
    assert!(f.world.cast_time_dilation(f.hero, 0));

    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attack_speed - base_as,
        Fixed::from_int(17)
    );
    f.step(90);
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attack_speed - base_as,
        Fixed::from_int(8)
    );
    f.step(90);
    assert_eq!(f.world.stats.get(f.hero).unwrap().attack_speed, base_as);
}

#[test]
fn chronosphere_freezes_buildings_spares_distortion_field_and_detects_for_casters_team() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 225);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (250, 0));
    let enemy_void = f.spawn_seated(3, Team::Dire, HeroId::FACELESS_VOID, (300, 0));
    const TOWER: bota_core::UnitDef = bota_core::UnitDef {
        true_sight: 0,
        ..bota_core::TOWERS[0]
    };
    let tower = f
        .world
        .spawn_unit(&TOWER, Team::Dire, f.mid + Vec2::from_ints(250, 150));
    for entity in [ally, f.foe] {
        f.world.apply_ability_mod(
            entity,
            Mk::StatMod {
                effect: Ef::RUNE_INVISIBILITY,
                stackable: false,
                delta: bota_core::StatDelta::ZERO,
                flags: bota_core::ModFlags::INVISIBLE.and(bota_core::ModFlags::UNDISPELLABLE),
            },
            Some(entity),
            Ab::CHRONOSPHERE,
            Some(180),
        );
    }
    f.world.all_vision = false;
    f.world.settle();
    assert!(!f.world.can_see(Team::Radiant, f.foe));
    assert!(!f.world.can_see(Team::Dire, ally));
    assert!(
        f.world
            .cast_chronosphere(f.hero, 0, Target::Pos(f.mid + Vec2::from_ints(225, 0)))
    );
    f.step(1);

    assert!(f.world.held(tower));
    assert!(f.world.held(ally));
    assert!(f.world.held(f.foe));
    assert!(!f.world.held(enemy_void));
    assert!(!f.has_effect(enemy_void, Ef::CHRONOSPHERE_SELFBUFF));
    assert!(f.world.can_see(Team::Radiant, f.foe));
    assert!(!f.world.can_see(Team::Dire, ally));
}

#[test]
fn distortion_field_checks_the_target_and_both_distances() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 850);
    let near_ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (1150, 0));
    let far_ally = f.spawn_seated(3, Team::Radiant, HeroId::SVEN, (1250, 0));
    let near_creep = f.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        f.mid + Vec2::from_ints(1100, 0),
    );
    let check_projectile_speed = |f: &mut HeroTestFixture, source, target, offset, speed| {
        let origin = f.mid + Vec2::from_ints(offset, 0);
        f.world.transform.get_mut(source).unwrap().pos = origin;
        let mut attack = crate::game::InstantAttackSpec::plain(source, target);
        attack.projectile_speed = Some(Fixed::from_int(900));
        f.world.perform_instant_attack(attack);
        let shot = f
            .world
            .entities
            .iter()
            .find(|&e| {
                f.world
                    .projectile
                    .get(e)
                    .is_some_and(|p| p.source == Some(source) && p.target == target)
            })
            .unwrap();
        f.step(1);
        let step = bota_core::per_tick(Fixed::from_int(speed));
        assert_eq!(
            f.pos(shot),
            bota_core::move_towards(origin, f.pos(target), step)
        );
        f.world.disjoint(target);
    };

    let (hero, foe) = (f.hero, f.foe);
    check_projectile_speed(&mut f, foe, near_ally, 850, 540);
    check_projectile_speed(&mut f, foe, near_ally, 600, 900);
    check_projectile_speed(&mut f, foe, far_ally, 850, 900);
    check_projectile_speed(&mut f, foe, near_creep, 850, 900);
    check_projectile_speed(&mut f, hero, foe, 600, 900);
}

#[test]
fn backtrack_checks_spell_block_and_break_before_rolling() {
    use crate::game::wire_id;
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
    set_fv_skills(&mut f, 25, 1, 0, 0, 0);
    learn_slot(&mut f.world, f.hero, 7);
    super::hero_harness::give_spell_block(&mut f.world, f.hero);
    let mut hit = crate::game::Hit::spell(
        Some(f.foe),
        Some(Inflictor::Ability(Ab::TIME_DILATION)),
        f.hero,
        100,
        Dk::Pure,
        r::NOMINAL_BP,
    );
    hit.blockable_source_team = Some(Team::Dire);
    f.world.hits.push_back(hit);
    let hp = f.hp(f.hero);
    let events = f.world.step();
    assert_eq!(f.hp(f.hero), hp);
    assert!(
        events
            .iter()
            .any(|event| matches!(event.kind(), EventKind::AbilityCast {
        caster, ability,
    } if caster == wire_id(f.hero) && ability == bota_core::NeutralAbility::SpellBlock.id()))
    );
    let backtrack_rolled = |world: &World, unit| {
        world
            .prd
            .get(unit)
            .is_some_and(|bank| bank.crit.sources().get(243).is_some_and(Option::is_some))
    };
    assert!(!backtrack_rolled(&f.world, f.hero));

    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::TIME_LOCK, Some(90));
    hit.blockable_source_team = None;
    f.world.hits.push_back(hit);
    f.step(1);
    assert_eq!(f.hp(f.hero), hp - Fixed::from_int(100));
    assert!(!backtrack_rolled(&f.world, f.hero));
}

#[test]
fn time_lock_excludes_item_bash_in_normal_mode_and_allows_it_in_ability_draft() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
    set_fv_skills(&mut f, 15, 0, 0, 4, 0);
    super::hero_harness::give_item(
        &mut f.world,
        f.hero,
        SlotId(0),
        bota_proto::ItemId::SKULL_BASHER,
    );
    let attack = crate::game::InstantAttackSpec::with_procs(f.hero, f.foe);
    let bash_procs = |world: &mut World| {
        (0..20)
            .filter(|_| {
                world.perform_instant_attack(attack);
                world.hits.pop_back().unwrap().proc.is_some()
            })
            .count()
    };
    assert_eq!(bash_procs(&mut f.world), 0);
    f.world.drafted_kits.enabled = true;
    assert!(bash_procs(&mut f.world) > 0);
}

#[test]
fn chronosphere_preserves_target_evasion() {
    use bota_core::{ModFlags, StatDelta};
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 250);
    set_fv_skills(&mut f, 6, 0, 0, 0, 1);
    let lina = f.spawn_seated(2, Team::Radiant, HeroId::LINA, (-600, 0));
    f.world.put_modifier(
        f.foe,
        crate::game::Modifier::new(
            Mk::StatMod {
                effect: Ef::SHIELDED,
                stackable: false,
                delta: StatDelta {
                    evasion_pct: 100,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            None,
            None,
            None,
        ),
    );
    super::hero_harness::push_attack_hit(&mut f.world, f.hero, f.foe, 100);
    f.step(1);
    assert_eq!(f.hp(f.foe), f.max_hp(f.foe));
    let center = f.pos(f.foe);
    assert!(f.world.cast_chronosphere(f.hero, 0, Target::Pos(center)));
    assert!(f.has_effect(f.foe, Ef::CHRONOSPHERE_FREEZE));
    assert!(!f.has_effect(lina, Ef::CHRONOSPHERE_FREEZE));
    super::hero_harness::push_attack_hit(&mut f.world, f.hero, f.foe, 100);
    super::hero_harness::push_attack_hit(&mut f.world, lina, f.foe, 100);
    f.step(1);
    assert_eq!(f.hp(f.foe), f.max_hp(f.foe));
}

#[test]
fn time_dilation_advances_the_charge_clock_on_the_same_ticks_as_cooldowns() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 250);
    let sniper = f.spawn_seated(2, Team::Dire, HeroId::SNIPER, (300, 0));
    f.set_level_and_skills(sniper, 6, [1, 1, 1, 1]);
    let pos = f.pos(sniper);
    let shrapnel = Ab::SHRAPNEL;
    let capacity = f.world.remaining_charges(sniper, shrapnel).unwrap();
    for _ in 0..capacity {
        assert!(f.world.cast_shrapnel(sniper, 0, Target::Pos(pos)).is_some());
    }
    let held = f.world.abilities.get(sniper).unwrap().slots[0];
    assert_eq!(held.id, shrapnel);
    let initial = f.world.project_ability_charges(sniper, &held).1;
    f.world.abilities.get_mut(sniper).unwrap().slots[1].cooldown = initial;
    assert!(f.world.cast_time_dilation(f.hero, 3));
    assert_eq!(dilation_on(&f.world, sniper).0, 36);
    for _ in 0..10 {
        f.step(1);
        let raw = f.world.abilities.get(sniper).unwrap().slots[1].cooldown;
        let view = f.world.view_full();
        let projected = view
            .unit(crate::game::wire_id(sniper))
            .unwrap()
            .abilities
            .iter()
            .find(|slot| slot.id == shrapnel)
            .unwrap();
        assert_eq!(projected.charge_restore_left, raw);
        assert_eq!(projected.cooldown_left, raw);
        assert_eq!(
            f.world
                .cast_wait(sniper, held, bota_core::ability_def(shrapnel).unwrap()),
            raw
        );
    }
    assert_eq!(
        f.world.project_ability_charges(sniper, &held).1,
        initial - 4
    );
}

#[test]
fn chronosphere_freezes_owned_courier_and_ward_without_hastening_them() {
    let mut fx = HeroTestFixture::new(HeroId::FACELESS_VOID, 700);
    let caster = fx.hero;
    let center = fx.pos(caster);
    let bodies = [
        fx.world.spawn_unit(
            &bota_core::COURIER,
            bota_proto::Team::Radiant,
            center + bota_proto::Vec2::from_ints(100, 0),
        ),
        fx.world.spawn_unit(
            &bota_core::OBSERVER_WARD,
            bota_proto::Team::Radiant,
            center + bota_proto::Vec2::from_ints(0, 100),
        ),
    ];
    for body in bodies {
        fx.world.owner.insert(body, bota_proto::SlotId(0));
    }
    fx.world.settle();
    assert!(fx.world.cast_chronosphere(caster, 0, Target::Pos(center)));
    for body in bodies {
        assert!(fx.has_effect(body, Ef::CHRONOSPHERE_FREEZE));
        assert!(!fx.has_effect(body, Ef::CHRONOSPHERE_SELFBUFF));
    }
}

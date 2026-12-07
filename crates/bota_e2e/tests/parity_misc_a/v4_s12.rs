//! Migrated black-box E2E parity suite (originally `parity_v4_s12.rs`).
//!
//! Covers Crystal Maiden Glacial Guard independent durations, Puck Dream Coil (no initial stun,
//! curved Illusory Orb duration, Scepter Rapid Fire projectile from coil center), Invoker (Scepter
//! Ice Floe vector, Tornado early dispel landing damage, Scepter Twister half creep damage, Chaos
//! Meteor stacked burns, EMP no creep mana restore, Shard Sun Strike 1 Forged Spirit, Melting
//! Strike 20-stack cap), Lifestealer (Scepter Infest vs BKB, Shard Infest DoT undispellable,
//! Infest self Basic Dispel), Pugna (Life Drain vs illusion, Oblivion Savant Blink during TP,
//! Decrepify vs BKB ally), Shadow Shaman (Scepter Shackles ally & radial Ether Shock), Tinker
//! (L1 Turret bounty & vision, Turret target range unaffected by AoE), Urn of Shadows (owner
//! death charge & Tempest Double exclusion), Echo Sabre on Spirit Bear, Prowler Shaman Petrify
//! (full HP player-controlled & BKB-piercing), and client order legality vs server admission on
//! Riki Shard Smoke Screen.

use bota_client_core::order_legality::Verdict;
use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, ControlKind, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, RejectReason, StatusFlags, TalentSlot, Target, Team, UnitKind, UpgradeKind,
    Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, ms, secs};

fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
    for orb in orbs {
        s.hero(invoker).cast(orb).until_cast();
    }
    s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
}

fn barrier_for_effect(s: &TestServer, seat: SeatHandle, effect: EffectId) -> u32 {
    s.view(seat)
        .barriers
        .iter()
        .filter(|b| b.effect == Some(effect))
        .map(|b| b.remaining)
        .sum()
}

// ---------------------------------------------------------------------------
// Crystal Maiden
// ---------------------------------------------------------------------------

#[test]
fn crystal_maiden_glacial_guard_barriers_keep_independent_eight_second_durations() {
    let (mut s, [cm, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[cm, axe], secs(20.0));

    s.hero(cm).cast_on(AbilityId::FROSTBITE, axe).until_cast();
    s.advance(secs(0.5));
    let first_barrier = barrier_for_effect(&s, cm, EffectId::CRYSTAL_NOVA_BARRIER);
    assert!(first_barrier > 0);

    // Wait 5.0s then cast Crystal Nova to stack a second independent 8.0s barrier.
    s.advance(secs(5.0));
    let axe_pos = s.view(axe).pos;
    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, axe_pos)
        .until_cast();
    s.advance(secs(0.5));
    let combined = barrier_for_effect(&s, cm, EffectId::CRYSTAL_NOVA_BARRIER);
    let second_barrier = combined.saturating_sub(first_barrier);
    assert!(second_barrier > 0);

    // Advance 3.5s: first barrier (~9s old > 8s) expires while second (~4s < 8s) persists.
    s.advance(secs(3.5));
    assert_eq!(
        barrier_for_effect(&s, cm, EffectId::CRYSTAL_NOVA_BARRIER),
        second_barrier
    );
}

// ---------------------------------------------------------------------------
// Puck
// ---------------------------------------------------------------------------

#[test]
fn puck_dream_coil_does_not_apply_removed_initial_stun() {
    let (mut s, [puck, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[puck, axe], secs(15.0));

    let axe_pos = s.view(axe).pos;
    s.hero(puck)
        .cast_on(AbilityId::DREAM_COIL, axe_pos)
        .until_cast();
    s.wait_for_effect(axe, EffectId::DREAM_COIL, secs(0.5));
    assert!(!s.view(axe).is_stunned());
    assert!(s.view(axe).has_status(StatusFlags::LEASHED));
}

#[test]
fn puck_curved_illusory_orb_persists_past_linear_travel_time() {
    let (mut s, [puck, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[puck, axe], secs(15.0));

    let start = ARENA_WEST + Vec2::from_ints(900, 0);
    let end = start + Vec2::from_ints(0, 400);
    let slot = s.view(puck).ability_slot(AbilityId::ILLUSORY_ORB);
    s.hero(puck).order(Order::Cast {
        slot,
        target: Target::Vector { start, end },
    });
    s.wait_until(secs(0.5), "curved Illusory Orb in flight", |s| {
        s.view_of(puck)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ILLUSORY_ORB)))
    });
    let launch_time = s.game_time();
    let mut max_dy = 0i32;
    let mut last_seen = launch_time;
    for _ in 0..56 {
        s.advance(ms(100));
        if let Some(orb) = s
            .view_of(puck)
            .projectiles
            .iter()
            .find(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ILLUSORY_ORB)))
        {
            last_seen = s.game_time();
            max_dy = max_dy.max((orb.pos.y - ARENA_WEST.y).to_int());
        }
    }
    let flight = last_seen - launch_time;
    // Linear orb expires at 2.6s; curved orb persists past 2.6s up to ~5.2s while curving laterally.
    assert!(
        flight >= secs(3.0) && flight <= secs(5.6) && max_dy > 50,
        "curved Illusory Orb must curve laterally (max_dy={max_dy}) and last 3.0..=5.6s (got {flight:?})"
    );
}

#[test]
fn puck_scepter_dream_coil_rapid_fire_launches_ranged_projectile_from_coil_center() {
    let (mut s, [puck, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[puck, axe], secs(15.0));

    let coil_center = ARENA_WEST + Vec2::from_ints(50, 0);
    s.hero(puck)
        .cast_on(AbilityId::DREAM_COIL, coil_center)
        .until_cast();
    s.wait_for_effect(axe, EffectId::DREAM_COIL, secs(0.5));

    // Move Puck far away so only Scepter Dream Coil Rapid Fire can attack Axe.
    s.hero(puck)
        .at(ARENA_WEST - Vec2::from_ints(2000, 0))
        .hold();
    s.advance(ms(100));
    let hp_before = s.view(axe).hp;
    s.wait_until(
        secs(3.0),
        "Scepter Dream Coil launches ranged projectile",
        |s| {
            assert!(
                s.view(axe).hp >= hp_before
                    || s.view_of(puck)
                        .projectiles
                        .iter()
                        .any(|p| p.team == Team::Radiant && p.inflictor.is_none() && p.homing),
                "Scepter Dream Coil must launch a projectile before dealing damage"
            );
            s.view_of(puck)
                .projectiles
                .iter()
                .any(|p| p.team == Team::Radiant && p.inflictor.is_none() && p.homing)
        },
    );
    let origin = s
        .view_of(puck)
        .projectiles
        .iter()
        .find(|p| p.team == Team::Radiant && p.inflictor.is_none() && p.homing)
        .unwrap()
        .pos;
    assert!(
        origin.within(coil_center, Fixed::from_int(100)),
        "Rapid Fire projectile must originate at coil center {coil_center:?}, got {origin:?}"
    );
}

// ---------------------------------------------------------------------------
// Invoker
// ---------------------------------------------------------------------------

#[test]
fn invoker_scepter_ice_floe_accepts_vector_targeting() {
    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    s.hero(invoker)
        .choose_upgrade(UpgradeKind::Scepter, 1)
        .refresh();
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::QUAS, AbilityId::QUAS, AbilityId::EXORT],
    );

    let start = ARENA_WEST + Vec2::from_ints(450, 0);
    let end = start + Vec2::from_ints(0, 300);
    let slot = s.view(invoker).ability_slot(AbilityId::ICE_WALL);
    s.hero(invoker)
        .try_order(Order::Cast {
            slot,
            target: Target::Vector { start, end },
        })
        .expect_accepted();
}

#[test]
fn invoker_tornado_deals_landing_damage_immediately_when_cyclone_is_dispelled_early() {
    let (mut s, [invoker, axe, oracle]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::ORACLE)
                .at(ARENA_WEST + Vec2::from_ints(0, 1500))
                .level(18)
                .max_abilities(),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe, oracle], secs(15.0));
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::WEX, AbilityId::WEX, AbilityId::QUAS],
    );

    let mark = s.checkpoint();
    let axe_pos = s.view(axe).pos;
    s.hero(invoker)
        .cast_on(AbilityId::TORNADO, axe_pos)
        .until_cast();
    s.wait_for_effect(axe, EffectId::INVOKER_TORNADO, secs(1.0));

    // Let Tornado wave clear Axe's spot, then dispel Tornado early via allied Oracle Fortune's End.
    s.advance(secs(0.6));
    let lifted_pos = s.view(axe).pos;
    s.hero(oracle)
        .at(lifted_pos + Vec2::from_ints(0, 100))
        .hold();
    s.hero(oracle)
        .cast_on(AbilityId::FORTUNES_END, oracle)
        .until_cast();
    s.advance(ms(270));
    s.hero(oracle).stop();
    s.wait_for_effect_end(axe, EffectId::INVOKER_TORNADO, secs(1.5));

    let dmg = s
        .events_for(invoker)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::TORNADO))
        .total();
    assert!(
        (230..=320).contains(&dmg),
        "Tornado must deal full landing damage when dispelled early, got {dmg}"
    );
}

#[test]
fn invoker_scepter_tornado_twisters_deal_half_damage_to_creeps() {
    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 1500)),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    s.hero(invoker)
        .choose_upgrade(UpgradeKind::Scepter, 2)
        .refresh();
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::WEX, AbilityId::WEX, AbilityId::QUAS],
    );

    s.hero(invoker)
        .cast_on(AbilityId::TORNADO, ARENA_WEST + Vec2::from_ints(1200, 0))
        .until_cast();
    s.advance(secs(0.85));

    let twister_spot = ARENA_WEST + Vec2::from_ints(400, 0);
    s.hero(axe).at(twister_spot).hold();
    let creep = s.spawn_wave_creep_at(invoker, true, twister_spot);
    s.hero(invoker).control(creep, ControlKind::Root, secs(5.0));
    s.advance(ms(100));

    let mark = s.checkpoint();
    s.advance(secs(1.0));
    let hero_dmg = s
        .events_for(invoker)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::TORNADO))
        .total();
    let creep_dmg = s
        .events_for(invoker)
        .since(mark)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(AbilityId::TORNADO))
        .total();
    assert!(hero_dmg > 0 && creep_dmg > 0);
    // 0% MR creep at 0.5x takes ~2/3 of 25% MR hero damage.
    assert!(
        creep_dmg < hero_dmg && (creep_dmg * 3 - hero_dmg * 2).abs() <= 12,
        "Scepter Tornado Twisters must deal 0.5x to creeps: creep={creep_dmg}, hero={hero_dmg}"
    );
}

#[test]
fn invoker_chaos_meteor_burn_stacks_independently_on_each_contact_tick() {
    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(30)
                .max_abilities()
                .item("item_heart"),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::EXORT, AbilityId::EXORT, AbilityId::WEX],
    );

    s.hero(invoker).control(axe, ControlKind::Root, secs(2.7));
    s.hero(invoker)
        .cast_on(
            AbilityId::CHAOS_METEOR,
            ARENA_WEST + Vec2::from_ints(250, 0),
        )
        .until_cast();
    // Meteor impact delay (1.3s) + 2 contact ticks (~0.6s) -> 2 independent burn instances.
    s.advance(secs(2.0));
    assert!(s.view(axe).has_effect(EffectId::CHAOS_METEOR_BURN));

    s.hero(axe).at(ARENA_WEST + Vec2::from_ints(0, 3000)).hold();
    let mark = s.checkpoint();
    s.advance(secs(3.5));
    let burn_hits = s
        .events_for(invoker)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::CHAOS_METEOR))
        .count();
    assert_eq!(
        burn_hits, 6,
        "2 independent 3s burn instances must deliver 6 pulses"
    );
}

#[test]
fn invoker_emp_does_not_restore_mana_from_creeps() {
    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::WEX, AbilityId::WEX, AbilityId::WEX],
    );

    s.create_creeps(axe, false, ARENA_WEST + Vec2::from_ints(300, 0));
    s.advance(ms(100));
    let (creep_id, creep_pos) = s
        .view_of(invoker)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepRanged)
        .map(|u| (u.id, u.pos))
        .expect("Dire ranged creep with mana pool");
    let creep = s.unit_handle(invoker, creep_id);
    assert!(s.unit_view(creep).mana >= 300);
    s.hero(invoker).control(creep, ControlKind::Stun, secs(5.0));

    s.hero(invoker)
        .cast_on(AbilityId::EMP, creep_pos)
        .until_cast();
    s.advance(secs(2.5));
    s.hero(invoker).set_pools(100, 1);
    let mana_before = s.view(invoker).mana;
    let regen = s.view(invoker).mana_regen.to_int();
    let invoker_id = s.view(invoker).id;
    let mark = s.checkpoint();

    s.advance(secs(0.85));
    assert!(s.try_unit_view(creep).map_or(0, |u| u.mana) < 50);
    let emp_mana_restored: i32 = s
        .events_for(invoker)
        .since(mark)
        .raw()
        .iter()
        .filter_map(|ev| match ev.kind {
            EventKind::Healed {
                target,
                mana,
                inflictor: Some(Inflictor::Ability(AbilityId::EMP)),
                ..
            } if target == invoker_id && mana > 0 => Some(mana),
            _ => None,
        })
        .sum();
    assert_eq!(emp_mana_restored, 0);
    assert!(s.view(invoker).mana <= mana_before + regen + 5);
}

#[test]
fn invoker_shard_sun_strike_spawns_one_forged_spirit_even_when_hitting_two_heroes() {
    let (mut s, [invoker, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST + Vec2::from_ints(40, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe, sven], secs(15.0));
    s.hero(invoker)
        .choose_upgrade(UpgradeKind::Shard, 3)
        .refresh();
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::EXORT, AbilityId::EXORT, AbilityId::EXORT],
    );

    s.hero(invoker)
        .cast_on(AbilityId::SUN_STRIKE, ARENA_EAST)
        .until_cast();
    s.advance(secs(2.0));
    let spirits = s
        .view_of(invoker)
        .units()
        .filter(|u| {
            u.team == Team::Radiant
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::FORGE_SPIRIT))
        })
        .count();
    assert_eq!(spirits, 1);
}

#[test]
fn invoker_forged_spirit_melting_strike_caps_at_twenty_stacks_not_twenty_armor() {
    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .talent(TalentSlot(4)),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .level(30)
                .max_abilities()
                .item("item_heart")
                .item("item_heart"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(30.0));
    s.hero(axe).refresh();
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::EXORT, AbilityId::EXORT, AbilityId::QUAS],
    );
    s.hero(invoker).cast(AbilityId::FORGE_SPIRIT).until_cast();
    s.advance(ms(170));

    let spirits: Vec<EntityId> = s
        .view_of(invoker)
        .units()
        .filter(|u| {
            u.team == Team::Radiant
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::FORGE_SPIRIT))
        })
        .map(|u| u.id)
        .collect();
    assert!(!spirits.is_empty());
    s.hero(invoker)
        .at(ARENA_WEST - Vec2::from_ints(1500, 0))
        .hold();
    for sid in spirits {
        let spirit = s.unit_handle(invoker, sid);
        s.unit(spirit).attack(axe);
    }
    for _ in 0..20 {
        s.advance(secs(1.0));
        s.hero(axe).set_pools(100, 100);
    }
    assert_eq!(
        s.view(axe)
            .effect(EffectId::MELTING_STRIKE)
            .and_then(|e| e.stacks),
        Some(20)
    );
}

// ---------------------------------------------------------------------------
// Lifestealer
// ---------------------------------------------------------------------------

#[test]
fn lifestealer_scepter_infest_cannot_enter_debuff_immune_enemy_hero() {
    let (mut s, [ls, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, axe], secs(15.0));

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(axe, StatusFlags::MAGIC_IMMUNE, secs(0.5));
    let _ = s.hero(ls).try_cast_on(AbilityId::INFEST, axe);
    s.advance(secs(0.5));
    assert!(!s.view(ls).has_effect(EffectId::INFEST));
    assert!(!s.view(axe).has_effect(EffectId::INFEST_EFFECT));
}

#[test]
fn lifestealer_shard_infest_dot_is_undispellable() {
    let (mut s, [ls, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .shard(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(180, 0))
                .level(18)
                .item("item_lotus_orb"),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, axe], secs(15.0));

    let creep = s.spawn_wave_creep_at(ls, true, ARENA_WEST + Vec2::from_ints(80, 0));
    s.hero(ls).control(creep, ControlKind::Stun, secs(4.0));
    s.hero(ls).cast_on(AbilityId::INFEST, creep).until_cast();
    s.wait_for_effect(ls, EffectId::INFEST, secs(0.5));

    s.hero(ls).cast(AbilityId::CONSUME).until_cast();
    s.wait_for_effect(axe, EffectId::INFEST_DOT, secs(0.5));

    s.hero(axe).use_item_on("item_lotus_orb", axe).until_cast();
    s.advance(ms(100));
    assert!(
        s.view(axe).has_effect(EffectId::INFEST_DOT),
        "Shard Infest DoT must be undispellable"
    );
}

#[test]
fn lifestealer_casting_infest_applies_basic_dispel_to_self() {
    let (mut s, [ls, cm, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(18)
                .max_abilities(),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(80, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ls, cm, sven], secs(15.0));

    let ls_pos = s.view(ls).pos;
    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, ls_pos)
        .until_cast();
    s.wait_for_effect(ls, EffectId::CRYSTAL_NOVA, secs(0.5));

    s.hero(ls).cast_on(AbilityId::INFEST, sven).until_cast();
    s.wait_for_effect(ls, EffectId::INFEST, secs(0.5));
    assert!(!s.view(ls).has_effect(EffectId::CRYSTAL_NOVA));
}

// ---------------------------------------------------------------------------
// Pugna
// ---------------------------------------------------------------------------

#[test]
fn pugna_life_drain_does_not_instantly_destroy_enemy_illusion() {
    let (mut s, [pugna, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .level(18)
                .max_abilities()
                .item("item_manta"),
        ])
        .build();
    s.hold_and_disarm_all(&[pugna, axe], secs(15.0));

    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(secs(0.35));
    let ill_pos = s
        .view_of(axe)
        .units()
        .find(|u| u.team == Team::Dire && u.has_effect(EffectId::ILLUSION))
        .expect("Dire Axe Manta illusion")
        .pos;
    let ill_id = s
        .view_of(pugna)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.hero == Some(HeroId::AXE)
                && u.pos.within(ill_pos, Fixed::from_int(10))
        })
        .expect("Dire Axe Manta illusion visible to Pugna")
        .id;
    let ill = s.unit_handle(pugna, ill_id);
    let hp_before = s.unit_view(ill).hp;

    s.hero(pugna)
        .cast_on(AbilityId::LIFE_DRAIN, ill)
        .until_cast();
    s.advance(secs(1.2));
    let hp_after = s.try_unit_view(ill).map(|u| u.hp);
    assert!(
        hp_after.is_some_and(|hp| hp > 0 && hp < hp_before),
        "Life Drain must damage illusion normally without instant-killing (before={hp_before}, after={hp_after:?})"
    );
}

#[test]
fn pugna_oblivion_savant_allows_blink_during_town_portal_scroll_without_cancelling_tp() {
    let (mut s, [pugna, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[pugna, axe], secs(15.0));
    s.hero(pugna).refresh();

    let tower = s.nearest_tower(pugna, Team::Radiant, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(pugna).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(tower_pos),
    });
    s.advance(secs(0.35));
    assert!(!s.view_of(pugna).teleports.is_empty());

    s.hero(pugna)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(0, 400))
        .until_cast();
    s.advance(ms(170));
    assert!(
        !s.view_of(pugna).teleports.is_empty(),
        "Oblivion Savant must let Pugna Blink during TP without cancelling TP"
    );
}

#[test]
fn pugna_decrepify_on_debuff_immune_ally_does_not_disarm_them() {
    let (mut s, [pugna, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(18)
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[pugna, sven], secs(15.0));
    s.hero(axe).hold();

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(axe, StatusFlags::MAGIC_IMMUNE, secs(0.5));
    s.hero(pugna)
        .cast_on(AbilityId::DECREPIFY, axe)
        .until_cast();
    s.advance(secs(0.35));
    assert!(!s.view(axe).has_status(StatusFlags::ETHEREAL));
    assert!(!s.view(axe).is_disarmed());
}

// ---------------------------------------------------------------------------
// Shadow Shaman
// ---------------------------------------------------------------------------

#[test]
fn shadow_shaman_scepter_shackles_on_ally_does_not_stun_or_damage_ally() {
    let (mut s, [ss, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(18),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ss, axe, sven], secs(15.0));
    s.advance(secs(2.5));

    let hp_before = s.view(axe).hp;
    s.hero(ss).cast_on(AbilityId::SHACKLES, axe).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(axe).has_effect(EffectId::SHADOW_SHAMAN_SHACKLES));
    assert!(!s.view(axe).is_stunned());
    assert!(s.view(axe).hp >= hp_before);
}

#[test]
fn shadow_shaman_scepter_shackles_ether_shock_does_not_damage_the_shackled_enemy() {
    let (mut s, [ss, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(18),
        ])
        .build();
    s.hold_and_disarm_all(&[ss, axe], secs(15.0));

    let mark = s.checkpoint();
    s.hero(ss).cast_on(AbilityId::SHACKLES, axe).until_cast();
    s.advance(secs(1.5));
    s.events_for(ss)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::ETHER_SHOCK))
        .assert_none();
}

// ---------------------------------------------------------------------------
// Tinker
// ---------------------------------------------------------------------------

#[test]
fn tinker_level_one_deploy_turrets_awards_five_gold_and_five_xp_bounty() {
    let (mut s, [tinker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .learn(AbilityId::DEPLOY_TURRETS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[tinker, axe], secs(15.0));
    s.hero(tinker).refresh();

    s.hero(tinker)
        .cast_on(
            AbilityId::DEPLOY_TURRETS,
            ARENA_WEST + Vec2::from_ints(80, 0),
        )
        .until_cast();
    s.advance(secs(1.0));
    let turret = s.unit_handle(
        axe,
        s.view_of(axe)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
            .expect("Tinker Turret spawned")
            .id,
    );
    let turret_def = &bota_core::heroes::tinker::TURRET_UNITS[0];
    assert_eq!((turret_def.day_vision, turret_def.night_vision), (700, 700));

    let gold_before = s.player(axe).gold();
    let xp_before = s.player(axe).xp;
    s.hero(axe).destroy(turret);
    s.advance(ms(50));
    let gold_gained = s.player(axe).gold() - gold_before;
    let xp_gained = s.player(axe).xp - xp_before;
    assert!((5..=6).contains(&gold_gained) && xp_gained == 5);
}

#[test]
fn tinker_deploy_turrets_target_range_is_not_widened_by_aoe_bonuses() {
    let run_with_shiva = |give_shiva: bool| -> (i32, i32) {
        let open_mid = Vec2::from_ints(8400, 8400);
        let mut tinker_spec = SeatSpec::radiant(HeroId::TINKER)
            .at(open_mid)
            .level(18)
            .max_abilities();
        if give_shiva {
            tinker_spec = tinker_spec.item("item_shivas_guard");
        }
        let (mut s, [tinker, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                tinker_spec,
                SeatSpec::dire(HeroId::AXE)
                    .at(open_mid + Vec2::from_ints(2000, 0))
                    .level(18),
            ])
            .build();
        s.hold_and_disarm_all(&[tinker, axe], secs(15.0));
        s.hero(tinker).refresh();

        s.hero(tinker)
            .cast_on(
                AbilityId::DEPLOY_TURRETS,
                open_mid + Vec2::from_ints(100, 0),
            )
            .until_cast();
        s.advance(ms(740));

        let east_turret_pos = s
            .view_of(tinker)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
            .max_by_key(|u| u.pos.x.raw)
            .expect("deployed turrets spawned")
            .pos;
        s.hero(axe)
            .at(east_turret_pos + Vec2::from_ints(845, 0))
            .hold();
        s.hero(tinker).control(axe, ControlKind::Stun, secs(5.0));
        let actual_dx = (s.view(axe).pos.x.raw - east_turret_pos.x.raw) / Fixed::ONE.raw;
        assert!((840..=850).contains(&actual_dx));

        let hp_before = s.view(axe).hp;
        s.advance(secs(3.7));
        (hp_before, s.view(axe).hp)
    };

    let (b0, b1) = run_with_shiva(false);
    assert_eq!(b1, b0);
    let (s0, s1) = run_with_shiva(true);
    assert_eq!(s1, s0);
}

// ---------------------------------------------------------------------------
// Items & Neutrals
// ---------------------------------------------------------------------------

#[test]
fn urn_of_shadows_gains_one_charge_when_owner_dies_with_zero_charges() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(ItemId::URN_OF_SHADOWS),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, sven], secs(15.0));
    assert_eq!(s.view(axe).item(ItemId::URN_OF_SHADOWS).charges, Some(0));

    s.hero(sven).destroy(axe);
    s.wait_for_death(axe, secs(0.5));
    let player = s.player(axe);
    let kit = player.kit.as_ref().expect("dead Axe kit");
    let charges = kit
        .items
        .iter()
        .flatten()
        .find(|it| it.id == ItemId::URN_OF_SHADOWS)
        .and_then(|it| it.charges)
        .unwrap_or(0);
    assert_eq!(charges, 1);
}

#[test]
fn urn_of_shadows_on_tempest_double_does_not_gain_charges_from_enemy_death() {
    let (mut s, [arc, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item(ItemId::URN_OF_SHADOWS),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[arc, axe], secs(15.0));
    s.hero(arc).refresh();

    s.hero(arc)
        .cast_on(
            AbilityId::TEMPEST_DOUBLE,
            ARENA_EAST - Vec2::from_ints(100, 0),
        )
        .until_cast();
    s.advance(secs(0.35));
    let arc_id = s.view(arc).id;
    let double = s.unit_handle(
        arc,
        s.view_of(arc)
            .units()
            .find(|u| {
                u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != arc_id
            })
            .expect("Tempest Double spawned")
            .id,
    );
    s.hero(arc).at(ARENA_WEST - Vec2::from_ints(2500, 0)).hold();
    s.advance(ms(100));

    s.hero(arc).destroy(axe);
    s.advance(ms(100));
    assert_eq!(
        s.unit_view(double)
            .item(ItemId::URN_OF_SHADOWS)
            .charges
            .unwrap_or(0),
        0
    );
}

#[test]
fn echo_sabre_procs_on_lone_druid_spirit_bear_attacks() {
    let (mut s, [ld, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_echo_sabre"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST).level(18),
        ])
        .build();
    s.hold_and_disarm_all(&[ld, axe], secs(15.0));

    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.0), "Spirit Bear spawned", |s| {
        s.view_of(ld)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
    });
    let bear = s.unit_handle(
        ld,
        s.view_of(ld)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
            .unwrap()
            .id,
    );
    s.hero(ld).put_item("item_echo_sabre", bear);
    s.wait_until(secs(1.0), "Spirit Bear carries Echo Sabre", |s| {
        s.unit_view(bear).has_item("item_echo_sabre")
    });
    s.hero(ld).at(ARENA_WEST - Vec2::from_ints(500, 0)).hold();

    s.unit(bear).attack(axe);
    s.wait_until(secs(2.5), "Spirit Bear procs Echo Sabre", |s| {
        s.unit_view(bear).item_cooldown("item_echo_sabre") > secs(0.0)
            || s.view(axe).has_effect(EffectId::ECHO_SABRE_SLOW)
    });
}

#[test]
fn player_controlled_prowler_shaman_procs_petrify_at_full_health() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(18)
                .item(ItemId::HELM_OF_THE_OVERLORD),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST).level(18),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, sven], secs(20.0));

    let (shaman, shaman_pos) = s.find_camp_neutral(axe, NeutralKind::ProwlerShaman);
    s.hero(axe)
        .use_item_on(ItemId::HELM_OF_THE_OVERLORD, shaman)
        .until_cast();
    s.advance(ms(200));

    s.hero(axe).at(shaman_pos + Vec2::from_ints(2000, 0)).hold();
    s.hero(sven).at(shaman_pos + Vec2::from_ints(90, 0)).hold();
    assert_eq!(s.unit_view(shaman).hp, s.unit_view(shaman).max_hp);

    s.unit(shaman).attack(sven);
    s.wait_for_status(sven, StatusFlags::ROOTED, secs(2.0));
}

#[test]
fn prowler_shaman_petrify_roots_debuff_immune_enemy() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(18)
                .item(ItemId::HELM_OF_THE_OVERLORD),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .level(18)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, sven], secs(20.0));

    let (shaman, shaman_pos) = s.find_camp_neutral(axe, NeutralKind::ProwlerShaman);
    s.hero(axe)
        .use_item_on(ItemId::HELM_OF_THE_OVERLORD, shaman)
        .until_cast();
    s.advance(ms(200));

    s.unit(shaman).set_pools(50, 100);
    s.hero(axe).at(shaman_pos + Vec2::from_ints(2000, 0)).hold();
    s.hero(sven).at(shaman_pos + Vec2::from_ints(90, 0)).hold();
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(sven, StatusFlags::MAGIC_IMMUNE, secs(0.5));

    s.unit(shaman).attack(sven);
    s.wait_for_status(sven, StatusFlags::ROOTED, secs(2.0));
}

// ---------------------------------------------------------------------------
// Client Order Legality vs Server Admission
// ---------------------------------------------------------------------------

#[test]
fn client_order_legality_does_not_certify_legal_when_server_rejects_ally_cast_in_riki_shard_smoke()
{
    let axe_spot = ARENA_WEST + Vec2::from_ints(180, 0);
    let (mut s, [abaddon, axe, riki]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::radiant(HeroId::AXE).at(axe_spot).level(18),
            SeatSpec::dire(HeroId::RIKI)
                .at(ARENA_WEST + Vec2::from_ints(360, 0))
                .level(18)
                .max_abilities()
                .shard(),
        ])
        .build();
    s.hold_and_disarm_all(&[abaddon, axe, riki], secs(15.0));

    s.hero(riki)
        .cast_on(AbilityId::SMOKE_SCREEN, axe_spot)
        .until_cast();
    s.wait_for_status(axe, StatusFlags::SILENCED, secs(0.5));

    let slot = s.view(abaddon).ability_slot(AbilityId::APHOTIC_SHIELD);
    let axe_id = s.entity_of(abaddon, axe).unwrap();
    let order = Order::Cast {
        slot,
        target: Target::Unit(axe_id),
    };
    let (client_verdict, server_res) = s.hero(abaddon).try_order_with_parity(order);
    assert_eq!(server_res.rejected(), &[RejectReason::WrongTargetKind]);
    assert_ne!(client_verdict, Verdict::Legal);
}

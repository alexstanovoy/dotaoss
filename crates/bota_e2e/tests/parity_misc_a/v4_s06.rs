//! Dota 7.42a gameplay, neutral, fog, and replay parity suite (migrated from `parity_v4_s06.rs`, 35 tests).

use std::collections::BTreeSet;

use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, WATER_BUBBLE_EFFECT, item_by_key, map_of};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Order, SlotId,
    StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset,
    master_key_for_neutral, ms, secs,
};

const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

#[test]
fn underlord_firestorm_burn_does_not_apply_to_roshan() {
    let pit = map_of(DOTA_ID).lairs[0].day;
    let (mut s, [ul, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD)
                .at(pit + Vec2::from_ints(-200, 0))
                .learn(AbilityId::FIRESTORM, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST),
        ])
        .build();
    let (rosh_id, rosh_pos) = s
        .view_of(ul)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .map(|u| (u.id, u.pos))
        .expect("Roshan in day pit");
    s.hero(ul)
        .cast_on(AbilityId::FIRESTORM, rosh_pos)
        .until_cast();
    s.advance(secs(1.5));
    let burned = s
        .view_of(ul)
        .unit(rosh_id)
        .expect("Roshan alive")
        .effects
        .iter()
        .any(|e| e.id == EffectId::FIRESTORM_BURN);
    assert!(!burned, "Firestorm max-HP% burn debuff must ignore Roshan");
}

#[test]
fn underlord_shard_firestorm_reduces_burn_duration_and_interval() {
    let (mut s, [ul, axe]) = TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::AXE, 200);
    s.hero(ul).skills(&[(AbilityId::FIRESTORM, 1)]).shard();
    s.hero(axe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(200));
    s.hero(ul)
        .cast_on(AbilityId::FIRESTORM, arena_east(200))
        .until_cast();
    s.wait_for_effect(axe, EffectId::FIRESTORM_BURN, secs(1.2));
    let total = s
        .view(axe)
        .effect(EffectId::FIRESTORM_BURN)
        .unwrap()
        .ticks_total
        .unwrap();
    assert_eq!(
        total, 45,
        "Shard Firestorm cuts burn duration 2.0s -> 1.5s (45t)"
    );
}

#[test]
fn underlord_death_keeps_fiends_gate_portals_and_ally_invading_force() {
    let (mut s, [ul, sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DARK_PORTAL, 1),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(80)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
        ])
        .build();
    s.hero(axe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(250));
    s.hero(ul)
        .cast_on(AbilityId::DARK_PORTAL, arena_east(2200))
        .until_cast();
    s.wait_until(secs(1.0), "Fiend's Gate portal spawns", |s| {
        s.view_of(ul)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::TwinGate && u.pos.within(ARENA_WEST, Fixed::from_int(350)))
    });
    let portal = s
        .view_of(ul)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos.within(ARENA_WEST, Fixed::from_int(350)))
        .unwrap()
        .id;
    s.hero(sven).order(Order::Move {
        target: Target::Unit(portal),
    });
    s.wait_for_effect(sven, EffectId::RAID_BOSS_BUFF, secs(4.0));
    s.hero(axe).destroy(ul);
    s.advance(ms(150));
    assert!(
        s.view_of(sven).unit(portal).is_some(),
        "Fiend's Gate survives Underlord death"
    );
    assert!(
        s.view(sven).has_effect(EffectId::RAID_BOSS_BUFF),
        "Invading Force persists after Underlord death"
    );
}

#[test]
fn bounty_hunter_track_debuff_is_hidden_from_enemies() {
    let (mut s, [bh, axe]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::AXE, 350);
    s.hero(bh).level(6).skills(&[(AbilityId::TRACK, 1)]);
    s.hero(axe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(350));
    s.hero(bh).cast_on(AbilityId::TRACK, axe).until_cast();
    let axe_id = s.entity_of(bh, axe).unwrap();
    s.wait_until(secs(1.0), "Radiant sees Track on Axe", |s| {
        s.view_of(bh).unit(axe_id).is_some_and(|u| {
            u.effects
                .iter()
                .any(|e| e.id == EffectId::BOUNTY_HUNTER_TRACK)
        })
    });
    assert!(!s.view(axe).has_effect(EffectId::BOUNTY_HUNTER_TRACK));
}

#[test]
fn bounty_hunter_track_pays_bonus_gold_when_tracked_enemy_is_denied() {
    let (mut s, [bh, qop, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BOUNTY_HUNTER)
                .at(OPEN_MID)
                .level(6)
                .learn(AbilityId::TRACK, 1),
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(OPEN_MID + Vec2::from_ints(0, 250))
                .learn(AbilityId::SHADOW_STRIKE, 1),
            SeatSpec::dire(HeroId::AXE).at(OPEN_MID + Vec2::from_ints(350, 0)),
            SeatSpec::dire(HeroId::SVEN).at(OPEN_MID + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(OPEN_MID + Vec2::from_ints(350, 0));
    s.hero(sven)
        .root_self(secs(15.0))
        .at(OPEN_MID + Vec2::from_ints(430, 0));
    s.hero(bh).cast_on(AbilityId::TRACK, axe).until_cast();
    s.hero(qop)
        .cast_on(AbilityId::SHADOW_STRIKE, axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::QOP_SHADOW_STRIKE, secs(1.2));

    s.hero(bh).at(OPEN_MID + Vec2::from_ints(-400, 0));
    s.hero(qop).at(OPEN_MID + Vec2::from_ints(-400, 250));
    s.hero(sven).item(ItemId::RAPIER);
    s.hero(axe).set_pools(15, 100);
    let gold0 = s.player(bh).gold.unwrap();
    let mark = s.checkpoint();
    s.hero(sven).attack(axe);
    s.wait_until(secs(2.0), "Sven denies Axe", |s| {
        s.events_for(sven)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Died { denied: true, .. }))
    });
    let expected = bota_core::heroes::bounty_hunter::data::BOUNTY_HUNTER_TRACK_V
        .bonus_gold_self
        .first()
        .int();
    assert!(s.player(bh).gold.unwrap() - gold0 >= expected);
}

#[test]
fn bounty_hunter_shuriken_toss_is_disjointable_by_blink() {
    let (mut s, [bh, axe]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::AXE, 360);
    s.hero(bh).skills(&[(AbilityId::SHURIKEN_TOSS, 1)]);
    s.hero(axe)
        .item("item_blink")
        .disarm_self(secs(10.0))
        .stop()
        .at(arena_east(360));
    let shuriken = Some(Inflictor::Ability(AbilityId::SHURIKEN_TOSS));
    s.hero(bh)
        .cast_on(AbilityId::SHURIKEN_TOSS, axe)
        .until_cast();
    s.wait_until(secs(1.0), "Shuriken projectile in flight", |s| {
        s.view_of(bh)
            .projectiles
            .iter()
            .any(|p| p.inflictor == shuriken)
    });
    let mark = s.checkpoint();
    s.hero(axe)
        .use_item_on("item_blink", arena_east(1060))
        .until_cast();
    s.advance(secs(1.5));
    assert_eq!(
        s.ability_damage_since(axe, mark, AbilityId::SHURIKEN_TOSS, axe),
        0
    );
}

#[test]
fn death_prophet_spirit_siphon_damage_pierces_debuff_immunity() {
    let measure = |bkb: bool| -> i32 {
        let (mut s, [dp, axe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::AXE, 250);
        s.hero(dp).skills(&[(AbilityId::SPIRIT_SIPHON, 1)]);
        s.hero(axe)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(250));
        if bkb {
            s.hero(axe)
                .item("item_black_king_bar")
                .use_item("item_black_king_bar")
                .until_cast();
            s.wait_for_status(axe, StatusFlags::DEBUFF_IMMUNE, secs(0.5));
        }
        let mark = s.checkpoint();
        s.hero(dp)
            .cast_on(AbilityId::SPIRIT_SIPHON, axe)
            .until_cast();
        s.advance(secs(1.05));
        s.ability_damage_since(dp, mark, AbilityId::SPIRIT_SIPHON, axe)
    };
    assert_eq!((measure(false), measure(true)), (20, 8));
}

#[test]
fn death_prophet_witchcraft_return_heal_scales_from_actual_damage_dealt() {
    let (mut s, [dp, axe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::AXE, 500);
    s.hero(dp).level(15).item(ItemId::RAPIER).set_pools(30, 100);
    s.hero(axe)
        .item("item_pavise")
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(500));

    s.hero(dp).attack(axe).until_hit();
    s.hero(dp).stop();
    s.hero(axe).use_item_on("item_pavise", axe).until_cast();
    let axe_hp0 = s.view(axe).hp;
    let mark = s.checkpoint();
    let mut prev_dp_hp = s.view(dp).hp;
    let mut max_tick_heal = 0i32;
    let mut barrier_hit = false;
    for _ in 0..90 {
        s.advance(ms(33));
        let hp = s.view(dp).hp;
        max_tick_heal = max_tick_heal.max(hp - prev_dp_hp);
        prev_dp_hp = hp;
        if s.view(axe).barriers.iter().any(|b| b.remaining < b.maximum) {
            barrier_hit = true;
        }
    }
    let witchcraft_healed: i32 = s
        .events_for(dp)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                inflictor: Some(Inflictor::Ability(AbilityId::WITCHCRAFT)),
                amount,
                ..
            } => Some(amount),
            _ => None,
        })
        .sum();
    assert!(barrier_hit);
    assert!(s.view(axe).hp >= axe_hp0);
    assert_eq!(witchcraft_healed, 0);
    assert!(max_tick_heal <= 3);
}

#[test]
fn drow_ranger_multishot_scales_from_base_attack_damage_not_bonus_damage() {
    let measure = |with_relic: bool| -> i32 {
        let (mut s, [drow, axe]) = TestServer::arena_duel_at(HeroId::DROW_RANGER, HeroId::AXE, 350);
        s.hero(drow).skills(&[(AbilityId::MULTISHOT, 1)]);
        if with_relic {
            s.hero(drow).item("item_relic");
        }
        s.hero(axe)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(350));
        let mark = s.checkpoint();
        s.hero(drow)
            .cast_on(AbilityId::MULTISHOT, arena_east(350))
            .until_cast();
        s.advance(secs(1.35));
        s.events_for(drow)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::MULTISHOT))
            .amounts()[0]
    };
    assert_eq!(measure(true), measure(false));
}

#[test]
fn drow_ranger_glacier_blocks_movement_in_front_not_behind() {
    let (mut s, [drow, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER).at(OPEN_MID),
            SeatSpec::dire(HeroId::AXE).at(OPEN_MID + Vec2::from_ints(500, 0)),
        ])
        .build();
    // Face Drow due East, cast Glacier.
    s.hero(drow).move_to(OPEN_MID + Vec2::from_ints(200, 0));
    s.advance(ms(200));
    s.hero(drow).stop().shard();
    let drow_pos = s.view(drow).pos;
    s.hero(drow).cast(AbilityId::GLACIER).until_cast();
    s.advance(ms(100));

    // In front (East) is blocked.
    s.hero(axe)
        .at(drow_pos + Vec2::from_ints(260, 0))
        .move_to(drow_pos);
    s.advance(secs(1.2));
    assert!(!s.view(axe).pos.within(drow_pos, Fixed::from_int(80)));

    // Behind (West) is open.
    s.hero(axe)
        .at(drow_pos - Vec2::from_ints(260, 0))
        .move_to(drow_pos);
    s.advance(secs(1.2));
    assert!(s.view(axe).pos.within(drow_pos, Fixed::from_int(80)));
}

#[test]
fn drow_ranger_glacier_high_ground_damage_bonus_requires_elevation_advantage() {
    let (mut s, [drow, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER).at(OPEN_MID),
            SeatSpec::dire(HeroId::AXE).at(OPEN_MID + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(drow).shard().stop();
    let base_dmg = s.view(drow).attack_damage;
    s.hero(drow).cast(AbilityId::GLACIER).until_cast();
    s.advance(ms(100));
    let drow_pos = s.view(drow).pos;
    assert_eq!(
        s.view(drow).attack_damage,
        base_dmg,
        "sheet damage unchanged"
    );

    // Equal elevation on Glacier vs lower flat mid-river ground 350u east.
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(drow_pos + Vec2::from_ints(60, 0));
    let m1 = s.checkpoint();
    s.hero(drow).attack(axe).until_hit();
    s.hero(drow).stop();
    let same_hit = s.events_for(drow).since(m1).damaged(axe).amounts()[0];

    s.hero(axe).at(drow_pos + Vec2::from_ints(350, 0));
    let m2 = s.checkpoint();
    s.hero(drow).attack(axe).until_hit();
    s.hero(drow).stop();
    let low_hit = s.events_for(drow).since(m2).damaged(axe).amounts()[0];
    assert!(
        low_hit >= same_hit + 6,
        "Glacier +25% high-ground bonus requires elevation advantage: same={same_hit}, low={low_hit}, base={base_dmg}"
    );
}

#[test]
fn earthshaker_enchant_totem_does_not_grant_true_strike() {
    let (mut s, [es, wr]) = TestServer::arena_duel_at(HeroId::EARTHSHAKER, HeroId::WINDRUNNER, 120);
    s.hero(es).skills(&[(AbilityId::ENCHANT_TOTEM, 1)]);
    s.hero(wr)
        .skills(&[(AbilityId::WINDRUN, 1)])
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(120));
    s.hero(es).cast(AbilityId::ENCHANT_TOTEM).until_cast();
    s.hero(wr).cast(AbilityId::WINDRUN).until_cast();
    s.wait_for_effect(wr, EffectId::WINDRUN, secs(1.0));
    let mark = s.checkpoint();
    let wr_id = s.entity_of(es, wr).unwrap();
    s.hero(es).attack(wr);
    s.wait_until(secs(2.0), "ES attack misses Windrun", |s| {
        s.events_for(es)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Missed { target, .. } if target == wr_id))
    });
    assert!(
        s.view(es).has_effect(EffectId::ENCHANT_TOTEM),
        "miss does not consume Enchant Totem"
    );
}

#[test]
fn earthshaker_slugger_does_not_trigger_on_plain_auto_attack_kills() {
    let (mut s, [es, axe]) = TestServer::arena_duel_at(HeroId::EARTHSHAKER, HeroId::AXE, 320);
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(320));
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.unit(creep).root_self(secs(15.0)).disarm_self(secs(15.0));
    s.hero(es).damage_on(creep, 500, DamageKind::Pure);
    let hp0 = s.view(axe).hp;
    let mark = s.checkpoint();
    s.hero(es).attack(creep);
    s.wait_until(secs(2.0), "creep dies to plain auto-attack", |s| {
        s.try_unit_view(creep).is_none()
    });
    s.advance(secs(1.0));
    assert_eq!(s.view(axe).hp, hp0);
    assert_eq!(s.events_for(axe).since(mark).damaged(axe).count(), 0);
}

#[test]
fn kunkka_scepter_ghostship_fires_two_forward_cannonballs() {
    let (mut s, [kk, axe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::GHOSTSHIP, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(150)),
        ])
        .build();
    s.hero(kk).scepter();
    s.hero(axe)
        .item("item_ward_observer")
        .use_item_on("item_ward_observer", arena_east(100))
        .until_cast();
    s.advance(ms(200));
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(1300));
    let mark = s.checkpoint();
    s.hero(kk)
        .cast_on(AbilityId::GHOSTSHIP, arena_east(600))
        .until_cast();
    s.advance(secs(6.0));
    let hits = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::GHOSTSHIP))
        .count();
    assert_eq!(hits, 4, "2 fleet ships x 2 forward cannonballs = 4 hits");
}

#[test]
fn kunkka_tidal_wave_disarms_without_stunning_spell_or_item_casts() {
    let (mut s, [kk, axe]) = TestServer::arena_duel_at(HeroId::KUNKKA, HeroId::AXE, 250);
    s.hero(kk).shard();
    s.hero(axe)
        .item("item_black_king_bar")
        .root_self(secs(10.0))
        .at(arena_east(250));
    s.hero(kk)
        .cast_on(AbilityId::TIDAL_WAVE, arena_east(250))
        .until_cast();
    s.wait_for_effect(axe, EffectId::TIDAL_WAVE_KNOCKBACK, secs(1.5));
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    assert!(s.view(axe).has_status(StatusFlags::DEBUFF_IMMUNE));
}

#[test]
fn snapfire_boomstick_amplifies_abilities_and_ignores_buildings() {
    let scatter = |dist: i32| -> i32 {
        let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, dist);
        s.hero(snap)
            .level(25)
            .skills(&[(AbilityId::SCATTERBLAST, 4)]);
        s.hero(axe)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(dist));
        let mark = s.checkpoint();
        s.hero(snap)
            .cast_on(AbilityId::SCATTERBLAST, arena_east(dist))
            .until_cast();
        s.advance(secs(1.0));
        s.ability_damage_since(snap, mark, AbilityId::SCATTERBLAST, axe)
    };
    let d480 = scatter(480);
    let d680 = scatter(680);
    let expected = (i64::from(d680) * 11_101 / 10_000) as i32;
    assert!(
        (d480 - expected).abs() <= 2,
        "d480={d480}, d680={d680}, expected={expected}"
    );

    let tower_hit = |dist: i32| -> i32 {
        let (mut s, [snap, _axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 2500);
        s.all_vision(true);
        s.hero(snap)
            .level(25)
            .item("item_dragon_lance")
            .item("item_dragon_lance");
        let (tid, tpos) = s
            .view_of(snap)
            .units
            .iter()
            .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
            .min_by_key(|u| (u.pos - ARENA_WEST).length_squared())
            .map(|u| (u.id, u.pos))
            .expect("Dire tower");
        s.hero(snap)
            .invulnerable(true)
            .at(tpos - Vec2::from_ints(dist, 0));
        let mark = s.checkpoint();
        s.hero(snap).order(Order::Attack {
            target: Target::Unit(tid),
        });
        s.wait_until(secs(2.0), "Snapfire hits tower", |s| {
            s.events_for(snap)
                .since(mark)
                .damaged_unit(tid)
                .by_attack()
                .count()
                >= 1
        });
        s.events_for(snap)
            .since(mark)
            .damaged_unit(tid)
            .by_attack()
            .amounts()[0]
    };
    assert_eq!(tower_hit(200), tower_hit(650));
}

#[test]
fn snapfire_scatterblast_initial_width_is_not_widened_by_chasm_stone() {
    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 100);
    s.hero(snap)
        .skills(&[(AbilityId::SCATTERBLAST, 1)])
        .item(ItemId::CHASM_STONE);
    s.hero(axe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_offset(0, 295));
    let mark = s.checkpoint();
    s.hero(snap)
        .cast_on(AbilityId::SCATTERBLAST, arena_east(600))
        .until_cast();
    s.advance(secs(1.0));
    assert_eq!(
        s.ability_damage_since(snap, mark, AbilityId::SCATTERBLAST, axe),
        0
    );
}

#[test]
fn snapfire_spit_out_kills_gobbled_creep() {
    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 500);
    s.hero(snap).scepter();
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(500));
    let creep = s.spawn_demo_melee_creep(snap, Team::Dire, arena_east(100));
    s.unit(creep).root_self(secs(15.0)).disarm_self(secs(15.0));
    s.hero(snap)
        .cast_on(AbilityId::GOBBLE_UP, creep)
        .until_cast();
    s.wait_until(secs(1.0), "Spit Creep slot appears", |s| {
        s.view(snap).try_ability(AbilityId::SPIT_CREEP).is_some()
    });
    s.hero(snap)
        .cast_on(AbilityId::SPIT_CREEP, arena_east(500))
        .until_cast();
    s.advance(secs(3.0));
    assert!(
        s.try_unit_view(creep).is_none(),
        "Spit Out kills gobbled creep on landing"
    );
}

#[test]
fn snapfire_mortimer_kisses_can_be_retargeted_while_channeling() {
    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 900);
    s.all_vision(true);
    s.hero(snap)
        .level(6)
        .skills(&[(AbilityId::MORTIMER_KISSES, 1)]);
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_offset(0, 900));
    let mark = s.checkpoint();
    s.hero(snap)
        .cast_on(AbilityId::MORTIMER_KISSES, arena_east(900))
        .until_cast();
    s.wait_until(secs(1.0), "channeling Mortimer Kisses", |s| {
        s.view(snap)
            .channel
            .is_some_and(|c| c.ability == AbilityId::MORTIMER_KISSES)
    });
    s.hero(snap).move_to(arena_offset(0, 900));
    s.advance(secs(6.0));
    assert!(s.ability_damage_since(axe, mark, AbilityId::MORTIMER_KISSES, axe) > 0);
}

#[test]
fn bounty_hunter_track_can_target_spirit_bear() {
    let (mut s, [bh, ld]) =
        TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::LONE_DRUID, 300);
    s.hero(bh).level(6).skills(&[(AbilityId::TRACK, 1)]);
    s.hero(ld)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(300));
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.5), "Spirit Bear visible", |s| {
        s.view_of(bh)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::CreepHero)
    });
    let bear = s
        .view_of(bh)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .unwrap()
        .id;
    s.hero(bh).cast_on(AbilityId::TRACK, bear).until_cast();
    s.advance(ms(500));
    let tracked = s
        .view_of(bh)
        .unit(bear)
        .unwrap()
        .effects
        .iter()
        .any(|e| e.id == EffectId::BOUNTY_HUNTER_TRACK);
    assert!(tracked);
}

#[test]
fn axe_culling_blade_kill_on_spirit_bear_resets_cooldown_and_grants_buff() {
    let (mut s, [axe, ld]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::LONE_DRUID, 200);
    s.hero(axe)
        .level(6)
        .skills(&[(AbilityId::CULLING_BLADE, 1)]);
    s.hero(ld)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(200));
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.5), "Spirit Bear spawned", |s| {
        s.try_controlled_unit(ld, |u| u.kind == UnitKind::CreepHero)
            .is_some()
    });
    let bear_ld = s.controlled_unit(ld, |u| u.kind == UnitKind::CreepHero);
    s.unit(bear_ld)
        .at(arena_east(120))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .set_pools(5, 100);
    let bear_axe = s
        .view_of(axe)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .unwrap()
        .id;
    s.hero(axe)
        .cast_on(AbilityId::CULLING_BLADE, bear_axe)
        .until_cast();
    s.wait_until(secs(1.0), "Spirit Bear culled", |s| {
        s.view_of(axe).unit(bear_axe).is_none()
    });
    assert_eq!(
        s.view(axe).ability(AbilityId::CULLING_BLADE).cooldown_left,
        0
    );
    assert!(s.view(axe).has_effect(EffectId::CULLING_BLADE_BOOST));
}

#[test]
fn underlord_atrophy_aura_grants_hero_damage_when_spirit_bear_dies() {
    let (mut s, [ul, ld]) =
        TestServer::arena_duel_at(HeroId::ABYSSAL_UNDERLORD, HeroId::LONE_DRUID, 250);
    s.hero(ul).level(10).skills(&[(AbilityId::ATROPHY_AURA, 1)]);
    s.hero(ld)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(250));
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.5), "Spirit Bear under Atrophy Aura", |s| {
        s.view_of(ul).units.iter().any(|u| {
            u.kind == UnitKind::CreepHero
                && u.effects
                    .iter()
                    .any(|e| e.id == EffectId::ATROPHY_AURA_DEBUFF)
        })
    });
    let bear = s
        .view_of(ul)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .unwrap()
        .id;
    let dmg0 = s.view(ul).attack_damage;
    s.hero(ul).destroy(bear);
    s.advance(ms(150));
    assert!(s.view(ul).has_effect(EffectId::ATROPHY_AURA_DAMAGE));
    assert_eq!(s.view(ul).attack_damage - dmg0, 30);
}

#[test]
fn enhancement_tough_knockback_resist_is_not_double_applied_on_gust() {
    let tough = item_by_key("item_enhancement_tough").expect("item_enhancement_tough");
    let measure = |with_tough: bool| -> f64 {
        let key = if with_tough {
            master_key_for_neutral(
                1,
                HeroId::AXE,
                0,
                3,
                "item_serrated_shiv",
                Some(tough),
                false,
            )
        } else {
            [7u8; 32]
        };
        let (mut s, [drow, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .neutral_items(with_tough)
            .seed(0)
            .master_key(key)
            .seats([
                SeatSpec::radiant(HeroId::DROW_RANGER)
                    .at(ARENA_WEST)
                    .learn(AbilityId::GUST, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(150)),
            ])
            .build();
        if with_tough {
            s.hero(axe)
                .craft_neutral_item(3, "item_serrated_shiv", Some(tough), false);
            assert_eq!(
                s.view(axe).neutral.unwrap().enchantment.unwrap().item,
                tough
            );
        }
        s.hero(drow).at(ARENA_WEST);
        s.hero(axe).stop().at(arena_east(150));
        let start = s.view(axe).pos;
        s.hero(drow).cast_on(AbilityId::GUST, start).until_cast();
        s.advance(secs(1.5));
        f64::from((s.view(axe).pos.x - start.x).raw) / f64::from(Fixed::ONE.raw)
    };
    let clean = measure(false);
    let with_tough = measure(true);
    let expected = clean * 0.60;
    assert!(
        clean >= 200.0 && (with_tough - expected).abs() <= 2.0,
        "clean={clean}, tough={with_tough}"
    );
}

#[test]
fn snapfire_talent_scatterblast_does_not_knock_back_debuff_immune_enemy() {
    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 150);
    s.hero(snap)
        .level(20)
        .skills(&[(AbilityId::SCATTERBLAST, 1)])
        .talent(TalentSlot(4));
    s.hero(axe)
        .item("item_black_king_bar")
        .stop()
        .at(arena_east(150))
        .use_item("item_black_king_bar")
        .until_cast();
    let start = s.view(axe).pos;
    s.hero(snap)
        .cast_on(AbilityId::SCATTERBLAST, start)
        .until_cast();
    s.advance(secs(1.2));
    assert_eq!(s.view(axe).pos, start);
}

#[test]
fn buckler_aura_does_not_buff_allied_lane_creeps() {
    let (mut s, [axe, _sven]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::SVEN, 1200);
    s.hero(axe).item("item_buckler");
    let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(120));
    s.unit(creep).root_self(secs(10.0)).disarm_self(secs(10.0));
    s.advance(ms(400));
    assert!(!s.unit_view(creep).has_effect(EffectId::BUCKLER_EFFECT));
}

#[test]
fn manta_style_shuffles_real_hero_position_across_seeds() {
    let mut stayed = 0usize;
    let mut moved = 0usize;
    let mut distinct = BTreeSet::new();
    for seed in 1u8..=24 {
        let (mut s, [axe, _sven]) = ScenarioBuilder::new()
            .arena_defaults()
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SVEN).at(arena_east(1200)),
            ])
            .build();
        s.hero(axe).item(ItemId::MANTA);
        let origin = s.view(axe).pos;
        s.hero(axe).use_item(ItemId::MANTA).until_cast();
        s.advance(ms(350));
        let pos = s.view(axe).pos;
        distinct.insert((pos.x.raw, pos.y.raw));
        if pos == origin {
            stayed += 1;
        } else {
            moved += 1;
        }
    }
    assert!(stayed > 0 && moved > 0 && distinct.len() >= 3);
}

#[test]
fn ogre_bruiser_ogre_smash_radius_is_widened_by_chasm_stone() {
    let (mut s, [doom, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER)
                .at(ARENA_WEST)
                .learn(AbilityId::DEVOUR, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(425)),
        ])
        .build();
    s.start_game();
    let (ogre, ogre_pos) = s.spawn_camp_neutral(doom, NeutralKind::OgreMauler);
    s.hero(doom)
        .at(ogre_pos + Vec2::from_ints(150, 0))
        .cast_on(AbilityId::DEVOUR, ogre)
        .until_cast();
    s.wait_until(secs(1.0), "Doom gets Ogre Smash", |s| {
        s.view(doom)
            .try_ability(NeutralAbility::OgreSmash.id())
            .is_some()
    });
    s.hero(doom).at(ARENA_WEST).item(ItemId::CHASM_STONE);
    s.hero(axe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(425));
    let mark = s.checkpoint();
    s.hero(doom)
        .cast_on(NeutralAbility::OgreSmash.id(), arena_east(200))
        .until_cast();
    s.advance(secs(2.5));
    assert!(s.ability_damage_since(axe, mark, NeutralAbility::OgreSmash.id(), axe) > 0);
}

#[test]
fn satyr_hellcaller_shockwave_accepts_unit_target_cast() {
    let (mut s, [doom, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER)
                .at(ARENA_WEST)
                .level(8)
                .learn(AbilityId::DEVOUR, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(350)),
        ])
        .build();
    s.start_game();
    let (satyr, satyr_pos) = s.spawn_camp_neutral(doom, NeutralKind::SatyrHellcaller);
    s.hero(doom)
        .at(satyr_pos + Vec2::from_ints(150, 0))
        .cast_on(AbilityId::DEVOUR, satyr)
        .until_cast();
    s.wait_until(secs(1.0), "Doom gets Shockwave", |s| {
        s.view(doom)
            .try_ability(NeutralAbility::Shockwave.id())
            .is_some()
    });
    s.hero(doom).at(ARENA_WEST);
    s.hero(axe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(350));
    let mark = s.checkpoint();
    s.hero(doom)
        .cast_on(NeutralAbility::Shockwave.id(), axe)
        .until_cast();
    s.advance(secs(1.5));
    assert!(s.ability_damage_since(doom, mark, NeutralAbility::Shockwave.id(), axe) > 0);
}

#[test]
fn froglet_mage_water_bubble_cannot_target_debuff_immune_ally() {
    let (mut s, [axe, _sven]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::SVEN, 2000);
    s.start_game();
    s.all_vision(true);
    let (frog, frog_pos) = s.spawn_camp_neutral(axe, NeutralKind::FrogletMage);
    s.hero(axe)
        .at(frog_pos + Vec2::from_ints(150, 0))
        .item("item_helm_of_the_dominator")
        .use_item_on("item_helm_of_the_dominator", frog)
        .until_cast();
    s.wait_until(secs(1.5), "Froglet Mage dominated", |s| {
        s.unit_view(frog).team == Team::Radiant
    });
    s.unit(frog).at(arena_east(150)).stop();
    s.hero(axe)
        .at(ARENA_WEST)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    let _ = s
        .unit(frog)
        .try_cast_on(NeutralAbility::WaterBubbleSmall.id(), axe);
    s.advance(ms(600));
    assert!(!s.view(axe).has_effect(WATER_BUBBLE_EFFECT));
}

#[test]
fn shuriken_toss_equal_distance_bounce_breaks_ties_by_seed_not_slot() {
    let mut sven_hits = 0usize;
    let mut viper_hits = 0usize;
    for seed in 1u8..=20 {
        let (mut s, [bh, axe, sven, viper]) = ScenarioBuilder::new()
            .arena_defaults()
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::BOUNTY_HUNTER)
                    .at(OPEN_MID)
                    .level(6)
                    .learn(AbilityId::SHURIKEN_TOSS, 1)
                    .learn(AbilityId::TRACK, 1),
                SeatSpec::dire(HeroId::AXE).at(OPEN_MID + Vec2::from_ints(200, 0)),
                SeatSpec::dire(HeroId::SVEN).at(OPEN_MID + Vec2::from_ints(200, 650)),
                SeatSpec::dire(HeroId::VIPER).at(OPEN_MID + Vec2::from_ints(200, -650)),
            ])
            .build();
        s.wtf(true);
        for (seat, pos) in [
            (axe, OPEN_MID + Vec2::from_ints(200, 0)),
            (sven, OPEN_MID + Vec2::from_ints(200, 650)),
            (viper, OPEN_MID + Vec2::from_ints(200, -650)),
        ] {
            s.hero(seat)
                .root_self(secs(15.0))
                .disarm_self(secs(15.0))
                .at(pos);
        }
        s.hero(bh).cast_on(AbilityId::TRACK, sven).until_cast();
        s.hero(bh).cast_on(AbilityId::TRACK, viper).until_cast();
        let sven_id = s.entity_of(bh, sven).unwrap();
        let viper_id = s.entity_of(bh, viper).unwrap();
        let mark = s.checkpoint();
        s.hero(bh)
            .cast_on(AbilityId::SHURIKEN_TOSS, axe)
            .until_cast();
        s.advance(secs(1.5));
        let first = s
            .events_for(bh)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::SHURIKEN_TOSS)),
                    ..
                } if target == sven_id || target == viper_id => Some(target),
                _ => None,
            });
        if first == Some(sven_id) {
            sven_hits += 1;
        } else {
            viper_hits += 1;
        }
    }
    assert!(
        sven_hits > 0 && viper_hits > 0,
        "sven={sven_hits}, viper={viper_hits}"
    );
}

#[test]
fn enemy_ability_bar_does_not_leak_hidden_shard_upgrade() {
    let (mut s, [axe, drow]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::DROW_RANGER, 300);
    s.hero(drow)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(300));
    let sees_glacier = |s: &bota_testkit::TestServer| {
        let did = s.entity_of(axe, drow).unwrap();
        s.view_of(axe)
            .unit(did)
            .unwrap()
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::GLACIER)
    };
    assert!(!sees_glacier(&s));
    s.hero(drow).shard();
    s.advance(ms(100));
    assert!(s.view_of(axe).player(SlotId(1)).unwrap().upgrades.is_none());
    assert!(
        !sees_glacier(&s),
        "enemy ability bar must not leak hidden Aghanim's Shard"
    );
}

#[test]
fn replay_planted_trees_preserve_live_sighting_order() {
    let (mut s, [axe, _sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(OPEN_MID),
            SeatSpec::dire(HeroId::SVEN).at(OPEN_MID + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(axe).item("item_branches").item("item_branches");
    s.hero(axe)
        .use_item_on("item_branches", OPEN_MID + Vec2::from_ints(150, 0))
        .until_cast();
    s.advance(ms(500));
    s.hero(axe)
        .use_item_on("item_branches", OPEN_MID + Vec2::from_ints(-150, 0))
        .until_cast();
    s.advance(ms(500));
    let live = s.view_of(axe).planted_trees.clone();
    assert_eq!(live.len(), 2);
    assert!(live[0].x > live[1].x);
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.planted_trees.clone());
}

#[test]
fn replay_disguised_illusion_matches_live_attack_action_phase() {
    let (mut s, [axe, drow]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(OPEN_MID),
            SeatSpec::dire(HeroId::DROW_RANGER).at(OPEN_MID + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(OPEN_MID);
    s.hero(drow)
        .item("item_mask_of_madness")
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.advance(ms(270));
    s.hero(drow).use_item("item_mask_of_madness").until_cast();

    let illus = s.illusions_on_team(drow, Team::Dire);
    assert!(!illus.is_empty());
    s.hero(drow).stop();
    for ill in &illus {
        s.unit(*ill).attack(axe);
    }
    let mark = s.checkpoint();
    let mut saw_phase = false;
    for _ in 0..40 {
        s.advance(ms(33));
        if s.view_of(axe)
            .units
            .iter()
            .any(|u| u.team == Team::Dire && u.kind == UnitKind::Hero && u.action_phase.is_some())
        {
            saw_phase = true;
        }
    }
    assert!(
        saw_phase,
        "Radiant observed disguised illusion attack action_phase"
    );
    s.assert_replay_parity_since(Team::Radiant, mark);
}

#[test]
fn replay_events_preserve_dead_caster_source_and_inflictor_on_lingering_dot() {
    let (mut s, [axe, veno]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::VENOMANCER)
                .at(arena_east(300))
                .learn(AbilityId::VENOMOUS_GALE, 1),
        ])
        .build();
    s.hero(axe).root_self(secs(15.0)).disarm_self(secs(15.0));
    s.hero(veno)
        .cast_on(AbilityId::VENOMOUS_GALE, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(axe, EffectId::VENOMANCER_VENOMOUS_GALE, secs(1.2));
    s.hero(axe).destroy(veno);
    s.advance(ms(100));
    let mark = s.checkpoint();
    s.wait_until(
        secs(3.5),
        "lingering Gale DoT ticks after Venomancer dies",
        |s| {
            s.events_for(axe).since(mark).all().any(|e| {
                matches!(
                    e.kind,
                    EventKind::Damaged {
                        source: Some(_),
                        inflictor: Some(Inflictor::Ability(AbilityId::VENOMOUS_GALE)),
                        ..
                    }
                )
            })
        },
    );
    let live_dot = s
        .events_for(axe)
        .since(mark)
        .all()
        .find(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    source: Some(_),
                    inflictor: Some(Inflictor::Ability(AbilityId::VENOMOUS_GALE)),
                    ..
                }
            )
        })
        .expect("live lingering Gale DoT")
        .clone();
    let replay_events = s.project_replay_events(Team::Radiant);
    assert!(
        replay_events.iter().any(|e| {
            e.time == live_dot.time
                && matches!(
                    e.kind,
                    EventKind::Damaged {
                        source: Some(_),
                        inflictor: Some(Inflictor::Ability(AbilityId::VENOMOUS_GALE)),
                        amount,
                        ..
                    } if matches!(live_dot.kind, EventKind::Damaged { amount: a, .. } if a == amount)
                )
        }),
        "TeamProjector must preserve dead caster source/inflictor on lingering DoT"
    );
}

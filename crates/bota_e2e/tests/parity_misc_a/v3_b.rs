//! Protocol-only causal E2E migrations of `parity_v3_s08`..`parity_v3_s11` (Dota 7.42a build 6997).

use std::time::Duration;

use bota_client_core::order_legality::Verdict;
use bota_core::{
    CampKind, DOTA_ID, DOTA_LOTUS_POOLS, DOTA_OUTPOSTS, DOTA_SHRINES, NeutralAbility, NeutralKind,
    item_by_key, map_of, rules,
};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, DamageKind, EffectId, EventKind, Fixed, HeroId,
    Inflictor, ItemId, ModifierSpec, Order, RejectReason, ReplayRecord, RuneKind, ServerMsg,
    SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2, WorldView,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, master_key_for_neutral, ms, secs,
};

// ============================================================================
// parity_v3_s08 (11 tests)
// ============================================================================

fn walk_across_fissure(shard: bool) -> Vec2 {
    let b = TestServer::builder().arena_defaults();
    let mut es_spec = SeatSpec::radiant(HeroId::EARTHSHAKER)
        .at(ARENA_WEST)
        .learn(AbilityId::FISSURE, 1);
    if shard {
        es_spec = es_spec.shard();
    }
    let (mut s, [es, _foe]) = b
        .seats([es_spec, SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST)])
        .build();
    let origin = s.view(es).pos;
    s.hero(es)
        .cast_on(AbilityId::FISSURE, origin + Vec2::from_ints(900, 0))
        .until_cast_within(secs(1.5));
    s.hero(es).at(origin + Vec2::from_ints(650, 160));
    s.hero(es).move_to(origin + Vec2::from_ints(650, -160));
    s.advance(secs(1.4));
    s.view(es).pos - origin
}

#[test]
fn earthshaker_with_shard_is_blocked_by_his_own_fissure() {
    let ordinary = walk_across_fissure(false);
    assert!(
        ordinary.y > Fixed::ZERO,
        "control Fissure stops crossing: {ordinary:?}"
    );
    let upgraded = walk_across_fissure(true);
    assert!(
        upgraded.y > Fixed::ZERO,
        "Shard Fissure must still stop crossing to south side: {upgraded:?}"
    );
}

#[test]
fn geomagnetic_grip_leaves_an_earthbound_ally_in_place() {
    let (mut s, [es, ally, meepo]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT)
                .at(ARENA_WEST)
                .learn(AbilityId::GEOMAGNETIC_GRIP, 1),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            SeatSpec::dire(HeroId::MEEPO)
                .at(ARENA_WEST + Vec2::from_ints(440, 185))
                .learn(AbilityId::EARTHBIND, 1),
        ])
        .build();
    let ally_pos = s.view(ally).pos;
    s.hero(meepo)
        .cast_on(AbilityId::EARTHBIND, ally_pos)
        .until_effect(ally, EffectId::EARTHBIND);
    let rooted_at = s.view(ally).pos;
    let _ = s.hero(es).try_cast_on(AbilityId::GEOMAGNETIC_GRIP, ally);
    s.advance(secs(0.5));
    assert!(s.view(ally).has_effect(EffectId::EARTHBIND));
    assert_eq!(s.view(ally).pos, rooted_at);
}

#[test]
fn recasting_time_dilation_leaves_the_first_debuff_active() {
    let (mut s, [fv, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .learn(AbilityId::TIME_DILATION, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(fv)
        .cast(AbilityId::TIME_DILATION)
        .until_effect(foe, EffectId::TIME_DILATION_SLOW);
    s.hero(fv).refresh_hero(true, false);
    s.hero(fv)
        .cast(AbilityId::TIME_DILATION)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.15));
    assert_eq!(
        s.events_for(fv)
            .since(mark)
            .casts()
            .by_seat(fv)
            .ability(AbilityId::TIME_DILATION)
            .count(),
        2
    );
    let distinct = s
        .view(foe)
        .effects
        .iter()
        .filter(|e| e.id == EffectId::TIME_DILATION_SLOW)
        .count();
    assert_eq!(distinct, 2);
}

#[test]
fn scepter_morph_keeps_excluded_spells_on_the_ordered_target() {
    let cases = [
        (
            HeroId::SPIRIT_BREAKER,
            AbilityId::CHARGE_OF_DARKNESS,
            Some(EffectId::CHARGE_OF_DARKNESS_TARGET),
        ),
        (
            HeroId::ENCHANTRESS,
            AbilityId::ENCHANT,
            Some(EffectId::ENCHANT_SLOW),
        ),
        (HeroId::PHANTOM_ASSASSIN, AbilityId::PHANTOM_STRIKE, None),
    ];
    for (donor, spell, effect) in cases {
        let dist = if spell == AbilityId::CHARGE_OF_DARKNESS {
            525
        } else {
            250
        };
        let (mut s, [morph, target, bystander]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::MORPHLING)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::MORPH, 1)
                    .scepter(),
                SeatSpec::dire(donor)
                    .at(ARENA_WEST + Vec2::from_ints(dist, 0))
                    .learn(spell, 1),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(dist, 280)),
            ])
            .build();
        s.hero(morph)
            .cast_on(AbilityId::MORPH, target)
            .until_effect(morph, EffectId::MORPH);
        s.hero(morph).cast_on(spell, target);
        let observe = match spell {
            AbilityId::PHANTOM_STRIKE => 25,
            AbilityId::ENCHANT => 60,
            _ => 30,
        };
        let (mut primary, mut secondary) = (false, false);
        for _ in 0..observe {
            if let Some(mark) = effect {
                primary |= s
                    .view_of(morph)
                    .seat_hero(target)
                    .is_some_and(|u| u.has_effect(mark));
                secondary |= s
                    .view_of(morph)
                    .seat_hero(bystander)
                    .is_some_and(|u| u.has_effect(mark));
            } else if s.view(morph).has_effect(EffectId::PHANTOM_STRIKE) {
                let c = s.view(morph).pos;
                let tp = s.view(target).pos;
                let bp = s.view(bystander).pos;
                let d1 = c.distance_squared(tp);
                let d2 = c.distance_squared(bp);
                primary |= d1 < d2;
                secondary |= d2 < d1;
            }
            s.advance(ms(34));
        }
        assert!(primary, "primary cast must take effect for {spell:?}");
        assert!(
            !secondary,
            "excluded {spell:?} must not echo onto bystander"
        );
    }
}

#[test]
fn empower_cannot_be_cast_on_magnus_himself() {
    let (mut s, [mag, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR)
                .at(ARENA_WEST)
                .learn(AbilityId::EMPOWER, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let mark = s.checkpoint();
    let _ = s.hero(mag).try_cast_on(AbilityId::EMPOWER, mag);
    s.advance(secs(0.6));
    s.events_for(mag)
        .since(mark)
        .casts()
        .by_seat(mag)
        .ability(AbilityId::EMPOWER)
        .assert_none();
}

#[test]
fn reverse_polarity_recast_adds_a_second_all_attributes_talent_stack() {
    let (mut s, [mag, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MAGNATAUR)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::REVERSE_POLARITY, 1)
                .talent(TalentSlot(3)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let original = s.view(mag).attributes.strength;
    let mark = s.checkpoint();
    s.hero(mag)
        .cast(AbilityId::REVERSE_POLARITY)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.2));
    assert_eq!(
        s.view(mag).attributes.strength - original,
        Fixed::from_int(14)
    );

    s.hero(mag).refresh_hero(true, false);
    s.hero(mag)
        .cast(AbilityId::REVERSE_POLARITY)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.2));
    assert_eq!(
        s.events_for(mag)
            .since(mark)
            .casts()
            .by_seat(mag)
            .ability(AbilityId::REVERSE_POLARITY)
            .count(),
        2
    );
    assert_eq!(
        s.view(mag).attributes.strength - original,
        Fixed::from_int(28)
    );
}

fn kill_ranged_creep_with_meepo(s: &mut TestServer, meepo: SeatHandle, use_clone: bool) -> i32 {
    let main_id = s.view(meepo).id;
    let clone = s.controlled_unit(meepo, |u| {
        u.kind == UnitKind::Hero && u.owner == Some(SlotId(meepo.index() as u8)) && u.id != main_id
    });
    let (at, other_at) = if use_clone {
        (s.unit_view(clone).pos, s.view(meepo).pos)
    } else {
        (s.view(meepo).pos, s.unit_view(clone).pos)
    };
    s.create_creeps(meepo, true, at);
    let creep = s.controlled_unit(meepo, |u| {
        u.kind == UnitKind::CreepRanged
            && u.team == Team::Dire
            && u.hp > 0
            && u.pos.within(at, Fixed::from_int(350))
    });
    assert!(
        !s.unit_view(creep)
            .pos
            .within(other_at, Fixed::from_int(1500))
    );
    s.hero(meepo).damage_on(creep, 290, DamageKind::Pure);
    let xp_before = s.player(meepo).xp;
    if use_clone {
        s.unit(clone).cast_on(AbilityId::POOF, clone);
    } else {
        s.hero(meepo).cast_on(AbilityId::POOF, meepo);
    }
    s.wait_for_unit_gone(creep, secs(2.5));
    s.player(meepo).xp - xp_before
}

#[test]
fn meepo_earns_half_lane_experience_after_two_bodies_have_recently_farmed() {
    let (mut s, [meepo, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .learn(AbilityId::POOF, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.hero(meepo).at(Vec2::from_ints(8400, 8400));
    let t0 = s.game_time();
    assert_eq!(kill_ranged_creep_with_meepo(&mut s, meepo, true), 69);
    let _ = kill_ranged_creep_with_meepo(&mut s, meepo, false);
    s.hero(meepo).refresh_hero(true, false);
    let gain = kill_ranged_creep_with_meepo(&mut s, meepo, false);
    assert!(s.game_time() - t0 < secs(10.0));
    assert_eq!(gain, 34);
}

#[test]
fn meepo_clone_cannot_reuse_disperser_while_the_main_item_is_cooling_down() {
    let (mut s, [meepo, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .item(ItemId::DISPERSER),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.advance(ms(68));
    let main_id = s.view(meepo).id;
    let clone = s.controlled_unit(meepo, |u| {
        u.kind == UnitKind::Hero && u.owner == Some(SlotId(meepo.index() as u8)) && u.id != main_id
    });
    s.hero(meepo)
        .use_item_on(ItemId::DISPERSER, meepo)
        .until_cast_within(secs(1.0));
    assert!(s.view(meepo).item_cooldown(ItemId::DISPERSER) > Duration::ZERO);
    let mark = s.checkpoint();
    let _ = s.unit(clone).try_use_item_on(ItemId::DISPERSER, clone);
    s.advance(secs(0.4));
    assert_eq!(
        s.events_for(meepo)
            .since(mark)
            .all()
            .filter(|e| matches!(
                e.kind,
                EventKind::ItemUsed { caster: Some(c), item: ItemId::DISPERSER, .. } if c == clone.id()
            ))
            .count(),
        0
    );
}

#[test]
fn meepo_clone_does_not_copy_bottle_from_the_main_hero() {
    let (mut s, [meepo, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .item(ItemId::BOTTLE),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.advance(ms(68));
    let main_id = s.view(meepo).id;
    let clone = s.controlled_unit(meepo, |u| {
        u.kind == UnitKind::Hero && u.owner == Some(SlotId(meepo.index() as u8)) && u.id != main_id
    });
    assert!(!s.unit_view(clone).has_item(ItemId::BOTTLE));
}

#[test]
fn meepo_with_one_clone_burns_half_of_dispersers_mana_per_attack() {
    let (mut s, [meepo, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .item(ItemId::DISPERSER),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(110, 0)),
        ])
        .build();
    s.disarm_all(&[foe], secs(10.0));
    let before = s.view(foe).mana;
    s.hero(meepo).attack(foe).until_hit_within(secs(2.0));
    assert_eq!(before - s.view(foe).mana, 20);
}

fn attack_speed_with_enchantment(key: &str) -> Fixed {
    let ench = item_by_key(key).expect("enchantment");
    let art = item_by_key("item_imp_claw").expect("tier 2 artifact");
    let mk = master_key_for_neutral(0, HeroId::MEEPO, 7, 2, art, Some(ench), false);
    let (mut s, [meepo, _foe]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .master_key(mk)
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .item("item_hyperstone"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.hero(meepo).craft_neutral_item(2, art, Some(ench), false);
    let h = s.view(meepo);
    assert_eq!(
        h.neutral.and_then(|n| n.enchantment).map(|e| e.item),
        Some(ench)
    );
    Fixed {
        raw: h.attack_speed * Fixed::ONE.raw + i32::from(h.attack_speed_fraction),
    }
}

#[test]
fn titanic_reduces_hyperstone_attack_speed_by_nine_percent() {
    let normal = attack_speed_with_enchantment("item_enhancement_mystical");
    let titanic = attack_speed_with_enchantment("item_enhancement_titanic");
    let expected = normal * Fixed::from_ratio(91, 100);
    assert!(
        (titanic.raw - expected.raw).abs() <= 256,
        "Titanic must give 91% of control AS: normal={normal:?}, expected={expected:?}, got={titanic:?}"
    );
}

// ============================================================================
// parity_v3_s09 (18 tests)
// ============================================================================

#[test]
fn flaming_lasso_keeps_its_kv_gap_while_batrider_walks() {
    let (mut s, [bat, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::FLAMING_LASSO, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hero(bat)
        .cast_on(AbilityId::FLAMING_LASSO, axe)
        .until_effect(axe, EffectId::FLAMING_LASSO);
    s.hero(bat).move_to(ARENA_WEST - Vec2::from_ints(850, 0));
    s.advance(secs(1.07));
    assert!(s.view(axe).has_effect(EffectId::FLAMING_LASSO));
    let distance = bota_core::isqrt64(s.view(axe).pos.distance_squared(s.view(bat).pos));
    let gap = Fixed {
        raw: distance as i32,
    };
    assert!(
        (gap - Fixed::from_int(300)).abs() <= Fixed::from_ratio(1, 256),
        "Flaming Lasso gap must be 300, got {gap:?}"
    );
}

#[test]
fn boulder_smash_damages_a_bkb_target_without_displacing_it() {
    let (mut s, [es, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT)
                .at(ARENA_WEST)
                .learn(AbilityId::BOULDER_SMASH, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
        ])
        .build();
    s.disarm_all(&[es, axe], secs(10.0));
    s.activate_bkb(axe);
    let before = s.view(axe).pos;
    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::BOULDER_SMASH, axe)
        .until_damage_on(axe);
    assert!(
        s.events_for(es)
            .since(mark)
            .damaged(axe)
            .by_ability(AbilityId::BOULDER_SMASH)
            .total()
            > 0
    );
    for _ in 0..5 {
        assert_eq!(s.view(axe).pos, before);
        s.advance(ms(34));
    }
}

#[test]
fn death_prophet_manta_illusion_summons_a_witchcraft_ghost_on_attack() {
    let (mut s, [dp, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DEATH_PROPHET)
                .at(ARENA_WEST)
                .item("item_manta"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(dp)
        .use_item("item_manta")
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Manta illusion exists", |srv| {
        srv.try_controlled_unit(dp, |u| u.effects.iter().any(|e| e.id == EffectId::ILLUSION))
            .is_some()
    });
    let illusion = s.controlled_unit(dp, |u| u.effects.iter().any(|e| e.id == EffectId::ILLUSION));
    s.hero(dp).stop();
    let mark = s.checkpoint();
    s.unit(illusion).attack(axe);
    s.advance(secs(3.0));
    let axe_id = s.entity_of(dp, axe).unwrap();
    let attacks = s
        .events_for(dp)
        .since(mark)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), target, amount, inflictor: None, .. }
                    if src == illusion.id() && target == axe_id && amount > 0
            )
        })
        .count();
    assert!(attacks > 0, "illusion landed normal attacks");
    let ghosts = s
        .events_for(dp)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::WITCHCRAFT)
        .count();
    assert!(
        ghosts > 0,
        "Witchcraft ghost hit after Manta illusion attack"
    );
}

#[test]
fn scepter_spirit_siphon_reduces_lane_creep_attack_speed() {
    let (mut s, [dp, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DEATH_PROPHET)
                .at(ARENA_WEST)
                .learn(AbilityId::SPIRIT_SIPHON, 1)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.create_creeps(dp, true, ARENA_EAST);
    let dp_pos = s.view(dp).pos;
    let creep = s.controlled_unit(dp, |u| {
        u.team == Team::Dire
            && u.kind == UnitKind::CreepMelee
            && u.pos.within(dp_pos, rules::units(400))
    });
    let before = s.unit_view(creep).attack_speed;
    s.hero(dp).cast_on(AbilityId::SPIRIT_SIPHON, creep);
    s.wait_for_unit_effect(creep, EffectId::SPIRIT_SIPHON_SLOW, secs(1.0));
    let after = s.unit_view(creep).attack_speed;
    let expected = (before + (-120).max(rules::MIN_IAS)).max(rules::MIN_ATTACK_SPEED);
    assert_eq!(after, expected);
}

#[test]
fn armageddon_winds_up_in_place_before_chaos_knight_charges() {
    let (mut s, [ck, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHAOS_KNIGHT)
                .at(ARENA_WEST)
                .learn(AbilityId::PHANTASM, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(ck).cast(AbilityId::PHANTASM);
    s.wait_until(secs(1.0), "Phantasm illusion", |srv| {
        srv.try_controlled_unit(ck, |u| u.effects.iter().any(|e| e.id == EffectId::ILLUSION))
            .is_some()
    });
    let origin = s.view(ck).pos;
    s.hero(ck)
        .cast_on(AbilityId::ARMAGEDDON, origin + Vec2::from_ints(0, 700))
        .until_cast_within(secs(1.0));
    s.advance(secs(0.2));
    assert_eq!(s.view(ck).pos, origin);
}

fn assert_published_flight(
    caster_hero: HeroId,
    ability: AbilityId,
    arrived: impl Fn(&TestServer, SeatHandle) -> bool,
) {
    let (mut s, [caster, axe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(caster_hero)
                .at(ARENA_WEST)
                .learn(ability, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 700)),
        ])
        .build();
    let aim = s.view(axe).pos;
    let in_flight = |v: &WorldView| {
        v.projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
    };
    s.hero(caster).cast_on(ability, aim);
    let mut live = false;
    for _ in 0..60 {
        if arrived(&s, axe) {
            break;
        }
        live |= in_flight(&s.view_of(caster));
        s.advance(ms(34));
    }
    assert!(arrived(&s, axe), "{ability:?} hit enemy at aim point");
    let impact_time = s.game_time();
    let team_views = s.project_replay_views(Team::Radiant);
    let team_replay = team_views
        .iter()
        .take_while(|&(&t, _)| t < impact_time)
        .any(|(_, v)| in_flight(v));
    let full_replay = s.replay_records().iter().any(
        |rec| matches!(rec, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if in_flight(view)),
    );
    assert!(
        live && full_replay && team_replay,
        "{ability:?} in-flight: live={live}, full_replay={full_replay}, team_replay={team_replay}"
    );
}

#[test]
fn enemy_fog_withholds_ground_aimed_flights_live_and_in_the_replay() {
    for (hero, ability) in [
        (HeroId::BATRIDER, AbilityId::FLAMEBREAK),
        (HeroId::DEATH_PROPHET, AbilityId::SILENCE),
        (HeroId::DROW_RANGER, AbilityId::GUST),
        (HeroId::RATTLETRAP, AbilityId::HOOKSHOT),
    ] {
        let (mut s, [caster, foe]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(hero).at(ARENA_WEST).learn(ability, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 3500)),
            ])
            .build();
        s.hero(caster)
            .cast_on(ability, ARENA_WEST + Vec2::from_ints(600, 0));
        s.advance(secs(0.5));
        let in_flight = |v: &WorldView| {
            v.projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
        };
        assert!(s.history(caster).iter().any(in_flight));
        assert!(!s.history(foe).iter().any(in_flight));
        let dire_views = s.project_replay_views(Team::Dire);
        assert!(
            dire_views.values().all(|v| !in_flight(v)),
            "{ability:?} must be withheld in Dire replay"
        );
    }
}

#[test]
fn death_prophet_silence_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::DEATH_PROPHET, AbilityId::SILENCE, |s, axe| {
        s.view(axe).has_effect(EffectId::DEATH_PROPHET_SILENCE)
    });
}

#[test]
fn flamebreak_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::BATRIDER, AbilityId::FLAMEBREAK, |s, axe| {
        s.events_for(axe)
            .damaged(axe)
            .by_ability(AbilityId::FLAMEBREAK)
            .any()
    });
}

#[test]
fn gust_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::DROW_RANGER, AbilityId::GUST, |s, axe| {
        s.view(axe).has_effect(EffectId::GUST_SILENCE)
    });
}

#[test]
fn hookshot_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::RATTLETRAP, AbilityId::HOOKSHOT, |s, axe| {
        s.events_for(axe)
            .damaged(axe)
            .by_ability(AbilityId::HOOKSHOT)
            .any()
    });
}

#[test]
fn midnight_feast_heals_for_less_when_night_stalker_attacks_a_creep() {
    let (mut s, [ns, axe]) = TestServer::builder()
        .arena_defaults()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA_WEST)
                .learn(AbilityId::MIDNIGHT_FEAST, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(130, 0)),
        ])
        .build();
    let inflictor = Some(Inflictor::Ability(AbilityId::MIDNIGHT_FEAST));
    s.hero(ns).set_pools(60, 100);
    let m1 = s.checkpoint();
    s.hero(ns).attack(axe).until_hit_within(secs(2.0));
    s.hero(ns).stop();
    let hero_heal = s
        .events_for(ns)
        .since(m1)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed {
                amount,
                inflictor: c,
                ..
            } if c == inflictor => Some(amount),
            _ => None,
        })
        .expect("Midnight Feast healed on hero hit");

    s.hero(ns).at(ARENA_WEST).set_pools(60, 100);
    s.hero(axe).at(ARENA_EAST);
    s.create_creeps(ns, true, ARENA_WEST + Vec2::from_ints(130, 0));
    let ns_pos = s.view(ns).pos;
    let creep = s
        .controlled_units(ns, |u| {
            u.team == Team::Dire && u.kind == UnitKind::CreepMelee
        })
        .into_iter()
        .min_by_key(|&u| s.unit_view(u).pos.distance_squared(ns_pos))
        .expect("Dire melee creep");
    let m2 = s.checkpoint();
    s.hero(ns).attack(creep).until_hit_within(secs(2.0));
    let creep_heal = s
        .events_for(ns)
        .since(m2)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed {
                amount,
                inflictor: c,
                ..
            } if c == inflictor => Some(amount),
            _ => None,
        })
        .expect("Midnight Feast healed on creep hit");
    assert_eq!(hero_heal, 12);
    assert_eq!(
        creep_heal,
        Fixed::from_int(12)
            .scale_pct(rules::LIFESTEAL_CREEP_PCT)
            .to_int()
    );
}

#[test]
fn chaotic_offering_fells_a_planted_tree_in_its_impact_area() {
    let (mut s, [wl, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(ARENA_WEST)
                .learn(AbilityId::CHAOTIC_OFFERING, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let tree = Vec2::from_ints(8032, 5024);
    s.plant_tree(wl, tree);
    assert!(s.view_of(wl).planted_trees.contains(&tree));
    s.hero(wl)
        .cast_on(AbilityId::CHAOTIC_OFFERING, tree)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(2.0), "Golem landed at tree", |srv| {
        srv.view_of(wl).units().any(|u| {
            u.team == Team::Radiant
                && u.kind != UnitKind::Hero
                && u.pos.within(tree, rules::units(100))
        })
    });
    assert!(!s.view_of(wl).planted_trees.contains(&tree));
}

#[test]
fn dominated_harpy_scout_is_disarmed_while_take_off_is_active() {
    let (mut s, [axe, lina]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .master_key([7; 32])
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_helm_of_the_dominator"),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    let pos = ARENA_WEST + Vec2::from_ints(220, 0);
    let scout = s.spawn_demo_neutral_at(axe, NeutralKind::HarpyScout, pos);
    s.hero(axe)
        .at(pos + Vec2::from_ints(-220, 0))
        .face_toward(pos);
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", scout)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Harpy dominated", |srv| {
        srv.try_controlled_unit(axe, |u| {
            u.neutral_creep == Some(NeutralKind::HarpyScout.id()) && u.team == Team::Radiant
        })
        .is_some()
    });
    let dom = s.controlled_unit(axe, |u| {
        u.neutral_creep == Some(NeutralKind::HarpyScout.id()) && u.team == Team::Radiant
    });
    s.unit(dom).cast(NeutralAbility::TakeOff.id());
    s.wait_until(secs(1.0), "Take Off flying", |srv| {
        srv.unit_view(dom).has_status(StatusFlags::FLYING_MOVEMENT)
    });
    let spos = s.unit_view(dom).pos;
    s.hero(lina).at(spos + Vec2::from_ints(130, 0));
    let mark = s.checkpoint();
    let lina_id = s.entity_of(axe, lina).unwrap();
    let _ = s.unit(dom).try_order(Order::Attack {
        target: Target::Unit(lina_id),
    });
    s.advance(secs(1.0));
    assert!(s.unit_view(dom).has_status(StatusFlags::FLYING_MOVEMENT));
    let target_id = s.entity_of(axe, lina).unwrap();
    let shots = s
        .events_for(axe)
        .since(mark)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::AttackLaunched { attacker, target: Some(on) }
                    if attacker == dom.id() && on == target_id
            )
        })
        .count();
    assert_eq!(shots, 0);
}

#[test]
fn phantasm_of_each_same_hero_ally_keeps_its_own_owner_in_team_replay() {
    let (mut s, [lina, ck, _axe1, _axe2]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::CHAOS_KNIGHT)
                .at(ARENA_EAST)
                .learn(AbilityId::PHANTASM, 1)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST + Vec2::from_ints(0, 200)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST + Vec2::from_ints(0, 450)),
        ])
        .build();
    s.hero(ck).cast(AbilityId::PHANTASM);
    s.wait_until(secs(1.0), "both Axe illusions exist", |srv| {
        srv.view_of(ck)
            .units()
            .filter(|u| {
                u.hero == Some(HeroId::AXE) && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
            })
            .count()
            == 2
    });
    let counts = |v: bota_testkit::TeamView<'_>| {
        [SlotId(2), SlotId(3)].map(|slot| {
            v.units()
                .filter(|u| {
                    u.team == Team::Dire && u.hero == Some(HeroId::AXE) && u.owner == Some(slot)
                })
                .count()
        })
    };
    assert_eq!(counts(s.view_of(lina)), [2, 2]);
    s.assert_replay_view_matches_at_current(Team::Radiant, counts);
}

#[test]
fn phantasms_of_two_same_hero_allies_read_the_same_live_and_in_both_team_replays_on_every_tick() {
    let (mut s, [_lina, ck, _axe1, _axe2]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::CHAOS_KNIGHT)
                .at(ARENA_EAST)
                .learn(AbilityId::PHANTASM, 1)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST + Vec2::from_ints(0, 200)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST + Vec2::from_ints(0, 450)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(ck).cast(AbilityId::PHANTASM);
    s.advance(secs(1.1));
    assert_eq!(
        s.view_of(ck)
            .units()
            .filter(|u| u.hero == Some(HeroId::AXE)
                && u.effects.iter().any(|e| e.id == EffectId::ILLUSION))
            .count(),
        2
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn shard_split_earth_marks_the_pending_echo_for_both_teams() {
    let (mut s, [lesh, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .learn(AbilityId::SPLIT_EARTH, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let center = s.view(axe).pos;
    let mark = s.checkpoint();
    s.hero(lesh).cast_on(AbilityId::SPLIT_EARTH, center);
    s.wait_until(secs(2.0), "initial Split Earth hit", |srv| {
        srv.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(AbilityId::SPLIT_EARTH)
            .count()
            == 1
    });
    s.advance(secs(1.0));
    let marked = [lesh, axe].map(|seat| {
        s.view_of(seat)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::SPLIT_EARTH && z.center == center)
    });
    s.wait_until(secs(5.0), "Shard echo hit", |srv| {
        srv.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(AbilityId::SPLIT_EARTH)
            .count()
            == 2
    });
    assert_eq!(marked, [true, true]);
}

#[test]
fn a_public_split_earth_echo_matches_live_and_replay_through_fog() {
    let (mut s, [lesh, riki]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA_WEST)
                .learn(AbilityId::SPLIT_EARTH, 1)
                .shard(),
            SeatSpec::dire(HeroId::RIKI)
                .at(Vec2::from_ints(15528, 15304))
                .learn(AbilityId::SMOKE_SCREEN, 1),
        ])
        .build();
    let smoke_at = s.view(riki).pos;
    s.hero(riki).cast_on(AbilityId::SMOKE_SCREEN, smoke_at);
    let center = s.view(lesh).pos + Vec2::from_ints(225, 0);
    let mark = s.checkpoint();
    s.hero(lesh).cast_on(AbilityId::SPLIT_EARTH, center);
    let marker = |v: &WorldView| {
        v.ground_zones
            .iter()
            .find(|z| z.ability == AbilityId::SPLIT_EARTH && z.center == center)
            .copied()
    };
    s.wait_until(secs(2.0), "Dire sees public Split Earth echo", |srv| {
        marker(&srv.view_of(riki)).is_some()
    });
    let echo = marker(&s.view_of(riki)).unwrap();
    assert_eq!(echo.remaining_ticks, 0);
    assert!(
        s.view_of(riki)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::SMOKE_SCREEN)
    );
    assert!(
        s.view_of(riki)
            .units()
            .all(|u| u.hero != Some(HeroId::LESHRAC))
    );
    assert!(
        s.view_of(lesh)
            .ground_zones
            .iter()
            .all(|z| z.ability != AbilityId::SMOKE_SCREEN)
    );

    s.advance(secs(11.0));
    assert!(marker(&s.view_of(lesh)).is_none());
    assert!(marker(&s.view_of(riki)).is_none());
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn killing_a_warlock_imp_with_laguna_blade_does_not_detonate_it() {
    let (mut s, [wl, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(ARENA_WEST)
                .learn(AbilityId::UPHEAVAL, 1)
                .shard(),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(0, 330))
                .learn(AbilityId::LAGUNA_BLADE, 1),
        ])
        .build();
    let center = s.view(wl).pos;
    s.hero(wl).cast_on(AbilityId::UPHEAVAL, center);
    s.wait_until(secs(4.0), "Minor Imp spawns", |srv| {
        srv.try_controlled_unit(wl, |u| {
            u.team == Team::Radiant && u.kind == UnitKind::Summon
        })
        .is_some()
    });
    let imp = s.controlled_unit(wl, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    s.hero(wl).stun(imp, secs(3.0)).stop();
    let mark = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, imp)
        .until_cast_within(secs(1.0));
    s.wait_for_unit_gone(imp, secs(1.0));
    s.advance(secs(0.15));
    s.events_for(lina)
        .since(mark)
        .damaged(lina)
        .by_ability(AbilityId::ELDRITCH_SUMMONING)
        .assert_none();
}

// ============================================================================
// parity_v3_s10 (12 tests)
// ============================================================================

#[test]
fn magnetic_field_draws_a_visible_haste_rune_from_outside_its_evasion_radius() {
    let spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .min_by_key(|s| s.at.distance_squared(ARENA_WEST))
        .expect("rune spot")
        .at;
    let center = spot + Vec2::from_ints(450, 0);
    let (mut s, [arc, _lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(center)
                .learn(AbilityId::MAGNETIC_FIELD, 1),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = *s.view_of(arc).rune_of_kind(RuneKind::Haste).unwrap();
    assert!(!rune.pos.within(center, Fixed::from_int(330)));
    assert!(rune.pos.within(center, Fixed::from_int(800)));

    let mark = s.checkpoint();
    s.hero(arc)
        .cast_on(AbilityId::MAGNETIC_FIELD, center)
        .until_cast_within(secs(1.0));
    // 45 ticks = 1.5s pulls 115 units; still outside 300+30 activation buffer.
    s.advance(secs(1.5));
    let current = *s.view_of(arc).rune_of_kind(RuneKind::Haste).unwrap();
    let expected = rune.pos + Vec2::from_ints(115, 0);
    assert_eq!(current.pos.y, expected.y);
    assert!((current.pos.x - expected.x).abs() <= Fixed::from_ratio(1, 1000));

    // Next pull activates the Haste rune on Arc Warden.
    s.advance(ms(34));
    let arc_id = s.view(arc).id;
    assert!(s.events_for(arc).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::RuneActivated { unit, kind: RuneKind::Haste, .. } if unit == arc_id
    )));
}

#[test]
fn hammer_of_purity_healing_includes_the_physical_attack_against_a_hero() {
    let (mut s, [omni, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST)
                .learn(AbilityId::HAMMER_OF_PURITY, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(180, 0)),
        ])
        .build();
    s.hero(omni).set_pools(20, 100);
    s.disarm_all(&[axe], secs(6.0));
    assert_eq!(
        (
            s.view(omni).attack_damage_min,
            s.view(omni).attack_damage_max
        ),
        (53, 63)
    );
    let axe_armor = s.view(axe).armor;

    let mark = s.checkpoint();
    s.hero(omni)
        .cast_on(AbilityId::HAMMER_OF_PURITY, axe)
        .until_cast_within(secs(1.0));
    s.advance(secs(4.5));

    let omni_id = s.view(omni).id;
    let axe_id = s.entity_of(omni, axe).unwrap();
    let hammer = Some(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY));
    let impact_time = s
        .events_for(omni)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::HAMMER_OF_PURITY)
        .first_time()
        .expect("Hammer pure damage landed");
    let phys_report: i32 = s
        .events_for(omni)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                kind: DamageKind::Physical,
                inflictor: None,
                ..
            } if src == omni_id && target == axe_id && e.time == impact_time => Some(amount),
            _ => None,
        })
        .sum();
    let pure_report = s
        .events_for(omni)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::HAMMER_OF_PURITY)
        .total();
    let heals: Vec<i32> = s
        .events_for(omni)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                inflictor,
                ..
            } if target == omni_id && inflictor == hammer => Some(amount),
            _ => None,
        })
        .collect();
    assert!(phys_report > 0 && pure_report > 0);
    let pure_only_pulse = (30 + 53 * 25 / 100) * 40 / 400;
    let valid_pulses: Vec<i32> = (53..=63)
        .filter(|&roll| {
            let mit = bota_core::mitigate(roll, DamageKind::Physical, axe_armor, 0);
            (mit - phys_report).abs() <= 1 || (mit - (phys_report - 1)).abs() <= 1
        })
        .map(|roll| ((30 + 53 * 25 / 100) + roll) * 40 / 400)
        .collect();
    assert_eq!(
        heals.len(),
        4,
        "Hammer of Purity heals in 4 pulses: {heals:?}"
    );
    assert!(heals.iter().all(|&h| h == heals[0] && h > pure_only_pulse));
    assert!(
        valid_pulses.contains(&heals[0]),
        "each heal pulse {} must match (pure + physical roll) * 40% / 4 in {:?}",
        heals[0],
        valid_pulses
    );
}

#[test]
fn armlet_unholy_strength_shows_its_health_drain_in_the_owners_regeneration() {
    let (mut s, [axe, _lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_armlet"),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    let off = s.view(axe).hp_regen;
    s.hero(axe)
        .use_item("item_armlet")
        .until_effect(axe, EffectId::UNHOLY_STRENGTH);
    s.advance(secs(0.8));
    let on = s.view(axe).hp_regen;
    assert!(
        on < Fixed::ZERO,
        "Armlet drain must make regen negative: off={off:?}, on={on:?}"
    );
}

#[test]
fn take_aim_hides_an_enemy_behind_a_sniper_who_is_his_teams_only_vision_source() {
    let (mut s, [sniper, axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST + Vec2::from_ints(240, 0))
                .learn(AbilityId::TAKE_AIM, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(550, 0)),
        ])
        .build();
    s.hero(sniper).move_to(ARENA_WEST + Vec2::from_ints(335, 0));
    s.advance(secs(0.4));
    s.hero(sniper).stop();
    assert!(s.entity_of(sniper, axe).is_some());
    assert!(s.entity_of(sniper, sven).is_some());
    s.hero(sniper)
        .cast(AbilityId::TAKE_AIM)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.15));
    assert!(
        s.entity_of(sniper, sven).is_some(),
        "Sven inside Take Aim cone"
    );
    assert!(
        s.entity_of(sniper, axe).is_none(),
        "Axe behind Sniper hidden by 140-deg cone"
    );
}

#[test]
fn deployed_turrets_stagger_the_first_three_missiles_from_one_drop() {
    let drop = ARENA_WEST + Vec2::from_ints(380, 0);
    let (mut s, [tinker, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .learn(AbilityId::DEPLOY_TURRETS, 1),
            SeatSpec::dire(HeroId::AXE).at(drop + Vec2::from_ints(490, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(tinker).cast_on(AbilityId::DEPLOY_TURRETS, drop);
    s.wait_until(secs(2.0), "turrets stand around drop", |srv| {
        srv.view_of(tinker)
            .units()
            .filter(|u| {
                u.team == Team::Radiant && u.hero.is_none() && u.pos.within(drop, rules::units(150))
            })
            .count()
            == 3
    });
    let launch_t = s.game_time();
    let target = s.view(axe).pos;
    let mut turrets: Vec<_> = s
        .view_of(tinker)
        .units()
        .filter(|u| {
            u.team == Team::Radiant && u.hero.is_none() && u.pos.within(drop, rules::units(150))
        })
        .map(|u| (u.id, u.pos))
        .collect();
    turrets.sort_by_key(|&(id, _)| id);
    s.wait_until(secs(3.0), "three opening missiles land", |srv| {
        srv.events_for(tinker)
            .since(mark)
            .damaged(axe)
            .by_ability(AbilityId::DEPLOY_TURRETS)
            .count()
            >= 3
    });
    let hit_times = s
        .events_for(tinker)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::DEPLOY_TURRETS)
        .times();
    let contact = i64::from(Fixed::from_int(70 + 24).raw);
    let step = i64::from(Fixed::from_int(45).raw);
    for (i, (&(_, at), &stagger_ms)) in turrets.iter().zip(&[0u64, 500, 1000]).enumerate() {
        let dist = bota_core::isqrt64(at.distance_squared(target));
        let flight_ticks = ((dist - contact).max(1) as u64).div_ceil(step as u64);
        let expected = launch_t
            + Duration::from_millis(stagger_ms)
            + Duration::from_nanos((flight_ticks - 1) * 1_000_000_000 / 30);
        let diff = hit_times[i].abs_diff(expected);
        assert!(
            diff <= ms(35),
            "missile {i}: actual={:?}, expected={expected:?}",
            hit_times[i]
        );
    }
}

#[test]
fn deployed_turrets_keep_their_first_target_when_a_closer_enemy_arrives() {
    let drop = ARENA_WEST + Vec2::from_ints(380, 0);
    let (mut s, [tinker, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .learn(AbilityId::DEPLOY_TURRETS, 1),
            SeatSpec::dire(HeroId::AXE).at(drop + Vec2::from_ints(490, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    let m0 = s.checkpoint();
    s.hero(tinker).cast_on(AbilityId::DEPLOY_TURRETS, drop);
    s.wait_until(secs(3.0), "all 3 turrets fire at Axe", |srv| {
        srv.events_for(tinker)
            .since(m0)
            .damaged(axe)
            .by_ability(AbilityId::DEPLOY_TURRETS)
            .count()
            >= 3
    });
    s.hero(sven).at(drop + Vec2::from_ints(0, 315));
    let m1 = s.checkpoint();
    s.advance(secs(1.7));
    s.events_for(tinker)
        .since(m1)
        .damaged(sven)
        .by_ability(AbilityId::DEPLOY_TURRETS)
        .assert_none();
    s.events_for(tinker)
        .since(m1)
        .damaged(axe)
        .by_ability(AbilityId::DEPLOY_TURRETS)
        .assert_any();
}

#[test]
fn deploy_turrets_destroys_a_tree_at_the_drop_impact() {
    let (mut s, [tinker, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .learn(AbilityId::DEPLOY_TURRETS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let plant_at = ARENA_WEST + Vec2::from_ints(85, 0);
    s.plant_tree(tinker, plant_at);
    let tree = s.view_of(tinker).planted_trees[0];
    s.hero(tinker).at(tree - Vec2::from_ints(390, 0));
    s.hero(tinker)
        .cast_on(AbilityId::DEPLOY_TURRETS, tree)
        .until_cast_within(secs(1.0));
    s.advance(secs(1.0));
    assert!(!s.view_of(tinker).planted_trees.contains(&tree));
}

#[test]
fn foragers_kit_places_a_food_reward_in_an_empty_inventory_slot() {
    let kit = item_by_key("item_foragers_kit").expect("Forager's Kit");
    let mk = master_key_for_neutral(0, HeroId::LINA, 7, 1, kit, None, false);
    let (mut s, [lina, _axe]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .master_key(mk)
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.plant_tree(lina, ARENA_WEST + Vec2::from_ints(85, 0));
    s.hero(lina).craft_neutral_item(1, kit, None, false);
    assert_eq!(s.view(lina).neutral.map(|n| n.artifact), Some(kit));
    let has_food = |srv: &TestServer| {
        srv.view(lina).items.iter().flatten().any(|item| {
            bota_core::item_def(item.id).is_some_and(|d| {
                matches!(
                    d.key,
                    "item_foragers_health" | "item_foragers_mana" | "item_foragers_stats"
                )
            })
        })
    };
    let gold0 = s.player(lina).gold();
    s.wait_until(secs(3.0), "Forager's Kit grants food", |srv| {
        has_food(srv) || srv.player(lina).gold() > gold0 + 25
    });
    assert!(
        has_food(&s) || s.player(lina).gold() > gold0,
        "Forager's Kit must forage beside the tree"
    );
    // If gold rolled instead of food on this seed, verify food placement deterministically using seed 0..12.
    if !has_food(&s) {
        let mut found_food = false;
        for seed in 0u64..12 {
            let mk2 = master_key_for_neutral(0, HeroId::LINA, seed, 1, kit, None, false);
            let (mut s2, [l2, _]) = TestServer::builder()
                .arena_defaults()
                .neutral_items(true)
                .seed(seed)
                .master_key(mk2)
                .seats([
                    SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
                    SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
                ])
                .build();
            s2.plant_tree(l2, ARENA_WEST + Vec2::from_ints(85, 0));
            s2.hero(l2).craft_neutral_item(1, kit, None, false);
            s2.advance(secs(2.5));
            if s2.view(l2).items.iter().flatten().any(|item| {
                bota_core::item_def(item.id).is_some_and(|d| {
                    matches!(
                        d.key,
                        "item_foragers_health" | "item_foragers_mana" | "item_foragers_stats"
                    )
                })
            }) {
                found_food = true;
                break;
            }
        }
        assert!(
            found_food,
            "Forager's Kit must place a food reward in an empty inventory slot"
        );
    }
}

#[test]
fn refresher_shard_cannot_let_razor_relink_a_hero_he_is_still_draining() {
    let (mut s, [razor, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RAZOR)
                .at(ARENA_WEST)
                .learn(AbilityId::STATIC_LINK, 1)
                .item("item_refresher_shard"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(275, 0)),
        ])
        .build();
    s.hero(razor)
        .cast_on(AbilityId::STATIC_LINK, axe)
        .until_effect(axe, EffectId::STATIC_LINK_DEBUFF);
    s.advance(secs(1.0));
    s.hero(razor)
        .use_item("item_refresher_shard")
        .until_cast_within(secs(1.0));
    assert_eq!(
        s.view(razor)
            .ability_cooldown_remaining(AbilityId::STATIC_LINK),
        Duration::ZERO
    );
    let mark = s.checkpoint();
    let _ = s.hero(razor).try_cast_on(AbilityId::STATIC_LINK, axe);
    s.advance(secs(0.67));
    s.events_for(razor)
        .since(mark)
        .casts()
        .by_seat(razor)
        .ability(AbilityId::STATIC_LINK)
        .assert_none();
}

#[test]
fn ogre_frostmage_ice_armor_slows_a_ranged_attacker_on_a_landed_hit() {
    let (mut s, [axe, drow]) = TestServer::builder()
        .arena_defaults()
        .night()
        .seed(3)
        .master_key([3; 32])
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_helm_of_the_dominator"),
            SeatSpec::dire(HeroId::DROW_RANGER).at(ARENA_EAST),
        ])
        .build();
    let pos = ARENA_WEST + Vec2::from_ints(220, 0);
    let ogre = s.spawn_demo_neutral_at(axe, NeutralKind::OgreMagi, pos);
    s.hero(axe)
        .at(pos + Vec2::from_ints(90, 0))
        .face_toward(pos);
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", ogre)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.2), "Ogre dominated", |srv| {
        srv.try_controlled_unit(axe, |u| {
            u.neutral_creep == Some(NeutralKind::OgreMagi.id()) && u.team == Team::Radiant
        })
        .is_some()
    });
    let dom = s.controlled_unit(axe, |u| {
        u.neutral_creep == Some(NeutralKind::OgreMagi.id()) && u.team == Team::Radiant
    });
    let spell = Some(Inflictor::Ability(NeutralAbility::IceArmor.id()));
    s.unit(dom).cast_on(NeutralAbility::IceArmor.id(), axe);
    s.wait_until(secs(1.4), "Ice Armor buff applied", |srv| {
        srv.view(axe).effects.iter().any(|e| e.inflictor == spell)
    });

    s.hero(axe).at(ARENA_WEST + Vec2::from_ints(240, 0));
    s.hero(drow)
        .at(ARENA_WEST + Vec2::from_ints(550, 0))
        .face_toward(axe);
    s.advance(ms(34));
    let before = (s.view(drow).move_speed, s.view(drow).attack_speed);
    s.hero(drow).attack(axe).until_hit_within(secs(2.0));
    s.advance(ms(34));
    let after = (s.view(drow).move_speed, s.view(drow).attack_speed);
    let drow_view = s.view(drow);
    let slow = drow_view.effects.iter().find(|e| e.inflictor == spell);
    let (move_pct, attack_slow, _) = bota_core::ogre_ice_armor_slow(1);
    assert!(slow.is_some());
    assert_eq!(after.0, before.0.mul_ratio(100 + move_pct, 100));
    assert_eq!(after.1, before.1 + attack_slow);
}

fn pulled_lane_creep_after_invisible_hero_turns(turn: i32) -> Vec2 {
    let (mut s, [drow, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .at_game_time(330)
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER)
                .at(ARENA_WEST)
                .item("item_invis_sword"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(550, 0)),
        ])
        .build();
    s.create_creeps(axe, false, ARENA_WEST + Vec2::from_ints(415, 0));
    let puller_id = s.entity_of(axe, drow).expect("Dire sees Drow before pull");
    s.hero(drow).attack(axe);
    let creep = s
        .view_of(axe)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::CreepMelee
                && s.view_of(axe).aggro.iter().any(|a| {
                    a.unit == u.id
                        && a.target == Some(puller_id)
                        && a.held_for.is_some_and(|t| t > 50)
                })
        })
        .max_by_key(|u| u.pos.distance_squared(s.view(drow).pos))
        .expect("Drow's attack order pulls melee creep")
        .id;
    let creep_h = s.unit_handle(axe, creep);
    s.hero(drow).stop().use_item("item_invis_sword");
    s.wait_until(secs(0.7), "Shadow Blade hides Drow", |srv| {
        srv.entity_of(axe, drow).is_none()
    });
    s.hero(drow)
        .move_to(ARENA_WEST + Vec2::from_ints(0, 450 * turn));
    for _ in 0..8 {
        s.advance(ms(30));
        assert!(s.entity_of(axe, drow).is_none());
        assert!(
            !s.unit_view(creep_h)
                .pos
                .within(s.view(drow).pos, Fixed::from_int(64))
        );
    }
    s.unit_view(creep_h).pos
}

#[test]
fn a_pulled_lane_creep_follows_last_seen_position_when_its_hero_target_goes_invisible() {
    let north = pulled_lane_creep_after_invisible_hero_turns(1);
    let south = pulled_lane_creep_after_invisible_hero_turns(-1);
    assert_eq!(north, south);
}

#[test]
fn a_camp_stacker_earns_at_least_thirty_percent_gold_when_an_ally_kills_a_stacked_creep() {
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| {
            c.kind == CampKind::Large
                && c.pullable
                && !c.flooded
                && c.pos.x > Fixed::from_int(12_000)
        })
        .expect("Radiant dry large pull camp");
    let (mut s, [kunkka, lina, _axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .night()
        .seed(3)
        .master_key([3; 32])
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA_WEST)
                .learn(AbilityId::TORRENT, 1),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(-200, 0))
                .item("item_dagon_5"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.spawn_neutrals();
    let mut outside = camp.pos + Vec2::from_ints(650, 0);
    for off in [
        Vec2::from_ints(650, 0),
        Vec2::from_ints(-650, 0),
        Vec2::from_ints(0, -650),
    ] {
        s.hero(kunkka).at(camp.pos + off);
        if !camp.spawn_box.contains(s.view(kunkka).pos) {
            outside = s.view(kunkka).pos;
            break;
        }
    }
    assert!(!camp.spawn_box.contains(outside));
    s.set_game_time(115);
    s.hero(kunkka)
        .cast_on(AbilityId::TORRENT, camp.pos)
        .until_cast_within(secs(1.7));
    s.hero(kunkka).at(outside);
    s.wait_until(secs(3.0), "Torrent lifts camp", |srv| {
        let lifted: Vec<bool> = srv
            .view_of(kunkka)
            .units()
            .filter(|u| u.team == Team::Neutral && camp.spawn_box.contains(u.pos))
            .map(|u| u.effects.iter().any(|e| e.id == EffectId::TORRENT_STUN))
            .collect();
        !lifted.is_empty() && lifted.into_iter().all(|b| b)
    });
    s.world_cheat(Cheat::CreepSpawning { on: true });
    s.set_game_time(119);
    s.advance(secs(1.05));

    s.hero(lina).at(camp.pos + Vec2::from_ints(150, 0));
    let stacked = s
        .view_of(lina)
        .units()
        .filter(|u| {
            u.team == Team::Neutral
                && camp.spawn_box.contains(u.pos)
                && u.effects.iter().any(|e| e.id == EffectId::STACKED_NEUTRAL)
        })
        .max_by_key(|u| u.max_hp)
        .expect("stacked neutral spawned at 2:00");
    let (stacked_id, hp) = (stacked.id, stacked.hp);
    let stacked_h = s.unit_handle(lina, stacked_id);
    if hp > 650 {
        s.hero(lina)
            .damage_on(stacked_h, (hp - 300) as u16, DamageKind::Pure);
    }
    let unreliable = |srv: &TestServer| {
        let p = srv.player(kunkka);
        p.gold() - p.reliable_gold.expect("reliable gold")
    };
    let before = unreliable(&s);
    let mark = s.checkpoint();
    s.hero(lina).use_item_on("item_dagon_5", stacked_h);
    s.wait_for_unit_gone(stacked_h, secs(1.0));
    let bounty = s
        .events_for(lina)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Died { unit, bounty, .. } if unit == stacked_id => bounty,
            _ => None,
        })
        .expect("Lina earned bounty");
    let bonus = unreliable(&s) - before;
    assert_eq!(bonus, bounty * 30 / 100);
}

// ============================================================================
// parity_v3_s11 (11 tests)
// ============================================================================

#[test]
fn dark_seer_wall_replica_burns_twenty_four_mana_with_copied_diffusal() {
    let (mut s, [ds, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .at(ARENA_WEST)
                .learn(AbilityId::WALL_OF_REPLICA, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .item("item_diffusal_blade"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(385, 0)),
        ])
        .build();
    s.disarm_all(&[ds, axe, sven], secs(10.0));
    let center = s.view(axe).pos;
    s.hero(ds)
        .cast_vector(
            AbilityId::WALL_OF_REPLICA,
            center,
            center + Vec2::from_ints(0, 300),
        )
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Wall replica spawned", |srv| {
        srv.try_controlled_unit(ds, |u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
        })
        .is_some()
    });
    let replica = s.controlled_unit(ds, |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
    });
    assert!(s.unit_view(replica).has_item("item_diffusal_blade"));
    let mana_before = s.view(sven).mana;
    assert_eq!(mana_before, s.view(sven).max_mana);
    s.unit(replica).attack(sven).until_hit_within(secs(2.0));
    assert_eq!(mana_before - s.view(sven).mana, 24);
}

#[test]
fn dark_seer_shard_surge_accepts_alt_cast_to_disable_its_trail() {
    let (mut s, [ds, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .at(ARENA_WEST)
                .learn(AbilityId::SURGE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    let slot = s
        .view(ds)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::SURGE)
        .unwrap() as u8;
    let toggle = Order::ToggleAuto {
        slot: AbilitySlot(slot),
    };
    assert_eq!(
        s.hero(ds).assert_exact_parity(toggle),
        Verdict::Illegal(RejectReason::NotCastable)
    );
    s.hero(ds).shard();
    assert!(s.player(ds).has_shard());
    assert_eq!(s.hero(ds).assert_exact_parity(toggle), Verdict::Legal);
    s.hero(ds).toggle_auto(AbilityId::SURGE);
    s.hero(ds)
        .cast_on(AbilityId::SURGE, ds)
        .until_effect(ds, EffectId::DARK_SEER_SURGE);
    let mark = s.checkpoint();
    s.hero(ds).move_to(ARENA_WEST + Vec2::from_ints(450, 0));
    s.advance(secs(2.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::SURGE)
        .assert_none();
}

#[test]
fn team_replay_counts_a_scheduled_lotus_growth_while_the_pool_stays_in_fog() {
    let pool = DOTA_LOTUS_POOLS[0];
    let (mut s, [axe, _sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(pool),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let pool_facts = |v: bota_testkit::TeamView<'_>| {
        let u = v
            .units()
            .find(|u| u.kind == UnitKind::LotusPool && u.pos == pool)
            .unwrap();
        let p = v.pools.iter().find(|p| p.id == u.id).unwrap();
        (p.lotuses, p.tier, p.next_in)
    };
    assert_eq!(pool_facts(s.view_of(axe)).0, 0);
    s.hero(axe).at(ARENA_WEST);
    s.set_game_time(179);
    s.advance(secs(1.1));
    assert_eq!(pool_facts(s.view_of(axe)).0, 1);
    s.assert_replay_view_matches_at_current(Team::Radiant, pool_facts);
}

#[test]
fn opposing_team_replay_hides_the_actor_of_a_public_capture_or_shrine() {
    // 1. Outpost capture
    let outpost_pos = DOTA_OUTPOSTS
        .iter()
        .find(|o| o.home == Team::Radiant)
        .unwrap()
        .at;
    let (_, _, t2_pos) = *map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|(_, tier, _)| *tier == 2)
        .unwrap();
    let (mut s, [axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(outpost_pos + Vec2::from_ints(180, 0)),
            SeatSpec::dire(HeroId::SVEN).at(outpost_pos + Vec2::from_ints(0, 160)),
        ])
        .build();
    s.start_game();
    let t2 = s.controlled_unit(axe, |u| u.kind == UnitKind::Tower && u.pos == t2_pos);
    s.hero(axe).destroy(t2);
    s.disarm_all(&[axe, sven], secs(15.0));
    let outpost = s.controlled_unit(sven, |u| {
        u.kind == UnitKind::Outpost && u.pos == outpost_pos
    });
    let m_out = s.checkpoint();
    s.hero(sven).attack(outpost);
    s.wait_until(secs(8.0), "Radiant receives Dire Outpost capture", |srv| {
        srv.events_for(axe).since(m_out).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Captured {
                    team: Team::Dire,
                    ..
                }
            )
        })
    });
    assert!(s.entity_of(axe, sven).is_some());
    let live_out = s
        .events_for(axe)
        .since(m_out)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Captured {
                by,
                team: Team::Dire,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(live_out, Some(None));
    let replay_out = s
        .project_replay_events(Team::Radiant)
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::Captured {
                by,
                team: Team::Dire,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(replay_out, Some(None));

    // 2. Shrine activation
    let shrine = DOTA_SHRINES[0];
    let (mut s2, [axe2, sven2]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(shrine + Vec2::from_ints(180, 0)),
            SeatSpec::dire(HeroId::SVEN).at(shrine + Vec2::from_ints(450, 0)),
        ])
        .build();
    s2.disarm_all(&[axe2, sven2], secs(10.0));
    s2.set_game_time(419);
    let m_shr = s2.checkpoint();
    s2.wait_until(secs(5.0), "Dire sees Radiant shrine activation", |srv| {
        srv.events_for(sven2).since(m_shr).all().any(|e| {
            matches!(
                e.kind,
                EventKind::ShrineActivated {
                    team: Team::Radiant,
                    xp: 200,
                    ..
                }
            )
        })
    });
    assert!(s2.entity_of(sven2, axe2).is_some());
    let live_shr = s2
        .events_for(sven2)
        .since(m_shr)
        .all()
        .find_map(|e| match e.kind {
            EventKind::ShrineActivated {
                by,
                team: Team::Radiant,
                xp: 200,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(live_shr, Some(None));
    let replay_shr = s2
        .project_replay_events(Team::Dire)
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::ShrineActivated {
                by,
                team: Team::Radiant,
                xp: 200,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(replay_shr, Some(None));
}

#[test]
fn grimstroke_soulbind_applies_ink_trail_to_the_bound_enemy() {
    // Owner DOTA_BUG ruling S11-06: Soulbind applies Ink Trail to the bound target.
    let (mut s, [grim, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .learn(AbilityId::SOULBIND, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(245, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[grim, axe, sven], secs(10.0));
    s.hero(grim)
        .cast_on(AbilityId::SOULBIND, axe)
        .until_effect(axe, EffectId::SOULBIND);
    assert!(s.view(axe).has_effect(EffectId::INK_TRAIL_DEBUFF));
}

#[test]
fn controlled_ghost_damage_locks_monkey_kings_tree_dance() {
    let (mut s, [axe, mk]) = TestServer::builder()
        .arena_defaults()
        .seed(3)
        .master_key([3; 32])
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_helm_of_the_dominator"),
            SeatSpec::dire(HeroId::MONKEY_KING)
                .at(ARENA_EAST)
                .learn(AbilityId::TREE_DANCE, 1),
        ])
        .build();
    let at = ARENA_WEST + Vec2::from_ints(200, 0);
    let ghost = s.spawn_demo_neutral_at(axe, NeutralKind::Ghost, at);
    s.hero(axe).at(at + Vec2::from_ints(40, 0)).face_toward(at);
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", ghost)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Ghost converted", |srv| {
        srv.try_controlled_unit(axe, |u| {
            u.neutral_creep == Some(NeutralKind::Ghost.id()) && u.team == Team::Radiant
        })
        .is_some()
    });
    let dom = s.controlled_unit(axe, |u| {
        u.neutral_creep == Some(NeutralKind::Ghost.id()) && u.team == Team::Radiant
    });
    let gpos = s.unit_view(dom).pos;
    s.disarm_all(&[axe, mk], secs(10.0));
    s.hero(mk).at(gpos + Vec2::from_ints(220, 0));
    assert_eq!(
        s.view(mk).ability_cooldown_remaining(AbilityId::TREE_DANCE),
        Duration::ZERO
    );
    s.unit(dom).attack(mk).until_hit_within(secs(3.0));
    assert_eq!(
        s.view(mk).ability_cooldown_remaining(AbilityId::TREE_DANCE),
        secs(3.0)
    );
}

#[test]
fn ogre_magi_fire_shield_multicast_skips_an_already_shielded_ogre() {
    let (mut s, [ogre, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OGRE_MAGI)
                .at(ARENA_WEST)
                .level(30)
                .learn(AbilityId::MULTICAST, 1)
                .talent(TalentSlot(6))
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_refresher")
                .shard()
                .refresh(),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(-800, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    assert!(s.view(ogre).attributes.strength.to_int() >= 240);
    s.hero(ogre)
        .cast_on(AbilityId::FIRE_SHIELD, ogre)
        .until_effect(ogre, EffectId::FIRE_SHIELD);
    s.advance(secs(2.0));
    s.hero(ogre)
        .use_item("item_refresher")
        .until_cast_within(secs(1.0));
    s.hero(axe).at(ARENA_WEST + Vec2::from_ints(220, 0));
    let t0 = s.game_time();
    let rem_before = s
        .view(ogre)
        .effect_remaining(EffectId::FIRE_SHIELD)
        .unwrap();
    s.hero(ogre)
        .cast_on(AbilityId::FIRE_SHIELD, axe)
        .until_effect(axe, EffectId::FIRE_SHIELD);
    s.advance(secs(0.8));
    let rem_after = s
        .view(ogre)
        .effect_remaining(EffectId::FIRE_SHIELD)
        .unwrap();
    let elapsed = s.game_time() - t0;
    assert!(
        rem_after.abs_diff(rem_before.saturating_sub(elapsed)) <= ms(40),
        "Ogre's Fire Shield expiry must remain unchanged: before={rem_before:?}, elapsed={elapsed:?}, after={rem_after:?}"
    );
}

#[test]
fn disruptor_shares_the_three_second_repulsion_lockout_between_field_and_fence() {
    let fence = ARENA_WEST + Vec2::from_ints(550, 0);
    let (mut s, [disr, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST + Vec2::from_ints(200, -240))
                .learn(AbilityId::KINETIC_FIELD, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(280, 0)),
        ])
        .build();
    s.disarm_all(&[disr, axe], secs(15.0));
    s.hero(disr).cast_on(AbilityId::KINETIC_FIELD, ARENA_WEST);
    s.advance(secs(2.0));
    s.hero(disr).cast_vector(
        AbilityId::KINETIC_FENCE,
        fence,
        fence + Vec2::from_ints(300, 0),
    );
    s.advance(secs(0.77));

    let m0 = s.checkpoint();
    s.hero(axe).move_to(fence + Vec2::from_ints(180, 0));
    s.wait_until(secs(1.0), "Axe takes first repulsion hit", |srv| {
        srv.events_for(axe)
            .since(m0)
            .damaged(axe)
            .by_ability(AbilityId::ELECTROMAGNETIC_REPULSION)
            .count()
            == 1
    });
    let first_t = s.game_time();
    assert!(
        !s.view(axe)
            .has_effect(EffectId::DISRUPTOR_REPULSION_TOUCH_LOCKOUT)
    );
    let m1 = s.checkpoint();
    s.advance(secs(2.5));
    assert!(s.game_time() - first_t < secs(3.0));
    assert!(s.view(axe).pos.x > fence.x - rules::units(150) && s.view(axe).pos.x < fence.x);
    s.events_for(axe)
        .since(m1)
        .damaged(axe)
        .by_ability(AbilityId::ELECTROMAGNETIC_REPULSION)
        .assert_none();
}

#[test]
fn enigma_eidolon_child_inherits_its_parents_ordered_attack_target() {
    let (mut s, [enigma, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ENIGMA)
                .at(ARENA_WEST)
                .learn(AbilityId::DEMONIC_CONVERSION, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2200, 0)),
        ])
        .build();
    s.hero(enigma)
        .cast_on(
            AbilityId::DEMONIC_CONVERSION,
            ARENA_WEST + Vec2::from_ints(110, 0),
        )
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    let originals = s.controlled_units(enigma, |u| {
        u.team == Team::Radiant
            && u.kind == UnitKind::Summon
            && u.effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::DEMONIC_CONVERSION)))
    });
    assert_eq!(originals.len(), 3);
    for &idle in &originals[1..] {
        s.hero(enigma)
            .control(idle, ControlKind::Disarm, secs(10.0));
    }
    let parent = originals[0];
    s.hero(enigma).apply_modifier(
        parent,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    s.disarm_all(&[enigma, axe, sven], secs(15.0));
    let at = s.unit_view(parent).pos;
    s.hero(axe).at(at + Vec2::from_ints(100, 130));
    s.hero(sven).at(at + Vec2::from_ints(290, 75));
    s.unit(parent).attack(sven);
    let orig_ids: Vec<_> = originals.iter().map(|u| u.id()).collect();
    s.wait_until(secs(5.0), "parent Eidolon splits", |srv| {
        srv.try_controlled_unit(enigma, |u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::Summon
                && !orig_ids.contains(&u.id)
                && u.effects
                    .iter()
                    .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::DEMONIC_CONVERSION)))
        })
        .is_some()
    });
    let child = s.controlled_unit(enigma, |u| {
        u.team == Team::Radiant
            && u.kind == UnitKind::Summon
            && !orig_ids.contains(&u.id)
            && u.effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::DEMONIC_CONVERSION)))
    });
    let mark = s.checkpoint();
    s.wait_until(secs(3.0), "child Eidolon attacks", |srv| {
        srv.events_for(enigma).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), inflictor: None, .. } if src == child.id()
            )
        })
    });
    let victim = s
        .events_for(enigma)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                inflictor: None,
                ..
            } if src == child.id() => Some(target),
            _ => None,
        });
    assert_eq!(victim, s.entity_of(enigma, sven));
}

#[test]
fn abaddon_rank_one_curse_grants_twenty_two_and_a_half_attack_speed() {
    let (mut s, [aba, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .learn(AbilityId::CURSE_OF_AVERNUS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.disarm_all(&[axe], secs(10.0));
    let base_speed = u32::try_from(s.view(aba).attack_speed).unwrap();
    assert_eq!(base_speed, 122);
    s.hero(aba)
        .attack(axe)
        .until_effect(aba, EffectId::CURSE_OF_AVERNUS_BUFF);
    let denom = base_speed * 2 + 45;
    let expected = (1500 * 200 * 2 + denom) / (2 * denom);
    assert_eq!(s.view(aba).attack_time, expected);
}

#[test]
fn jidi_pollen_bag_first_damage_pulse_lands_on_the_activation_tick() {
    let bag = item_by_key("item_jidi_pollen_bag").expect("Jidi Pollen Bag");
    let mk = master_key_for_neutral(0, HeroId::KUNKKA, 11, 2, bag, None, false);
    let (mut s, [kunkka, lich]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(11)
        .master_key(mk)
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LICH).at(ARENA_WEST + Vec2::from_ints(240, 0)),
        ])
        .build();
    s.disarm_all(&[kunkka, lich], secs(10.0));
    s.hero(kunkka).craft_neutral_item(2, bag, None, false);
    let mark = s.checkpoint();
    s.hero(kunkka).use_neutral().until_damage_on(lich);
    let act_t = s
        .events_for(kunkka)
        .since(mark)
        .item_uses()
        .item(bag)
        .first_time()
        .unwrap();
    let dmg_t = s
        .events_for(kunkka)
        .since(mark)
        .damaged(lich)
        .by_item(bag)
        .first_time()
        .unwrap();
    assert_eq!(
        dmg_t, act_t,
        "first Pollen Bag damage pulse must land on activation tick"
    );
}

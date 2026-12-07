//! Lycan (`npc_dota_hero_lycan`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, assert_fixed_near, ms, secs,
};

#[test]
fn lycan_pack_hunter_order_exact_damage_heal_duration_and_basic_dispel() {
    let (mut s, [lycan, foe]) =
        TestServer::arena_duel_held(HeroId::LYCAN, bota_proto::HeroId::PUDGE, 120);
    s.hold_and_disarm_all(&[foe], secs(60.0));
    s.hold_all(&[lycan]);

    assert_eq!(s.view(lycan).move_speed, Fixed::from_int(305));
    assert_eq!(s.view(lycan).attack_damage_min, 52);

    // Wound Lycan so Pack Hunter healing is observable.
    s.hero(foe).damage_on(lycan, 300, DamageKind::Pure);
    let lycan_id = s.view(lycan).id;
    let foe_id = s.entity_of(lycan, foe).unwrap();
    let pack = Some(Inflictor::Ability(AbilityId::PACK_HUNTER));

    for _ in 0..2 {
        let mark = s.checkpoint();
        s.hero(lycan).attack(foe).until_hit();
        s.hero(lycan).hold();
        let evs = s.events_for(lycan).since(mark).raw();
        let base_dmg = evs
            .iter()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    kind: DamageKind::Physical,
                    ..
                } if target == foe_id => Some(amount),
                _ => None,
            })
            .expect("base attack landed");
        let pack_dmg = evs
            .iter()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor,
                    kind: DamageKind::Physical,
                    ..
                } if target == foe_id && inflictor == pack => Some(amount),
                _ => None,
            })
            .expect("Pack Hunter bonus physical damage landed");
        assert!(
            pack_dmg >= 1 && pack_dmg <= bota_core::Damage::whole(base_dmg).percent(5).ceil() + 1,
            "Pack Hunter deals 5% bonus physical damage (base={base_dmg}, pack={pack_dmg})"
        );
        let healed = evs.iter().any(|e| {
            matches!(
                e.kind,
                EventKind::Healed { target, inflictor, amount, .. }
                    if target == lycan_id && inflictor == pack && amount >= 1
            )
        });
        assert!(healed, "Pack Hunter must heal Lycan on marked target hit");
        assert_eq!(s.view(foe).effect_count(EffectId::PACK_HUNTER_MARKED), 1);
        assert_duration_approx(
            s.view(foe)
                .effect_duration(EffectId::PACK_HUNTER_MARKED)
                .expect("Pack Hunter mark duration"),
            secs(6.0),
            ms(100),
            "Pack Hunter mark duration 6.0s",
        );
    }

    // Basic dispel (BKB) clears Pack Hunter mark.
    s.hero(foe).item("item_black_king_bar");
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    assert!(!s.view(foe).has_effect(EffectId::PACK_HUNTER_MARKED));

    // Break prevents Lycan from applying new Pack Hunter marks.
    s.apply_silver_edge_break(lycan);
    s.hero(lycan).hold();
    s.hero(lycan).attack(foe).until_hit();
    s.hero(lycan).hold();
    assert!(!s.view(foe).has_effect(EffectId::PACK_HUNTER_MARKED));
}

#[test]
fn lycan_summon_wolves_replacement_hightail_invisibility_and_talents() {
    let (mut s, [lycan, foe]) =
        TestServer::arena_duel_held(HeroId::LYCAN, bota_proto::HeroId::PUDGE, 300);
    s.hero(lycan).level(25).learn(AbilityId::SUMMON_WOLVES, 4);
    s.hold_and_disarm_all(&[lycan, foe], secs(60.0));

    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    let wolves = s.find_units(lycan, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_WOLVES))
    });
    assert_eq!(wolves.len(), 2, "base Summon Wolves spawns 2 wolves");

    let w0 = s.unit_view(wolves[0]);
    assert_eq!(w0.max_hp, 475);
    assert_eq!(w0.attack_damage_min, 52);
    assert_eq!(w0.attack_range, Fixed::from_int(90));
    assert_eq!(w0.magic_resist_bp(), 6000);
    assert_eq!(w0.ability_level(AbilityId::LYCAN_WOLF_CRIPPLE), Some(1));
    assert!(
        w0.has_effect(EffectId::LYCAN_WOLF_INVIS),
        "L4 wolves start invisible"
    );

    // Attacking breaks wolf invisibility; step wolf out of melee auto-attack range so it fades back in 2.0s.
    s.unit(wolves[0]).attack(foe).until_hit();
    s.unit(wolves[0]).at(ARENA_WEST).hold();
    assert!(
        !s.unit_view(wolves[0])
            .has_effect(EffectId::LYCAN_WOLF_INVIS)
    );
    s.advance(secs(1.8));
    assert!(
        !s.unit_view(wolves[0])
            .has_effect(EffectId::LYCAN_WOLF_INVIS)
    );
    s.wait_for_unit_effect(wolves[0], EffectId::LYCAN_WOLF_INVIS, secs(0.6));

    // Shard (+1 wolf) + L10L + L15R + L25L talents, recast replaces previous wolves.
    let lycan_attack_time_before = s.view(lycan).attack_time;
    s.hero(lycan)
        .shard()
        .talent(bota_proto::TalentSlot(0))
        .talent(bota_proto::TalentSlot(3))
        .talent(bota_proto::TalentSlot(6))
        .refresh_hero(true, true);
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();

    let wolves2 = s.find_units(lycan, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_WOLVES))
    });
    assert_eq!(wolves2.len(), 3, "Shard spawns 3 wolves and replaces old");
    assert!(wolves.iter().all(|&w| s.try_unit_view(w).is_none()));

    let w2 = s.unit_view(wolves2[0]);
    assert_eq!(w2.max_hp, 475 + 375);
    assert_eq!(w2.attack_damage_min, 52 + 14);
    assert_eq!(w2.attack_time, 675);
    assert_eq!(
        s.view(lycan).attack_time,
        lycan_attack_time_before,
        "L25L wolf BAT talent must not alter Lycan's own attack time"
    );
    assert!(!w2.is_phased());
    let w2_as = w2.attack_speed;

    let wolf = wolves2[0];
    s.unit(wolf)
        .cast(AbilityId::LYCAN_WOLF_HIGHTAIL)
        .until_cast();
    s.wait_for_unit_effect(wolf, EffectId::LYCAN_WOLF_HIGHTAIL, secs(0.5));
    let ht = s.unit_view(wolf);
    assert!(ht.is_phased());
    assert_eq!(ht.evasion, Fixed::ONE);
    assert_eq!(ht.move_speed, Fixed::from_int(550));
    assert_eq!(ht.attack_speed, w2_as + 20);
    assert_duration_approx(
        ht.effect_duration(EffectId::LYCAN_WOLF_HIGHTAIL)
            .expect("Hightail duration"),
        secs(6.0),
        ms(100),
        "Hightail lasts 6s",
    );
    s.wait_for_unit_effect_end(wolf, EffectId::LYCAN_WOLF_HIGHTAIL, secs(6.5));
}

#[test]
fn lycan_howl_day_radius_vs_night_global_bkb_dormant_and_talents() {
    let (mut s, [lycan, foe]) =
        TestServer::arena_duel_held(HeroId::LYCAN, bota_proto::HeroId::PUDGE, 3000);
    s.hero(lycan).level(10).learn(AbilityId::HOWL, 1);
    s.hold_and_disarm_all(&[lycan, foe], secs(60.0));

    // Daytime: 2000 radius does not reach 3000u away.
    s.time_of_day(false);
    s.hero(lycan).cast(AbilityId::HOWL).until_cast();
    assert!(!s.view(foe).has_effect(EffectId::HOWL));

    // Nighttime: Howl is global (-4 armor at L1).
    s.time_of_day(true);
    let armor_before = s.view(foe).armor;
    s.hero(lycan).refresh_hero(true, true);
    s.hero(lycan).cast(AbilityId::HOWL).until_cast();
    assert!(s.view(foe).has_effect(EffectId::HOWL));
    assert_eq!(armor_before - s.view(foe).armor, Fixed::from_int(4));

    // L10R talent (-3 Howl armor -> -7 total).
    s.hero(lycan)
        .talent(bota_proto::TalentSlot(1))
        .refresh_hero(true, true);
    s.hero(lycan).cast(AbilityId::HOWL).until_cast();
    assert_eq!(armor_before - s.view(foe).armor, Fixed::from_int(7));

    // BKB dispels existing Howl and suppresses new Howl armor reduction dormantly.
    s.hero(foe).item("item_black_king_bar");
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    s.hero(lycan).refresh_hero(true, true);
    s.hero(lycan).cast(AbilityId::HOWL).until_cast();
    assert!(s.view(foe).has_effect(EffectId::HOWL));
    assert_eq!(s.view(foe).armor, armor_before);
}

#[test]
fn lycan_feral_impulse_aura_on_lycan_and_wolves_and_break() {
    let (mut s, [lycan, foe]) =
        TestServer::arena_duel_held(HeroId::LYCAN, bota_proto::HeroId::PUDGE, 300);
    s.hero(lycan).level(10).learn(AbilityId::SUMMON_WOLVES, 1);
    s.hold_and_disarm_all(&[lycan, foe], secs(30.0));

    let dmg_before = s.view(lycan).attack_damage;
    let regen_before = s.view(lycan).hp_regen;

    s.hero(lycan).learn(AbilityId::FERAL_IMPULSE, 1);
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    let wolf = s.require_unit(lycan, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_WOLVES))
    });
    s.wait_for_effect(lycan, EffectId::FERAL_IMPULSE, secs(0.5));
    s.wait_for_unit_effect(wolf, EffectId::FERAL_IMPULSE, secs(0.5));

    // Rank 1: +10% base damage and +2.0 HP/s regeneration.
    let dmg_after = s.view(lycan).attack_damage;
    let regen_after = s.view(lycan).hp_regen;
    assert_eq!(dmg_after - dmg_before, dmg_before * 10 / 100);
    assert_fixed_near(
        regen_after - regen_before,
        Fixed::from_int(2),
        Fixed::from_ratio(1, 20),
        "Feral Impulse L1 adds +2 HP/s regen",
    );

    s.apply_silver_edge_break(lycan);
    s.wait_for_effect_end(lycan, EffectId::FERAL_IMPULSE, secs(1.0));
}

#[test]
fn lycan_shapeshift_speed_unslowable_hp_night_vision_crit_and_talents() {
    let (mut s, [lycan, foe]) =
        TestServer::arena_duel_held(HeroId::LYCAN, bota_proto::HeroId::PUDGE, 120);
    s.time_of_day(true);
    s.hero(lycan)
        .level(20)
        .learn(AbilityId::SUMMON_WOLVES, 1)
        .learn(AbilityId::SHAPESHIFT, 1);
    s.hero(foe).level(25);
    s.hold_and_disarm_all(&[foe], secs(60.0));
    s.hold_all(&[lycan]);

    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    let wolf = s.require_unit(lycan, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_WOLVES))
    });
    s.unit(wolf).hold();

    let hp_before = s.view(lycan).max_hp;
    let vision_before = s.view(lycan).vision_radius.unwrap();

    s.hero(lycan).cast(AbilityId::SHAPESHIFT).until_cast();
    s.hero(lycan).hold();
    let cd_before = s
        .view(lycan)
        .ability_cooldown_remaining(AbilityId::SHAPESHIFT);
    // 1.1s transform delay before Shapeshift activates.
    assert!(!s.view(lycan).has_effect(EffectId::SHAPESHIFT));
    s.advance(secs(0.9));
    assert!(!s.view(lycan).has_effect(EffectId::SHAPESHIFT));
    s.wait_for_effect(lycan, EffectId::SHAPESHIFT, secs(0.6));
    s.wait_for_unit_effect(wolf, EffectId::SHAPESHIFT_SPEED, secs(0.5));

    // Apply a genuine slow (Diffusal Blade): Shapeshift makes Lycan and his wolves unslowable at 550 MS.
    s.hero(foe).item(ItemId::DIFFUSAL_BLADE);
    s.hero(foe)
        .use_item_on(ItemId::DIFFUSAL_BLADE, lycan)
        .until_completed();
    assert_eq!(s.view(lycan).move_speed, Fixed::from_int(550));
    assert_eq!(s.view(lycan).max_hp - hp_before, 225);
    assert_eq!(
        s.view(lycan).vision_radius.unwrap() - vision_before,
        Fixed::from_int(1000)
    );
    assert_eq!(s.unit_view(wolf).move_speed, Fixed::from_int(550));

    // Attack foe until a Shapeshift critical hit lands.
    let mark = s.checkpoint();
    let lycan_id = s.view(lycan).id;
    s.hero(lycan).attack(foe);
    s.wait_until(secs(12.0), "Shapeshift produces a critical hit", |s| {
        s.events_for(lycan).since(mark).raw().iter().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    critical: true,
                    source: Some(by),
                    ..
                } if by == lycan_id
            )
        })
    });
    s.hero(lycan).hold();

    // L15L talent (-15s Shapeshift cooldown).
    s.hero(lycan)
        .talent(bota_proto::TalentSlot(2))
        .refresh_hero(true, true);
    s.hero(lycan).cast(AbilityId::SHAPESHIFT).until_cast();
    let cd_after = s
        .view(lycan)
        .ability_cooldown_remaining(AbilityId::SHAPESHIFT);
    assert_duration_approx(
        cd_before.saturating_sub(cd_after),
        secs(15.0),
        ms(300),
        "L15L reduces Shapeshift cooldown by 15s",
    );
}

#[test]
fn lycan_wolf_bite_turns_ally_into_a_pack_hunter_and_reset_ends_it() {
    let (mut s, [lycan, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::SHAPESHIFT, 1)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(220, 0))
                .level(20),
            SeatSpec::radiant(HeroId::SNIPER).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[foe], secs(60.0));
    s.hold_all(&[lycan, ally]);

    // Wolf Bite only applies to allied heroes (not enemies, not self).
    let _ = s.hero(lycan).try_cast_on(AbilityId::WOLF_BITE, foe);
    s.advance(secs(0.4));
    assert!(!s.view(foe).has_effect(EffectId::WOLF_BITE));
    let _ = s.hero(lycan).try_cast_on(AbilityId::WOLF_BITE, lycan);
    s.advance(secs(0.4));
    assert!(!s.view(lycan).has_effect(EffectId::WOLF_BITE));

    let ally_hp_before = s.view(ally).max_hp;
    s.hero(lycan)
        .cast_on(AbilityId::WOLF_BITE, ally)
        .until_cast();
    s.wait_for_effect(ally, EffectId::WOLF_BITE, secs(0.5));
    let ally_v = s.view(ally);
    assert_eq!(ally_v.move_speed, Fixed::from_int(550));
    assert_eq!(ally_v.attack_range, Fixed::from_int(150));
    assert_eq!(ally_v.max_hp - ally_hp_before, 225);

    // Wound both Lycan and Sniper; Sniper's melee Wolf Bite attack heals Sniper and marks foe.
    s.hero(foe).damage_on(lycan, 300, DamageKind::Pure);
    s.hero(foe).damage_on(ally, 300, DamageKind::Pure);
    let lycan_id = s.view(lycan).id;
    let ally_id = s.entity_of(lycan, ally).unwrap();
    let pack = Some(Inflictor::Ability(AbilityId::PACK_HUNTER));
    let mark = s.checkpoint();
    s.hero(ally).attack(foe).until_hit();
    s.hero(ally).hold();
    let evs = s.events_for(lycan).since(mark).raw();
    assert!(
        !evs.iter()
            .any(|e| matches!(&e.kind, EventKind::ProjectileLaunched { source, .. } if source.as_deref() == Some(&ally_id))),
        "Wolf Bite turns Sniper into melee (no attack projectile)"
    );
    assert!(
        evs.iter().any(|e| matches!(
            e.kind,
            EventKind::Healed { target, inflictor, amount, .. }
                if target == ally_id && inflictor == pack && amount >= 1
        )),
        "Wolf Bite ally heals from Pack Hunter"
    );
    assert!(
        !evs.iter().any(|e| matches!(
            e.kind,
            EventKind::Healed { target, inflictor, .. }
                if target == lycan_id && inflictor == pack
        )),
        "Wolf Bite ally attack does not heal Lycan"
    );
    assert_eq!(
        s.view_of(lycan)
            .seat_hero(foe)
            .unwrap()
            .effect(EffectId::PACK_HUNTER_MARKED)
            .and_then(|e| e.caster),
        Some(ally_id)
    );

    s.hero(lycan).reset_hero();
    assert!(!s.view(ally).has_effect(EffectId::WOLF_BITE));
}

#[test]
fn lycan_dominated_creep_marks_in_range_and_uses_existing_marks_outside_it() {
    let (mut s, [lycan, foe]) =
        TestServer::arena_duel_held(HeroId::LYCAN, bota_proto::HeroId::PUDGE, 200);
    s.hero(lycan)
        .level(12)
        .learn(AbilityId::FERAL_IMPULSE, 1)
        .learn(AbilityId::SHAPESHIFT, 1)
        .item(ItemId::HELM_OF_THE_DOMINATOR);
    s.hero(foe).level(20);
    s.hold_and_disarm_all(&[foe], secs(60.0));
    s.hold_all(&[lycan]);

    let creep_at = ARENA_WEST + Vec2::from_ints(160, 120);
    let creep = s.spawn_demo_melee_creep(lycan, Team::Dire, creep_at);
    s.hero(lycan)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_completed();
    s.wait_for_unit_effect(creep, EffectId::FERAL_IMPULSE, secs(0.5));

    s.hero(lycan).cast(AbilityId::SHAPESHIFT).until_cast();
    s.wait_for_effect(lycan, EffectId::SHAPESHIFT, secs(2.0));
    s.wait_for_unit_effect(creep, EffectId::SHAPESHIFT_SPEED, secs(0.5));
    s.unit(creep).hold();

    // Lycan places the first Pack Hunter mark on foe.
    s.hero(lycan).attack(foe).until_hit();
    s.hero(lycan).hold();
    assert_eq!(s.view(foe).effect_count(EffectId::PACK_HUNTER_MARKED), 1);

    // Move creep & foe beyond 1200u of Lycan: creep cannot add a new mark, but heals from Lycan's mark.
    let lycan_pos = s.view(lycan).pos;
    s.unit(creep)
        .at(lycan_pos + Vec2::from_ints(1220, 0))
        .hold();
    s.hero(foe).at(lycan_pos + Vec2::from_ints(1300, 0)).hold();
    s.hero(foe).damage_on(creep, 300, DamageKind::Pure);
    let creep_hp_hurt = s.unit_view(creep).hp;
    s.unit(creep).attack(foe).until_hit();
    s.unit(creep).hold();
    assert_eq!(s.view(foe).effect_count(EffectId::PACK_HUNTER_MARKED), 1);
    assert!(
        s.unit_view(creep).hp > creep_hp_hurt,
        "dominated creep outside 1200u still heals from existing Pack Hunter mark"
    );

    // Move creep within 1200u of Lycan: creep adds its own mark (2 total), subsequent hit refreshes (still 2).
    s.unit(creep)
        .at(lycan_pos + Vec2::from_ints(1120, 0))
        .hold();
    s.hero(foe).at(lycan_pos + Vec2::from_ints(1200, 0)).hold();
    s.unit(creep).attack(foe).until_hit();
    s.unit(creep).hold();
    assert_eq!(s.view(foe).effect_count(EffectId::PACK_HUNTER_MARKED), 2);
    s.unit(creep).attack(foe).until_hit();
    s.unit(creep).hold();
    assert_eq!(s.view(foe).effect_count(EffectId::PACK_HUNTER_MARKED), 2);

    // BKB dispels both marks, but new marks still attach during debuff immunity.
    s.hero(foe).item("item_black_king_bar");
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    assert_eq!(s.view(foe).effect_count(EffectId::PACK_HUNTER_MARKED), 0);
    s.unit(creep).attack(foe).until_hit();
    s.unit(creep).hold();
    assert_eq!(
        s.view(foe).effect_count(EffectId::PACK_HUNTER_MARKED),
        1,
        "new Pack Hunter marks attach during debuff immunity"
    );
}

#[test]
fn lycan_shapeshift_does_not_crit_structures() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, EventKind, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, item, secs};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // COMB-15: Lycan Shapeshift does NOT crit structures.
    let (mut srv15, [lycan15, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(true)
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .level(18)
                .learn(AbilityId::SHAPESHIFT, 3)
                .item(item("item_moon_shard"))
                .item(item("item_moon_shard")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let t1 = srv15
        .find_units(lycan15, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Dire
        })
        .into_iter()
        .min_by_key(|&t| srv15.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let t1_id = srv15.unit_view(t1).id;
    let t1_pos = srv15.unit_view(t1).pos;
    srv15.hero(lycan15).at(t1_pos + Vec2::from_ints(-180, 0));
    srv15.clear_events();
    srv15.hero(lycan15).attack(t1);
    srv15.advance(secs(2.5));
    let max_normal = srv15
        .events_for(lycan15)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == t1_id => Some(amount),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    assert!(max_normal > 10);
    srv15.hero(lycan15).refresh();
    srv15.hero(lycan15).cast(AbilityId::SHAPESHIFT);
    srv15.advance(secs(1.5));
    srv15.clear_events();
    srv15.hero(lycan15).attack(t1);
    srv15.advance(secs(6.0));
    let max_ss = srv15
        .events_for(lycan15)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == t1_id => Some(amount),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    assert!(
        max_ss * 10 <= max_normal * 14,
        "COMB-15: Lycan Shapeshift must not crit structures (normal={max_normal}, ss={max_ss})"
    );
}

#[test]
fn maledict_curses_player_controlled_lycan_wolves() {
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    fn has_ability_damage(
        s: &bota_testkit::TestServer,
        seat: bota_testkit::SeatHandle,
        since: bota_testkit::Checkpoint,
        ability: AbilityId,
        target_id: EntityId,
    ) -> bool {
        s.events_for(seat).since(since).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    amount,
                    ..
                } if target == target_id && ab == ability && amount > 0
            )
        })
    }

    let (mut s, [wd, lycan]) = TestServer::arena_duel_at(HeroId::WITCH_DOCTOR, HeroId::LYCAN, 1200);
    s.hero(wd)
        .level(19)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(lycan)
        .skills(&[(AbilityId::SUMMON_WOLVES, 1)])
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    s.wait_until(secs(1.0), "Lycan wolf spawns", |s| {
        s.view_of(wd)
            .units
            .iter()
            .any(|u| u.team == Team::Dire && u.kind == UnitKind::Summon)
    });
    let (wolf_id, wolf_pos) = s
        .view_of(wd)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Summon)
        .map(|u| (u.id, u.pos))
        .unwrap();
    let mark = s.checkpoint();
    s.hero(wd)
        .cast_on(AbilityId::MALEDICT, wolf_pos)
        .until_cast();
    s.advance(secs(1.1));
    assert!(s.view_of(wd).unit(wolf_id).is_some_and(|u| u.hp > 0));
    assert!(has_ability_damage(
        &s,
        wd,
        mark,
        AbilityId::MALEDICT,
        wolf_id
    ));
}

#[test]
fn lycan_wolf_bite_uses_rank_three_shapeshift_cooldown() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::assert_duration_approx;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [lycan, sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lycan, sven, axe], secs(15.0));
    assert_eq!(s.view(lycan).ability(AbilityId::SHAPESHIFT).level, Some(3));

    s.hero(lycan)
        .cast_on(AbilityId::WOLF_BITE, sven)
        .until_cast();
    assert_duration_approx(
        s.view(lycan)
            .ability_cooldown_remaining(AbilityId::WOLF_BITE),
        secs(85.0),
        ms(100),
        "rank-3 Wolf Bite cooldown matches 85s Shapeshift",
    );
}

/// H2-103: Lycan Pack Hunter bonus damage & heal must NOT proc through Debuff Immunity (BKB).
#[test]
fn lycan_pack_hunter_does_not_proc_through_debuff_immunity() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [lycan, axe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(15),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(15)
            .item("item_black_king_bar"),
    ])
    .immortal_heroes(true)
    .build();

    // Apply initial Pack Hunter mark while enemy is not BKB'd.
    s.hero(lycan).attack(axe).until_hit_on(axe);
    s.hero(lycan).stop();

    // Enemy pops BKB, Lycan drops to 40% HP and attacks once.
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.hero(lycan).set_pools(40, 100);

    let log = s.measure(lycan, |s| {
        s.hero(lycan).attack(axe).until_hit_on(axe);
    });
    assert_eq!(
        log.heals().by(AbilityId::PACK_HUNTER).total(),
        0,
        "Lycan Pack Hunter healed/procced while attacking a Debuff Immune (BKB) target (H2-103)"
    );
}

/// H2-102: Lycan's L25 Wolves BAT talent (`special_bonus_unique_lycan_2`) must NOT reduce Lycan's own BAT
/// (live Dota 7.42a confirmed: Lycan own BAT stays `1.7 -> 1.7`).
#[test]
fn lycan_wolves_bat_talent_does_not_reduce_lycan_own_bat() {
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [lycan, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(25),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let at_before = s.view(lycan).attack_time;
    s.hero(lycan).talent(TalentSlot(6)); // special_bonus_unique_lycan_2
    assert_eq!(
        s.view(lycan).attack_time,
        at_before,
        "Lycan Wolves BAT talent cut Lycan's own attack_time (H2-102)"
    );
}

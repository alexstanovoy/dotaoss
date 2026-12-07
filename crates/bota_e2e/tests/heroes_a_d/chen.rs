//! End-to-end causal tests for Chen.

use bota_core::NeutralKind;
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId as Ab, ControlKind, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor,
    ItemId, SlotId, TalentSlot, Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, dist_units, east, ms, offset, secs,
};

fn persuade(s: &mut TestServer, chen: SeatHandle, target: UnitHandle) {
    s.hero(chen)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, target)
        .until_cast();
    assert_eq!(s.unit_view(target).team, Team::Radiant);
}

#[test]
fn chen_kit_follows_the_6997_slots_and_draft_pool() {
    let (s, [chen, _]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 400);
    assert_eq!(
        &s.view(chen).ability_bar()[..5],
        &[
            Ab::PENITENCE,
            Ab::HOLY_PERSUASION,
            Ab::DIVINE_FAVOR,
            Ab::ZEALOT,
            Ab::HAND_OF_GOD,
        ]
    );
    assert_eq!(s.view(chen).ability_level(Ab::ZEALOT), Some(1));
    let pool = bota_core::draftable_kit(HeroId::CHEN).expect("draft pool");
    assert_eq!(
        pool.basics,
        [Ab::PENITENCE, Ab::HOLY_PERSUASION, Ab::DIVINE_FAVOR]
    );
    assert_eq!(pool.ultimate, Ab::HAND_OF_GOD);
    assert!(bota_core::is_hero_innate(Ab::ZEALOT));
}

#[test]
fn penitence_deals_pure_damage_slows_and_quickens_allied_attackers() {
    let (mut s, [chen, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 780)),
            SeatSpec::radiant(HeroId::AXE).at(offset(ARENA_WEST, 680, 100)),
        ])
        .build();
    s.hero(chen)
        .level(7)
        .learn(Ab::PENITENCE, 4)
        .control(chen, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe).hold();
    s.hero(ally).hold();

    let speed = s.view(foe).move_speed;
    let as_ally0 = s.view(ally).attack_speed;
    let mark = s.checkpoint();
    s.hero(chen).cast_on(Ab::PENITENCE, foe).until_cast();
    s.wait_for_effect(foe, Ef::PENITENCE, secs(1.5));
    assert_eq!(
        s.events_for(chen)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::PENITENCE))
            .amounts(),
        [240]
    );
    assert_eq!(
        s.view(foe).move_speed,
        speed * Fixed::from_int(70) / Fixed::from_int(100)
    );

    s.hero(ally).attack(foe);
    s.wait_for_effect(ally, Ef::PENITENCE_ATTACK_SPEED, secs(1.0));
    assert_eq!(s.view(ally).attack_speed, as_ally0 + 80);
    s.hero(chen).control(ally, ControlKind::Disarm, secs(20.0));
    s.hero(ally).hold();

    s.wait_for_effect_end(foe, Ef::PENITENCE, secs(12.0));
    s.wait_for_effect_end(ally, Ef::PENITENCE_ATTACK_SPEED, secs(1.0));
}

#[test]
fn rank_four_persuasion_takes_the_same_centaur_like_the_b17_control() {
    let (mut s, [chen, _]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 520);
    s.hero(chen).learn(Ab::HOLY_PERSUASION, 4).hold();
    let centaur = s.spawn_demo_neutral_at(chen, NeutralKind::CentaurKhan, east(ARENA_WEST, 220));
    assert_eq!(s.unit_view(centaur).max_hp, 1100);
    let mana0 = s.unit_view(centaur).mana;
    let unrel0 = s.player(chen).unreliable_gold().unwrap();
    let xp0 = s.player(chen).xp;

    persuade(&mut s, chen, centaur);
    let cv = s.unit_view(centaur);
    assert_eq!(cv.owner, Some(SlotId(chen.index() as u8)));
    assert_eq!(cv.max_hp, 450);
    assert_eq!(cv.hp, 450);
    assert_eq!(cv.mana, mana0);
    assert_eq!(s.player(chen).xp, xp0);
    assert!(s.player(chen).unreliable_gold().unwrap() > unrel0);
    assert!(cv.abilities.iter().any(|a| a.id == Ab::ANOINT));
    assert!(cv.abilities.len() <= MAX_ABILITY_SLOTS);
}

#[test]
fn a_persuaded_centaur_pays_its_creep_gold_and_withholds_chens_xp_share() {
    for persuaded in [true, false] {
        let (mut s, [chen, foe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
                SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 520)),
            ])
            .build();
        s.hero(chen)
            .level(7)
            .learn(Ab::HOLY_PERSUASION, 4)
            .control(chen, ControlKind::Disarm, secs(30.0))
            .hold();
        s.hero(foe).item(ItemId::RAPIER).item(ItemId::RAPIER).hold();
        s.start_game();
        let (centaur, cpos) = s.spawn_camp_neutral(chen, NeutralKind::CentaurKhan);
        s.hero(chen).at(east(cpos, -220)).hold();
        // Keep foe away until after persuasion so Centaur Khan's neutral AI doesn't War Stomp interrupt Chen!
        s.hero(foe).at(east(cpos, 1500)).hold();
        if persuaded {
            persuade(&mut s, chen, centaur);
        }
        s.hero(foe).at(east(cpos, 100)).hold();
        if !persuaded {
            s.hero(foe).damage_on(centaur, 1000, DamageKind::Pure);
        } else {
            s.set_unit_hp(centaur, 50);
        }
        let foe_g0 = s.player(foe).unreliable_gold().unwrap();
        let chen_xp0 = s.player(chen).xp;
        let foe_xp0 = s.player(foe).xp;
        s.hero(foe).attack(centaur);
        s.wait_until(secs(3.0), "foe kills Centaur", |s| {
            s.try_unit_view(centaur).is_none()
        });
        let paid = s.player(foe).unreliable_gold().unwrap() - foe_g0;
        assert!(
            (48..=58).contains(&paid),
            "persuaded={persuaded}, paid={paid}"
        );
        let foe_xp_gain = s.player(foe).xp - foe_xp0;
        let chen_xp_gain = s.player(chen).xp - chen_xp0;
        assert!(
            (45..=48).contains(&foe_xp_gain),
            "persuaded={persuaded}, foe_xp_gain={foe_xp_gain}"
        );
        if persuaded {
            assert!(
                chen_xp_gain <= 3,
                "persuaded centaur withholds Chen's 45 XP share (got {chen_xp_gain})"
            );
        } else {
            assert!(
                (45..=48).contains(&chen_xp_gain) && (chen_xp_gain - foe_xp_gain).abs() <= 1,
                "wild centaur splits 45 XP evenly to Chen (chen={chen_xp_gain}, foe={foe_xp_gain})"
            );
        }
    }
}

#[test]
fn a_persuaded_creep_pays_half_its_xp_with_chen_far_away_or_dead() {
    for chen_dead in [false, true] {
        let (mut s, [chen, foe]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 520);
        s.hero(chen).learn(Ab::HOLY_PERSUASION, 4).hold();
        s.hero(foe).item(ItemId::RAPIER).hold();
        let centaur =
            s.spawn_demo_neutral_at(chen, NeutralKind::CentaurKhan, east(ARENA_WEST, 220));
        persuade(&mut s, chen, centaur);
        s.hero(chen).at(east(ARENA_WEST, -4000)).hold();
        if chen_dead {
            s.hero(chen).suicide();
            s.wait_for_death(chen, secs(1.0));
        }
        let __v1 = s.view(foe).pos;
        s.unit(centaur)
            .at(east(__v1, -100))
            .damage(400, DamageKind::Pure);
        let foe_xp0 = s.player(foe).xp;
        s.hero(foe).attack(centaur);
        s.wait_until(secs(2.0), "foe kills persuaded Centaur", |s| {
            s.try_unit_view(centaur).is_none()
        });
        assert_eq!(s.player(foe).xp - foe_xp0, 45);
    }
}

#[test]
fn persuasion_takes_non_creep_hero_summons_and_refuses_creep_heroes() {
    let (mut s, [chen, bm, warlock]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::BEASTMASTER).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::WARLOCK).at(offset(ARENA_WEST, 400, 150)),
        ])
        .build();
    s.hero(chen)
        .level(18)
        .learn(Ab::HOLY_PERSUASION, 4)
        .shard()
        .hold();
    s.hero(bm)
        .level(18)
        .learn(Ab::SUMMON_RAZORBACK, 1)
        .scepter()
        .hold();
    s.hero(warlock)
        .level(6)
        .learn(Ab::CHAOTIC_OFFERING, 1)
        .hold();

    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, offset(ARENA_WEST, 800, 800))
        .until_cast();
    s.advance(secs(0.6));

    let boar = s.find_units(bm, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SUMMON_RAZORBACK))
    })[0];
    let hide = s.find_units(bm, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SUMMON_THUNDERHIDE))
    })[0];
    let golem = s.find_units(warlock, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::CHAOTIC_OFFERING))
    })[0];

    // Regular summon (Razorback Boar) CAN be persuaded.
    s.unit(boar).at(east(ARENA_WEST, 200)).hold();
    persuade(&mut s, chen, boar);
    assert_eq!(s.unit_view(boar).owner, Some(SlotId(chen.index() as u8)));

    // Creep-heroes (Warlock Golem & Thunderhide) are refused!
    for protected in [golem, hide] {
        s.unit(protected).at(east(ARENA_WEST, 220)).hold();
        let m = s.checkpoint();
        s.hero(chen)
            .refresh_hero(true, true)
            .cast_on(Ab::HOLY_PERSUASION, protected);
        s.advance(secs(0.35));
        s.events_for(chen)
            .since(m)
            .casts()
            .by_seat(chen)
            .ability(Ab::HOLY_PERSUASION)
            .assert_none();
        assert_eq!(s.unit_view(protected).team, Team::Dire);
    }
}

#[test]
fn divine_favor_aura_active_and_undispellable() {
    let (mut s, [chen, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::ORACLE).at(east(ARENA_WEST, 1800)),
            SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, 600)),
        ])
        .build();
    s.hero(chen).level(7).learn(Ab::DIVINE_FAVOR, 4).hold();
    s.hero(foe).level(7).learn(Ab::FORTUNES_END, 4).hold();
    s.hero(ally).hold();
    s.advance(ms(150));

    assert!(s.view(ally).has_effect(Ef::DIVINE_FAVOR_AURA));
    assert!(!s.view(foe).has_effect(Ef::DIVINE_FAVOR_AURA));
    let armor0 = s.view(ally).armor;

    s.hero(chen).cast_on(Ab::DIVINE_FAVOR, ally).until_cast();
    assert!(s.view(ally).has_effect(Ef::DIVINE_FAVOR));
    assert_eq!(s.view(ally).armor, armor0 + Fixed::from_int(20));

    // Undispellable by enemy Fortune's End (Basic Dispel on enemy buffs).
    s.hero(foe)
        .at(east(ARENA_WEST, 900))
        .cast_on(Ab::FORTUNES_END, ally)
        .until_cast();
    s.advance(secs(0.6));
    assert!(s.view(ally).has_effect(Ef::DIVINE_FAVOR));

    // Leaving aura radius drops DIVINE_FAVOR_AURA.
    s.hero(ally).at(east(ARENA_WEST, 2500)).hold();
    s.wait_for_effect_end(ally, Ef::DIVINE_FAVOR_AURA, secs(1.0));
}

#[test]
fn the_army_cap_evicts_the_oldest_convert_and_persuasion_respects_levels_ancients_and_heroes() {
    let (mut s, [chen, foe]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 500);
    s.hero(chen)
        .level(12)
        .learn(Ab::HOLY_PERSUASION, 1)
        .control(chen, ControlKind::Disarm, secs(60.0))
        .hold();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(60.0))
        .hold();
    let k1 = s.spawn_demo_neutral_at(chen, NeutralKind::Kobold, offset(ARENA_WEST, 200, 0));
    let k2 = s.spawn_demo_neutral_at(chen, NeutralKind::Kobold, offset(ARENA_WEST, 200, 120));
    s.hero(chen).control(k1, ControlKind::Disarm, secs(60.0));
    s.hero(chen).control(k2, ControlKind::Disarm, secs(60.0));
    persuade(&mut s, chen, k1);
    persuade(&mut s, chen, k2);
    assert!(
        s.try_unit_view(k1).is_none(),
        "rank-1 cap evicts oldest convert"
    );
    assert!(s.try_unit_view(k2).is_some());
    assert_eq!(s.player(chen).kills + s.player(chen).deaths, 0);

    // Level 5 Centaur Khan requires rank 3; Ancient Black Dragon requires Shard; hero refused.
    let centaur =
        s.spawn_demo_neutral_at(chen, NeutralKind::CentaurKhan, offset(ARENA_WEST, 350, 0));
    let dragon =
        s.spawn_demo_neutral_at(chen, NeutralKind::BlackDragon, offset(ARENA_WEST, 350, 140));
    s.hero(chen)
        .control(centaur, ControlKind::Disarm, secs(60.0));
    s.hero(chen)
        .control(dragon, ControlKind::Disarm, secs(60.0));
    s.hero(chen).refresh_hero(true, true);
    let m_ref = s.checkpoint();
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, centaur);
    s.advance(secs(0.3));
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, dragon);
    s.advance(secs(0.3));
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, foe);
    s.advance(secs(0.3));
    s.events_for(chen)
        .since(m_ref)
        .casts()
        .by_seat(chen)
        .ability(Ab::HOLY_PERSUASION)
        .assert_none();

    s.hero(chen)
        .learn(Ab::HOLY_PERSUASION, 3)
        .learn(Ab::HAND_OF_GOD, 1)
        .shard();
    persuade(&mut s, chen, dragon);
    persuade(&mut s, chen, centaur);
    assert!(s.try_unit_view(dragon).is_some() && s.try_unit_view(centaur).is_some());
}

#[test]
fn persuaded_lane_creep_is_controllable_and_midas_refuses_persuaded_only() {
    let (mut s, [chen, foe]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 300);
    s.hero(chen).learn(Ab::HOLY_PERSUASION, 1).hold();
    s.hero(foe).item(ItemId::HAND_OF_MIDAS).hold();

    let lane = s.spawn_demo_lane_creep(
        chen,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 200),
    );
    persuade(&mut s, chen, lane);
    assert_eq!(s.unit_view(lane).owner, Some(SlotId(chen.index() as u8)));
    let dest = offset(ARENA_WEST, 200, 300);
    s.unit(lane).move_to(dest);
    s.advance(secs(0.5));
    assert!(s.unit_view(lane).pos.y > ARENA_WEST.y + Fixed::from_int(30));

    // Midas refuses enemy persuaded creep, succeeds on wild neutral creep!
    let tame = s.spawn_demo_neutral_at(chen, NeutralKind::Kobold, east(ARENA_WEST, 150));
    let wild = s.spawn_demo_neutral_at(chen, NeutralKind::Kobold, east(ARENA_WEST, 250));
    s.hero(chen).control(tame, ControlKind::Disarm, secs(30.0));
    s.hero(chen).control(wild, ControlKind::Disarm, secs(30.0));
    persuade(&mut s, chen, tame);
    s.hero(foe).use_item_on(ItemId::HAND_OF_MIDAS, tame);
    s.advance(secs(0.35));
    assert!(s.try_unit_view(tame).is_some());
    assert!(s.view(foe).item_ready(ItemId::HAND_OF_MIDAS));
    s.hero(foe).use_item_on(ItemId::HAND_OF_MIDAS, wild);
    s.wait_until(secs(1.0), "Midas kills wild creep", |s| {
        s.try_unit_view(wild).is_none()
    });
}

#[test]
fn hand_of_god_global_heal_and_scepter_debuff_immunity_channel() {
    let (mut s, [chen, foe, near, far]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 500)),
            SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, 400)),
            SeatSpec::radiant(HeroId::AXE).at(offset(ARENA_WEST, -2500, -2500)),
        ])
        .build();
    s.hero(chen)
        .level(18)
        .learn(Ab::HOLY_PERSUASION, 1)
        .learn(Ab::HAND_OF_GOD, 3)
        .scepter()
        .hold();
    let kobold = s.spawn_demo_neutral_at(chen, NeutralKind::Kobold, east(ARENA_WEST, 200));
    persuade(&mut s, chen, kobold);

    s.set_hp(far, 10);
    s.set_hp(foe, 10);
    let __v1 = s.unit_view(kobold).hp;
    s.set_unit_hp(kobold, 10);

    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(secs(0.8));
    assert!(s.view(far).hp >= 400);
    assert!(s.view(far).has_effect(Ef::HAND_OF_GOD));
    assert!(!s.view(far).has_effect(Ef::HAND_OF_GOD_SCEPTER));
    assert!(s.view(near).has_effect(Ef::HAND_OF_GOD_SCEPTER));
    assert!(s.view(near).is_debuff_immune());
    assert!(s.unit_view(kobold).hp > 10);
    assert!(s.view(foe).hp < 100);
    assert!(!s.view(foe).has_effect(Ef::HAND_OF_GOD));

    s.wait_for_effect_end(near, Ef::HAND_OF_GOD_SCEPTER, secs(7.5));
}

#[test]
fn zealot_bonuses_anoint_exclusivity_raise_recall_late_wave_and_dominator() {
    // 1. Every convert gets Zealot damage_pct (5% + 2%/lvl, +12% L15R); ONLY Anointed gets flat damage (2/lvl, +25% L10L).
    let (mut s, [chen, _]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 2500);
    s.hero(chen)
        .level(10)
        .learn(Ab::HOLY_PERSUASION, 2)
        .control(chen, ControlKind::Disarm, secs(60.0))
        .hold();
    let k1 = s.spawn_demo_neutral_at(chen, NeutralKind::Kobold, offset(ARENA_WEST, 200, 0));
    let k2 = s.spawn_demo_neutral_at(chen, NeutralKind::Kobold, offset(ARENA_WEST, 200, 120));
    s.hero(chen).control(k1, ControlKind::Disarm, secs(60.0));
    s.hero(chen).control(k2, ControlKind::Disarm, secs(60.0));
    let base_dmg = s.unit_view(k1).attack_damage;
    persuade(&mut s, chen, k1);
    persuade(&mut s, chen, k2);
    let convert_dmg = s.unit_view(k1).attack_damage;
    assert!(
        convert_dmg > base_dmg,
        "Zealot +25% base dmg: {base_dmg} -> {convert_dmg}"
    );
    assert_eq!(s.unit_view(k2).attack_damage, convert_dmg);

    s.unit(k1).cast(Ab::ANOINT).until_cast();
    assert!(s.unit_view(k1).has_effect(Ef::ANOINT));
    assert_eq!(s.unit_view(k1).attack_damage, convert_dmg + 20);
    assert_eq!(s.unit_view(k2).attack_damage, convert_dmg);

    // Anointing k2 transfers Anoint off k1 (one Anointed Zealot at a time).
    s.unit(k2).cast(Ab::ANOINT).until_cast();
    assert!(!s.unit_view(k1).has_effect(Ef::ANOINT));
    assert!(s.unit_view(k2).has_effect(Ef::ANOINT));
    assert_eq!(s.unit_view(k1).attack_damage, convert_dmg);
    assert_eq!(s.unit_view(k2).attack_damage, convert_dmg + 20);

    // Talents L10L (slot 0: +25% flat -> 25) and L15R (slot 3: +12% pct).
    s.hero(chen)
        .level(15)
        .talent(TalentSlot(0))
        .talent(TalentSlot(3));
    assert!(s.unit_view(k2).attack_damage > s.unit_view(k1).attack_damage + 20);

    // 2. Zealot raises starter melee creep, refuses while alive, raises fallen anointed Kobold within army cap!
    let (mut s2, [c2, _]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 2500);
    c2_zealot_lifecycle(&mut s2, c2);

    // 3. Persuasion on Chen himself recalls converts on 3s cooldown (refused on other allies).
    let (mut s3, [c3, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 2500)),
            SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, -500)),
        ])
        .build();
    s3.hero(c3).level(5).learn(Ab::HOLY_PERSUASION, 4).hold();
    let k3 = s3.spawn_demo_neutral_at(c3, NeutralKind::Kobold, east(ARENA_WEST, 200));
    persuade(&mut s3, c3, k3);
    s3.hero(c3).refresh_hero(true, true);
    let m_ally = s3.checkpoint();
    s3.hero(c3).cast_on(Ab::HOLY_PERSUASION, ally);
    s3.advance(secs(0.3));
    s3.events_for(c3)
        .since(m_ally)
        .casts()
        .by_seat(c3)
        .ability(Ab::HOLY_PERSUASION)
        .assert_none();
    s3.unit(k3).at(east(ARENA_WEST, 2500)).hold();
    s3.hero(c3).cast_on(Ab::HOLY_PERSUASION, c3).until_cast();
    let cd = s3.ticks_to_dur(s3.view(c3).ability(Ab::HOLY_PERSUASION).cooldown_left);
    assert!(
        cd > secs(2.7) && cd <= secs(3.0),
        "self-recall CD 3s, got {cd:?}"
    );
    assert!(s3.unit_view(k3).has_effect(Ef::HOLY_PERSUASION_TELEPORT));
    s3.wait_until(secs(3.5), "convert recalled to Chen", |s| {
        dist_units(s.unit_view(k3).pos, s.view(c3).pos) <= 300
    });

    // 4. Dominated creep via Helm of the Dominator gets Zealot, Anoint, Divine Favor, Hand of God, and Recall!
    let (mut s4, [c4, _]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 2500);
    s4.hero(c4)
        .level(12)
        .learn(Ab::HOLY_PERSUASION, 4)
        .learn(Ab::DIVINE_FAVOR, 1)
        .learn(Ab::HAND_OF_GOD, 3)
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .hold();
    let dk = s4.spawn_demo_neutral_at(c4, NeutralKind::Kobold, east(ARENA_WEST, 200));
    let base_dk_dmg = s4.unit_view(dk).attack_damage;
    s4.hero(c4).use_item_on(ItemId::HELM_OF_THE_DOMINATOR, dk);
    s4.advance(ms(150));
    assert_eq!(s4.unit_view(dk).team, Team::Radiant);
    assert!(s4.unit_view(dk).attack_damage > base_dk_dmg);
    s4.unit(dk).cast(Ab::ANOINT).until_cast();
    assert!(s4.unit_view(dk).has_effect(Ef::ANOINT));
    s4.hero(c4).cast_on(Ab::DIVINE_FAVOR, c4).until_cast();
    assert!(s4.unit_view(dk).has_effect(Ef::DIVINE_FAVOR));
    let __v1 = s4.unit_view(dk).hp;
    s4.set_unit_hp(dk, 10);
    s4.hero(c4).cast(Ab::HAND_OF_GOD).until_cast();
    assert!(s4.unit_view(dk).hp > 10);
    s4.unit(dk).at(east(ARENA_WEST, 2500)).hold();
    s4.hero(c4)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, c4)
        .until_cast();
    s4.wait_until(secs(3.5), "dominated creep recalled to Chen", |s| {
        dist_units(s.unit_view(dk).pos, s.view(c4).pos) <= 300
    });
}

fn c2_zealot_lifecycle(s: &mut TestServer, chen: SeatHandle) {
    s.hero(chen).level(6).learn(Ab::HOLY_PERSUASION, 1).hold();
    // Starter Zealot is a melee lane creep; refused while alive.
    s.hero(chen).cast(Ab::ZEALOT).until_cast();
    let starter = s.find_units(chen, |u| u.effects.iter().any(|e| e.id == Ef::ANOINT));
    assert_eq!(starter.len(), 1);
    assert_eq!(s.unit_view(starter[0]).kind, UnitKind::CreepMelee);
    s.hero(chen)
        .control(starter[0], ControlKind::Disarm, secs(60.0));
    s.unit(starter[0]).hold();
    let m_z1 = s.checkpoint();
    s.hero(chen).refresh_hero(true, true).cast(Ab::ZEALOT);
    s.advance(secs(0.3));
    s.events_for(chen)
        .since(m_z1)
        .casts()
        .by_seat(chen)
        .ability(Ab::ZEALOT)
        .assert_none();

    // Persuade + anoint Kobold, kill it -> Zealot raises a new Anointed Kobold with 400 + 50*6 = 700 max HP!
    let k = s.spawn_demo_neutral_at(chen, NeutralKind::Kobold, east(ARENA_WEST, 200));
    s.hero(chen).control(k, ControlKind::Disarm, secs(30.0));
    persuade(s, chen, k);
    s.unit(k).cast(Ab::ANOINT).until_cast();
    let m_z2 = s.checkpoint();
    s.hero(chen).refresh_hero(true, true).cast(Ab::ZEALOT);
    s.advance(secs(0.3));
    s.events_for(chen)
        .since(m_z2)
        .casts()
        .by_seat(chen)
        .ability(Ab::ZEALOT)
        .assert_none();
    s.kill_unit(k);
    s.wait_until(secs(1.0), "anointed Kobold dies", |s| {
        s.try_unit_view(k).is_none()
    });

    // Persuade a second Kobold (fills rank-1 cap) then cast Zealot -> raises anointed Kobold & stays within cap 1!
    let k2 = s.spawn_demo_neutral_at(chen, NeutralKind::Kobold, offset(ARENA_WEST, 200, 120));
    s.hero(chen).control(k2, ControlKind::Disarm, secs(30.0));
    persuade(s, chen, k2);
    s.hero(chen).cast(Ab::ZEALOT).until_cast();
    assert!(
        s.try_unit_view(k2).is_none(),
        "raising Zealot evicts excess convert to respect cap"
    );
    let raised = s.find_units(chen, |u| u.effects.iter().any(|e| e.id == Ef::ANOINT));
    assert_eq!(raised.len(), 1);
    assert_ne!(raised[0].id(), k.id());
    assert_eq!(
        s.unit_view(raised[0]).neutral_creep,
        Some(NeutralKind::Kobold.id())
    );
    assert_eq!(s.unit_view(raised[0]).max_hp, 700);
    let cd = s.ticks_to_dur(s.view(chen).ability(Ab::ZEALOT).cooldown_left);
    assert!(
        cd > secs(50.0) && cd <= secs(54.0),
        "L6 Zealot CD ~54s, got {cd:?}"
    );
}

#[test]
fn a_wave_creep_anointed_and_fallen_rises_with_its_kind_and_tier() {
    let (mut s, [chen, _]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 2500);
    s.hero(chen).level(12).learn(Ab::HOLY_PERSUASION, 4).hold();
    let creep = s.spawn_demo_lane_creep(
        chen,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Super,
        east(ARENA_WEST, 200),
    );
    persuade(&mut s, chen, creep);
    s.unit(creep).cast(Ab::ANOINT).until_cast();
    assert!(s.unit_view(creep).has_effect(Ef::ANOINT));
    s.kill_unit(creep);
    s.wait_until(secs(1.0), "anointed super creep dies", |s| {
        s.try_unit_view(creep).is_none()
    });

    s.hero(chen).cast(Ab::ZEALOT).until_cast();
    let raised = s.find_units(chen, |u| u.effects.iter().any(|e| e.id == Ef::ANOINT))[0];
    assert_ne!(raised.id(), creep.id());
    assert_eq!(s.unit_view(raised).kind, UnitKind::CreepMelee);
    assert_eq!(s.unit_view(raised).creep_tier, Some(CreepTier::Super));
}

#[test]
fn persuasion_cannot_retake_helm_of_the_overlord_creep_hero() {
    let (mut s, [chen, foe]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::PUDGE, 400);
    s.hero(chen)
        .level(12)
        .learn(Ab::HOLY_PERSUASION, 4)
        .shard()
        .hold();
    s.hero(foe).item(ItemId::HELM_OF_THE_OVERLORD).hold();
    let wildkin = s.spawn_demo_neutral_at(chen, NeutralKind::Wildkin, east(ARENA_WEST, 200));
    let base_rank = s.unit_view(wildkin).abilities[0].level;

    s.hero(foe)
        .use_item_on(ItemId::HELM_OF_THE_OVERLORD, wildkin);
    s.advance(ms(150));
    assert!(s.unit_view(wildkin).max_hp >= 1800);
    if let Some(r) = base_rank {
        assert_eq!(s.unit_view(wildkin).abilities[0].level, Some(r + 1));
    }

    let m_ov = s.checkpoint();
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, wildkin);
    s.advance(secs(0.35));
    s.events_for(chen)
        .since(m_ov)
        .casts()
        .by_seat(chen)
        .ability(Ab::HOLY_PERSUASION)
        .assert_none();
    assert!(s.try_unit_view(wildkin).is_some());
    assert!(s.unit_view(wildkin).max_hp >= 1800);
    assert_eq!(s.unit_view(wildkin).team, Team::Dire);
}

#[test]
fn chen_unsummons_remote_kobold_and_refills_dark_troll_mana_on_persuade() {
    use bota_client_core::IssuedOrder;
    use bota_core::NeutralKind;
    use bota_proto::AbilityId as Ab;
    use bota_proto::DamageKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::SlotId;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 2. Chen unsummons remote Kobold Soldier past 3s damage lockout; refills Dark Troll Summoner mana on persuade.
    {
        let (mut sc, [chen, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::CHEN).learn(Ab::HOLY_PERSUASION, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
            ])
            .build();
        let fountain = sc.view(chen).pos;
        let (kobold, kpos) = sc.spawn_camp_neutral(chen, NeutralKind::KoboldTunneler);
        sc.hero(chen).at(kpos + Vec2::from_ints(0, 175)).stop();
        sc.hero(chen)
            .cast_on(Ab::HOLY_PERSUASION, kobold)
            .until_cast();
        sc.wait_until(secs(1.5), "Kobold persuaded", |s| {
            s.unit_view(kobold).owner == Some(SlotId(0))
        });
        sc.unit(kobold).at(ARENA).stop();
        sc.hero(chen).at(fountain).stop();
        sc.advance(secs(3.5));
        sc.hero(chen).refresh_hero(true, true);
        assert!(
            !sc.view(chen)
                .pos
                .within(sc.unit_view(kobold).pos, Fixed::from_int(1000))
        );
        sc.hero(chen)
            .cast_on(Ab::HOLY_PERSUASION, kobold)
            .until_cast();
        sc.wait_for_unit_gone(kobold, secs(1.2));
    }
    {
        let (mut st, [chen, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::CHEN)
                    .level(9)
                    .learn(Ab::HOLY_PERSUASION, 4),
                SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
            ])
            .build();
        st.start_game();
        let (troll, tpos) = st.spawn_camp_neutral(chen, NeutralKind::DarkTrollWarlord);
        st.hero(chen).at(tpos + Vec2::from_ints(0, 155)).stop();
        let troll_id = st
            .view_of(chen)
            .units()
            .find(|u| u.neutral_creep == Some(NeutralKind::DarkTrollWarlord.id()))
            .expect("Chen sees Dark Troll")
            .id;
        st.step_issued(
            chen,
            &[IssuedOrder::hero(Order::Cheat {
                cheat: bota_proto::Cheat::Damage {
                    target: Target::Unit(troll_id),
                    amount: 600,
                    kind: DamageKind::Pure,
                },
            })],
        );
        st.wait_until(secs(2.5), "Dark Troll casts Raise Dead", |s| {
            s.unit_view(troll).max_mana - s.unit_view(troll).mana >= 30
        });
        st.hero(chen)
            .cast_on(Ab::HOLY_PERSUASION, troll)
            .until_cast();
        st.wait_until(secs(1.0), "Chen persuades Dark Troll", |s| {
            s.unit_view(troll).owner == Some(SlotId(0))
        });
        assert_eq!(st.unit_view(troll).mana, st.unit_view(troll).max_mana);
    }
}

#[test]
fn chen_persuaded_fell_spirit_vex_waits_for_its_projectile_to_arrive() {
    use bota_core::NeutralAbility;
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [chen, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::HOLY_PERSUASION, 1),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8380, 5000)),
        ])
        .build();
    let creep = s.spawn_demo_neutral_at(
        chen,
        NeutralKind::FelBeast,
        ARENA_WEST + Vec2::from_ints(90, 0),
    );
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, creep)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Fel Beast persuaded", |srv| {
        srv.unit_view(creep).team == Team::Radiant
    });
    s.unit(creep).stop();
    let vex = NeutralAbility::Vex.id();
    s.unit(creep)
        .cast_on(vex, sven)
        .until_cast_within(secs(1.0));
    let control = s.view(sven).statuses.bits & (StatusFlags::SILENCED | StatusFlags::DISARMED);
    assert_eq!(
        control, 0,
        "Vex cannot disable distant target on launch tick"
    );
}

#[test]
fn chen_persuaded_harpy_scout_take_off_grants_flying_movement() {
    use bota_core::NeutralAbility;
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;
    fn persuade_neutral(
        s: &mut TestServer,
        chen: SeatHandle,
        kind: NeutralKind,
    ) -> bota_testkit::UnitHandle {
        s.hero(chen).level(6).learn(AbilityId::HOLY_PERSUASION, 1);
        let unit = s.spawn_demo_neutral_at(chen, kind, east(ARENA_WEST, 90));
        s.hero(chen)
            .cast_on(AbilityId::HOLY_PERSUASION, unit)
            .until_cast();
        s.wait_until(secs(1.0), "Holy Persuasion converts neutral", |s| {
            s.unit_view(unit).team == Team::Radiant
        });
        s.unit(unit).stop();
        unit
    }

    let (mut s, [chen, _sven]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::SVEN, 380);
    let scout = persuade_neutral(&mut s, chen, NeutralKind::HarpyScout);
    let take_off = NeutralAbility::TakeOff.id();
    s.unit(scout).cast(take_off).until_cast();
    s.advance(secs(1.0));
    assert!(s.unit_view(scout).has_status(StatusFlags::FLYING_MOVEMENT));
}

#[test]
fn chen_persuaded_harpy_scout_take_off_spends_mana_over_time() {
    use bota_core::NeutralAbility;
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;
    fn persuade_neutral(
        s: &mut TestServer,
        chen: SeatHandle,
        kind: NeutralKind,
    ) -> bota_testkit::UnitHandle {
        s.hero(chen).level(6).learn(AbilityId::HOLY_PERSUASION, 1);
        let unit = s.spawn_demo_neutral_at(chen, kind, east(ARENA_WEST, 90));
        s.hero(chen)
            .cast_on(AbilityId::HOLY_PERSUASION, unit)
            .until_cast();
        s.wait_until(secs(1.0), "Holy Persuasion converts neutral", |s| {
            s.unit_view(unit).team == Team::Radiant
        });
        s.unit(unit).stop();
        unit
    }

    let (mut s, [chen, _sven]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::SVEN, 380);
    let scout = persuade_neutral(&mut s, chen, NeutralKind::HarpyScout);
    let take_off = NeutralAbility::TakeOff.id();
    s.unit(scout).cast(take_off).until_cast();
    s.advance(secs(1.0));
    let mp0 = s.unit_view(scout).mana;
    s.advance(secs(2.0));
    assert!(s.unit_view(scout).mana < mp0);
}

/// S10-25: Chen L25 talent Hand of God applies a Strong Dispel removing stuns from allies.
#[test]
fn chen_l25_hand_of_god_applies_strong_dispel_removing_stuns() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::TalentSlot;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [chen, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST + Vec2::from_ints(0, 400))
                .level(25)
                .learn(AbilityId::HAND_OF_GOD, 1)
                .talent(TalentSlot(7)),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .level(7)
                .learn(AbilityId::EARTH_SPIKE, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[chen, axe, lion], secs(15.0));

    s.hero(lion).face_toward(axe);
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, axe)
        .until_cast();
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.5));

    s.hero(chen).cast(AbilityId::HAND_OF_GOD).until_cast();
    s.advance(secs(0.5));
    assert!(!s.view(axe).is_stunned());
}

/// S10-26: Chen Scepter Hand of God does not grant Debuff Immunity to Chen himself.
#[test]
fn chen_scepter_hand_of_god_does_not_make_chen_himself_debuff_immune() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [chen, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST)
                .level(6)
                .scepter()
                .learn(AbilityId::HAND_OF_GOD, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[chen, lion], secs(15.0));

    s.hero(chen).cast(AbilityId::HAND_OF_GOD).until_cast();
    s.wait_for_status(chen, StatusFlags::CHANNELLING, secs(0.8));
    s.advance(ms(170));
    assert!(!s.view(chen).has_effect(EffectId::HAND_OF_GOD_SCEPTER));
    assert!(!s.view(chen).has_status(StatusFlags::DEBUFF_IMMUNE));
}

/// S10-27: Chen Hand of God heals banished/hidden allies (under Shadow Demon Disruption).
#[test]
fn chen_hand_of_god_heals_banished_allies() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [chen, axe, sd]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::HAND_OF_GOD, 3),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_DEMON)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .learn(AbilityId::DISRUPTION, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[chen, axe, sd], secs(15.0));

    s.hero(axe).set_pools(30, 100);
    let hp_before = s.view(axe).hp;
    s.hero(sd).face_toward(axe);
    s.hero(sd).cast_on(AbilityId::DISRUPTION, axe).until_cast();
    s.wait_for_status(axe, StatusFlags::OUT_OF_GAME, secs(1.0));

    s.hero(chen).cast(AbilityId::HAND_OF_GOD).until_cast();
    s.wait_for_status_end(axe, StatusFlags::OUT_OF_GAME, secs(3.5));
    let expected = (hp_before + 600).min(s.view(axe).max_hp);
    assert!(s.view(axe).hp >= expected);
}

/// S10-28: Chen starts with a melee lane creep as Anointed Zealot summonable at match start.
#[test]
fn chen_starts_with_anointed_zealot_summonable_at_match_start() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [chen, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(800, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[chen, axe], secs(15.0));

    s.hero(chen).cast(AbilityId::ZEALOT).until_cast();
    s.advance(secs(0.85));
    let chen_id = s.view(chen).id;
    assert!(s.view_of(chen).units().any(|u| {
        u.team == Team::Radiant
            && u.owner == Some(SlotId(0))
            && u.id != chen_id
            && u.kind != UnitKind::Courier
    }));
}

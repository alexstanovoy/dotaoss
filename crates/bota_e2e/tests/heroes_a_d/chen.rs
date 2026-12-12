//! End-to-end causal tests for Chen.

use bota_core::{NeutralAbility, NeutralKind};
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId as Ab, ControlKind, CreepTier, DamageKind, EffectId as Ef, HeroId, Inflictor, ItemId,
    SlotId, StatusFlags, TalentSlot, Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle, arena_east,
    arena_offset, dist_units, east, offset,
};

use crate::support::{
    ab_hits, assert_cast_on_refused, assert_cast_refused, duel, fx, pduel, pvs_pudge, vs_pudge,
};

fn chen(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::CHEN, dx, lvl, skills)
}

fn persuade(s: &mut TestServer, chen: SeatHandle, target: UnitHandle) {
    s.hero(chen)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, target)
        .until_cast();
    assert_eq!(s.unit_view(target).team, Team::Radiant);
}

fn persuade_neutral(s: &mut TestServer, chen: SeatHandle, kind: NeutralKind) -> UnitHandle {
    s.hero(chen).level(6).learn(Ab::HOLY_PERSUASION, 1);
    let unit = s.spawn_demo_neutral_at(chen, kind, arena_east(90));
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, unit).until_cast();
    s.wait_until(1.s(), "persuaded", |s| {
        s.unit_view(unit).team == Team::Radiant
    });
    s.unit(unit).stop();
    unit
}

fn anointed(s: &TestServer, chen: SeatHandle) -> Vec<UnitHandle> {
    s.find_units(chen, |u| u.effects.iter().any(|e| e.id == Ef::ANOINT))
}

#[test]
fn chen_kit_follows_the_6997_slots_and_draft_pool() {
    let (s, [c, _]) = chen(400, 1, &[]);
    let bar = [
        Ab::PENITENCE,
        Ab::HOLY_PERSUASION,
        Ab::DIVINE_FAVOR,
        Ab::ZEALOT,
        Ab::HAND_OF_GOD,
    ];
    assert_eq!(&s.view(c).ability_bar()[..5], &bar);
    assert_eq!(s.view(c).ability_level(Ab::ZEALOT), Some(1));
    let pool = bota_core::draftable_kit(HeroId::CHEN).unwrap();
    assert_eq!(
        pool.basics,
        [Ab::PENITENCE, Ab::HOLY_PERSUASION, Ab::DIVINE_FAVOR]
    );
    assert_eq!(pool.ultimate, Ab::HAND_OF_GOD);
    assert!(bota_core::is_hero_innate(Ab::ZEALOT));
}

#[test]
fn penitence_deals_pure_damage_slows_and_quickens_allied_attackers() {
    let (mut s, [c, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(Ab::PENITENCE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(780).held(),
        Seat::rad(HeroId::AXE).at(arena_offset(680, 100)).held(),
    ])
    .build();

    let (speed, as0) = (s.view(foe).move_speed, s.view(ally).attack_speed);
    let m = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::PENITENCE, foe)
        .until_effect(foe, Ef::PENITENCE);
    assert_eq!(ab_hits(&s, c, m, foe, Ab::PENITENCE), [240]);
    assert_eq!(s.view(foe).move_speed, speed * fx(70) / fx(100));

    s.hero(ally)
        .attack(foe)
        .until_effect(ally, Ef::PENITENCE_ATTACK_SPEED);
    assert_eq!(s.view(ally).attack_speed, as0 + 80);
    s.hero(c).control(ally, ControlKind::Disarm, 20.s());
    s.hero(ally).hold();

    s.wait_for_effect_end(foe, Ef::PENITENCE, 12.s());
    s.wait_effect_end(ally, Ef::PENITENCE_ATTACK_SPEED);
}

#[test]
fn rank_four_persuasion_takes_the_same_centaur_like_the_b17_control() {
    let (mut s, [c, _]) = chen(520, 1, &[(Ab::HOLY_PERSUASION, 4)]);
    let centaur = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(220));
    assert_eq!(s.unit_view(centaur).max_hp, 1100);
    let (mana0, unrel0, xp0) = (
        s.unit_view(centaur).mana,
        s.player(c).unreliable_gold().unwrap(),
        s.player(c).xp,
    );

    persuade(&mut s, c, centaur);
    let cv = s.unit_view(centaur);
    assert_eq!(
        (cv.owner, cv.max_hp, cv.hp, cv.mana),
        (Some(SlotId(c.index() as u8)), 450, 450, mana0)
    );
    assert_eq!(s.player(c).xp, xp0);
    assert!(s.player(c).unreliable_gold().unwrap() > unrel0);
    assert!(
        cv.abilities.iter().any(|a| a.id == Ab::ANOINT) && cv.abilities.len() <= MAX_ABILITY_SLOTS
    );
}

#[test]
fn a_persuaded_centaur_pays_its_creep_gold_and_withholds_chens_xp_share() {
    for persuaded in [true, false] {
        // The foe stands west of the Large camp's spawn box east of the arena, or it never spawns.
        let (mut s, [c, foe]) = chen(250, 7, &[(Ab::HOLY_PERSUASION, 4)]);
        s.hero(c).control(c, ControlKind::Disarm, 60.s());
        s.hero(foe).items(&[ItemId::RAPIER; 2]);
        s.start_game();
        let (centaur, cpos) = s.spawn_camp_neutral(c, NeutralKind::CentaurKhan);
        s.hero(c).at(east(cpos, -220)).hold();
        s.hero(foe).at(east(cpos, 1500)).hold();
        if persuaded {
            persuade(&mut s, c, centaur);
        }
        s.hero(foe).at(east(cpos, 100)).hold();
        if persuaded {
            s.set_unit_hp(centaur, 50);
        } else {
            s.hero(foe).damage_on(centaur, 1000, DamageKind::Pure);
        }
        let start = s.game_time();
        let (g0, cxp0, fxp0) = (
            s.player(foe).unreliable_gold().unwrap(),
            s.player(c).xp,
            s.player(foe).xp,
        );
        s.hero(foe).attack(centaur);
        s.wait_gone(centaur);
        let (paid, fxp, cxp) = (
            s.player(foe).unreliable_gold().unwrap() - g0,
            s.player(foe).xp - fxp0,
            s.player(c).xp - cxp0,
        );
        // Centaur Conqueror pays 49..54 unreliable gold. Halve its 90 XP,
        // subtracting the passive XP shared by both heroes (first at 1s, then every 1.2s).
        assert!((49..=54).contains(&paid));
        let passive = if persuaded { cxp } else { cxp - 45 };
        assert_eq!(fxp, 45 + passive);
        let elapsed = (s.game_time() - start).as_nanos();
        let period = 1_200_000_000;
        assert!(((elapsed / period) as i32..=elapsed.div_ceil(period) as i32).contains(&passive));
    }
}

#[test]
fn a_persuaded_creep_pays_half_its_xp_with_chen_far_away_or_dead() {
    for chen_dead in [false, true] {
        let (mut s, [c, foe]) = chen(520, 1, &[(Ab::HOLY_PERSUASION, 4)]);
        s.hero(foe).item(ItemId::RAPIER);
        let centaur = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(220));
        persuade(&mut s, c, centaur);
        s.hero(c).at(arena_east(-4000)).hold();
        if chen_dead {
            s.hero(c).suicide();
            s.wait_death(c);
        }
        let fpos = s.view(foe).pos;
        s.unit(centaur)
            .at(east(fpos, -100))
            .damage(400, DamageKind::Pure);
        let fxp0 = s.player(foe).xp;
        s.hero(foe).attack(centaur);
        s.wait_gone(centaur);
        assert_eq!(s.player(foe).xp - fxp0, 45);
    }
}

#[test]
fn persuasion_takes_non_creep_hero_summons_and_refuses_creep_heroes() {
    let (mut s, [c, bm, warlock]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(18)
            .learn(Ab::HOLY_PERSUASION, 4)
            .shard()
            .held(),
        Seat::dire(HeroId::BEASTMASTER)
            .east(400)
            .level(18)
            .learn(Ab::SUMMON_RAZORBACK, 1)
            .scepter()
            .held(),
        Seat::dire(HeroId::WARLOCK)
            .at(arena_offset(400, 150))
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1)
            .held(),
    ])
    .build();

    s.hero(bm)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_offset(800, 800))
        .until_cast();
    s.advance(0.6.s());

    let by = |owner, ab| s.find_units(owner, |u| u.summoned_by == Some(Inflictor::Ability(ab)))[0];
    let (boar, hide, golem) = (
        by(bm, Ab::SUMMON_RAZORBACK),
        by(bm, Ab::SUMMON_THUNDERHIDE),
        by(warlock, Ab::CHAOTIC_OFFERING),
    );

    s.unit(boar).at(arena_east(200)).hold();
    persuade(&mut s, c, boar);
    assert_eq!(s.unit_view(boar).owner, Some(SlotId(c.index() as u8)));

    // Creep-heroes (Warlock Golem & Thunderhide) are refused.
    for protected in [golem, hide] {
        s.unit(protected).at(arena_east(220)).hold();
        s.hero(c).refresh_hero(true, true);
        assert_cast_on_refused(&mut s, c, Ab::HOLY_PERSUASION, protected, 0.35.s());
        assert_eq!(s.unit_view(protected).team, Team::Dire);
    }
}

#[test]
fn divine_favor_aura_active_and_undispellable() {
    let (mut s, [c, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(Ab::DIVINE_FAVOR, 4)
            .held(),
        Seat::dire(HeroId::ORACLE)
            .east(1800)
            .level(7)
            .learn(Ab::FORTUNES_END, 4)
            .held(),
        Seat::rad(HeroId::AXE).east(600).held(),
    ])
    .build();
    s.wait_effect(ally, Ef::DIVINE_FAVOR_AURA);
    s.expect_no_effect(foe, Ef::DIVINE_FAVOR_AURA);
    let armor0 = s.view(ally).armor;

    s.hero(c).cast_on(Ab::DIVINE_FAVOR, ally).until_cast();
    s.expect_effect(ally, Ef::DIVINE_FAVOR);
    assert_eq!(s.view(ally).armor, armor0 + fx(20));

    // Undispellable by enemy Fortune's End; leaving aura radius drops DIVINE_FAVOR_AURA.
    s.hero(foe)
        .at(arena_east(900))
        .cast_on(Ab::FORTUNES_END, ally)
        .until_cast();
    s.advance(0.6.s());
    s.expect_effect(ally, Ef::DIVINE_FAVOR);
    s.hero(ally).at(arena_east(2500)).hold();
    s.wait_effect_end(ally, Ef::DIVINE_FAVOR_AURA);
}

#[test]
fn the_army_cap_evicts_the_oldest_convert_and_persuasion_respects_levels_ancients_and_heroes() {
    let (mut s, [c, foe]) = pvs_pudge(HeroId::CHEN, 500, 12, &[(Ab::HOLY_PERSUASION, 1)]);
    let k1 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(200, 120));
    s.hero(c)
        .control(k1, ControlKind::Disarm, 60.s())
        .control(k2, ControlKind::Disarm, 60.s());
    persuade(&mut s, c, k1);
    persuade(&mut s, c, k2);
    assert!(s.try_unit_view(k1).is_none() && s.try_unit_view(k2).is_some());
    assert_eq!(s.player(c).kills + s.player(c).deaths, 0);

    // Level 5 Centaur requires rank 3; Ancient Black Dragon requires Shard; hero refused.
    let centaur = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(350));
    let dragon = s.spawn_demo_neutral_at(c, NeutralKind::BlackDragon, arena_offset(350, 140));
    s.hero(c)
        .control(centaur, ControlKind::Disarm, 60.s())
        .control(dragon, ControlKind::Disarm, 60.s())
        .refresh_hero(true, true);
    for t in [centaur, dragon] {
        assert_cast_on_refused(&mut s, c, Ab::HOLY_PERSUASION, t, 0.3.s());
    }
    assert_cast_on_refused(&mut s, c, Ab::HOLY_PERSUASION, foe, 0.3.s());

    s.hero(c)
        .skills(&[(Ab::HOLY_PERSUASION, 3), (Ab::HAND_OF_GOD, 1)])
        .shard();
    persuade(&mut s, c, dragon);
    persuade(&mut s, c, centaur);
    assert!(s.try_unit_view(dragon).is_some() && s.try_unit_view(centaur).is_some());
}

#[test]
fn persuaded_lane_creep_is_controllable_and_midas_refuses_persuaded_only() {
    let (mut s, [c, foe]) = chen(300, 1, &[(Ab::HOLY_PERSUASION, 1)]);
    s.hero(foe).item(ItemId::HAND_OF_MIDAS);

    let lane = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(200));
    persuade(&mut s, c, lane);
    assert_eq!(s.unit_view(lane).owner, Some(SlotId(c.index() as u8)));
    s.unit(lane).move_to(arena_offset(200, 300));
    s.advance(0.5.s());
    assert!(s.unit_view(lane).pos.y > ARENA_WEST.y + fx(30));

    // Midas refuses enemy persuaded creep, succeeds on wild neutral creep.
    let tame = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(150));
    let wild = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(250));
    s.hero(c)
        .control(tame, ControlKind::Disarm, 30.s())
        .control(wild, ControlKind::Disarm, 30.s());
    persuade(&mut s, c, tame);
    s.hero(foe).use_item_on(ItemId::HAND_OF_MIDAS, tame);
    s.advance(0.35.s());
    assert!(s.try_unit_view(tame).is_some() && s.view(foe).item_ready(ItemId::HAND_OF_MIDAS));
    s.hero(foe).use_item_on(ItemId::HAND_OF_MIDAS, wild);
    s.wait_gone(wild);
}

#[test]
fn hand_of_god_global_heal_and_scepter_debuff_immunity_channel() {
    let (mut s, [c, foe, near, far]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(18)
            .skills(&[(Ab::HOLY_PERSUASION, 1), (Ab::HAND_OF_GOD, 3)])
            .scepter()
            .held(),
        Seat::dire(HeroId::PUDGE).east(500),
        Seat::rad(HeroId::AXE).east(400),
        Seat::rad(HeroId::AXE).at(arena_offset(-2500, -2500)),
    ])
    .build();
    let kobold = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    persuade(&mut s, c, kobold);
    s.set_hp(far, 10);
    s.set_hp(foe, 10);
    s.set_unit_hp(kobold, 10);

    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(0.8.s());
    assert!(s.view(far).hp >= 400 && s.unit_view(kobold).hp > 10 && s.view(foe).hp < 100);
    s.expect_effect(far, Ef::HAND_OF_GOD);
    s.expect_no_effect(far, Ef::HAND_OF_GOD_SCEPTER);
    s.expect_effect(near, Ef::HAND_OF_GOD_SCEPTER);
    assert!(s.view(near).is_debuff_immune());
    s.expect_no_effect(foe, Ef::HAND_OF_GOD);
    s.wait_effect_end(near, Ef::HAND_OF_GOD_SCEPTER);
}

#[test]
fn zealot_bonuses_anoint_exclusivity_and_talents() {
    let (mut s, [c, _]) = pvs_pudge(HeroId::CHEN, 2500, 10, &[(Ab::HOLY_PERSUASION, 2)]);
    let k1 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(200, 120));
    s.hero(c)
        .control(k1, ControlKind::Disarm, 60.s())
        .control(k2, ControlKind::Disarm, 60.s());
    let base_dmg = s.unit_view(k1).attack_damage;
    persuade(&mut s, c, k1);
    persuade(&mut s, c, k2);
    let convert_dmg = s.unit_view(k1).attack_damage;
    assert!(convert_dmg > base_dmg && s.unit_view(k2).attack_damage == convert_dmg);

    s.unit(k1).cast(Ab::ANOINT).until_cast();
    assert!(s.unit_view(k1).has_effect(Ef::ANOINT));
    assert_eq!(
        (s.unit_view(k1).attack_damage, s.unit_view(k2).attack_damage),
        (convert_dmg + 20, convert_dmg)
    );

    // Anointing k2 transfers Anoint off k1; L10L (+25% flat) & L15R (+12% pct) scale bonuses.
    s.unit(k2).cast(Ab::ANOINT).until_cast();
    assert!(!s.unit_view(k1).has_effect(Ef::ANOINT) && s.unit_view(k2).has_effect(Ef::ANOINT));
    assert_eq!(
        (s.unit_view(k1).attack_damage, s.unit_view(k2).attack_damage),
        (convert_dmg, convert_dmg + 20)
    );
    s.hero(c)
        .level(15)
        .talent(TalentSlot(0))
        .talent(TalentSlot(3));
    assert!(s.unit_view(k2).attack_damage > s.unit_view(k1).attack_damage + 20);
}

#[test]
fn zealot_raises_starter_refuses_while_alive_and_raises_fallen_anointed_within_cap() {
    let (mut s, [c, _]) = chen(2500, 6, &[(Ab::HOLY_PERSUASION, 1)]);

    // Starter Zealot is a melee lane creep; refused while alive.
    s.hero(c).cast(Ab::ZEALOT).until_cast();
    let starter = anointed(&s, c);
    assert_eq!(
        (starter.len(), s.unit_view(starter[0]).kind),
        (1, UnitKind::CreepMelee)
    );
    s.hero(c).control(starter[0], ControlKind::Disarm, 60.s());
    s.unit(starter[0]).hold();
    s.hero(c).refresh_hero(true, true);
    assert_cast_refused(&mut s, c, Ab::ZEALOT, 0.3.s());

    // Persuade + anoint Kobold, kill it -> Zealot raises a new Anointed Kobold (400 + 50*6 = 700 HP).
    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    s.hero(c).control(k, ControlKind::Disarm, 30.s());
    persuade(&mut s, c, k);
    s.unit(k).cast(Ab::ANOINT).until_cast();
    s.hero(c).refresh_hero(true, true);
    assert_cast_refused(&mut s, c, Ab::ZEALOT, 0.3.s());
    s.kill_unit(k);
    s.wait_gone(k);

    // Fill rank-1 cap then cast Zealot -> raises anointed Kobold & evicts excess.
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(200, 120));
    s.hero(c).control(k2, ControlKind::Disarm, 30.s());
    persuade(&mut s, c, k2);
    s.hero(c).cast(Ab::ZEALOT).until_cast();
    assert!(s.try_unit_view(k2).is_none());
    let raised = anointed(&s, c);
    assert_eq!(raised.len(), 1);
    assert_ne!(raised[0].id(), k.id());
    assert_eq!(
        (
            s.unit_view(raised[0]).neutral_creep,
            s.unit_view(raised[0]).max_hp
        ),
        (Some(NeutralKind::Kobold.id()), 700)
    );
    let cd = s.view(c).ability_cooldown_remaining(Ab::ZEALOT);
    assert!(cd > 50.s() && cd <= 54.s());
}

#[test]
fn persuasion_self_cast_recalls_converts_on_three_second_cooldown() {
    let (mut s, [c, _, ally]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(5)
            .learn(Ab::HOLY_PERSUASION, 4)
            .held(),
        Seat::dire(HeroId::PUDGE).east(2500),
        Seat::rad(HeroId::AXE).east(-500),
    ])
    .build();
    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    persuade(&mut s, c, k);
    s.hero(c).refresh_hero(true, true);
    assert_cast_on_refused(&mut s, c, Ab::HOLY_PERSUASION, ally, 0.3.s());

    s.unit(k).at(arena_east(2500)).hold();
    s.hero(c).cast_on(Ab::HOLY_PERSUASION, c).until_cast();
    let cd = s.view(c).ability_cooldown_remaining(Ab::HOLY_PERSUASION);
    assert!(cd > 2.7.s() && cd <= 3.s() && s.unit_view(k).has_effect(Ef::HOLY_PERSUASION_TELEPORT));
    s.wait_until(3.5.s(), "convert recalled", |s| {
        dist_units(s.unit_view(k).pos, s.view(c).pos) <= 300
    });
}

#[test]
fn dominated_creep_receives_zealot_anoint_divine_favor_hand_of_god_and_recall() {
    let skills = [
        (Ab::HOLY_PERSUASION, 4),
        (Ab::DIVINE_FAVOR, 1),
        (Ab::HAND_OF_GOD, 3),
    ];
    let (mut s, [c, _]) = chen(2500, 12, &skills);
    s.hero(c).item(ItemId::HELM_OF_THE_DOMINATOR);
    let dk = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    let base_dmg = s.unit_view(dk).attack_damage;
    s.hero(c).use_item_on(ItemId::HELM_OF_THE_DOMINATOR, dk);
    s.advance(150.ms());
    assert!(s.unit_view(dk).team == Team::Radiant && s.unit_view(dk).attack_damage > base_dmg);

    s.unit(dk).cast(Ab::ANOINT).until_cast();
    assert!(s.unit_view(dk).has_effect(Ef::ANOINT));
    s.hero(c).cast_on(Ab::DIVINE_FAVOR, c).until_cast();
    assert!(s.unit_view(dk).has_effect(Ef::DIVINE_FAVOR));
    s.set_unit_hp(dk, 10);
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    assert!(s.unit_view(dk).hp > 10);

    s.unit(dk).at(arena_east(1200)).hold();
    s.hero(c)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, c)
        .until_cast();
    s.wait_until(3.5.s(), "dominated creep recalled", |s| {
        dist_units(s.unit_view(dk).pos, s.view(c).pos) <= 300
    });
}

#[test]
fn a_wave_creep_anointed_and_fallen_rises_with_its_kind_and_tier() {
    let (mut s, [c, _]) = chen(2500, 12, &[(Ab::HOLY_PERSUASION, 4)]);
    let creep = s.spawn_demo_lane_creep(
        c,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Super,
        arena_east(200),
    );
    persuade(&mut s, c, creep);
    s.unit(creep).cast(Ab::ANOINT).until_cast();
    assert!(s.unit_view(creep).has_effect(Ef::ANOINT));
    s.kill_unit(creep);
    s.wait_gone(creep);

    s.hero(c).cast(Ab::ZEALOT).until_cast();
    let raised = anointed(&s, c)[0];
    assert_ne!(raised.id(), creep.id());
    assert_eq!(
        (s.unit_view(raised).kind, s.unit_view(raised).creep_tier),
        (UnitKind::CreepMelee, Some(CreepTier::Super))
    );
}

#[test]
fn persuasion_cannot_retake_helm_of_the_overlord_creep_hero() {
    let (mut s, [c, foe]) = chen(400, 12, &[(Ab::HOLY_PERSUASION, 4)]);
    s.hero(c).shard();
    s.hero(foe).item(ItemId::HELM_OF_THE_OVERLORD);
    let wildkin = s.spawn_demo_neutral_at(c, NeutralKind::Wildkin, arena_east(200));
    let base_rank = s.unit_view(wildkin).abilities[0].level;

    s.hero(foe)
        .use_item_on(ItemId::HELM_OF_THE_OVERLORD, wildkin);
    s.advance(150.ms());
    assert!(s.unit_view(wildkin).max_hp >= 1800);
    if let Some(r) = base_rank {
        assert_eq!(s.unit_view(wildkin).abilities[0].level, Some(r + 1));
    }
    assert_cast_on_refused(&mut s, c, Ab::HOLY_PERSUASION, wildkin, 0.35.s());
    assert!(s.try_unit_view(wildkin).is_some() && s.unit_view(wildkin).max_hp >= 1800);
    assert_eq!(s.unit_view(wildkin).team, Team::Dire);
}

#[test]
fn chen_unsummons_remote_kobold_and_refills_dark_troll_mana_on_persuade() {
    let build_camp = |lvl: u8, rank: u8| {
        TestServer::builder()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::CHEN)
                    .level(lvl)
                    .learn(Ab::HOLY_PERSUASION, rank),
                SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
            ])
            .build()
    };
    // 1. Chen unsummons remote Kobold Soldier past 3s damage lockout.
    let (mut sc, [c, _]) = build_camp(1, 1);
    let fountain = sc.view(c).pos;
    let (kobold, kpos) = sc.spawn_camp_neutral(c, NeutralKind::KoboldTunneler);
    sc.hero(c)
        .at(offset(kpos, 0, 175))
        .stop()
        .cast_on(Ab::HOLY_PERSUASION, kobold)
        .until_cast();
    sc.wait_until(1.5.s(), "Kobold persuaded", |s| {
        s.unit_view(kobold).owner == Some(SlotId(0))
    });
    sc.unit(kobold).at(ARENA_WEST).stop();
    sc.hero(c).at(fountain).stop();
    sc.advance(3.5.s());
    sc.hero(c).refresh_hero(true, true);
    assert!(!sc.view(c).pos.within(sc.unit_view(kobold).pos, fx(1000)));
    sc.hero(c).cast_on(Ab::HOLY_PERSUASION, kobold).until_cast();
    sc.wait_gone(kobold);

    // 2. Chen refills Dark Troll Summoner mana on persuade.
    let (mut st, [c, _]) = build_camp(9, 4);
    st.start_game();
    let (troll, tpos) = st.spawn_camp_neutral(c, NeutralKind::DarkTrollWarlord);
    st.hero(c)
        .at(offset(tpos, 0, 155))
        .stop()
        .damage_on(troll, 600, DamageKind::Pure);
    st.wait_until(2.5.s(), "Troll casts Raise Dead", |s| {
        s.unit_view(troll).max_mana - s.unit_view(troll).mana >= 30
    });
    st.hero(c).cast_on(Ab::HOLY_PERSUASION, troll).until_cast();
    st.wait_until(1.s(), "Troll persuaded", |s| {
        s.unit_view(troll).owner == Some(SlotId(0))
    });
    assert_eq!(st.unit_view(troll).mana, st.unit_view(troll).max_mana);
}

#[test]
fn chen_persuaded_fell_spirit_vex_waits_for_its_projectile_to_arrive() {
    let (mut s, [c, sven]) = duel(HeroId::CHEN, HeroId::SVEN, 380, 1, &[]);
    let creep = persuade_neutral(&mut s, c, NeutralKind::FelBeast);
    s.unit(creep)
        .cast_on(NeutralAbility::Vex.id(), sven)
        .until_cast();
    assert_eq!(
        s.view(sven).statuses.bits & (StatusFlags::SILENCED | StatusFlags::DISARMED),
        0
    );
}

#[test]
fn chen_persuaded_harpy_scout_take_off_grants_flying_movement() {
    let (mut s, [c, _]) = duel(HeroId::CHEN, HeroId::SVEN, 380, 1, &[]);
    let scout = persuade_neutral(&mut s, c, NeutralKind::HarpyScout);
    s.unit(scout)
        .cast(NeutralAbility::TakeOff.id())
        .until_cast();
    s.advance(1.s());
    assert!(s.unit_view(scout).has_status(StatusFlags::FLYING_MOVEMENT));
}

#[test]
fn chen_persuaded_harpy_scout_take_off_spends_mana_over_time() {
    let (mut s, [c, _]) = duel(HeroId::CHEN, HeroId::SVEN, 380, 1, &[]);
    let scout = persuade_neutral(&mut s, c, NeutralKind::HarpyScout);
    s.unit(scout)
        .cast(NeutralAbility::TakeOff.id())
        .until_cast();
    s.advance(1.s());
    let mp0 = s.unit_view(scout).mana;
    s.advance(2.s());
    assert!(s.unit_view(scout).mana < mp0);
}

#[test]
fn chen_l25_hand_of_god_applies_strong_dispel_removing_stuns() {
    let (mut s, [c, axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .at(arena_offset(0, 400))
            .level(25)
            .learn(Ab::HAND_OF_GOD, 1)
            .talent(TalentSlot(7)),
        Seat::rad(HeroId::AXE).east(200),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(7)
            .learn(Ab::EARTH_SPIKE, 4),
    ])
    .passive()
    .build();
    s.hero(lion)
        .face_toward(axe)
        .cast_on(Ab::EARTH_SPIKE, axe)
        .until_cast();
    s.wait_status(axe, StatusFlags::STUNNED);
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.wait_status_end(axe, StatusFlags::STUNNED);
}

#[test]
fn chen_scepter_hand_of_god_does_not_make_chen_himself_debuff_immune() {
    let (mut s, [c, _]) = pduel(HeroId::CHEN, HeroId::LION, 350, 6, &[(Ab::HAND_OF_GOD, 1)]);
    s.hero(c).scepter().cast(Ab::HAND_OF_GOD).until_cast();
    s.wait_status(c, StatusFlags::CHANNELLING);
    s.advance(170.ms());
    s.expect_no_effect(c, Ef::HAND_OF_GOD_SCEPTER);
    assert!(!s.view(c).has_status(StatusFlags::DEBUFF_IMMUNE));
}

#[test]
fn chen_hand_of_god_heals_banished_allies() {
    let (mut s, [c, axe, sd]) = TestServer::arena([
        Seat::rad(HeroId::CHEN).level(18).learn(Ab::HAND_OF_GOD, 3),
        Seat::rad(HeroId::AXE).east(200),
        Seat::dire(HeroId::SHADOW_DEMON)
            .east(400)
            .learn(Ab::DISRUPTION, 1),
    ])
    .passive()
    .build();
    s.hero(axe).set_pools(30, 100);
    let hp0 = s.view(axe).hp;
    s.hero(sd)
        .face_toward(axe)
        .cast_on(Ab::DISRUPTION, axe)
        .until_cast();
    s.wait_status(axe, StatusFlags::OUT_OF_GAME);
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.wait_status_end(axe, StatusFlags::OUT_OF_GAME);
    assert!(s.view(axe).hp >= (hp0 + 600).min(s.view(axe).max_hp));
}

#[test]
fn chen_starts_with_anointed_zealot_summonable_at_match_start() {
    let (mut s, [c, _]) = pduel(HeroId::CHEN, HeroId::AXE, 800, 1, &[]);
    s.hero(c).cast(Ab::ZEALOT).until_cast();
    s.advance(0.85.s());
    let cid = s.view(c).id;
    assert!(s.view_of(c).units().any(|u| {
        u.team == Team::Radiant
            && u.owner == Some(SlotId(0))
            && u.id != cid
            && u.kind != UnitKind::Courier
    }));
}

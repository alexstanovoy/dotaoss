//! End-to-end causal tests for Chen.

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, CreepTier, DamageKind, EffectId as Ef, HeroId, Inflictor, ItemId,
    SlotId, StatusFlags, TalentSlot, Team, UnitKind,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle,
    arena_east, arena_offset, dist_units, east, offset,
};

use dotaoss_scenarios::helpers::{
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
    let pool = dotaoss_core::draftable_kit(HeroId::CHEN).unwrap();
    assert_eq!(
        pool.basics,
        [Ab::PENITENCE, Ab::HOLY_PERSUASION, Ab::DIVINE_FAVOR]
    );
    assert_eq!(pool.ultimate, Ab::HAND_OF_GOD);
    assert!(dotaoss_core::is_hero_innate(Ab::ZEALOT));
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

    // Starter Anointed Zealot spawns at match start as a melee creep; Zealot is refused while alive.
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

    // Fill rank-1 Holy Persuasion cap then cast Zealot -> raises Anointed Kobold in its own
    // dedicated Zealot slot without evicting k2 (Dota 7.42a build 7029).
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(200, 120));
    s.hero(c).control(k2, ControlKind::Disarm, 30.s());
    persuade(&mut s, c, k2);
    s.hero(c).cast(Ab::ZEALOT).until_cast();
    assert!(s.try_unit_view(k2).is_some());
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
    let (s, [c, _]) = pduel(HeroId::CHEN, HeroId::AXE, 800, 1, &[]);
    let cid = s.view(c).id;
    assert!(s.view_of(c).units().any(|u| {
        u.team == Team::Radiant
            && u.owner == Some(SlotId(0))
            && u.id != cid
            && u.kind != UnitKind::Courier
            && u.has_effect(Ef::ANOINT)
    }));
}

fn persuade_causal(s: &mut TestServer, chen: SeatHandle, target: UnitHandle) {
    s.advance(0.1.s());
    s.hero(chen)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, target)
        .until_cast();
    s.advance(0.1.s());
    s.unit(target).hold();
}

#[test]
fn chen_starts_match_with_anointed_zealot_melee_creep() {
    let (mut s, [c, _foe]) = TestServer::builder()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .level(1)
                .learn(Ab::HOLY_PERSUASION, 1)
                .passive(),
            SeatSpec::dire(HeroId::PUDGE).east(2000).passive(),
        ])
        .build();

    // Chen spawns at match start with a living Anointed Zealot (`npc_dota_chen_zealot`)
    // carrying Martyrdom and leaving Zealot off cooldown.
    let starters = anointed(&s, c);
    assert_eq!(starters.len(), 1);
    let starter = starters[0];
    let sv = s.unit_view(starter);
    assert_eq!(sv.kind, UnitKind::CreepMelee);
    assert_eq!(sv.max_hp, 550);
    assert_eq!(sv.move_speed, fx(332));
    assert_eq!(sv.ability_level(Ab::MARTYRDOM), Some(1));
    assert!(sv.try_ability(Ab::ANOINT).is_none());
    assert_eq!(s.view(c).ability_cooldown_remaining(Ab::ZEALOT), 0.s());

    // Zealot is refused while the Anointed Zealot lives.
    assert_cast_refused(&mut s, c, Ab::ZEALOT, 0.35.s());

    // Move out of Radiant Fountain so neutral test creeps are not shot by the fountain turret.
    s.hero(c).at(ARENA_WEST).hold();
    s.unit(starter).at(arena_east(100)).hold();

    // Anointed Zealot occupies its own slot outside Holy Persuasion's `max_units` (1 at rank 1).
    let k1 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(180));
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(180, 120));
    persuade(&mut s, c, k1);
    assert!(s.try_unit_view(starter).is_some() && s.try_unit_view(k1).is_some());
    persuade(&mut s, c, k2);
    assert!(
        s.try_unit_view(starter).is_some()
            && s.try_unit_view(k1).is_none()
            && s.try_unit_view(k2).is_some()
    );

    // Anointing k2 transfers Martyrdom & Anoint off starter; starter becomes a regular convert
    // subject to Holy Persuasion's rank-1 cap when k3 is persuaded.
    s.unit(k2).cast(Ab::ANOINT).until_effect(k2, Ef::ANOINT);
    assert_eq!(s.unit_view(k2).ability_level(Ab::MARTYRDOM), Some(1));
    assert!(s.unit_view(k2).try_ability(Ab::ANOINT).is_none());
    assert!(!s.unit_view(starter).has_effect(Ef::ANOINT));
    assert_eq!(s.unit_view(starter).ability_level(Ab::ANOINT), Some(1));
    assert!(s.unit_view(starter).try_ability(Ab::MARTYRDOM).is_none());

    let k3 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(180, -120));
    persuade(&mut s, c, k3);
    assert!(
        s.try_unit_view(starter).is_none()
            && s.try_unit_view(k2).is_some()
            && s.try_unit_view(k3).is_some()
    );

    // Subsequent Chen death/respawn does not auto-resurrect a fallen Anointed Zealot.
    s.kill_unit(k2);
    s.wait_gone(k2);
    s.hero(c).suicide();
    s.wait_death(c);
    s.hero(c).respawn();
    s.advance(0.5.s());
    assert!(anointed(&s, c).is_empty());

    // Casting Zealot manually raises the fallen Anointed Kobold with Martyrdom without evicting k3.
    s.hero(c).cast(Ab::ZEALOT).until_cast();
    let raised = anointed(&s, c);
    assert_eq!(raised.len(), 1);
    assert!(s.try_unit_view(k3).is_some());
    assert_eq!(s.unit_view(raised[0]).ability_level(Ab::MARTYRDOM), Some(1));
}

#[test]
fn chen_anointed_zealot_is_immune_to_creep_instakills_and_transfers_immunity() {
    let (mut s, [c, doom, ench, clinkz]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(Ab::HOLY_PERSUASION, 4)
            .passive(),
        Seat::dire(HeroId::DOOM_BRINGER)
            .east(320)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .item(ItemId::HAND_OF_MIDAS)
            .item(ItemId::HELM_OF_THE_DOMINATOR)
            .passive(),
        Seat::dire(HeroId::ENCHANTRESS)
            .at(arena_offset(320, 140))
            .level(7)
            .learn(Ab::ENCHANT, 4)
            .passive(),
        Seat::dire(HeroId::CLINKZ)
            .at(arena_offset(320, -140))
            .level(7)
            .learn(Ab::DEATH_PACT, 4)
            .passive(),
    ])
    .build();

    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(160));
    let c2 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_offset(160, 120));
    persuade_causal(&mut s, c, c1);
    persuade_causal(&mut s, c, c2);
    s.unit(c1).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.observe(c1).ability(Ab::MARTYRDOM).level.assert_eq(1);

    // Anointed Zealot is a creep-hero: Devour, Midas, HotD, Enchant and Death Pact all refuse it.
    s.hero(doom).try_cast_on(Ab::DEVOUR, c1).allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).alive.assert_true();
    s.observe(doom)
        .ability(Ab::DEVOUR)
        .cooldown
        .assert_eq(0.s());

    s.hero(doom)
        .try_use_item_on(ItemId::HAND_OF_MIDAS, c1)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).alive.assert_true();

    s.hero(doom)
        .try_use_item_on(ItemId::HELM_OF_THE_DOMINATOR, c1)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).alive.assert_true();
    s.observe(doom)
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .cooldown
        .assert_eq(0.s());

    s.hero(ench).try_cast_on(Ab::ENCHANT, c1).allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).has_effect(Ef::ENCHANT_SLOW).assert_false();
    s.observe(ench)
        .ability(Ab::ENCHANT)
        .cooldown
        .assert_eq(0.s());

    s.hero(clinkz)
        .try_cast_on(Ab::DEATH_PACT, c1)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).alive.assert_true();
    s.observe(clinkz)
        .ability(Ab::DEATH_PACT)
        .cooldown
        .assert_eq(0.s());

    // Transferring Anoint to c2 removes creep-hero protection from c1 and grants it to c2.
    s.unit(c2).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.observe(c2).ability(Ab::MARTYRDOM).level.assert_eq(1);

    s.hero(doom).cast_on(Ab::DEVOUR, c1).until_cast();
    s.wait_death(c1);
    s.observe(c1).alive.assert_false();
    s.observe(doom)
        .ability(Ab::DEVOUR)
        .cooldown
        .assert_gt(0.s());

    s.hero(clinkz)
        .try_cast_on(Ab::DEATH_PACT, c2)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(c2).alive.assert_true();
    s.observe(clinkz)
        .ability(Ab::DEATH_PACT)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn chen_martyrdom_sacrifices_zealot_to_damage_enemy_hero_with_magical_projectile() {
    let (mut s, [c, foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(Ab::HOLY_PERSUASION, 4)
            .passive(),
        Seat::dire(HeroId::DOOM_BRINGER)
            .east(420)
            .level(7)
            .passive(),
    ])
    .build();

    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(120));
    persuade_causal(&mut s, c, c1);
    s.unit(c1).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.observe(c1).ability(Ab::MARTYRDOM).level.assert_eq(1);
    s.observe(c1).max_hp.assert_eq(750);

    // Martyrdom sacrifices the Anointed Zealot on cast completion without triggering Zealot's CD,
    // and launches a 1000-speed Magical projectile amplified by Zealot's spell amp (+19% at lv 7).
    // Raw = 25 + 20% * 750 = 175; * 1.19 = 208.25; Doom lv7 MR (27.52%) -> ~151 dmg.
    let m1 = s.checkpoint();
    s.unit(c1).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c1);
    s.observe(c1).alive.assert_false();
    s.observe(c).ability(Ab::ZEALOT).cooldown.assert_eq(0.s());
    s.advance(0.6.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_in(Interval::data("Martyrdom lv7 vs Doom lv7 MR", 148..=155));

    // Resurrected Anointed Zealot carries Martyrdom; Cloak mitigates the Magical projectile.
    s.hero(foe).item(ItemId::CLOAK);
    s.hero(c).cast(Ab::ZEALOT).until_cast();
    let c2 = s.summoned(c, Ab::ZEALOT, "npc_dota_neutral_centaur_khan", 0);
    s.unit(c2).at(arena_east(120)).hold();
    s.observe(c2).ability(Ab::MARTYRDOM).level.assert_eq(1);
    let m2 = s.checkpoint();
    s.unit(c2).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c2);
    s.advance(0.6.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_in(Interval::data(
            "Martyrdom lv7 vs Doom lv7 + Cloak MR",
            118..=126,
        ));
}

#[test]
fn chen_martyrdom_heals_allied_hero_for_half_value_and_respects_linkens_and_bkb() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(Ab::HOLY_PERSUASION, 4)
            .passive(),
        Seat::rad(HeroId::AXE).east(220).hp(200).passive(),
        Seat::dire(HeroId::DOOM_BRINGER)
            .east(420)
            .level(7)
            .passive(),
    ])
    .build();

    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(120));
    persuade_causal(&mut s, c, c1);
    // 1. Allied heal = 50% of (25 + 20% * 750) = 87.5 (no spell amp on heal).
    s.unit(c1).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.unit(c1).cast_on(Ab::MARTYRDOM, ally);
    s.wait_death(c1);
    s.advance(0.45.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "200 HP Axe + 87.5 Martyrdom heal + ~1.7s regen",
        287..=298,
    ));

    // 2. Linken's Sphere blocks Martyrdom on impact; Zealot still sacrifices itself on cast.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::ZEALOT)
        .until_cast();
    let c2 = s.summoned(c, Ab::ZEALOT, "npc_dota_neutral_centaur_khan", 0);
    s.unit(c2).at(arena_east(120)).hold();
    let m_linkens = s.checkpoint();
    s.unit(c2).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c2);
    s.advance(0.6.s());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_gt(0.s());
    s.observe_damage_since(m_linkens, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_eq(0);

    // 3. Debuff Immunity (BKB): Martyrdom pierces immunity (targetable) and is mitigated by BKB MR.
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::ZEALOT)
        .until_cast();
    let c3 = s.summoned(c, Ab::ZEALOT, "npc_dota_neutral_centaur_khan", 0);
    s.unit(c3).at(arena_east(120)).hold();
    let m_bkb = s.checkpoint();
    s.unit(c3).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c3);
    s.advance(0.6.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_in(Interval::data(
            "Martyrdom lv7 vs BKB Doom (+60% MR)",
            52..=64,
        ));
}

#[test]
fn chen_shard_raises_persuaded_creep_ability_level_by_one_and_retroactively() {
    let (mut s, [c, _foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(Ab::HOLY_PERSUASION, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1200).passive(),
    ])
    .build();

    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(180));
    persuade_causal(&mut s, c, c1);
    s.observe(c1)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(1);

    // Acquiring Aghanim's Shard retroactively grants +1 ability level to existing converts.
    s.hero(c).shard();
    s.advance(0.2.s());
    s.observe(c1)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(2);

    // Newly persuaded converts also gain +1 ability level, without double-upgrading c1.
    let c2 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_offset(180, 120));
    persuade_causal(&mut s, c, c2);
    s.observe(c2)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(2);
    s.observe(c1)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(2);
}

#[test]
fn chen_shard_persuaded_creeps_reach_ability_level_three_at_15min_and_four_at_30min() {
    let (mut s, [c, _foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(Ab::HOLY_PERSUASION, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1200).passive(),
    ])
    .build();

    // At 15:00+, neutral abilities start at level 2; Shard raises them by +1 to level 3.
    s.set_game_time(15 * 60 + 5);
    let c15 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(180));
    persuade_causal(&mut s, c, c15);
    s.observe(c15)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(3);

    // At 30:00+, neutral abilities start at level 3; Shard raises them by +1 to level 4 (capped).
    s.set_game_time(30 * 60 + 5);
    let c30 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_offset(180, 120));
    persuade_causal(&mut s, c, c30);
    s.observe(c30)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(4);
}

#[test]
fn skills_holy_persuasion_converts_a_lane_creep_and_applies_its_modifier() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Team;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [chen, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .learn(Ab::HOLY_PERSUASION, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(chen, Team::Dire, arena_east(100));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, creep)
        .until_cast();
    s.advance(166.ms());
    s.observe(creep)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
}

#[test]
fn skills_edges_persuaded_creeps_survive_chens_death() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [chen, _]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .learn(Ab::HOLY_PERSUASION, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let creep = s.spawn_demo_neutral_at(chen, dotaoss_core::NeutralKind::Kobold, arena_east(100));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, creep)
        .until_cast();
    s.unit(creep).hold();
    s.hero(chen).suicide();
    s.advance(166.ms());
    s.observe(chen).alive.assert_false();
    s.observe(creep).alive.assert_true();
    s.observe(creep)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
}

/// Holy Persuasion starts its recall cooldown even when Chen has no converts.
#[test]
fn dotaoss_bug_chen_can_cast_holy_persuasion_on_himself_without_converts() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [chen]) = TestServer::arena([Seat::rad(HeroId::CHEN)
        .learn(Ab::HOLY_PERSUASION, 1)
        .passive()])
    .build();
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, chen).until_cast();
    s.advance(800.ms());
    s.observe(chen)
        .ability(Ab::HOLY_PERSUASION)
        .cooldown
        .assert_gt(0.s());
}

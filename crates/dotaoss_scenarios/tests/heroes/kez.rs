//! Behavioral protocol tests for Kez (`npc_dota_hero_kez`, Dota 7.42a):
//! Switch Discipline, shared CDs & Scepter window, Echo Slash, Grappling Claw, Falcon Rush,
//! Talon Toss, Shodo Sai, Kazurai Katana, Raptor Dance, Raven's Veil, and Ability Draft.

use std::time::Duration;

use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, DamageKind, DraftedKit, EffectId as Ef, EventKind, Fixed, HeroId,
    Inflictor, ItemId, Order, OutgoingOrder, RejectReason, SlotId, StatusFlags, TalentSlot, Target,
    Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, ScenarioBuilder, Seat, SeatHandle, SeatSpec, TestServer, arena_east,
    arena_offset,
};

fn kez_duel(dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).max_abilities(),
        Seat::dire(HeroId::PUDGE).east(dx).passive(),
    ])
    .build();
    s.hero(foe).root_self(40.s());
    (s, [kez, foe])
}

fn switch_discipline(s: &mut TestServer, kez: SeatHandle) {
    s.hero(kez)
        .refresh()
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
}

fn ad_kits(q: Ab) -> Vec<DraftedKit> {
    vec![
        DraftedKit::from_picks(SlotId(0), [q, Ab::HEX, Ab::MANA_DRAIN], Ab::FINGER_OF_DEATH),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ]
}

#[test]
fn kez_switch_discipline_hud_stats_cooldown_and_respawn() {
    let (mut s, [kez, foe]) = kez_duel(500);

    // Katana HUD layout + range (225) + attack_time ratio vs Sai (1.9s vs 1.5s) + 12% Agi base dmg.
    let shown_kat = s.view(kez).ability_bar();
    assert_eq!(
        shown_kat[..6],
        [
            Ab::ECHO_SLASH,
            Ab::GRAPPLING_CLAW,
            Ab::KAZURAI_KATANA,
            Ab::SWITCH_DISCIPLINE,
            Ab::EMPTY,
            Ab::RAPTOR_DANCE,
        ]
    );
    assert!(shown_kat.len() <= MAX_ABILITY_SLOTS);
    let (kat_at, kat_dmg) = (s.view(kez).attack_time, s.view(kez).attack_damage);
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(225));

    // Switch Discipline cooldown at L18: 8.0s - 18*0.25s = 3.5s (105t); Octarine (-20%) -> 2.8s (84t); WTF -> 0.
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    let cd_l18 = s.view(kez).ability(Ab::SWITCH_DISCIPLINE).cooldown_left;
    assert_eq!(cd_l18, dotaoss_proto::Ticks::new(105));

    let shown_sai = s.view(kez).ability_bar();
    assert_eq!(
        shown_sai[..6],
        [
            Ab::FALCON_RUSH,
            Ab::TALON_TOSS,
            Ab::SHODO_SAI,
            Ab::SWITCH_DISCIPLINE,
            Ab::EMPTY,
            Ab::RAVENS_VEIL,
        ]
    );
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(150));
    assert!(s.view(kez).attack_time < kat_at);
    s.expect_effect(kez, Ef::KEZ_SAI_SWAP);
    let kat_bonus = (s.view(kez).attributes.agility * Fixed::from_ratio(12, 100)).to_int();
    assert_eq!(s.view(kez).attack_damage, kat_dmg - kat_bonus);

    s.hero(kez)
        .item(ItemId::OCTARINE_CORE)
        .refresh()
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    let cd_oct = s.view(kez).ability(Ab::SWITCH_DISCIPLINE).cooldown_left;
    assert_eq!(cd_oct, dotaoss_proto::Ticks::new(84));
    s.expect_effect(kez, Ef::KEZ_KATANA_SWAP);
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(225));

    s.wtf(true);
    s.hero(kez)
        .refresh()
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    assert_eq!(
        s.view(kez).ability(Ab::SWITCH_DISCIPLINE).cooldown_left,
        dotaoss_proto::Ticks::ZERO
    );
    s.wtf(false);

    // Discipline persists across death & respawn (currently in Sai stance).
    s.die_and_respawn(kez, foe, ARENA_WEST);
    assert_eq!(s.view(kez).ability_bar()[0], Ab::FALCON_RUSH);
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(150));
    switch_discipline(&mut s, kez);
    assert_eq!(s.view(kez).ability_bar()[0], Ab::ECHO_SLASH);
}

#[test]
fn kez_switch_discipline_rejects_stale_queued_slot_click() {
    let (mut s, [kez, _]) = kez_duel(500);
    // Move first, queue Katana slot 0 (Echo Slash), immediately Switch Discipline (IMMEDIATE keeps queue).
    s.hero(kez).move_to(arena_offset(-100, 0));
    s.hero(kez).order_queued(Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    });
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();

    let empty: [&[OutgoingOrder]; 2] = [&[], &[]];
    assert!(
        (0..45).any(|_| s.step_orders_raw(&empty)[kez.index()].contains(&RejectReason::EmptySlot)),
        "stale queued Katana click must be rejected with EmptySlot"
    );
    s.expect_no_effect(kez, Ef::FALCON_RUSH);
}

#[test]
fn kez_discipline_pairs_share_cooldown_without_scepter() {
    let (mut s, [kez, _]) = kez_duel(500);
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    let cd_echo = s.view(kez).ability(Ab::ECHO_SLASH).cooldown_left;
    assert_eq!(cd_echo, dotaoss_proto::Ticks::new(12 * 30));
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    let cd_falcon = s.view(kez).ability(Ab::FALCON_RUSH).cooldown_left;
    assert_eq!(cd_falcon.count(), cd_echo.count() - 1);
    assert_eq!(
        s.view(kez).ability(Ab::TALON_TOSS).cooldown_left,
        dotaoss_proto::Ticks::ZERO
    );
}

#[test]
fn kez_scepter_switch_window_spares_counterpart_and_preserves_window() {
    let (mut s, [kez, foe]) = kez_duel(500);
    s.hero(kez).scepter().refresh();

    // Switch to Sai -> Switch goes on CD and grants 3s KEZ_SWITCH_AGHS.
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert!(
        s.view(kez)
            .ability_cooldown_remaining(Ab::SWITCH_DISCIPLINE)
            > Duration::ZERO
    );
    s.expect_effect(kez, Ef::KEZ_SWITCH_AGHS);

    // Cast Falcon Rush -> spares Echo Slash, consumes KEZ_SWITCH_AGHS, refreshes Switch Discipline.
    s.hero(kez).cast(Ab::FALCON_RUSH).until_cast();
    let falcon_cd1 = s.view(kez).ability(Ab::FALCON_RUSH).cooldown_left;
    assert_eq!(falcon_cd1, dotaoss_proto::Ticks::new(12 * 30));
    assert_eq!(
        s.view(kez).ability(Ab::SWITCH_DISCIPLINE).cooldown_left,
        dotaoss_proto::Ticks::ZERO
    );
    s.expect_no_effect(kez, Ef::KEZ_SWITCH_AGHS);

    // Switch back to Katana -> Echo Slash spared & fresh KEZ_SWITCH_AGHS granted.
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert_eq!(
        s.view(kez).ability(Ab::ECHO_SLASH).cooldown_left,
        dotaoss_proto::Ticks::ZERO
    );
    s.expect_effect(kez, Ef::KEZ_SWITCH_AGHS);

    // Cast Echo Slash while Falcon Rush is ALREADY on CD -> preserves window and leaves Falcon Rush CD unreset.
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    s.expect_effect(kez, Ef::KEZ_SWITCH_AGHS);
    // Cast Grappling Claw (counterpart Talon Toss is ready) -> spares Talon Toss & consumes preserved window.
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe).until_cast();
    s.expect_no_effect(kez, Ef::KEZ_SWITCH_AGHS);
    assert_eq!(
        s.view(kez).ability(Ab::SWITCH_DISCIPLINE).cooldown_left,
        dotaoss_proto::Ticks::ZERO
    );
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert_eq!(
        s.view(kez).ability(Ab::TALON_TOSS).cooldown_left,
        dotaoss_proto::Ticks::ZERO
    );
    assert!(s.view(kez).ability(Ab::FALCON_RUSH).cooldown_left.count() < falcon_cd1.count() - 5);
}

#[test]
fn kez_echo_slash_line_echo_no_spell_amp_bleed_and_l25_strike_count() {
    let run = |with_kaya: bool, with_l25: bool| -> (usize, i32, bool) {
        let (mut s, [kez, foe]) = kez_duel(500);
        s.hero(kez).level(25).disarm_self(20.s());
        if with_kaya {
            s.hero(kez).item(ItemId::KAYA).item(ItemId::KAYA);
        }
        if with_l25 {
            s.hero(kez).talent(TalentSlot(6)); // L25L +1 Echo Slash strike
        }
        s.hero(kez).refresh().face_toward(foe);
        let hits = s
            .measure(kez, |s| {
                s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
                s.advance(2.6.s());
            })
            .damaged(foe)
            .by_ability(Ab::ECHO_SLASH)
            .amounts();
        (
            hits.len(),
            hits.first().copied().unwrap_or(0),
            s.view(foe).has_effect(Ef::KAZURAI_BLEED),
        )
    };

    let (base_n, base_first, bleed) = run(false, false);
    let (amp_n, amp_first, _) = run(true, false);
    let (l25_n, _, _) = run(false, true);
    assert!(bleed, "Echo Slash must open Kazurai bleed");
    assert_eq!((base_n, amp_n, l25_n), (2, 2, 3));
    assert_eq!(amp_first, base_first);
}

#[test]
fn kez_grappling_claw_pull_speed_and_bkb_slow_suppression() {
    let (mut s, [kez, foe]) = kez_duel(800);
    let (start, hp0) = (s.view(kez).pos, s.view(foe).hp);

    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe).until_cast();
    s.wait_until(0.6.s(), "Grappling Claw pull starts", |s| {
        s.view(kez).pos.x > start.x + Fixed::from_int(30)
    });
    let p1 = s.view(kez).pos;
    s.advance(100.ms()); // 3 ticks at 60 u/tick = 180u
    assert!((s.view(kez).pos.x - p1.x).to_int() >= 140);
    s.advance(0.6.s());
    assert!(
        s.view(kez)
            .pos
            .within(s.view(foe).pos, Fixed::from_int(200))
    );
    s.expect_effect(foe, Ef::GRAPPLING_CLAW_SLOW);
    assert!(s.view(foe).hp < hp0);

    // Targets Debuff-Immune (BKB) enemy and still pulls Kez, while slow is suppressed.
    let (mut sb, [kb, fb]) = kez_duel(500);
    sb.activate_bkb(fb);
    let (ms0, x0) = (sb.view(fb).move_speed, sb.view(kb).pos.x);
    sb.hero(kb).cast_on(Ab::GRAPPLING_CLAW, fb).until_cast();
    sb.advance(0.8.s());
    assert!(sb.view(kb).pos.x > x0 + Fixed::from_int(150));
    assert_eq!(sb.view(fb).move_speed, ms0, "slow suppressed under BKB");
}

#[test]
fn kez_grappling_claw_cast_range_scales_with_rank() {
    for (rank, reaches_850) in [(1, false), (4, true)] {
        let (mut s, [kez, foe]) = TestServer::arena([
            Seat::rad(HeroId::KEZ)
                .level(18)
                .learn(Ab::GRAPPLING_CLAW, rank),
            Seat::dire(HeroId::PUDGE).east(850).passive(),
        ])
        .build();
        s.hero(foe).root_self(10.s());
        s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe);
        s.advance(150.ms());
        assert_eq!(
            !s.view(kez).ability_ready(Ab::GRAPPLING_CLAW),
            reaches_850,
            "rank={rank} at 850u"
        );
    }
}

#[test]
fn kez_falcon_rush_echo_phase_and_slow_resist() {
    let (mut s, [kez, foe]) = kez_duel(150);
    s.hero(foe).level(10).skills(&[(Ab::ROT, 4)]);
    switch_discipline(&mut s, kez);
    let ms_normal = s.view(kez).move_speed;

    s.hero(foe).cast(Ab::ROT).until_cast();
    s.advance(250.ms());
    let ms_rot_plain = s.view(kez).move_speed;
    assert!(ms_rot_plain < ms_normal);

    s.hero(kez)
        .cast(Ab::FALCON_RUSH)
        .until_effect(kez, Ef::FALCON_RUSH);
    s.expect_status(kez, StatusFlags::PHASED);
    assert!(s.view(kez).move_speed > ms_rot_plain + Fixed::from_int(20));

    let hits = s
        .measure(kez, |s| {
            s.hero(kez).attack(foe).until_hit();
            s.hero(kez).stop();
            s.advance(350.ms());
        })
        .damaged(foe)
        .amounts();
    assert!(hits.len() >= 2, "Falcon Rush echoes attack: {hits:?}");
}

#[test]
fn kez_falcon_rush_lunge_speed_hold_and_break_range() {
    // 1. Lunge speed (850 u/s = ~28.3 u/tick, never stacking walk speed) and stops in reach.
    let (mut s, [kez, foe]) = kez_duel(450);
    switch_discipline(&mut s, kez);
    s.hero(kez).cast(Ab::FALCON_RUSH).until_cast();
    s.hero(kez).attack(foe);
    let mut step_dists = Vec::new();
    for _ in 0..20 {
        let from = s.view(kez).pos;
        s.advance(33.ms());
        let dx = (s.view(kez).pos.x - from.x).to_int();
        if dx >= 20 {
            step_dists.push(dx);
        } else if !step_dists.is_empty() {
            break;
        }
    }
    assert!(
        step_dists.len() >= 3
            && step_dists[..step_dists.len() - 1]
                .iter()
                .all(|&d| d == 850 / 30)
            && step_dists.last().is_some_and(|&d| d <= 850 / 30),
        "expected pure 850 u/s (~28u/tick), got {step_dists:?}"
    );
    let reach =
        s.view(kez).attack_range + s.view(kez).bound + s.view(foe).bound + Fixed::from_int(10);
    assert!(s.view(kez).pos.within(s.view(foe).pos, reach));

    // 2. Holds past rush_range (700u) up to break_range, then breaks off past 1200u to walk.
    let (mut sb, [kb, fb]) = kez_duel(450);
    switch_discipline(&mut sb, kb);
    sb.hero(kb).cast(Ab::FALCON_RUSH).until_cast();
    sb.hero(kb).attack(fb);
    sb.advance(70.ms());
    let p_mid = sb.view(kb).pos + Vec2::from_ints(700, 0);
    sb.hero(fb).at(p_mid);
    let x_mid = sb.view(kb).pos.x;
    sb.advance(200.ms());
    assert!((sb.view(kb).pos.x - x_mid).to_int() >= 140);
    let p_brk = sb.view(kb).pos + Vec2::from_ints(1200, 0);
    sb.hero(fb).at(p_brk);
    let x_brk = sb.view(kb).pos.x;
    sb.advance(200.ms());
    let walked = (sb.view(kb).pos.x - x_brk).to_int();
    // Past the break range Kez walks at his normal speed for 0.2s.
    assert_eq!(walked, sb.view(kb).move_speed.mul_ratio(6, 30).to_int());

    // 3. Fresh far target at 1000u (> rush_range): walks instead of lunging.
    let (mut sf, [kf, ff]) = kez_duel(1000);
    switch_discipline(&mut sf, kf);
    sf.hero(kf).cast(Ab::FALCON_RUSH).until_cast();
    let x_far0 = sf.view(kf).pos.x;
    sf.hero(kf).attack(ff);
    sf.advance(200.ms());
    assert!((sf.view(kf).pos.x - x_far0).to_int() < 110);
}

#[test]
fn kez_talon_toss_true_strike_silence_and_no_spell_amp() {
    // Learn only Grappling Claw/Talon Toss (not Shodo Sai) so passive Sai crits do not skew comparison.
    let run = |with_kaya: bool| -> i32 {
        let (mut s, [kez, wr]) = TestServer::arena([
            Seat::rad(HeroId::KEZ)
                .level(18)
                .learn(Ab::GRAPPLING_CLAW, 4)
                .passive(),
            Seat::dire(HeroId::WINDRUNNER)
                .east(600)
                .level(7)
                .learn(Ab::WINDRUN, 4)
                .passive(),
        ])
        .build();
        if with_kaya {
            s.hero(kez).item(ItemId::KAYA).item(ItemId::KAYA).refresh();
        }
        switch_discipline(&mut s, kez);
        s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
        let dmg = s
            .measure(kez, |s| {
                s.hero(kez)
                    .cast_on(Ab::TALON_TOSS, wr)
                    .until_effect(wr, Ef::TALON_TOSS_SILENCE);
            })
            .damaged(wr)
            .total();
        s.expect_status(wr, StatusFlags::SILENCED);
        dmg
    };

    let (plain, amplified) = (run(false), run(true));
    assert!(plain > 0, "Talon Toss True Strike hits through Windrun");
    assert_eq!(
        amplified, plain,
        "fixed-damage attack untouched by spell amp"
    );
}

#[test]
fn kez_talon_toss_cast_range_scales_with_rank() {
    for (rank, reaches_850) in [(1, false), (4, true)] {
        let (mut s, [kez, foe]) = TestServer::arena([
            Seat::rad(HeroId::KEZ)
                .level(18)
                .learn(Ab::GRAPPLING_CLAW, rank),
            Seat::dire(HeroId::PUDGE).east(850).passive(),
        ])
        .build();
        s.hero(kez).root_self(10.s());
        s.hero(foe).root_self(10.s());
        switch_discipline(&mut s, kez);
        if reaches_850 {
            s.hero(kez).cast_on(Ab::TALON_TOSS, foe).until_cast();
        } else {
            s.hero(kez).cast_on(Ab::TALON_TOSS, foe);
            s.advance(300.ms());
        }
        assert_eq!(
            !s.view(kez).ability_ready(Ab::TALON_TOSS),
            reaches_850,
            "Talon Toss rank={rank} at 850u"
        );
    }
}

#[test]
fn kez_shodo_sai_parry_mark_crit_and_shard_riposte() {
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).max_abilities(),
        Seat::dire(HeroId::PUDGE).east(150).item(ItemId::RAPIER),
    ])
    .build();
    s.hero(foe).root_self(30.s());
    switch_discipline(&mut s, kez);

    let foe_id = s.entity_of(kez, foe);
    let plain_hit = (0..6)
        .find_map(|_| {
            let log = s.measure(kez, |s| {
                s.hero(kez).attack(foe).until_hit();
                s.hero(kez).stop();
            });
            log.all().find_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    critical: false,
                    ..
                } if Some(target) == foe_id => Some(amount),
                _ => None,
            })
        })
        .expect("baseline non-crit Sai hit");

    // Drop Kez to 10% HP (< lethal Rapier hit), parry TOWARD foe -> lethal blow negated.
    s.hero(kez)
        .set_pools(10, 100)
        .cast_on(Ab::SHODO_SAI, arena_east(150))
        .until_cast();
    assert_eq!(s.view(kez).ability_bar()[2], Ab::SHODO_SAI_PARRY_CANCEL);
    let hp_before = s.view(kez).hp;
    s.hero(foe).attack(kez);
    s.wait_effect(foe, Ef::SHODO_SAI_MARK);
    s.hero(foe).stop();
    assert!(s.is_alive(kez) && s.view(kez).hp >= hp_before);
    s.expect_status(foe, StatusFlags::STUNNED);
    // Dota 7.42a (oracle/runs/run_1797057550, 2×11/11) kept Parry Cancel
    // after the mark and restored Shodo Sai on cancellation or expiry.
    assert_eq!(s.view(kez).ability_bar()[2], Ab::SHODO_SAI_PARRY_CANCEL);
    s.hero(kez).cast(Ab::SHODO_SAI_PARRY_CANCEL).until_cast();
    assert_eq!(s.view(kez).ability_bar()[2], Ab::SHODO_SAI);

    // Follow-up attack consumes mark, stuns foe, and crits for ~2x paid hit.
    let crit_hit = s
        .measure(kez, |s| {
            s.hero(kez).attack(foe).until_hit();
            s.hero(kez).stop();
            s.advance(50.ms());
        })
        .damaged(foe)
        .total();
    s.expect_no_effect(foe, Ef::SHODO_SAI_MARK);
    s.expect_status(foe, StatusFlags::STUNNED);
    assert!(
        crit_hit >= plain_hit * 16 / 10 && crit_hit <= plain_hit * 24 / 10,
        "plain={plain_hit}, crit={crit_hit}"
    );

    // With Shard: parry riposte adds +50% crit damage (~2.5x paid hit).
    s.hero(kez)
        .shard()
        .refresh()
        .cast_on(Ab::SHODO_SAI, arena_east(150))
        .until_cast();
    s.hero(foe).attack(kez);
    s.wait_effect(foe, Ef::SHODO_SAI_MARK);
    s.hero(foe).stop();
    assert_eq!(s.view(kez).ability_bar()[2], Ab::SHODO_SAI_PARRY_CANCEL);
    s.wait_effect_end(kez, Ef::SHODO_SAI_PARRY);
    assert_eq!(s.view(kez).ability_bar()[2], Ab::SHODO_SAI);
    let shard_crit = s
        .measure(kez, |s| {
            s.hero(kez).attack(foe).until_hit();
            s.hero(kez).stop();
            s.advance(50.ms());
        })
        .damaged(foe)
        .total();
    assert!(
        shard_crit > crit_hit + 20,
        "plain={crit_hit}, shard={shard_crit}"
    );
}

#[test]
fn kez_shodo_sai_back_attack_not_parried_and_cancel_stealable_by_rubick() {
    // Attack from BEHIND is NOT parried.
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).max_abilities(),
        Seat::dire(HeroId::PUDGE).east(150),
    ])
    .build();
    s.hero(foe).root_self(15.s());
    switch_discipline(&mut s, kez);
    s.hero(kez)
        .cast_on(Ab::SHODO_SAI, arena_offset(-200, 0))
        .until_cast();
    let hp0 = s.view(kez).hp;
    s.hero(foe).attack(kez).until_hit();
    s.hero(foe).stop();
    assert!(s.view(kez).hp < hp0, "attack from behind is not parried");
    s.expect_no_effect(foe, Ef::SHODO_SAI_MARK);

    // Cancelling a parry via SHODO_SAI_PARRY_CANCEL leaves SHODO_SAI as Rubick's Spell Steal source.
    let (mut sr, [kr, rub]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).max_abilities(),
        Seat::dire(HeroId::RUBICK)
            .east(600)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive(),
    ])
    .build();
    switch_discipline(&mut sr, kr);
    sr.hero(kr)
        .cast_on(Ab::SHODO_SAI, arena_east(150))
        .until_cast();
    assert_eq!(sr.view(kr).ability_bar()[2], Ab::SHODO_SAI_PARRY_CANCEL);
    sr.hero(kr).cast(Ab::SHODO_SAI_PARRY_CANCEL).until_cast();
    assert_eq!(sr.view(kr).ability_bar()[2], Ab::SHODO_SAI);
    sr.hero(rub).cast_on(Ab::SPELL_STEAL, kr).until_cast();
    sr.wait_until(1.5.s(), "Rubick steals Shodo Sai", |s| {
        s.view(rub).try_ability(Ab::SHODO_SAI).is_some()
    });
}

#[test]
fn kez_kazurai_katana_bleed_dispel_impale_and_shard_heal() {
    // Compare Kez HP gain on active Kazurai Katana impale WITHOUT Shard vs WITH Shard.
    let impale_hp_gain = |with_shard: bool| -> i32 {
        let (mut s, [kez, foe]) = kez_duel(150);
        s.hero(kez).item(ItemId::RAPIER);
        if with_shard {
            s.hero(kez).shard();
        }
        s.hero(kez).refresh().set_pools(25, 100);
        s.hero(foe).level(25);
        for _ in 0..4 {
            s.hero(kez).attack(foe).until_hit();
        }
        s.hero(kez).stop();
        s.expect_effect(foe, Ef::KAZURAI_BLEED);
        let hp0 = s.view(kez).hp;
        s.hero(kez).cast_on(Ab::KAZURAI_KATANA, foe).until_cast();
        s.advance(150.ms());
        s.view(kez).hp - hp0
    };
    let (gain_no_shard, gain_with_shard) = (impale_hp_gain(false), impale_hp_gain(true));
    assert!(
        gain_with_shard > gain_no_shard + 20,
        "no_shard=+{gain_no_shard}, with_shard=+{gain_with_shard}"
    );

    // Bleed ticks over time, Basic Dispel (Lotus Orb) cleanses it, and base impale roots without stun.
    let (mut s, [kez, foe]) = kez_duel(150);
    s.hero(foe).level(20);
    for _ in 0..4 {
        s.hero(kez).attack(foe).until_hit();
    }
    s.hero(kez).stop();
    s.expect_effect(foe, Ef::KAZURAI_BLEED);
    let mark = s.checkpoint();
    s.advance(1.2.s());
    s.expect_damaged_by(kez, mark, foe, Ab::KAZURAI_KATANA);

    s.activate_lotus(foe);
    s.expect_no_effect(foe, Ef::KAZURAI_BLEED);
    let m_post = s.checkpoint();
    s.advance(2.s());
    assert_eq!(
        s.ability_damage_since(kez, m_post, Ab::KAZURAI_KATANA, foe),
        0
    );

    for _ in 0..3 {
        s.hero(kez).attack(foe).until_hit();
    }
    s.hero(kez).stop();
    let dmg = s
        .measure(kez, |s| {
            s.hero(kez).cast_on(Ab::KAZURAI_KATANA, foe).until_cast();
            s.advance(50.ms());
        })
        .damaged(foe)
        .total();
    s.expect_status(foe, StatusFlags::ROOTED);
    s.expect_no_status(foe, StatusFlags::STUNNED);
    assert!(dmg > 0);
}

#[test]
fn kez_kazurai_katana_shard_impale_backstab_stuns_front_roots() {
    for (behind, expect_stun) in [(true, true), (false, false)] {
        let (mut s, [kez, foe]) = TestServer::arena([
            Seat::rad(HeroId::KEZ).level(18).max_abilities().shard(),
            Seat::dire(HeroId::PUDGE).east(150).level(20).passive(),
        ])
        .build();
        s.hero(foe).face_toward(if behind {
            arena_east(350)
        } else {
            arena_east(50)
        });
        s.hero(kez).cast_on(Ab::KAZURAI_KATANA, foe).until_cast();
        s.advance(50.ms());
        assert_eq!(s.view(foe).is_stunned(), expect_stun, "behind={behind}");
        assert_eq!(s.view(foe).is_rooted(), !expect_stun, "behind={behind}");
    }
}

#[test]
fn kez_kazurai_katana_illusion_bleeds_but_ally_deny_and_tower_do_not() {
    // Manta illusions of Kez DO apply Kazurai Katana bleed.
    let (mut s, [kez, foe]) = kez_duel(200);
    s.hero(kez).disarm_self(30.s());
    s.hero(foe).level(20);
    let illus = s.spawn_manta_illusions(kez);
    assert_eq!(illus.len(), 2);
    s.unit(illus[0]).attack(foe).until_hit();
    s.unit(illus[0]).stop();
    s.expect_effect(foe, Ef::KAZURAI_BLEED);

    // Negative controls: denying allied creep and attacking enemy tower open NO Kazurai bleed.
    let (mut sc, [kc, _]) = kez_duel(1500);
    let ally_creep = sc.spawn_demo_melee_creep(kc, Team::Radiant, arena_east(120));
    sc.unit(ally_creep).root_self(15.s()).disarm_self(15.s());
    sc.hero(kc).damage_on(ally_creep, 350, DamageKind::Pure);
    sc.hero(kc).attack(ally_creep).until_hit();
    sc.hero(kc).stop();
    if let Some(cv) = sc.try_unit_view(ally_creep) {
        assert!(!cv.has_effect(Ef::KAZURAI_BLEED));
    }

    let tower = sc.nearest_tower(kc, Team::Dire, ARENA_WEST);
    let tower_pos = sc.unit_view(tower).pos;
    sc.hero(kc)
        .invulnerable(true)
        .at(tower_pos - Vec2::from_ints(180, 0));
    let m_tw = sc.checkpoint();
    sc.hero(kc).attack(tower);
    sc.wait_until(2.s(), "Kez hits tower", |s| {
        s.events_for(kc).since(m_tw).damaged(tower).any()
    });
    sc.hero(kc).stop();
    s.expect_no_effect(foe, Ef::SHODO_SAI_MARK);
    sc.expect_no_effect(tower, Ef::KAZURAI_BLEED);
}

#[test]
fn kez_raptor_dance_invuln_no_spell_amp_and_landed_damage_heal() {
    let measure = |with_kaya: bool, with_armor: bool| -> (i32, i32) {
        let (mut s, [kez, foe]) = kez_duel(200);
        s.hero(kez).disarm_self(20.s());
        if with_kaya {
            s.hero(kez).item(ItemId::KAYA).item(ItemId::KAYA);
        }
        s.hero(kez).refresh().set_pools(25, 100);
        s.hero(foe).level(20);
        if with_armor {
            for _ in 0..4 {
                s.hero(foe).item("item_platemail");
            }
        }
        let hp0 = s.view(kez).hp;
        let start = s.game_time();
        let mark = s.checkpoint();
        s.hero(kez).cast(Ab::RAPTOR_DANCE);
        s.advance(70.ms());
        s.expect_status(kez, StatusFlags::INVULNERABLE);
        s.advance(250.ms());
        s.expect_no_status(kez, StatusFlags::INVULNERABLE);
        s.wait_effect(kez, Ef::RAPTOR_DANCE);
        s.expect_no_status(kez, StatusFlags::DEBUFF_IMMUNE);
        s.expect_status(kez, StatusFlags::SILENCED);
        s.expect_status(kez, StatusFlags::MUTED);
        s.expect_status(kez, StatusFlags::DISARMED);
        s.wait_effect_end(kez, Ef::RAPTOR_DANCE);
        let hits = s
            .events_for(kez)
            .since(mark)
            .damaged(foe)
            .by_ability(Ab::RAPTOR_DANCE)
            .amounts();
        let damage: i32 = hits.iter().sum();
        // Heal 100% of damage lost. The wire ceils each slash, while both HP
        // snapshots floor. Charge regeneration only for this cast's elapsed frames.
        let frames = ((s.game_time() - start).as_nanos() * 30 + 500_000_000) / 1_000_000_000;
        let regen = s.view(kez).hp_regen.mul_ratio(frames as i32, 30);
        let gain = s.view(kez).hp - hp0;
        let lo = damage - hits.len() as i32 + regen.to_int();
        let hi = damage - (-regen).to_int();
        assert!(
            (lo..=hi).contains(&gain),
            "{gain} from {hits:?} + {regen:?}"
        );
        (damage, gain)
    };
    let (dmg_plain, gained_plain) = measure(false, false);
    let (dmg_kaya, _) = measure(true, false);
    let (dmg_armored, gained_armored) = measure(false, true);
    assert!(dmg_plain > 300);
    assert_eq!(dmg_kaya, dmg_plain);
    assert!(dmg_armored < dmg_plain);
    assert!(gained_armored < gained_plain);
}

#[test]
fn kez_raptor_dance_cancelled_by_stun_after_invuln_window() {
    let (mut s, [kez, sven]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).max_abilities().passive(),
        Seat::dire(HeroId::SVEN)
            .east(200)
            .level(7)
            .learn(Ab::STORM_BOLT, 4)
            .passive(),
    ])
    .build();

    let mark = s.checkpoint();
    s.hero(kez).cast(Ab::RAPTOR_DANCE);
    s.advance(250.ms()); // past 0.2s invuln, still inside 1.0s windup
    s.expect_no_status(kez, StatusFlags::INVULNERABLE);
    s.hero(sven).cast_on(Ab::STORM_BOLT, kez).until_cast();
    s.advance(2.s());
    s.expect_no_effect(kez, Ef::RAPTOR_DANCE);
    assert_eq!(s.ability_damage_since(kez, mark, Ab::RAPTOR_DANCE, sven), 0);
}

#[test]
fn kez_ravens_veil_invis_mark_and_blind() {
    let (mut s, [kez, foe]) = kez_duel(900);
    switch_discipline(&mut s, kez);
    let vis0 = s.view(foe).vision_radius.expect("vision");

    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    s.wait_status(kez, StatusFlags::INVISIBLE);
    s.wait_effect(foe, Ef::SHODO_SAI_MARK);
    s.expect_effect(foe, Ef::RAVENS_VEIL_BLIND);
    assert_eq!(
        s.view(foe).vision_radius.unwrap(),
        vis0 / Fixed::from_int(2)
    );

    // Attacking reveals Kez from Raven's Veil invisibility; blind lasts 4.0s.
    s.hero(kez).at(arena_east(780)).attack(foe).until_hit();
    s.hero(kez).stop();
    s.expect_no_effect(kez, Ef::RAVENS_VEIL);
    s.wait_for_effect_end(foe, Ef::RAVENS_VEIL_BLIND, 5.s());
}

#[test]
fn kez_ravens_veil_chasm_stone_widens_aoe() {
    // Chasm Stone (+40 AoE) widens blast_radius (1500 -> 1540) exactly once.
    for (past_widened, expect_marked) in [(-20, true), (20, false)] {
        let (mut s, [kez, foe]) = kez_duel(900);
        s.hero(kez).item(ItemId::CHASM_STONE).refresh();
        switch_discipline(&mut s, kez);
        let apart = 1500 + 40 + s.view(foe).bound.to_int() + past_widened;
        s.hero(foe).at(arena_east(apart));
        s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
        s.advance(3.s());
        assert_eq!(
            s.view(foe).has_effect(Ef::SHODO_SAI_MARK),
            expect_marked,
            "edge delta={past_widened}"
        );
    }
}

#[test]
fn kez_ability_draft_paired_sai_action_and_no_hidden_shodo_sai() {
    // 1. Drafted Echo Slash exposes paired Falcon Rush without Switch Discipline and casts on L1 21s CD.
    let (mut s, [hero, _]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(ad_kits(Ab::ECHO_SLASH))
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::ECHO_SLASH, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(500)),
        ])
        .build();
    let shown = s.view(hero).ability_bar();
    assert!(
        shown.contains(&Ab::ECHO_SLASH)
            && shown.contains(&Ab::FALCON_RUSH)
            && !shown.contains(&Ab::SWITCH_DISCIPLINE)
    );
    s.hero(hero).cast(Ab::ECHO_SLASH).until_cast();
    let cd = s.view(hero).ability(Ab::ECHO_SLASH).cooldown_left;
    assert_eq!(cd, dotaoss_proto::Ticks::new(21 * 30));

    // 2. Drafted Kazurai Katana bleeds normally and NEVER fires hidden Shodo Sai marks.
    let (mut s2, [h2, f2]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(ad_kits(Ab::KAZURAI_KATANA))
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::KAZURAI_KATANA, 4)
                .item("item_hyperstone")
                .item("item_hyperstone"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(arena_east(140))
                .level(20)
                .passive(),
        ])
        .build();
    for _ in 0..8 {
        s2.hero(h2).attack(f2).until_hit();
    }
    s2.hero(h2).stop();
    s2.expect_effect(f2, Ef::KAZURAI_BLEED);
    s2.expect_no_effect(f2, Ef::SHODO_SAI_MARK);
}

#[test]
fn kez_grappling_claw_waits_for_hook_impact_before_pulling() {
    let (mut s, [kez, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .build();
    let start = s.view(kez).pos;
    s.hero(kez)
        .cast_on(Ab::GRAPPLING_CLAW, axe)
        .until_cast_within(0.5.s());
    assert_eq!(s.view(kez).pos, start, "Kez stays put until hook impacts");
}

#[test]
fn kez_raptor_dance_does_not_cleave_through_battle_fury() {
    let (mut s, [kez, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .max_abilities()
            .item("item_bfury"),
        Seat::dire(HeroId::AXE).east(325),
        Seat::dire(HeroId::SVEN).east(550),
    ])
    .build();
    let log = s.measure(kez, |s| {
        s.hero(kez).cast(Ab::RAPTOR_DANCE);
        s.advance(4.s());
    });
    log.damaged(axe).by_ability(Ab::RAPTOR_DANCE).assert_any();
    log.damaged(sven).by_item("item_bfury").assert_none();
}

#[test]
fn kez_echo_slash_fells_iron_branch_tree_in_its_path() {
    let tree_at = arena_offset(32, 24);
    let (mut s, [kez, _]) = kez_duel(1500);
    s.plant_tree(kez, tree_at);
    s.hero(kez)
        .at(tree_at + Vec2::from_ints(-550, 0))
        .face_toward(tree_at)
        .stop();
    assert_eq!(s.view_of(kez).planted_trees.len(), 1);
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    s.advance(1.s());
    assert!(s.view_of(kez).planted_trees.is_empty());
}

#[test]
fn kez_grappling_claw_destroys_the_targeted_iron_branch_tree() {
    let tree = arena_offset(32, 24);
    let (mut s, [kez, _]) = kez_duel(1500);
    s.plant_tree(kez, tree);
    s.hero(kez).at(tree + Vec2::from_ints(-500, 0)).stop();
    assert!(s.view_of(kez).planted_trees.contains(&tree));
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, tree).until_cast();
    s.advance(1.5.s());
    assert!(!s.view_of(kez).planted_trees.contains(&tree));
}

#[test]
fn falcon_rush_echo_scales_with_bonus_attack_damage() {
    let (mut s, [kez, sky]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .learn(Ab::ECHO_SLASH, 1)
            .item("item_demon_edge")
            .item("item_demon_edge")
            .item("item_demon_edge")
            .item("item_demon_edge"),
        Seat::dire(HeroId::SKYWRATH_MAGE).east(120),
    ])
    .build();
    s.hero(kez)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast_within(0.5.s())
        .cast(Ab::FALCON_RUSH)
        .until_cast_within(0.5.s());
    let log = s.measure(kez, |s| {
        let m = s.checkpoint();
        s.hero(kez).attack(sky);
        s.wait_until(1.2.s(), "Falcon Rush echo hit", |srv| {
            srv.events_for(kez)
                .since(m)
                .damaged(sky)
                .by_ability(Ab::FALCON_RUSH)
                .any()
        });
    });
    let echo = log.damaged(sky).by_ability(Ab::FALCON_RUSH).amounts()[0];
    let attack = log.damaged(sky).by_source_seat(kez).by_attack().amounts()[0];
    let (min_raw, max_raw) = (22 + 27 + 4 * 40, 28 + 27 + 4 * 40);
    assert_eq!(
        (s.view(kez).attack_damage_min, s.view(kez).attack_damage_max),
        (min_raw, max_raw)
    );
    let landed = |raw_tenths: i32| (raw_tenths * 100 + 1009) / 1010;
    let possible: Vec<i32> = (min_raw..=max_raw)
        .filter(|&r| landed(r * 10) == attack)
        .map(|r| landed(r * 3))
        .collect();
    let expected = *possible.first().expect("weapon roll explains attack");
    assert!(possible.iter().all(|&x| x == expected));
    assert_eq!(echo, expected);
}

#[test]
fn kez_shodo_sai_passive_crits_without_applying_stun_mark() {
    let (mut s, [kez, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(19)
            .max_abilities()
            .item("item_moon_shard")
            .item("item_moon_shard"),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(21)
            .item("item_heart")
            .passive(),
    ])
    .build();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(kez).attack(axe);
    assert!(
        !s.wait_until_opt(8.s(), |s| {
            s.view(axe).has_effect(Ef::SHODO_SAI_MARK) || s.view(axe).is_stunned()
        }),
        "Shodo Sai passive must never apply SHODO_SAI_MARK or stun"
    );
    s.events_for(kez)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(Ab::SHODO_SAI))
        .assert_any();
}

#[test]
fn kez_shodo_sai_shard_adds_bonus_stun_to_mark_trigger_not_parry() {
    let (mut s, [kez, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(19).max_abilities().shard(),
        Seat::dire(HeroId::AXE).east(120),
    ])
    .build();
    s.hero(kez).hold().cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.hero(axe).hold();
    s.advance(100.ms());
    let axe_pos = s.view(axe).pos;
    s.hero(kez)
        .face_toward(axe_pos)
        .cast_on(Ab::SHODO_SAI, axe_pos)
        .until_effect(kez, Ef::SHODO_SAI_PARRY);
    s.hold_and_disarm_all(&[kez], 0.8.s());

    s.hero(axe).attack(kez);
    s.wait_effect(axe, Ef::SHODO_SAI_MARK);
    let parry_start = s.game_time();
    s.hero(axe).hold();
    s.wait_status_end(axe, StatusFlags::STUNNED);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.game_time() - parry_start,
        0.4.s(),
        "Shard must not extend Parry counter-stun past 0.4s"
    );

    s.wait_status_end(kez, StatusFlags::DISARMED);
    s.hero(kez).attack(axe);
    s.wait_status(axe, StatusFlags::STUNNED);
    let mark_start = s.game_time();
    s.hero(kez).hold();
    s.wait_status_end(axe, StatusFlags::STUNNED);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.game_time() - mark_start,
        1.s(),
        "Shard Shodo Sai mark trigger stun must be 1.0s (0.8s + 0.2s)"
    );
}

#[test]
fn kez_switch_discipline_katana_swap_grants_pct_bonus_consumed_on_first_hit() {
    let (mut s, [kez, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).item("item_rapier"),
        Seat::dire(HeroId::AXE)
            .east(120)
            .item("item_heart")
            .item("item_heart")
            .passive(),
    ])
    .master_key([3; 32])
    .build();
    s.hero(kez).hold().cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());
    s.hero(kez)
        .refresh_hero(true, false)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_effect(kez, Ef::KEZ_KATANA_SWAP);
    s.hero(axe).refresh_hero(false, true);

    let first_hit = s
        .measure(kez, |s| {
            s.hero(kez).attack(axe).until_hit();
            s.hero(kez).hold();
            s.advance(50.ms());
        })
        .damaged(axe)
        .by_attack()
        .amounts()[0];
    s.expect_no_effect(kez, Ef::KEZ_KATANA_SWAP);

    let second_hit = s
        .measure(kez, |s| {
            s.hero(kez).attack(axe).until_hit();
        })
        .damaged(axe)
        .by_attack()
        .amounts()[0];
    // Each attack may independently roll within the base range and be blocked for 16 by Axe.
    let v = s.view(kez);
    let hit = |amount, bonus| {
        [0, 16].into_iter().any(|block| {
            let roll = |raw| {
                dotaoss_core::Damage::whole(raw)
                    .percent(bonus)
                    .subtract(dotaoss_core::Damage::whole(block))
                    .mitigate(DamageKind::Physical, s.view(axe).armor, 0)
                    .ceil()
            };
            (roll(v.attack_damage_min)..=roll(v.attack_damage_max)).contains(&amount)
        })
    };
    assert!(hit(first_hit, 112), "{first_hit}");
    assert!(hit(second_hit, 100), "{second_hit}");
    assert!(first_hit > second_hit);
}

#[test]
fn kez_echo_slash_deals_equal_damage_on_opening_and_echo_strikes() {
    let (mut s, [kez, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(7).learn(Ab::ECHO_SLASH, 4),
        Seat::dire(HeroId::AXE).east(200).level(21),
    ])
    .master_key([3; 32])
    .passive()
    .build();

    let hits = s
        .measure(kez, |s| {
            s.hero(kez)
                .face_toward(axe)
                .cast(Ab::ECHO_SLASH)
                .until_cast();
            s.advance(2.s());
        })
        .damaged(axe)
        .by_ability(Ab::ECHO_SLASH)
        .amounts();
    assert!(hits.len() >= 2 && hits[0] == hits[1], "{hits:?}");
}

#[test]
fn kez_grappling_claw_tree_lands_at_tree_position() {
    let (mut s, [kez, _]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(7).learn(Ab::GRAPPLING_CLAW, 4),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
    ])
    .passive()
    .build();

    let (tree_idx, tree) = s
        .map_trees()
        .iter()
        .copied()
        .enumerate()
        .find(|(_, t)| t.within(ARENA_WEST, Fixed::from_int(1500)))
        .expect("a tree near ARENA_WEST");
    s.hero(kez)
        .at(tree + Vec2::from_ints(-400, 0))
        .face_toward(tree)
        .hold()
        .cast_on(Ab::GRAPPLING_CLAW, tree)
        .until_cast();
    s.advance(1.5.s());
    assert!(s.view(kez).pos.distance_squared(tree) <= Fixed::from_int(10).squared_raw());
    assert!(s.view_of(kez).felled_trees.contains(&(tree_idx as u32)));
}

#[test]
fn kez_kazurai_katana_active_blocked_by_disarm() {
    let (mut s, [kez, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .learn(Ab::KAZURAI_KATANA, 4)
            .disarmed(),
        Seat::dire(HeroId::AXE).east(180).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let hp_before = s.observe(axe).hp;
    let mana_before = s.observe(kez).mana.value();
    s.hero(kez).cast_on(Ab::KAZURAI_KATANA, axe);
    s.advance(0.5.s());

    (hp_before - s.observe(axe).hp).assert_eq(0);
    s.observe(kez).mana.assert_eq(mana_before);
}

#[test]
fn kez_grappling_claw_disarmed_pulls_and_slows_without_landing_attack() {
    let (mut s, [kez, axe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .learn(Ab::GRAPPLING_CLAW, 4)
            .disarmed(),
        Seat::dire(HeroId::AXE).east(450).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let hp_before = s.observe(axe).hp;
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, axe);
    s.advance(0.6.s());

    // Disarmed Kez still pulls in and applies Grappling Claw slow, but skips the landing attack.
    s.observe(axe).move_speed.assert_eq(Fixed::from_int(100));
    (hp_before - s.observe(axe).hp).assert_eq(0);
}

#[test]
fn kez_raptor_dance_sets_silenced_muted_disarmed_not_debuff_immune() {
    let (mut s, [kez, _axe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(20).learn(Ab::RAPTOR_DANCE, 3),
        Seat::dire(HeroId::AXE).east(220).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(kez).cast(Ab::RAPTOR_DANCE);
    s.advance(1.2.s());

    s.observe(kez).debuff_immune.assert_false();
    s.observe(kez).silenced.assert_true();
    s.observe(kez).muted.assert_true();
    s.observe(kez).disarmed.assert_true();
}

/// [Track 1 / Hunter #9] The first riposte leaves Shodo Sai's 1.5 s parry active.
#[test]
fn dotaoss_bug_kez_shodo_sai_parry_persists_after_first_parry() {
    use dotaoss_proto::EffectId;
    use dotaoss_proto::Fixed;
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [kez, sven]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_kez"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("kez_kazurai_katana"), 4)
            .held()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_sven"))
            .east(140)
            .level(18)
            // Hold alone lets Sven attack during the weapon swap, before the parry.
            .passive(),
    ])
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    let kez_hp0 = s.observe(kez).hp;
    s.hero(kez).cast(ab("kez_switch_weapons"));
    s.advance(0.2.s());
    (kez_hp0.clone() - s.observe(kez).hp).assert_eq(0);
    s.hero(kez).cast_on(ab("kez_shodo_sai"), arena_east(140));
    s.advance(0.2.s());
    s.hero(sven).attack(kez);
    s.advance(0.8.s());

    (kez_hp0 - s.observe(kez).hp).assert_eq(0);
    s.observe(sven)
        .has_effect(EffectId::SHODO_SAI_MARK)
        .assert_true();
    // 310 × (100 + 12 from Sai swap − 25 from parry) / 100, truncated once to Q16.16.
    s.observe(kez)
        .move_speed
        .assert_eq(Fixed::from_ratio(2697, 10));
}

/// Kez Raptor Dance does not stun Kez or spend mana during its 1.0s cast-point windup (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_kez_raptor_dance_windup_stuns_and_spends_mana_early() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [kez, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_kez"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("kez_raptor_dance"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(kez).cast(ab("kez_raptor_dance"));
    s.advance(0.4.s());

    let obs = s.observe(kez);
    obs.stunned.assert_false();
    obs.mana.assert_ge(660);
}

/// Kez retains his mana during Kazurai Katana's attack windup (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_kazurai_katana_spends_mana_after_its_windup() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [kez, sven]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .learn(Ab::KAZURAI_KATANA, 1)
            .mana(200)
            .passive(),
        Seat::dire(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.observe(kez)
        .ability(Ab::KAZURAI_KATANA)
        .level
        .assert_eq(1);
    s.hero(kez)
        .try_cast_on(Ab::KAZURAI_KATANA, sven)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(kez).mana.assert_ge(200);
}

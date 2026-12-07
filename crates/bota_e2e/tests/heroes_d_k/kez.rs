//! Behavioral protocol tests for Kez (`npc_dota_hero_kez`, Dota 7.42a):
//! Switch Discipline HUD swap / stats / CD / respawn / stale queue refusal, shared CDs & Scepter
//! switch window, Echo Slash (line, echo, bleed, no spell amp, L25 +1 strike), Grappling Claw
//! (projectile impact pull speed, rank range, BKB slow suppression), Falcon Rush (echo, phase,
//! slow resist, lunge speed & break range), Talon Toss (True Strike, no spell amp, silence, rank
//! range), Shodo Sai (mark crit & stun, front vs back parry, Shard riposte, parry-cancel Rubick
//! steal), Kazurai Katana (bleed drain, dispel, impale root vs Shard backstab stun, Shard heal,
//! illusion bleed, ally & tower negative controls), Raptor Dance (invuln windup, stun cancel,
//! no spell amp, landed-damage heal), Raven's Veil (invis, mark, blind, Chasm Stone AoE widening),
//! and Ability Draft paired Sai exposure without hidden Shodo Sai.

use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId as Ab, AbilitySlot, DamageKind, DraftedKit, EffectId as Ef, EventKind, Fixed, HeroId,
    Inflictor, ItemId, Order, RejectReason, SlotId, StatusFlags, TalentSlot, Target, Team,
    UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

fn switch_discipline(s: &mut bota_testkit::TestServer, kez: bota_testkit::SeatHandle) {
    s.hero(kez).refresh();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
}

#[test]
fn kez_switch_discipline_hud_stats_cooldown_respawn_and_stale_queue() {
    let (mut s, [kez, foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 500);
    s.hero(kez).level(18).max_abilities().refresh();
    s.hero(foe)
        .root_self(secs(40.0))
        .disarm_self(secs(40.0))
        .at(arena_east(500));

    // 1. Katana HUD layout + range (225) + attack_time ratio vs Sai (1.9s vs 1.5s) + 12% Agi base dmg!
    let shown_kat = s.view(kez).ability_bar();
    assert_eq!(
        shown_kat[..4],
        [
            Ab::ECHO_SLASH,
            Ab::GRAPPLING_CLAW,
            Ab::KAZURAI_KATANA,
            Ab::SWITCH_DISCIPLINE
        ]
    );
    assert_eq!(shown_kat[4..6], [Ab::EMPTY, Ab::RAPTOR_DANCE]);
    assert!(shown_kat.len() <= MAX_ABILITY_SLOTS);
    let kat_rng = s.view(kez).attack_range;
    let kat_at = s.view(kez).attack_time;
    let kat_dmg = s.view(kez).attack_damage;
    assert_eq!(kat_rng, Fixed::from_int(225));

    // Switch Discipline cooldown at L18: 8.0s - 18*0.25s = 3.5s (105t); Octarine (-20%) -> 2.8s (84t); WTF -> 0.
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    let cd_l18 = s.view(kez).ability(Ab::SWITCH_DISCIPLINE).cooldown_left;
    assert!(
        (102..=106).contains(&cd_l18),
        "L18 Switch CD = 3.5s (~105t, got {cd_l18})"
    );

    let shown_sai = s.view(kez).ability_bar();
    assert_eq!(
        shown_sai[..4],
        [
            Ab::FALCON_RUSH,
            Ab::TALON_TOSS,
            Ab::SHODO_SAI,
            Ab::SWITCH_DISCIPLINE
        ]
    );
    assert_eq!(shown_sai[4..6], [Ab::EMPTY, Ab::RAVENS_VEIL]);
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(150));
    assert!(
        s.view(kez).attack_time < kat_at,
        "Sai 1.5s BAT faster than Katana 1.9s BAT"
    );
    assert!(s.view(kez).has_effect(Ef::KEZ_SAI_SWAP));
    let agi = s.view(kez).attributes.agility;
    let kat_bonus = (agi * Fixed::from_ratio(12, 100)).to_int();
    assert_eq!(
        s.view(kez).attack_damage,
        kat_dmg - kat_bonus,
        "Katana 12% Agility base damage bonus ({kat_bonus}) removed in Sai stance"
    );

    // Octarine Core (-20% CD): 3.5s -> 2.8s (84t) + KEZ_KATANA_SWAP buff on return to Katana!
    s.hero(kez).item(ItemId::OCTARINE_CORE).refresh();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    let cd_oct = s.view(kez).ability(Ab::SWITCH_DISCIPLINE).cooldown_left;
    assert!(
        (81..=85).contains(&cd_oct),
        "Octarine Switch CD = 2.8s (~84t, got {cd_oct})"
    );
    assert!(s.view(kez).has_effect(Ef::KEZ_KATANA_SWAP));
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(225));

    // WTF mode -> 0 CD!
    s.wtf(true);
    s.hero(kez)
        .refresh()
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    assert_eq!(s.view(kez).ability(Ab::SWITCH_DISCIPLINE).cooldown_left, 0);
    s.wtf(false);

    // 2. Discipline persists across death & respawn (currently in Sai stance)!
    s.die_and_respawn(kez, foe, ARENA_WEST);
    assert_eq!(
        s.view(kez).ability_bar()[0],
        Ab::FALCON_RUSH,
        "Sai persists after respawn"
    );
    assert_eq!(s.view(kez).attack_range, Fixed::from_int(150));
    switch_discipline(&mut s, kez);
    assert_eq!(
        s.view(kez).ability_bar()[0],
        Ab::ECHO_SLASH,
        "one switch returns to Katana"
    );

    // 3. Stale queued Katana slot-0 click is refused with EmptySlot after switching to Sai (never casts Falcon Rush)!
    let (mut sq, [kq, _fq]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 500);
    sq.hero(kq).level(18).max_abilities().refresh();
    // Hold/Move first, queue Katana slot 0 (Echo Slash) while in Katana layout, then immediately Switch Discipline
    // (IMMEDIATE behavior does not clear queued orders!), then finish Move -> queued slot 0 is stale -> EmptySlot!
    sq.hero(kq).move_to(arena_offset(-100, 0));
    sq.hero(kq).order_queued(Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    });
    sq.hero(kq).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    let mut saw_empty_slot = false;
    let empty: [&[bota_proto::OutgoingOrder]; 2] = [&[], &[]];
    for _ in 0..45 {
        let rej = sq.step_orders_raw(&empty);
        if rej[kq.index()].contains(&RejectReason::EmptySlot) {
            saw_empty_slot = true;
            break;
        }
    }
    assert!(
        saw_empty_slot,
        "stale queued Katana click must be rejected with EmptySlot after stance switch"
    );
    assert!(
        !sq.view(kq).has_effect(Ef::FALCON_RUSH),
        "stale Katana click must cast no Sai spell"
    );
}

#[test]
fn kez_shared_cooldown_and_scepter_switch_window_rules() {
    // 1. Without Scepter: discipline pair (Echo Slash <-> Falcon Rush) shares CD; other pairs untouched!
    let (mut s, [kez, foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 500);
    s.hero(kez).level(18).max_abilities().refresh();
    s.hero(foe)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(500));

    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    let cd_echo = s.view(kez).ability(Ab::ECHO_SLASH).cooldown_left;
    assert!(
        (350..=362).contains(&cd_echo),
        "L4 Echo Slash 12s CD (~360t, got {cd_echo})"
    );
    // Switch to Sai to inspect Falcon Rush & Talon Toss on the wire HUD!
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    let cd_falcon = s.view(kez).ability(Ab::FALCON_RUSH).cooldown_left;
    assert!(
        (cd_echo - 15..=cd_echo).contains(&cd_falcon),
        "Falcon Rush shares Echo Slash CD"
    );
    assert_eq!(
        s.view(kez).ability(Ab::TALON_TOSS).cooldown_left,
        0,
        "other pairs untouched"
    );

    // 2. With Scepter: Switch grants 3s KEZ_SWITCH_AGHS; first cast spares counterpart + refreshes Switch;
    // casting an ability whose counterpart is ALREADY on CD preserves KEZ_SWITCH_AGHS & doesn't overwrite counterpart CD!
    let (mut sa, [ka, fa]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 500);
    sa.hero(ka).level(18).max_abilities().scepter().refresh();
    sa.hero(fa)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(500));

    // Switch to Sai -> gain KEZ_SWITCH_AGHS.
    sa.hero(ka).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert!(sa.view(ka).has_effect(Ef::KEZ_SWITCH_AGHS));
    // Cast Falcon Rush -> spares Echo Slash, consumes KEZ_SWITCH_AGHS, refreshes Switch Discipline!
    sa.hero(ka).cast(Ab::FALCON_RUSH).until_cast();
    let falcon_cd1 = sa.view(ka).ability(Ab::FALCON_RUSH).cooldown_left;
    assert!((350..=362).contains(&falcon_cd1));
    assert_eq!(sa.view(ka).ability(Ab::SWITCH_DISCIPLINE).cooldown_left, 0);
    assert!(!sa.view(ka).has_effect(Ef::KEZ_SWITCH_AGHS));

    // Switch back to Katana -> Echo Slash is READY (spared!) AND Kez gains fresh KEZ_SWITCH_AGHS while Falcon Rush cools down!
    sa.hero(ka).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert_eq!(
        sa.view(ka).ability(Ab::ECHO_SLASH).cooldown_left,
        0,
        "Scepter spared Echo Slash"
    );
    assert!(sa.view(ka).has_effect(Ef::KEZ_SWITCH_AGHS));

    // Cast Echo Slash while Falcon Rush is ALREADY on CD -> preserves KEZ_SWITCH_AGHS and leaves Falcon Rush CD unreset!
    sa.hero(ka).cast(Ab::ECHO_SLASH).until_cast();
    assert!(
        sa.view(ka).has_effect(Ef::KEZ_SWITCH_AGHS),
        "casting ability whose counterpart is already on CD must preserve Scepter window"
    );
    // Cast Grappling Claw (whose counterpart Talon Toss is ready) -> spares Talon Toss & consumes preserved window!
    sa.hero(ka).cast_on(Ab::GRAPPLING_CLAW, fa).until_cast();
    assert!(!sa.view(ka).has_effect(Ef::KEZ_SWITCH_AGHS));
    assert_eq!(sa.view(ka).ability(Ab::SWITCH_DISCIPLINE).cooldown_left, 0);
    sa.hero(ka).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert_eq!(
        sa.view(ka).ability(Ab::TALON_TOSS).cooldown_left,
        0,
        "preserved window spared Talon Toss"
    );
    // Falcon Rush must have continued ticking down (not been reset to 360t when Echo Slash was cast)!
    let falcon_cd_now = sa.view(ka).ability(Ab::FALCON_RUSH).cooldown_left;
    assert!(
        falcon_cd_now < falcon_cd1 - 5,
        "Falcon Rush CD must not reset when Echo Slash was cast (was {falcon_cd1}, now {falcon_cd_now})"
    );
}

#[test]
fn kez_echo_slash_line_echo_no_spell_amp_bleed_and_l25_strike_count() {
    // 1. Echo Slash hits along facing line, opens Kazurai bleed, echoes again, and ignores spell amp!
    let run = |with_kaya: bool, with_l25: bool| -> (usize, i32, bool) {
        let (mut s, [kez, foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 500);
        s.hero(kez)
            .level(25)
            .max_abilities()
            .disarm_self(secs(20.0));
        if with_kaya {
            s.hero(kez).item(ItemId::KAYA).item(ItemId::KAYA);
        }
        if with_l25 {
            s.hero(kez).talent(TalentSlot(6)); // L25L +1 Echo Slash strike
        }
        s.hero(kez).refresh();
        s.hero(foe)
            .root_self(secs(20.0))
            .disarm_self(secs(20.0))
            .at(arena_east(500));
        // Face east toward foe before casting Echo Slash.
        s.hero(kez).move_to(arena_east(100));
        s.advance(ms(150));
        s.hero(kez).stop();
        s.hero(kez).at(ARENA_WEST);

        let mark = s.checkpoint();
        s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
        s.advance(secs(2.6));
        let hits = s
            .events_for(kez)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::ECHO_SLASH))
            .amounts();
        let bleed = s.view(foe).has_effect(Ef::KAZURAI_BLEED);
        (hits.len(), hits.first().copied().unwrap_or(0), bleed)
    };

    let (base_n, base_first, bleed) = run(false, false);
    let (amp_n, amp_first, _) = run(true, false);
    let (l25_n, _, _) = run(false, true);
    assert!(bleed, "Echo Slash attack must open Kazurai Katana bleed");
    assert_eq!(base_n, 2, "base Echo Slash hits twice (slash + 1 echo)");
    assert_eq!(amp_n, 2);
    assert!(
        (amp_first - base_first).abs() <= 4,
        "Echo Slash is an attack unaffected by spell amp (base={base_first}, kaya={amp_first})"
    );
    assert_eq!(
        l25_n, 3,
        "L25L strike count talent adds +1 Echo Slash echo (3 hits total)"
    );
}

#[test]
fn kez_grappling_claw_pull_speed_rank_range_and_bkb_slow_suppression() {
    // 1. Projectile impact starts 1800 u/s pull, carries Kez to target, slows & strikes on arrival!
    let (mut s, [kez, foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 800);
    s.hero(kez).level(18).max_abilities().refresh();
    s.hero(foe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(800));
    let start = s.view(kez).pos;
    let hp0 = s.view(foe).hp;

    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe).until_cast();
    // Claw projectile flies first before pull starts!
    s.wait_until(secs(0.6), "Grappling Claw pull starts", |s| {
        s.view(kez).pos.x > start.x + Fixed::from_int(30)
    });
    let p1 = s.view(kez).pos;
    s.advance(ms(100)); // 3 ticks at 60 u/tick = 180u!
    let p2 = s.view(kez).pos;
    let pull_dist = (p2.x - p1.x).to_int();
    assert!(
        pull_dist >= 140,
        "Grappling Claw pulls at ~1800 u/s (moved {pull_dist}u in 0.1s)"
    );
    s.advance(secs(0.6));
    assert!(
        s.view(kez)
            .pos
            .within(s.view(foe).pos, Fixed::from_int(200))
    );
    assert!(s.view(foe).has_effect(Ef::GRAPPLING_CLAW_SLOW));
    assert!(s.view(foe).hp < hp0, "Grappling Claw attacks on arrival");

    // 2. Cast range increases with rank (L1=650 must walk from 850u, L4=950 casts immediately from 850u)!
    let (mut sr1, [kr1, fr1]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 850);
    sr1.hero(kr1).level(18).skills(&[(Ab::GRAPPLING_CLAW, 1)]);
    sr1.hero(fr1)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(850));
    sr1.hero(kr1).cast_on(Ab::GRAPPLING_CLAW, fr1);
    sr1.advance(ms(150));
    assert_eq!(
        sr1.view(kr1).ability(Ab::GRAPPLING_CLAW).cooldown_left,
        0,
        "L1 (650u) must walk before casting at 850u"
    );

    let (mut sr4, [kr4, fr4]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 850);
    sr4.hero(kr4).level(18).skills(&[(Ab::GRAPPLING_CLAW, 4)]);
    sr4.hero(fr4)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(850));
    sr4.hero(kr4).cast_on(Ab::GRAPPLING_CLAW, fr4);
    sr4.advance(ms(150));
    assert!(
        sr4.view(kr4).ability(Ab::GRAPPLING_CLAW).cooldown_left > 0,
        "L4 (950u) casts immediately at 850u"
    );

    // 3. Targets Debuff-Immune (BKB) enemy and still pulls Kez, while slow is suppressed!
    let (mut sb, [kb, fb]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 500);
    sb.hero(kb).level(18).max_abilities().refresh();
    sb.hero(fb)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .item("item_black_king_bar")
        .at(arena_east(500))
        .use_item("item_black_king_bar")
        .until_cast();
    let ms0 = sb.view(fb).move_speed;
    let x0 = sb.view(kb).pos.x;
    sb.hero(kb).cast_on(Ab::GRAPPLING_CLAW, fb).until_cast();
    sb.advance(secs(0.8));
    assert!(
        sb.view(kb).pos.x > x0 + Fixed::from_int(150),
        "still grapples to BKB foe"
    );
    assert_eq!(sb.view(fb).move_speed, ms0, "slow suppressed under BKB");
}

#[test]
fn kez_falcon_rush_echo_phase_slow_resist_and_lunge_speed_break_range() {
    // 1. Falcon Rush grants phase + 60% slow resist and echoes each attack!
    let (mut s, [kez, foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 150);
    s.hero(kez).level(18).max_abilities().refresh();
    s.hero(foe)
        .level(10)
        .skills(&[(Ab::ROT, 4)])
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(150));
    switch_discipline(&mut s, kez);
    let ms_normal = s.view(kez).move_speed;
    // Measure slow under Pudge Rot WITHOUT Falcon Rush vs WITH Falcon Rush (60% slow resist).
    s.hero(foe).cast(Ab::ROT).until_cast();
    s.advance(ms(250));
    let ms_rot_plain = s.view(kez).move_speed;
    assert!(ms_rot_plain < ms_normal);

    s.hero(kez).cast(Ab::FALCON_RUSH).until_cast();
    s.advance(ms(100));
    assert!(s.view(kez).has_effect(Ef::FALCON_RUSH));
    assert!(
        s.view(kez).has_status(StatusFlags::PHASED),
        "Falcon Rush phases Kez"
    );
    assert!(
        s.view(kez).move_speed > ms_rot_plain + Fixed::from_int(20),
        "L4 Falcon Rush 60% slow resist reduces Rot slow ({ms_rot_plain} -> {})",
        s.view(kez).move_speed
    );
    // Attack once -> Falcon Rush adds an echo strike!
    let mark = s.checkpoint();
    s.hero(kez).attack(foe).until_hit();
    s.hero(kez).stop();
    s.advance(ms(350));
    let hits = s.events_for(kez).since(mark).damaged(foe).amounts();
    assert!(hits.len() >= 2, "Falcon Rush echoes Kez's attack: {hits:?}");

    // 2. Lunge speed (850 u/s = ~28.3 u/tick, NOT rush+walk ~39 u/tick!), stops in reach,
    // holds past rush_range up to break_range, breaks off past break_range, and walks for far targets!
    let (mut sl, [kl, fl]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 450);
    sl.hero(kl).level(18).max_abilities().refresh();
    sl.hero(fl)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(450));
    switch_discipline(&mut sl, kl);
    sl.hero(kl).cast(Ab::FALCON_RUSH).until_cast();
    sl.hero(kl).attack(fl);
    let mut step_dists = Vec::new();
    for _ in 0..20 {
        let from = sl.view(kl).pos;
        sl.advance(ms(33)); // 1 tick (33.3ms) -> pure 850 u/s = ~28.3 u/tick!
        let dx = (sl.view(kl).pos.x - from.x).to_int();
        if dx >= 20 {
            step_dists.push(dx);
        } else if !step_dists.is_empty() {
            break;
        }
    }
    assert!(
        step_dists.len() >= 3,
        "expected >= 3 lunge steps at ~28u/t, got {step_dists:?}"
    );
    assert!(
        step_dists.iter().all(|&d| (25..=31).contains(&d)),
        "lunge must move at pure 850 u/s (~28u/tick), never stacking walk speed: {step_dists:?}"
    );
    let reach =
        sl.view(kl).attack_range + sl.view(kl).bound + sl.view(fl).bound + Fixed::from_int(10);
    assert!(
        sl.view(kl).pos.within(sl.view(fl).pos, reach),
        "lunge stops in attack reach"
    );

    // Hold past rush_range (700u) vs break off past break_range (1200u) vs far target (1000u walks)!
    let (mut sb, [kb, fb]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 450);
    sb.hero(kb).level(18).max_abilities().refresh();
    sb.hero(fb)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(450));
    switch_discipline(&mut sb, kb);
    sb.hero(kb).cast(Ab::FALCON_RUSH).until_cast();
    sb.hero(kb).attack(fb);
    sb.advance(ms(70)); // lunge started
    // Move target to +700 (past rush_range, inside break_range) -> continues lunging at ~850 u/s!
    let p_mid = sb.view(kb).pos + Vec2::from_ints(700, 0);
    sb.hero(fb).at(p_mid);
    let x_mid = sb.view(kb).pos.x;
    sb.advance(ms(200)); // 6 ticks -> ~170u lunge
    assert!(
        (sb.view(kb).pos.x - x_mid).to_int() >= 140,
        "lunge holds past rush_range up to break_range"
    );
    // Move target to +1200 (past break_range) -> breaks off and falls back to normal walk (~11u/t)!
    let p_brk = sb.view(kb).pos + Vec2::from_ints(1200, 0);
    sb.hero(fb).at(p_brk);
    let x_brk = sb.view(kb).pos.x;
    sb.advance(ms(200)); // 6 ticks walking -> ~70u, NOT 170u!
    let walked = (sb.view(kb).pos.x - x_brk).to_int();
    assert!(
        (40..=110).contains(&walked),
        "past break_range falls back to walk ({walked}u in 0.2s)"
    );

    // Fresh far target at 1000u (> rush_range): walks instead of lunging!
    let (mut sf, [kf, ff]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 1000);
    sf.hero(kf).level(18).max_abilities().refresh();
    sf.hero(ff)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(1000));
    switch_discipline(&mut sf, kf);
    sf.hero(kf).cast(Ab::FALCON_RUSH).until_cast();
    let x_far0 = sf.view(kf).pos.x;
    sf.hero(kf).attack(ff);
    sf.advance(ms(200));
    assert!(
        (sf.view(kf).pos.x - x_far0).to_int() < 110,
        "far target beyond rush_range is walked to"
    );
}

#[test]
fn kez_talon_toss_damage_silence_true_strike_no_spell_amp_and_rank_range() {
    // True Strike hits 100% evasive Windrun target, silences, and spell amp (Kaya) does NOT boost attack damage!
    // Learn only Grappling Claw/Talon Toss (not Shodo Sai) so passive Sai crits do not skew the comparison.
    let run = |with_kaya: bool| -> i32 {
        let (mut s, [kez, wr]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::WINDRUNNER, 600);
        s.hero(kez)
            .level(18)
            .skills(&[(Ab::GRAPPLING_CLAW, 4)])
            .disarm_self(secs(15.0));
        if with_kaya {
            s.hero(kez).item(ItemId::KAYA).item(ItemId::KAYA);
        }
        s.hero(kez).refresh();
        s.hero(wr)
            .level(7)
            .skills(&[(Ab::WINDRUN, 4)])
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(600));
        switch_discipline(&mut s, kez);
        s.hero(wr).cast(Ab::WINDRUN).until_cast();
        s.wait_for_effect(wr, Ef::WINDRUN, secs(1.0));

        let mark = s.checkpoint();
        s.hero(kez).cast_on(Ab::TALON_TOSS, wr).until_cast();
        s.wait_for_effect(wr, Ef::TALON_TOSS_SILENCE, secs(1.5));
        assert!(s.view(wr).has_status(StatusFlags::SILENCED));
        s.events_for(kez).since(mark).damaged(wr).total()
    };

    let plain = run(false);
    let amplified = run(true);
    assert!(
        plain > 0,
        "Talon Toss True Strike must hit through Windrun 100% evasion"
    );
    assert_eq!(
        amplified, plain,
        "Talon Toss is a fixed-damage attack untouched by spell amp"
    );

    // Rank scaling range (L1=650 must walk from 850u, L4=950 casts immediately from 850u)!
    let (mut sr1, [kr1, fr1]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 850);
    sr1.hero(kr1)
        .level(18)
        .skills(&[(Ab::GRAPPLING_CLAW, 1)])
        .root_self(secs(10.0));
    sr1.hero(fr1)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(850));
    switch_discipline(&mut sr1, kr1);
    sr1.hero(kr1).cast_on(Ab::TALON_TOSS, fr1);
    sr1.advance(ms(300));
    assert_eq!(
        sr1.view(kr1).ability(Ab::TALON_TOSS).cooldown_left,
        0,
        "L1 Talon Toss cannot reach 850u"
    );

    let (mut sr4, [kr4, fr4]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 850);
    sr4.hero(kr4)
        .level(18)
        .skills(&[(Ab::GRAPPLING_CLAW, 4)])
        .root_self(secs(10.0));
    sr4.hero(fr4)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(850));
    switch_discipline(&mut sr4, kr4);
    sr4.hero(kr4).cast_on(Ab::TALON_TOSS, fr4).until_cast();
    assert!(
        sr4.view(kr4).ability(Ab::TALON_TOSS).cooldown_left > 0,
        "L4 Talon Toss reaches 850u"
    );
}

#[test]
fn kez_shodo_sai_mark_crit_parry_front_vs_back_shard_riposte_and_rubick_steal() {
    // 1. Parry front negates a lethal attack, stuns & marks attacker, swaps HUD slot 2 back to SHODO_SAI;
    // Shodo Sai mark crit multiplies paid damage ~2x and spends mark + stuns; Shard parry adds +50% riposte crit!
    let (mut s, [kez, foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 150);
    s.hero(kez).level(18).max_abilities().refresh();
    s.hero(foe)
        .item(ItemId::RAPIER)
        .root_self(secs(30.0))
        .at(arena_east(150));
    switch_discipline(&mut s, kez);

    // First measure baseline non-crit plain Sai hit on foe (no mark).
    let plain_hit = (0..6)
        .find_map(|_| {
            let m = s.checkpoint();
            s.hero(kez).attack(foe).until_hit();
            s.hero(kez).stop();
            s.events_for(kez).since(m).all().find_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    critical: false,
                    ..
                } if Some(target) == s.entity_of(kez, foe) => Some(amount),
                _ => None,
            })
        })
        .expect("baseline non-crit Sai hit");

    // Drop Kez to low HP (10% < lethal Rapier hit), parry TOWARD foe -> lethal blow negated!
    s.hero(kez).set_pools(10, 100);
    s.hero(kez)
        .cast_on(Ab::SHODO_SAI, arena_east(150))
        .until_cast();
    assert_eq!(s.view(kez).ability_bar()[2], Ab::SHODO_SAI_PARRY_CANCEL);
    let hp_before_parry = s.view(kez).hp;
    s.hero(foe).attack(kez);
    s.wait_for_effect(foe, Ef::SHODO_SAI_MARK, secs(2.0));
    s.hero(foe).stop();
    assert!(s.is_alive(kez), "parried lethal blow never lands");
    assert!(s.view(kez).hp >= hp_before_parry);
    assert!(
        s.view(foe).has_status(StatusFlags::STUNNED),
        "attacker stunned on parry"
    );
    assert_eq!(s.view(kez).ability_bar()[2], Ab::SHODO_SAI);

    // Follow-up attack immediately consumes the mark, stuns foe, and crits for ~2x paid hit!
    let m_crit = s.checkpoint();
    s.hero(kez).attack(foe).until_hit();
    s.hero(kez).stop();
    s.advance(ms(50));
    let crit_hit = s.events_for(kez).since(m_crit).damaged(foe).total();
    assert!(
        !s.view(foe).has_effect(Ef::SHODO_SAI_MARK),
        "crit spends mark"
    );
    assert!(
        s.view(foe).has_status(StatusFlags::STUNNED),
        "marked hit stuns foe"
    );
    assert!(
        crit_hit >= plain_hit * 16 / 10 && crit_hit <= plain_hit * 24 / 10,
        "Shodo Sai mark crit multiplies paid hit ~2x: plain={plain_hit}, crit={crit_hit}"
    );

    // With Shard: parry riposte adds +50% crit damage (~2.5x paid hit, strictly > un-sharded crit)!
    s.hero(kez).shard().refresh();
    s.hero(foe).refresh();
    s.hero(kez)
        .cast_on(Ab::SHODO_SAI, arena_east(150))
        .until_cast();
    s.hero(foe).attack(kez);
    s.wait_for_effect(foe, Ef::SHODO_SAI_MARK, secs(2.0));
    s.hero(foe).stop();
    let m_shard = s.checkpoint();
    s.hero(kez).attack(foe).until_hit();
    s.hero(kez).stop();
    s.advance(ms(50));
    let shard_crit = s.events_for(kez).since(m_shard).damaged(foe).total();
    assert!(
        shard_crit > crit_hit + 20,
        "Shard parry riposte (+50% crit) hits harder than plain mark crit: plain={crit_hit}, shard={shard_crit}"
    );

    // 2. Attack from BEHIND is NOT parried!
    let (mut sb, [kb, fb]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 150);
    sb.hero(kb).level(18).max_abilities().refresh();
    sb.hero(fb).root_self(secs(15.0)).at(arena_east(150));
    switch_discipline(&mut sb, kb);
    // Parry facing WEST (away from foe at arena_east(150)).
    sb.hero(kb)
        .cast_on(Ab::SHODO_SAI, arena_offset(-200, 0))
        .until_cast();
    let hp0 = sb.view(kb).hp;
    sb.hero(fb).attack(kb).until_hit();
    sb.hero(fb).stop();
    assert!(sb.view(kb).hp < hp0, "attack from behind is not parried");
    assert!(!sb.view(fb).has_effect(Ef::SHODO_SAI_MARK));

    // 3. Cancelling a parry via SHODO_SAI_PARRY_CANCEL leaves SHODO_SAI as Rubick's Spell Steal source!
    let (mut sr, [kr, rub]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ).at(ARENA_WEST).level(18),
            SeatSpec::dire(HeroId::RUBICK)
                .at(arena_east(600))
                .level(6)
                .learn(Ab::SPELL_STEAL, 1),
        ])
        .build();
    sr.hero(kr).max_abilities().refresh();
    sr.hero(rub)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(600));
    switch_discipline(&mut sr, kr);
    sr.hero(kr)
        .cast_on(Ab::SHODO_SAI, arena_east(150))
        .until_cast();
    assert_eq!(sr.view(kr).ability_bar()[2], Ab::SHODO_SAI_PARRY_CANCEL);
    sr.hero(kr).cast(Ab::SHODO_SAI_PARRY_CANCEL).until_cast();
    assert_eq!(
        sr.view(kr).ability_bar()[2],
        Ab::SHODO_SAI,
        "parry cancelled"
    );
    sr.hero(rub).cast_on(Ab::SPELL_STEAL, kr).until_cast();
    sr.wait_until(secs(1.5), "Rubick steals Shodo Sai", |s| {
        s.view(rub).try_ability(Ab::SHODO_SAI).is_some()
    });
}

#[test]
fn kez_kazurai_katana_bleed_dispel_impale_shard_backstab_illusion_ally_tower() {
    // 1. Bleed drains pool, Basic Dispel (Lotus Orb) ends bleed, active impale opens half pool & roots (without Shard),
    // Shard heals Kez from bleed, Shard impale from behind STUNS vs front ROOTS (passive bleed ignores angle)!
    let (mut s, [kez, foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 150);
    s.hero(kez).level(18).max_abilities().shard().refresh();
    s.hero(foe)
        .level(20)
        .item(ItemId::LOTUS_ORB)
        .root_self(secs(40.0))
        .disarm_self(secs(40.0))
        .at(arena_east(150));

    // Compare Kez HP gain on active Kazurai Katana impale WITHOUT Shard vs WITH Shard!
    let impale_hp_gain = |with_shard: bool| -> i32 {
        let (mut sg, [kg, fg]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 150);
        sg.hero(kg).level(18).max_abilities().item(ItemId::RAPIER);
        if with_shard {
            sg.hero(kg).shard();
        }
        sg.hero(kg).refresh().set_pools(25, 100);
        sg.hero(fg)
            .level(25)
            .root_self(secs(20.0))
            .disarm_self(secs(20.0))
            .at(arena_east(150));
        for _ in 0..4 {
            sg.hero(kg).attack(fg).until_hit();
        }
        sg.hero(kg).stop();
        assert!(sg.view(fg).has_effect(Ef::KAZURAI_BLEED));
        let hp0 = sg.view(kg).hp;
        sg.hero(kg).cast_on(Ab::KAZURAI_KATANA, fg).until_cast();
        sg.advance(ms(150));
        sg.view(kg).hp - hp0
    };
    let gain_no_shard = impale_hp_gain(false);
    let gain_with_shard = impale_hp_gain(true);
    assert!(
        gain_with_shard > gain_no_shard + 20,
        "Shard Kazurai Katana impale heals Kez for opened bleed (no_shard=+{gain_no_shard}, with_shard=+{gain_with_shard})"
    );

    // Apply bleed and verify ticking + Basic Dispel (Lotus Orb) cleanses Kazurai bleed completely!
    for _ in 0..4 {
        s.hero(kez).attack(foe).until_hit();
    }
    s.hero(kez).stop();
    assert!(s.view(foe).has_effect(Ef::KAZURAI_BLEED));
    let mark_heal = s.checkpoint();
    s.advance(secs(1.2));
    let bleed_ticks = s.ability_damage_since(kez, mark_heal, Ab::KAZURAI_KATANA, foe);
    assert!(bleed_ticks > 0, "Kazurai bleed ticks over time");

    // Basic Dispel (Lotus Orb) cleanses Kazurai bleed completely!
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(ms(50));
    assert!(!s.view(foe).has_effect(Ef::KAZURAI_BLEED));
    let m_post_dispel = s.checkpoint();
    s.advance(secs(2.0));
    assert_eq!(
        s.ability_damage_since(kez, m_post_dispel, Ab::KAZURAI_KATANA, foe),
        0
    );

    // Without Shard: active impale roots (never stuns), attacks, and opens half of existing bleed pool!
    let (mut sn, [kn, fn_foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 150);
    sn.hero(kn).level(18).max_abilities().refresh();
    sn.hero(fn_foe)
        .level(20)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(150));
    for _ in 0..3 {
        sn.hero(kn).attack(fn_foe).until_hit();
    }
    sn.hero(kn).stop();
    let m_imp = sn.checkpoint();
    sn.hero(kn).cast_on(Ab::KAZURAI_KATANA, fn_foe).until_cast();
    sn.advance(ms(50));
    assert!(
        sn.view(fn_foe).has_status(StatusFlags::ROOTED),
        "base impale roots"
    );
    assert!(
        !sn.view(fn_foe).has_status(StatusFlags::STUNNED),
        "base impale does not stun"
    );
    assert!(
        sn.events_for(kn).since(m_imp).damaged(fn_foe).total() > 0,
        "impale attacks & bursts bleed"
    );

    // With Shard: active impale from BEHIND stuns, from FRONT roots!
    for (behind, expect_stun) in [(true, true), (false, false)] {
        let (mut sa, [ka, fa]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 150);
        sa.hero(ka).level(18).max_abilities().shard().refresh();
        sa.hero(fa)
            .level(20)
            .disarm_self(secs(20.0))
            .at(arena_east(150));
        // Turn Pudge either east (away from Kez -> behind=true) or west (toward Kez -> behind=false).
        let walk_dir = if behind {
            arena_east(350)
        } else {
            arena_east(50)
        };
        sa.hero(fa).move_to(walk_dir);
        sa.advance(ms(200));
        sa.hero(fa).stop().at(arena_east(150));
        sa.hero(ka).cast_on(Ab::KAZURAI_KATANA, fa).until_cast();
        sa.advance(ms(50));
        assert_eq!(
            sa.view(fa).has_status(StatusFlags::STUNNED),
            expect_stun,
            "Shard impale behind={behind} stunned mismatch"
        );
        assert_eq!(
            sa.view(fa).has_status(StatusFlags::ROOTED),
            !expect_stun,
            "Shard impale behind={behind} rooted mismatch"
        );
    }

    // 2. Real Dota 7.42a: Manta illusions of Kez DO apply Kazurai Katana bleed; ally denies & towers do NOT!
    let (mut si, [ki, fi]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 200);
    si.hero(ki)
        .level(18)
        .max_abilities()
        .item(ItemId::MANTA)
        .disarm_self(secs(30.0))
        .refresh();
    si.hero(fi)
        .level(20)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(200));
    si.hero(ki).use_item(ItemId::MANTA).until_cast();
    si.advance(ms(300));
    let illus = si.illusions_on_team(ki, Team::Radiant);
    assert_eq!(illus.len(), 2);
    si.unit(illus[0]).attack(fi).until_hit();
    si.unit(illus[0]).stop();
    assert!(
        si.view(fi).has_effect(Ef::KAZURAI_BLEED),
        "Kez Manta illusion applies Kazurai Katana bleed (verified live on Dota 7.42a)"
    );

    // Negative controls: denying allied creep and attacking enemy tower open NO Kazurai bleed!
    let (mut sc, [kc, _fc]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 1500);
    sc.hero(kc).level(18).max_abilities().refresh();
    let ally_creep = sc.spawn_demo_melee_creep(kc, Team::Radiant, arena_east(120));
    sc.unit(ally_creep)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    sc.hero(kc).damage_on(ally_creep, 350, DamageKind::Pure); // < 50% HP -> deniable
    sc.hero(kc).attack(ally_creep).until_hit();
    sc.hero(kc).stop();
    if let Some(cv) = sc.try_unit_view(ally_creep) {
        assert!(
            !cv.has_effect(Ef::KAZURAI_BLEED),
            "ally deny opens no Kazurai bleed"
        );
    }

    let (tower_id, tower_pos) = sc
        .view_of(kc)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| (u.pos - ARENA_WEST).length_squared())
        .map(|u| (u.id, u.pos))
        .expect("Dire tower");
    sc.hero(kc)
        .invulnerable(true)
        .at(tower_pos - Vec2::from_ints(180, 0));
    let m_tw = sc.checkpoint();
    sc.hero(kc).order(Order::Attack {
        target: Target::Unit(tower_id),
    });
    sc.wait_until(secs(2.0), "Kez hits tower", |s| {
        s.events_for(kc).since(m_tw).damaged_unit(tower_id).count() >= 1
    });
    sc.hero(kc).stop();
    assert!(
        !sc.view_of(kc)
            .unit(tower_id)
            .unwrap()
            .has_effect(Ef::KAZURAI_BLEED),
        "attacks on a tower open no Kazurai bleed"
    );
}

#[test]
fn kez_raptor_dance_windup_invuln_stun_cancel_no_spell_amp_and_landed_heal() {
    // 1. Invulnerable during 0.2s invuln_period, own windup hold does NOT cancel dance,
    // slashes while Debuff-Immune, ignores spell amp, and heals strictly for LANDED damage!
    let measure = |with_kaya: bool, with_armor: bool| -> (i32, i32) {
        let (mut s, [kez, foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 200);
        s.hero(kez)
            .level(18)
            .max_abilities()
            .disarm_self(secs(20.0));
        if with_kaya {
            s.hero(kez).item(ItemId::KAYA).item(ItemId::KAYA);
        }
        s.hero(kez).refresh().set_pools(25, 100);
        s.hero(foe)
            .level(20)
            .root_self(secs(20.0))
            .disarm_self(secs(20.0))
            .at(arena_east(200));
        if with_armor {
            s.hero(foe)
                .item("item_platemail")
                .item("item_platemail")
                .item("item_platemail")
                .item("item_platemail");
        }
        let hp0 = s.view(kez).hp;
        let mark = s.checkpoint();
        s.hero(kez).cast(Ab::RAPTOR_DANCE).until_cast();
        s.advance(ms(70));
        assert!(
            s.view(kez).has_status(StatusFlags::INVULNERABLE),
            "invuln during 0.2s windup start"
        );
        s.advance(ms(250));
        assert!(
            !s.view(kez).has_status(StatusFlags::INVULNERABLE),
            "invuln lasts only 0.2s"
        );
        s.wait_for_effect(kez, Ef::RAPTOR_DANCE, secs(1.5));
        assert!(
            s.view(kez).has_status(StatusFlags::DEBUFF_IMMUNE),
            "debuff immune while slashing"
        );
        s.wait_for_effect_end(kez, Ef::RAPTOR_DANCE, secs(3.0));
        let dmg = s.ability_damage_since(kez, mark, Ab::RAPTOR_DANCE, foe);
        let gained = s.view(kez).hp - hp0;
        (dmg, gained)
    };

    // Baseline passive HP regen over the same ~2.4s window with no Raptor Dance cast.
    let regen_baseline = {
        let (mut sr, [kr, _fr]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 200);
        sr.hero(kr)
            .level(18)
            .max_abilities()
            .disarm_self(secs(20.0))
            .refresh()
            .set_pools(25, 100);
        let hp0 = sr.view(kr).hp;
        sr.advance(secs(2.4));
        sr.view(kr).hp - hp0
    };

    let (dmg_plain, gained_plain) = measure(false, false);
    let (dmg_kaya, _) = measure(true, false);
    let (dmg_armored, gained_armored) = measure(false, true);
    let heal_plain = gained_plain - regen_baseline;
    let heal_armored = gained_armored - regen_baseline;
    assert!(dmg_plain > 300);
    assert_eq!(
        dmg_kaya, dmg_plain,
        "Raptor Dance slashes are attacks untouched by spell amp"
    );
    assert!(
        (heal_armored - dmg_armored).abs() <= 15 && heal_armored < heal_plain,
        "Raptor Dance heals for LANDED damage, not pre-armor damage: armored=(dmg={dmg_armored}, heal={heal_armored}), plain=(dmg={dmg_plain}, heal={heal_plain})"
    );

    // 2. Enemy stun after 0.2s invuln_period during windup cancels Raptor Dance (0 damage)!
    let (mut sc, [kc, sven]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::SVEN, 200);
    sc.hero(kc)
        .level(18)
        .max_abilities()
        .disarm_self(secs(15.0))
        .refresh();
    sc.hero(sven)
        .level(7)
        .skills(&[(Ab::STORM_BOLT, 4)])
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(200));
    let mc = sc.checkpoint();
    sc.hero(kc).cast(Ab::RAPTOR_DANCE).until_cast();
    sc.advance(ms(250)); // past 0.2s invuln, still inside 1.0s windup
    assert!(!sc.view(kc).has_status(StatusFlags::INVULNERABLE));
    sc.hero(sven).cast_on(Ab::STORM_BOLT, kc).until_cast();
    sc.advance(secs(2.0));
    assert!(!sc.view(kc).has_effect(Ef::RAPTOR_DANCE));
    assert_eq!(
        sc.ability_damage_since(kc, mc, Ab::RAPTOR_DANCE, sven),
        0,
        "enemy stun during Raptor Dance windup cancels the dance"
    );
}

#[test]
fn kez_ravens_veil_invis_mark_blind_and_chasm_stone_aoe_widening() {
    // 1. Hides Kez (broken by attack), marks & blinds enemy heroes (50% vision for 4s)!
    let (mut s, [kez, foe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 900);
    s.hero(kez).level(18).max_abilities().refresh();
    s.hero(foe)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(900));
    switch_discipline(&mut s, kez);
    let vis0 = s.view(foe).vision_radius.expect("vision");

    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    s.wait_for_status(kez, StatusFlags::INVISIBLE, secs(1.0));
    s.wait_for_effect(foe, Ef::SHODO_SAI_MARK, secs(2.0));
    assert!(s.view(foe).has_effect(Ef::RAVENS_VEIL_BLIND));
    assert_eq!(
        s.view(foe).vision_radius.unwrap(),
        vis0 / Fixed::from_int(2)
    );
    // Attacking reveals Kez from Raven's Veil invisibility!
    s.hero(kez).at(arena_east(780));
    s.hero(kez).attack(foe).until_hit();
    s.hero(kez).stop();
    assert!(!s.view(kez).has_effect(Ef::RAVENS_VEIL));
    // Blind lasts 4.0s.
    s.wait_for_effect_end(foe, Ef::RAVENS_VEIL_BLIND, secs(5.0));

    // 2. Chasm Stone (+40 AoE) widens blast_radius (1500 -> 1540) exactly once!
    for (past_widened, expect_marked) in [(-20, true), (20, false)] {
        let (mut sw, [kw, fw]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::PUDGE, 900);
        sw.hero(kw)
            .level(18)
            .max_abilities()
            .item(ItemId::CHASM_STONE)
            .refresh();
        switch_discipline(&mut sw, kw);
        let bound = sw.view(fw).bound.to_int();
        let apart = 1500 + 40 + bound + past_widened;
        sw.hero(fw)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(apart));
        sw.hero(kw).cast(Ab::RAVENS_VEIL).until_cast();
        sw.advance(secs(3.0));
        assert_eq!(
            sw.view(fw).has_effect(Ef::SHODO_SAI_MARK),
            expect_marked,
            "Chasm Stone Raven's Veil edge delta={past_widened}"
        );
    }
}

#[test]
fn kez_ability_draft_paired_sai_action_and_no_hidden_shodo_sai() {
    // 1. Drafted Echo Slash exposes paired Falcon Rush without Switch Discipline and casts on L1 21s CD!
    let kits1 = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::ECHO_SLASH, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [hero, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(kits1)
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::ECHO_SLASH, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(500)),
        ])
        .build();
    let shown = s.view(hero).ability_bar();
    assert!(shown.contains(&Ab::ECHO_SLASH));
    assert!(
        shown.contains(&Ab::FALCON_RUSH),
        "AD exposes paired Sai action without Switch Discipline"
    );
    assert!(!shown.contains(&Ab::SWITCH_DISCIPLINE));
    s.hero(hero).cast(Ab::ECHO_SLASH).until_cast();
    let cd = s.view(hero).ability(Ab::ECHO_SLASH).cooldown_left;
    assert!(
        (620..=632).contains(&cd),
        "L1 drafted Echo Slash 21s CD (~630t, got {cd})"
    );

    // 2. Drafted Kazurai Katana bleeds normally and NEVER fires hidden Shodo Sai marks!
    let kits2 = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::KAZURAI_KATANA, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s2, [h2, f2]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(kits2)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::KAZURAI_KATANA, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(140)).level(20),
        ])
        .build();
    s2.hero(h2)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .root_self(secs(20.0));
    s2.hero(f2)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(140));
    for _ in 0..8 {
        s2.hero(h2).attack(f2).until_hit();
    }
    s2.hero(h2).stop();
    assert!(
        s2.view(f2).has_effect(Ef::KAZURAI_BLEED),
        "drafted Kazurai Katana still bleeds"
    );
    assert!(
        !s2.view(f2).has_effect(Ef::SHODO_SAI_MARK),
        "drafted Katana runs no hidden Shodo Sai"
    );
}

#[test]
fn kez_grappling_claw_waits_for_hook_impact_before_pulling() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(800, 0)),
        ])
        .build();
    let start = s.view(kez).pos;
    s.hero(kez)
        .cast_on(AbilityId::GRAPPLING_CLAW, axe)
        .until_cast_within(secs(0.5));
    assert_eq!(s.view(kez).pos, start, "Kez stays put until hook impacts");
}

#[test]
fn kez_raptor_dance_does_not_cleave_through_battle_fury() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [kez, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_bfury")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(325, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(550, 0)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(kez).cast(AbilityId::RAPTOR_DANCE);
    s.advance(secs(4.0));
    s.events_for(kez)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::RAPTOR_DANCE)
        .assert_any();
    s.events_for(kez)
        .since(mark)
        .damaged(sven)
        .by_item("item_bfury")
        .assert_none();
}

#[test]
fn kez_echo_slash_fells_iron_branch_tree_in_its_path() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let tree_at = Vec2::from_ints(8032, 5024);
    let (mut s, [kez, axe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::AXE, 1500);
    let _ = axe;
    s.hero(kez).level(18).max_abilities();
    s.plant_tree(kez, tree_at);
    // Walk briefly east so Kez faces directly toward the planted tree.
    s.hero(kez)
        .at(tree_at + Vec2::from_ints(-550, 0))
        .move_to(tree_at);
    s.advance(ms(400));
    s.hero(kez).stop().at(tree_at + Vec2::from_ints(-550, 0));
    assert_eq!(s.view_of(kez).planted_trees.len(), 1);

    s.hero(kez).cast(AbilityId::ECHO_SLASH).until_cast();
    s.advance(secs(1.0));
    assert!(s.view_of(kez).planted_trees.is_empty());
}

#[test]
fn kez_grappling_claw_destroys_the_targeted_iron_branch_tree() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let tree = Vec2::from_ints(8032, 5024);
    let (mut s, [kez, axe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::AXE, 1500);
    let _ = axe;
    s.hero(kez).level(18).max_abilities();
    s.plant_tree(kez, tree);
    s.hero(kez).at(tree + Vec2::from_ints(-500, 0)).stop();
    assert!(s.view_of(kez).planted_trees.contains(&tree));

    s.hero(kez)
        .cast_on(AbilityId::GRAPPLING_CLAW, tree)
        .until_cast();
    s.advance(secs(1.5));
    assert!(!s.view_of(kez).planted_trees.contains(&tree));
}

#[test]
fn kez_scepter_resets_switch_and_spares_the_alternate_cooldown() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_ultimate_scepter"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[kez, axe], secs(15.0));

    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    assert!(
        s.view(kez)
            .ability_cooldown_remaining(AbilityId::SWITCH_DISCIPLINE)
            > secs(0.0)
    );
    s.hero(kez).cast(AbilityId::FALCON_RUSH).until_cast();
    s.advance(ms(100));
    assert_eq!(
        s.view(kez)
            .ability_cooldown_remaining(AbilityId::SWITCH_DISCIPLINE),
        secs(0.0),
        "Scepter must refresh Switch Discipline after first Sai cast"
    );
    // Switch back to Katana and confirm Echo Slash was spared from cooldown.
    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    assert_eq!(
        s.view(kez)
            .ability_cooldown_remaining(AbilityId::ECHO_SLASH),
        secs(0.0),
        "Scepter must spare Katana counterpart Echo Slash cooldown"
    );
}

#[test]
fn falcon_rush_echo_scales_with_bonus_attack_damage() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [kez, sky]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .learn(AbilityId::ECHO_SLASH, 1)
                .item("item_demon_edge")
                .item("item_demon_edge")
                .item("item_demon_edge")
                .item("item_demon_edge"),
            SeatSpec::dire(HeroId::SKYWRATH_MAGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(kez)
        .cast(AbilityId::SWITCH_DISCIPLINE)
        .until_cast_within(secs(0.5));
    s.hero(kez)
        .cast(AbilityId::FALCON_RUSH)
        .until_cast_within(secs(0.5));
    let mark = s.checkpoint();
    s.hero(kez).attack(sky);
    s.wait_until(secs(1.2), "Falcon Rush echo hit", |srv| {
        srv.events_for(kez)
            .since(mark)
            .damaged(sky)
            .by_ability(AbilityId::FALCON_RUSH)
            .any()
    });
    let echo = s
        .events_for(kez)
        .since(mark)
        .damaged(sky)
        .by_ability(AbilityId::FALCON_RUSH)
        .amounts()[0];
    let kez_id = s.view(kez).id;
    let sky_id = s.entity_of(kez, sky).unwrap();
    let attack = s
        .events_for(kez)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                inflictor: None,
                ..
            } if src == kez_id && target == sky_id => Some(amount),
            _ => None,
        })
        .unwrap();
    let (min_raw, max_raw) = (22 + 27 + 4 * 40, 28 + 27 + 4 * 40);
    assert_eq!(
        (s.view(kez).attack_damage_min, s.view(kez).attack_damage_max),
        (min_raw, max_raw)
    );
    let landed_report = |raw_tenths: i32| (raw_tenths * 100 + 1009) / 1010;
    let possible: Vec<i32> = (min_raw..=max_raw)
        .filter(|&r| landed_report(r * 10) == attack)
        .map(|r| landed_report(r * 3))
        .collect();
    let expected = *possible
        .first()
        .expect("weapon roll explains attack report");
    assert!(possible.iter().all(|&x| x == expected));
    assert_eq!(echo, expected);
}

/// S10-29: Kez Shodo Sai passive crits without applying a stun mark.
#[test]
fn kez_shodo_sai_passive_crits_without_applying_stun_mark() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(19)
                .max_abilities()
                .item("item_moon_shard")
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(21)
                .item("item_heart"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(20.0));
    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    s.advance(ms(100));

    let mark = s.checkpoint();
    s.hero(kez).attack(axe);
    let saw_mark_or_stun = s.wait_until_opt(secs(8.0), |s| {
        s.view(axe).has_effect(EffectId::SHODO_SAI_MARK) || s.view(axe).is_stunned()
    });
    assert!(
        !saw_mark_or_stun,
        "Shodo Sai passive must never apply SHODO_SAI_MARK or stun"
    );
    s.events_for(kez)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::SHODO_SAI))
        .assert_any();
}

/// S10-30: Kez Shard adds +0.2s stun to the Shodo Sai mark trigger (1.0s), not to Parry (0.4s).
#[test]
fn kez_shodo_sai_shard_adds_bonus_stun_to_mark_trigger_not_parry() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::assert_duration_approx;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(19)
                .max_abilities()
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(kez).hold();
    s.hero(axe).hold();

    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    s.advance(ms(100));
    let axe_pos = s.view(axe).pos;
    s.hero(kez).face_toward(axe_pos);
    s.hero(kez)
        .cast_on(AbilityId::SHODO_SAI, axe_pos)
        .until_cast();
    s.wait_for_effect(kez, EffectId::SHODO_SAI_PARRY, secs(0.5));
    s.hold_and_disarm_all(&[kez], secs(0.8));

    s.hero(axe).attack(kez);
    s.wait_for_effect(axe, EffectId::SHODO_SAI_MARK, secs(1.5));
    let parry_start = s.game_time();
    s.hero(axe).hold();
    s.wait_for_status_end(axe, StatusFlags::STUNNED, secs(1.0));
    let parry_dur = s.game_time() - parry_start;
    assert_duration_approx(
        parry_dur,
        secs(0.4),
        ms(100),
        "Shard must not extend Parry counter-stun past 0.4s",
    );

    s.wait_for_status_end(kez, StatusFlags::DISARMED, secs(1.0));
    s.hero(kez).attack(axe);
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.5));
    let mark_start = s.game_time();
    s.hero(kez).hold();
    s.wait_for_status_end(axe, StatusFlags::STUNNED, secs(2.0));
    let mark_dur = s.game_time() - mark_start;
    assert_duration_approx(
        mark_dur,
        secs(1.0),
        ms(100),
        "Shard Shodo Sai mark trigger stun must be 1.0s (0.8s + 0.2s)",
    );
}

/// S10-31: Switch Discipline Katana swap grants +12% damage consumed on the first Katana hit.
#[test]
fn kez_switch_discipline_katana_swap_grants_pct_bonus_consumed_on_first_hit() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .master_key([3; 32])
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .item("item_rapier"),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item("item_heart")
                .item("item_heart"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));
    s.hero(kez).hold();

    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    s.advance(ms(100));
    s.hero(kez).refresh_hero(true, false);
    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    s.wait_for_effect(kez, EffectId::KEZ_KATANA_SWAP, secs(0.5));
    s.hero(axe).refresh_hero(false, true);

    let mark1 = s.checkpoint();
    s.hero(kez).attack(axe).until_hit();
    s.hero(kez).hold();
    s.advance(ms(50));
    let first_hit = s
        .events_for(kez)
        .since(mark1)
        .damaged(axe)
        .by_attack()
        .amounts()[0];
    assert!(
        !s.view(kez).has_effect(EffectId::KEZ_KATANA_SWAP),
        "Katana swap bonus must be consumed on first Katana hit"
    );

    let mark2 = s.checkpoint();
    s.hero(kez).attack(axe).until_hit();
    let second_hit = s
        .events_for(kez)
        .since(mark2)
        .damaged(axe)
        .by_attack()
        .amounts()[0];
    let expected_first = second_hit * 112 / 100;
    assert!(
        (first_hit - expected_first).abs() <= 20,
        "Katana swap first hit must deal +12% over unboosted hit (first={first_hit}, second={second_hit}, expected~={expected_first})"
    );
}

/// S10-32: Kez Echo Slash deals equal damage on opening and echo strikes.
#[test]
fn kez_echo_slash_deals_equal_damage_on_opening_and_echo_strikes() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .master_key([3; 32])
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ECHO_SLASH, 4),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(21),
        ])
        .build();
    s.hold_and_disarm_all(&[kez, axe], secs(15.0));

    let mark = s.checkpoint();
    s.hero(kez).face_toward(axe);
    s.hero(kez).cast(AbilityId::ECHO_SLASH).until_cast();
    s.advance(secs(2.0));
    let hits = s
        .events_for(kez)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::ECHO_SLASH))
        .amounts();
    assert!(
        hits.len() >= 2,
        "Echo Slash must record both strikes: {hits:?}"
    );
    assert!(
        (hits[0] - hits[1]).abs() <= 15,
        "Echo Slash strikes diverged: {hits:?}"
    );
}

/// S10-33: Kez Grappling Claw on a tree destroys the tree and lands at the tree's position.
#[test]
fn kez_grappling_claw_tree_lands_at_tree_position() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::GRAPPLING_CLAW, 4),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.hold_and_disarm_all(&[kez, axe], secs(15.0));

    let (tree_idx, tree) = s
        .session(kez)
        .statics()
        .trees()
        .iter()
        .copied()
        .enumerate()
        .find(|(_, t)| t.within(ARENA_WEST, Fixed::from_int(1500)))
        .expect("a tree near ARENA_WEST");
    s.hero(kez)
        .at(tree + Vec2::from_ints(-400, 0))
        .face_toward(tree)
        .hold();

    s.hero(kez)
        .cast_on(AbilityId::GRAPPLING_CLAW, tree)
        .until_cast();
    s.advance(secs(1.5));
    assert!(
        s.view(kez).pos.distance_squared(tree) <= Fixed::from_int(10).squared_raw(),
        "Grappling Claw must land at tree {tree:?}, got {:?}",
        s.view(kez).pos
    );
    assert!(s.view_of(kez).felled_trees.contains(&(tree_idx as u32)));
}

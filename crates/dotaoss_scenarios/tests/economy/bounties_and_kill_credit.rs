//! Protocol-only E2E tests for creep/flagbearer/neutral/structure/hero bounties,
//! gold-cap reporting (`bounty` vs `bounty_gross` & `GoldAward` privacy),
//! kill-credit attribution, assist-gold scaling, Flesh Heap / Necromastery hooks,
//! and 10-hero fight event-budget framing.

use dotaoss_core::{NeutralKind, rules};
use dotaoss_proto::{
    AbilityId as Ab, CreepSide, DamageKind, EffectId as Ef, EntityId, EventKind, Fixed,
    FrameReader, GoldWhy, HeroId, Inflictor, ItemId, MAX_EVENTS_PER_BATCH, MAX_ORDERS_PER_TICK,
    MAX_PLANTED_TREES, MAX_SEATS, MAX_STATIC_TREES, ModifierSpec, Payment, ServerMsg, SlotId, Team,
    UnitKind as Uk, Vec2, encode_frame_to_vec,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    offset,
};

const FAR_AWAY: Vec2 = Vec2::from_ints(2500, 2500);

fn died_event(
    s: &TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
    unit_id: EntityId,
) -> EventKind {
    s.events_for(viewer)
        .since(mark)
        .find(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == unit_id))
        .unwrap_or_else(|| panic!("expected Died event for {unit_id:?}"))
        .kind
        .clone()
}

fn any_died_event(s: &TestServer, viewer: SeatHandle, mark: Checkpoint) -> EventKind {
    s.events_for(viewer)
        .since(mark)
        .find(|ev| matches!(ev, EventKind::Died { .. }))
        .expect("expected Died event")
        .kind
        .clone()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GoldPayment {
    recipient: SlotId,
    team: Team,
    why: GoldWhy,
    amount: i32,
    gross: i32,
}

fn assert_hidden_bounty(s: &TestServer, viewer: SeatHandle, mark: Checkpoint) {
    assert!(matches!(
        any_died_event(s, viewer, mark),
        EventKind::Died { .. }
    ));
    assert!(
        s.events_for(viewer)
            .since(mark)
            .all()
            .all(|e| !matches!(e.kind, EventKind::Paid { .. }))
    );
}

fn died_bounties(
    s: &TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
    unit_id: EntityId,
) -> (Option<i32>, Option<u16>) {
    let _ = died_event(s, viewer, mark, unit_id);
    s.events_for(viewer)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Paid {
                payment:
                    Payment::Gold {
                        amount,
                        gross,
                        why: GoldWhy::KillBounty,
                    },
                from: Some(u),
                ..
            } if u == unit_id => Some((Some(amount), u16::try_from(gross).ok())),
            _ => None,
        })
        .unwrap_or((None, None))
}

fn died_awards(
    s: &TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
    unit_id: EntityId,
) -> Option<Vec<GoldPayment>> {
    let _ = died_event(s, viewer, mark, unit_id);
    let list: Vec<GoldPayment> = s
        .events_for(viewer)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Paid {
                to,
                team,
                payment: Payment::Gold { amount, gross, why },
                from: Some(u),
            } if u == unit_id => Some(GoldPayment {
                recipient: to,
                team,
                why,
                amount,
                gross,
            }),
            _ => None,
        })
        .collect();
    (!list.is_empty()).then_some(list)
}

fn respawn_now(s: &mut TestServer, hero: SeatHandle) {
    s.hero(hero).respawn();
    s.wait_respawn(hero);
}

fn award_sum(awards: &[GoldPayment], slot: u8) -> i32 {
    awards
        .iter()
        .filter(|a| a.recipient == SlotId::new(slot).expect("slot"))
        .map(|a| a.amount)
        .sum()
}

fn spawn_flagbearer(s: &mut TestServer, viewer: SeatHandle) -> (UnitHandle, Vec2, EntityId) {
    s.set_game_time(119);
    let u = s.wait_spawn(viewer, "Dire Flagbearer spawns", |u| {
        u.kind == Uk::CreepFlagbearer && u.team == Team::Dire
    });
    (u, s.unit_view(u).pos, s.unit_view(u).id)
}

fn flagbearer_match<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::builder().all_vision(true).seats(seats).build()
}

fn finish_with_rad_creeps(
    s: &mut TestServer,
    rad: SeatHandle,
    victim: SeatHandle,
    pos: Vec2,
) -> Vec<EntityId> {
    let creeps = s.spawn_wave_creeps_at(rad, false, offset(pos, 70, 0));
    let ids = creeps.iter().map(|&c| s.unit_view(c).id).collect();
    s.hero(victim).set_pools(1, 100);
    s.wait_death(victim);
    ids
}

#[test]
fn creep_bounty_ranges_upgrades_privacy_and_public_hero_kill_gold() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE).gold(0),
        Seat::dire(HeroId::AXE).east(120),
    ])
    .build();

    let (mut melee_seen, mut ranged_seen) = (0usize, 0usize);
    for _ in 0..4 {
        let creeps = s.spawn_wave_creeps_at(rad, true, arena_east(120));
        assert!(!creeps.is_empty());
        for c in creeps {
            let (kind, cid) = (s.unit_view(c).kind, s.unit_view(c).id);
            let (g0, xp0, mark) = (s.player(rad).gold(), s.player(rad).xp(), s.checkpoint());
            s.hero(rad).destroy(c);
            let (dg, dxp) = (s.player(rad).gold() - g0, s.player(rad).xp() - xp0);
            // A creep's bounty is drawn from its `BountyGoldMin..=BountyGoldMax`: 34..=39 melee,
            // 43..=52 ranged (7.42a `npc_units.txt`).
            if kind == Uk::CreepMelee {
                assert!((34..=39).contains(&dg), "base melee gold {dg}");
                assert_eq!(dxp, 57);
                melee_seen += 1;
            } else {
                assert!((43..=52).contains(&dg), "base ranged gold {dg}");
                assert_eq!(dxp, 69);
                ranged_seen += 1;
            }
            assert_eq!(
                died_bounties(&s, rad, mark, cid),
                (Some(dg), Some(dg as u16))
            );
            assert_hidden_bounty(&s, dire, mark);
        }
    }
    assert!(melee_seen > 0 && ranged_seen > 0);

    s.set_game_time(15 * 60 + 5);
    for c in s.spawn_wave_creeps_at(rad, true, arena_east(120)) {
        let kind = s.unit_view(c).kind;
        let (g0, xp0) = (s.player(rad).gold(), s.player(rad).xp());
        s.hero(rad).destroy(c);
        let (dg, dxp) = (s.player(rad).gold() - g0, s.player(rad).xp() - xp0);
        // Two upgrades by 15:05, one every 15 waves (7:30): melee +1 gold to both ends a step,
        // ranged +3 gold and +8 experience.
        if kind == Uk::CreepMelee {
            assert!(
                (36..=41).contains(&dg) && dxp == 57,
                "upgraded melee {dg}/{dxp}"
            );
        } else {
            assert!(
                (49..=58).contains(&dg) && dxp == 85,
                "upgraded ranged {dg}/{dxp}"
            );
        }
    }

    let (mark_h, dire_id) = (s.checkpoint(), s.seen_hero(rad, dire).id);
    s.hero(rad).destroy(dire);
    let rad_b = died_bounties(&s, rad, mark_h, dire_id).0;
    assert!(rad_b.is_some_and(|b| b > 0));
    assert_hidden_bounty(&s, dire, mark_h);
}

#[test]
fn creep_bounty_purse_cap_reports_paid_vs_gross_and_hides_from_enemy() {
    for room in [0_i32, 15, 500] {
        let (mut s, [r, d]) = TestServer::arena([
            Seat::rad(HeroId::AXE).gold(rules::MAX_HELD_GOLD - room),
            Seat::dire(HeroId::AXE).east(120),
        ])
        .with_spectator()
        .build();
        let creep = s
            .spawn_wave_creeps_at(r, true, arena_east(120))
            .into_iter()
            .find(|&c| s.unit_view(c).kind == Uk::CreepMelee)
            .expect("Dire melee");
        let (cid, mark, before) = (s.unit_view(creep).id, s.checkpoint(), s.player(r).gold());
        s.hero(r).destroy(creep);
        let taken = s.player(r).gold() - before;
        let (bounty, bounty_gross) = died_bounties(&s, r, mark, cid);
        let gross = i32::from(bounty_gross.expect("gross bounty"));
        // The melee creep's bounty, drawn from 34..=39.
        assert!((34..=39).contains(&gross) && taken == gross.min(room) && bounty == Some(taken));
        assert_hidden_bounty(&s, d, mark);
    }
}

#[test]
fn flagbearer_bonus_radius_xp_and_enemy_privacy() {
    let (mut s, [killer, near_ally, far_ally, dire]) = flagbearer_match([
        Seat::rad(HeroId::AXE).gold(0),
        Seat::rad(HeroId::LINA).gold(0),
        Seat::rad(HeroId::SVEN).gold(0),
        Seat::dire(HeroId::AXE).gold(0),
    ]);
    let (flag, flag_pos, flag_id) = spawn_flagbearer(&mut s, killer);
    s.hero(killer).at(offset(flag_pos, -2000, 0));
    s.hero(near_ally).at(offset(flag_pos, 1400, 0));
    s.hero(far_ally).at(offset(flag_pos, 1650, 0));
    s.hero(dire).at(offset(flag_pos, 100, 0));

    let g_before = [killer, near_ally, far_ally, dire].map(|h| s.player(h).gold());
    let (xp_killer0, mark) = (s.player(killer).xp(), s.checkpoint());
    s.hero(killer).destroy(flag);
    let dg: Vec<i32> = [killer, near_ally, far_ally, dire]
        .into_iter()
        .zip(g_before)
        .map(|(h, b)| s.player(h).gold() - b)
        .collect();

    let awards = died_awards(&s, killer, mark, flag_id).expect("Radiant awards");
    let kill_aw = awards
        .iter()
        .find(|a| a.why == GoldWhy::KillBounty)
        .expect("KillBounty");
    let bonus: Vec<_> = awards
        .iter()
        .filter(|a| a.why == GoldWhy::FlagbearerBonus)
        .collect();
    assert_eq!((kill_aw.recipient, bonus.len()), (SlotId::of::<0>(), 2));
    assert!(
        bonus.iter().any(|a| a.recipient == SlotId::of::<0>())
            && bonus.iter().any(|a| a.recipient == SlotId::of::<1>())
    );
    assert!(!bonus.iter().any(|a| matches!(a.recipient.index(), 2 | 3)));
    let bonus_amt = bonus[0].amount;
    // 10 gold plus 100% of the flagbearer's own bounty, drawn from the melee 34..=39.
    assert!((44..=49).contains(&bonus_amt), "bonus={bonus_amt}");
    assert!(dg[0] >= kill_aw.amount + bonus_amt && dg[1] >= bonus_amt && dg[2] <= 1 && dg[3] <= 1);
    assert_eq!(s.player(killer).xp(), xp_killer0, "2000u killer gets 0 XP");
    assert_hidden_bounty(&s, dire, mark);
}

#[test]
fn flagbearer_full_purse_reports_zero_paid_and_positive_gross() {
    let (mut s, [rad, _]) = flagbearer_match([Seat::rad(HeroId::AXE), Seat::dire(HeroId::AXE)]);
    let (flag, f_pos, f_id) = spawn_flagbearer(&mut s, rad);
    s.hero(rad).at(offset(f_pos, 100, 0));
    s.set_unreliable_gold(rad, rules::MAX_HELD_GOLD);
    let mark = s.checkpoint();
    s.hero(rad).destroy(flag);
    let awards = died_awards(&s, rad, mark, f_id).expect("awards on full purse");
    assert!(
        awards
            .iter()
            .any(|a| a.why == GoldWhy::KillBounty && a.amount == 0 && a.gross >= 34)
    );
    assert!(
        awards
            .iter()
            .any(|a| a.why == GoldWhy::FlagbearerBonus && a.amount == 0 && a.gross >= 44)
    );
}

#[test]
fn flagbearer_deny_pays_zero_gold_and_half_xp() {
    let (mut s, [rad_obs, dire_den]) =
        flagbearer_match([Seat::rad(HeroId::AXE), Seat::dire(HeroId::AXE)]);
    let (flag, f_pos, f_id) = spawn_flagbearer(&mut s, dire_den);
    s.hero(rad_obs).at(offset(f_pos, 200, 0));
    s.hero(dire_den).at(offset(f_pos, 80, 0));
    let (xp0, mark) = (s.player(rad_obs).xp(), s.checkpoint());
    s.hero(dire_den).destroy(flag);
    let EventKind::Died { denied, .. } = died_event(&s, dire_den, mark, f_id) else {
        unreachable!()
    };
    assert!(denied && died_awards(&s, dire_den, mark, f_id).is_none());
    assert_eq!(
        s.player(rad_obs).xp() - xp0,
        rules::FLAGBEARER_XP * rules::DENIED_XP_PCT / 100
    );
}

#[test]
fn flagbearer_player_illusion_kill_awards_bonus() {
    let (mut s, [rad, dire]) = flagbearer_match([
        Seat::rad(HeroId::AXE).item("item_manta"),
        Seat::dire(HeroId::AXE),
    ]);
    let (flag, f_pos, f_id) = spawn_flagbearer(&mut s, rad);
    s.hero(rad).at(offset(f_pos, 120, 0));
    let ill = s.spawn_manta_illusions(rad)[0];
    s.hero(rad).damage_on(flag, 520, DamageKind::Pure);
    let mark = s.checkpoint();
    s.unit(ill).attack(flag).until_hit();
    s.wait_gone(flag);
    let awards = died_awards(&s, rad, mark, f_id).unwrap_or_default();
    assert!(
        awards
            .iter()
            .any(|a| a.why == GoldWhy::FlagbearerBonus && a.amount >= 44)
    );
    assert!(
        s.events_for(dire)
            .since(mark)
            .all()
            .all(|ev| !matches!(ev.kind, EventKind::Paid { .. }))
    );
}

#[test]
fn hero_first_blood_assist_tower_roshan_and_courier_pay_only_unreliable_gold() {
    let (mut s, [killer, ally, victim]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::LINA).offset(0, 200),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .with_spectator()
    .immortal_structures(false)
    .build();

    assert_eq!(
        (
            s.player(killer).as_view().reliable_gold(),
            s.player(ally).as_view().reliable_gold()
        ),
        (Some(0), Some(0))
    );

    let u0 = [killer, ally].map(|h| s.player(h).unreliable_gold().unwrap());
    s.hero(ally).attack(victim).until_hit();
    s.hero(killer).destroy(victim);
    s.wait_death(victim);
    assert_eq!(s.player(ally).assists, 1);
    for (h, old_u) in [killer, ally].into_iter().zip(u0) {
        assert!(
            s.player(h).as_view().reliable_gold() == Some(0)
                && s.player(h).unreliable_gold().unwrap() > old_u
        );
    }

    let rosh_pos = s
        .full_view()
        .units()
        .find(|u| u.kind == Uk::Roshan)
        .expect("Roshan")
        .pos;
    s.hero(killer).at(offset(rosh_pos, 120, 0));
    s.hero(ally).at(Vec2::from_ints(2200, 2200));
    let targets = [
        (
            "Dire T1 Tower",
            s.require_unit(killer, |u| u.kind == Uk::Tower && u.team == Team::Dire),
        ),
        ("Roshan", s.roshan(killer).expect("Roshan")),
        ("Dire Courier", s.courier_unit(victim)),
    ];
    for (label, target) in targets {
        let u_before = [killer, ally].map(|h| s.player(h).unreliable_gold().unwrap());
        s.hero(killer).destroy(target);
        for (h, old_u) in [killer, ally].into_iter().zip(u_before) {
            assert_eq!(
                s.player(h).as_view().reliable_gold(),
                Some(0),
                "{label} pays 0 reliable"
            );
            assert!(
                s.player(h).unreliable_gold().unwrap() > old_u,
                "{label} pays unreliable"
            );
        }
    }
}

#[test]
fn kill_credit_sole_damager_debuff_assist_and_previous_life_expiry() {
    let (mut s, [damager, debuffer, victim]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).gold(1000),
        Seat::rad(HeroId::SLARDAR)
            .offset(0, 200)
            .level(6)
            .learn(Ab::CORROSIVE_HAZE, 1)
            .gold(1000),
        Seat::dire(HeroId::SHADOW_FIEND).east(200).gold(2000),
    ])
    .build();
    let (vp, v_id, d_id) = (
        s.view(victim).pos,
        s.seen_hero(damager, victim).id,
        s.view(damager).id,
    );
    s.hero(damager).attack(victim).until_hit();
    s.hero(debuffer)
        .cast_on(Ab::CORROSIVE_HAZE, victim)
        .until_cast();
    s.hero(damager).at(FAR_AWAY);
    s.hero(debuffer).at(offset(FAR_AWAY, 0, 200));
    let (g0, mark) = (
        [damager, debuffer].map(|h| s.player(h).gold()),
        s.checkpoint(),
    );
    let creep_ids = finish_with_rad_creeps(&mut s, damager, victim, vp);

    assert_eq!(
        (
            s.player(damager).kills,
            s.player(damager).assists,
            s.player(debuffer).kills,
            s.player(debuffer).assists
        ),
        (1, 0, 0, 1)
    );
    assert!(s.player(damager).gold() - g0[0] >= 245 && s.player(debuffer).gold() - g0[1] > 0);
    let EventKind::Died {
        killer,
        credited_hero,
        ..
    } = died_event(&s, damager, mark, v_id)
    else {
        unreachable!()
    };
    assert!(
        killer.is_some_and(|k| creep_ids.contains(&k)) && credited_hero.as_deref() == Some(&d_id)
    );

    respawn_now(&mut s, victim);
    s.hero(victim).at(vp).set_pools(1, 100);
    s.wait_death(victim);
    assert_eq!((s.player(victim).deaths, s.player(damager).kills), (2, 1));
}

#[test]
fn kill_credit_multiple_damagers_split_bounty_and_spend_first_blood() {
    let (mut s, [h1, h2, v]) = TestServer::arena([
        Seat::rad(HeroId::AXE).gold(1000),
        Seat::rad(HeroId::LINA).offset(0, 200).gold(1000),
        Seat::dire(HeroId::AXE).east(200).gold(2000),
    ])
    .build();
    let vp = s.view(v).pos;
    s.hero(h1).attack(v).until_hit();
    s.hero(h2).attack(v).until_hit();
    s.hero(h1).at(FAR_AWAY);
    s.hero(h2).at(offset(FAR_AWAY, 0, 200));
    let g_pre = [h1, h2].map(|h| s.player(h).gold());
    finish_with_rad_creeps(&mut s, h1, v, vp);
    let (d1, d2) = (
        s.player(h1).gold() - g_pre[0],
        s.player(h2).gold() - g_pre[1],
    );
    assert_eq!((s.player(h1).kills, s.player(h2).kills, d1), (0, 0, d2));
    assert!(d1 > 150);

    respawn_now(&mut s, v);
    let (vid2, mark_fb) = (s.seen_hero(h1, v).id, s.checkpoint());
    s.hero(h1).destroy(v);
    let kb = died_awards(&s, h1, mark_fb, vid2)
        .unwrap()
        .into_iter()
        .find(|a| a.why == GoldWhy::KillBounty)
        .expect("KillBounty");
    assert_eq!(kb.amount, 110);
}

#[test]
fn kill_credit_undamaged_creep_finish_splits_base_bounty() {
    let (mut s, [u1, u2, uv]) = TestServer::arena([
        Seat::rad(HeroId::AXE).at(FAR_AWAY).gold(1000),
        Seat::rad(HeroId::LINA)
            .at(offset(FAR_AWAY, 0, 200))
            .gold(1000),
        Seat::dire(HeroId::AXE).at(ARENA_WEST).gold(2000),
    ])
    .build();
    let g_u = [u1, u2].map(|h| s.player(h).gold());
    finish_with_rad_creeps(&mut s, u1, uv, ARENA_WEST);
    assert_eq!(
        (s.player(u1).gold() - g_u[0], s.player(u2).gold() - g_u[1]),
        (55, 55)
    );
}

#[test]
fn kill_credit_fresh_debuff_does_not_refresh_expired_damage() {
    let (mut s, [sl, v]) = TestServer::arena([
        Seat::rad(HeroId::SLARDAR)
            .level(6)
            .learn(Ab::CORROSIVE_HAZE, 1),
        Seat::dire(HeroId::AXE).east(150),
    ])
    .build();
    let vp = s.view(v).pos;
    s.hero(sl).attack(v).until_hit().stop();
    s.advance(20.5.s());
    s.hero(sl).cast_on(Ab::CORROSIVE_HAZE, v).until_cast();
    s.hero(sl).at(FAR_AWAY);
    finish_with_rad_creeps(&mut s, sl, v, vp);
    assert_eq!((s.player(sl).kills, s.player(sl).assists), (0, 1));
}

#[test]
fn kill_credit_assist_radius_and_dead_distant_participant() {
    let (mut s, [k, dist_dead, near, far, v]) = TestServer::arena([
        Seat::rad(HeroId::AXE).gold(500),
        Seat::rad(HeroId::LINA).offset(0, 200).gold(500),
        Seat::rad(HeroId::SVEN).east(1300).gold(500),
        Seat::rad(HeroId::PUDGE).east(2600).gold(500),
        Seat::dire(HeroId::AXE).east(120).gold(2000),
    ])
    .build();

    s.hero(dist_dead).attack(v).until_hit();
    s.hero(dist_dead).at(FAR_AWAY).suicide();
    s.wait_death(dist_dead);
    let g_pre = [k, dist_dead, near, far].map(|h| s.player(h).gold());
    s.hero(k).destroy(v);
    s.wait_death(v);
    assert!(!s.is_alive(dist_dead));
    assert!(s.player(dist_dead).gold() > g_pre[1]);
    assert!(s.player(near).gold() > g_pre[2]);
    assert_eq!(s.player(far).gold(), g_pre[3]);
}

#[test]
fn kill_credit_assist_participation_expires_at_20_seconds() {
    for (wait, credited) in [(19.s(), true), (20.5.s(), false)] {
        let (mut s, [k, a, v]) = TestServer::arena([
            Seat::rad(HeroId::AXE).gold(1000),
            Seat::rad(HeroId::LINA).offset(0, 200).gold(1000),
            Seat::dire(HeroId::AXE).east(120).gold(2000),
        ])
        .build();
        s.hero(a).attack(v).until_hit();
        s.hero(a).at(FAR_AWAY);
        s.advance(wait);
        let g_a = s.player(a).gold();
        s.hero(k).destroy(v);
        s.wait_death(v);
        assert_eq!(s.player(a).assists == 1, credited, "wait={wait:?}");
        assert_eq!(s.player(a).gold() > g_a, credited, "wait={wait:?}");
    }
}

#[test]
fn kill_credit_scaled_assist_gold_and_team_award_privacy() {
    let (mut s, [k, a, v]) = TestServer::arena([
        Seat::rad(HeroId::AXE).gold(1000),
        Seat::rad(HeroId::LINA).offset(0, 200).gold(1000),
        Seat::dire(HeroId::AXE).east(120).gold(4000),
    ])
    .build();
    s.hero(a).apply_modifier(
        a,
        ModifierSpec {
            gold_income: 20_000,
            ..ModifierSpec::NOMINAL
        },
        30.s(),
    );
    s.hero(a).attack(v).until_hit();
    let (v_id, g_k, g_a, mark) = (
        s.seen_hero(k, v).id,
        s.player(k).gold(),
        s.player(a).gold(),
        s.checkpoint(),
    );
    s.hero(k).destroy(v);
    let awards = died_awards(&s, k, mark, v_id).expect("Radiant awards");
    let assist_for = |slot| {
        awards
            .iter()
            .find(|aw| {
                aw.recipient == SlotId::new(slot).expect("slot") && aw.why == GoldWhy::Assist
            })
            .unwrap()
            .amount
    };
    assert_eq!(assist_for(1), assist_for(0) * 2);
    assert_eq!(
        (award_sum(&awards, 0), award_sum(&awards, 1)),
        (s.player(k).gold() - g_k, s.player(a).gold() - g_a)
    );
    assert_hidden_bounty(&s, v, mark);
}

#[test]
fn kill_credit_ten_seat_match_awards_within_cap() {
    let mut specs: Vec<Seat> = (0..9)
        .map(|i| Seat::rad(HeroId::LINA).offset(0, 80 * i).gold(1000))
        .collect();
    specs.push(Seat::dire(HeroId::AXE).east(200).gold(9000));
    let (mut s, seats) = TestServer::builder()
        .arena_defaults()
        .seats_vec(specs)
        .build();
    let (k, v) = (seats[0], seats[9]);
    let (v_id, mark) = (s.seen_hero(k, v).id, s.checkpoint());
    s.hero(k).destroy(v);
    let awards = died_awards(&s, k, mark, v_id).unwrap();
    assert_eq!(awards.len(), 10);
}

#[test]
fn kill_credit_max_held_gold_cap_matches_reported_awards() {
    let (mut s, [r1, r2, v]) = TestServer::arena([
        Seat::rad(HeroId::AXE).gold(1),
        Seat::rad(HeroId::LINA).offset(0, 150).gold(1),
        Seat::dire(HeroId::AXE).east(120).gold(rules::MAX_HELD_GOLD),
    ])
    .build();
    let (v_id, g0, mark) = (
        s.seen_hero(r1, v).id,
        [r1, r2].map(|h| s.player(h).gold()),
        s.checkpoint(),
    );
    s.hero(r1).destroy(v);
    let awards = died_awards(&s, r1, mark, v_id).unwrap();
    for (idx, seat) in [r1, r2].into_iter().enumerate() {
        assert_eq!(s.player(seat).gold(), rules::MAX_HELD_GOLD);
        assert_eq!(
            award_sum(&awards, idx as u8),
            s.player(seat).gold() - g0[idx]
        );
    }
}

#[test]
fn kill_credit_zero_damage_hit_earns_assist_not_kill() {
    let (mut s, [lina, v]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .learn(Ab::DRAGON_SLAVE, 1)
            .gold(1000),
        Seat::dire(HeroId::AXE).east(200).gold(1000),
    ])
    .build();
    let vp = s.view(v).pos;
    s.hero(v).apply_modifier(
        v,
        ModifierSpec {
            magic_resist: 10_000,
            ..ModifierSpec::NOMINAL
        },
        30.s(),
    );
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, vp).until_hit();
    s.hero(v).clear_modifiers(v);
    s.hero(lina).at(FAR_AWAY);
    finish_with_rad_creeps(&mut s, lina, v, vp);
    assert_eq!((s.player(lina).kills, s.player(lina).assists), (0, 1));
}

#[test]
fn kill_credit_neutral_finish_grants_no_gold_xp_or_tp_with_min_respawn() {
    let (mut s, [rad, v]) = TestServer::arena([
        Seat::rad(HeroId::AXE).gold(1000),
        Seat::dire(HeroId::AXE).east(150),
    ])
    .with_spectator()
    .build();
    s.hero(rad).attack(v).until_hit().stop();
    s.spawn_neutrals();
    let neut_pos = s
        .full_view()
        .units()
        .find(|u| u.team == Team::Neutral && u.kind == Uk::CreepNeutral)
        .expect("neutral")
        .pos;
    s.hero(v).at(offset(neut_pos, 70, 0)).set_pools(1, 100);
    let (g_rad, xp_rad, tp0) = (
        s.player(rad).gold(),
        s.player(rad).xp(),
        s.view(v).item_charges(ItemId::TOWN_PORTAL_SCROLL),
    );
    let neut = s.require_unit(v, |u| {
        u.team == Team::Neutral && u.pos.within(neut_pos, Fixed::from_int(300))
    });
    s.hero(v).attack(neut);
    s.wait_death(v);
    assert_eq!(
        (
            s.player(rad).kills,
            s.player(rad).gold(),
            s.player(rad).xp()
        ),
        (0, g_rad, xp_rad)
    );
    assert!(s.player(v).respawn_remaining() >= 25.5.s());
    respawn_now(&mut s, v);
    assert_eq!(s.view(v).item_charges(ItemId::TOWN_PORTAL_SCROLL), tp0);
    s.kill_creeps(CreepSide::Neutral);
}

#[test]
fn kill_credit_sf_necromastery_souls_follow_physical_finisher() {
    let necro = Ef(11);
    let (mut s, [sf, v]) = TestServer::arena_duel_at(HeroId::SHADOW_FIEND, HeroId::AXE, 150);
    let vp = s.view(v).pos;
    s.hero(sf).attack(v).until_hit();
    s.hero(sf).at(FAR_AWAY);
    let souls0 = s.view(sf).effect_stacks(necro).unwrap_or(0);
    finish_with_rad_creeps(&mut s, sf, v, vp);
    assert_eq!(
        (
            s.player(sf).kills,
            s.view(sf).effect_stacks(necro).unwrap_or(0)
        ),
        (1, souls0)
    );

    respawn_now(&mut s, v);
    s.hero(sf).destroy(v);
    assert!(s.view(sf).effect_stacks(necro).unwrap_or(0) > souls0);
}

#[test]
fn kill_credit_sf_presence_aura_records_distant_assist() {
    let (mut s, [k, sf, v]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::SHADOW_FIEND)
            .east(200)
            .learn(Ab::PRESENCE, 1),
        Seat::dire(HeroId::AXE).east(120),
    ])
    .build();
    s.wait_for_effect_from(v, Inflictor::Ability(Ab::PRESENCE), 2.s());
    s.hero(sf).at(FAR_AWAY);
    s.hero(k).destroy(v);
    assert_eq!(s.player(sf).assists, 1);
}

#[test]
fn kill_credit_pudge_flesh_heap_distant_assist_and_own_kill() {
    let (mut s, [pudge, ally, v]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).item("item_orchid"),
        Seat::rad(HeroId::AXE).offset(0, 200),
        Seat::dire(HeroId::AXE).east(150),
    ])
    .build();
    let vp = s.view(v).pos;
    s.hero(pudge).use_item_on("item_orchid", v).until_cast();
    s.hero(pudge).at(FAR_AWAY);
    s.hero(ally).destroy(v);
    assert_eq!(s.view(pudge).effect_stacks(Ef::FLESH_HEAP), Some(1));

    respawn_now(&mut s, v);
    s.hero(v).at(vp);
    s.hero(pudge).destroy(v);
    assert_eq!(s.view(pudge).effect_stacks(Ef::FLESH_HEAP), Some(2));
}

#[test]
fn kill_credit_streak_xp_requires_hero_credit() {
    let (mut s, [r, d]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::AXE).east(150).level(4),
    ])
    .build();
    for _ in 0..3 {
        s.hero(d).destroy(r);
        respawn_now(&mut s, r);
    }
    let dp = s.view(d).pos;
    s.hero(r).at(offset(dp, 200, 0));
    let xp0 = s.player(r).xp();
    finish_with_rad_creeps(&mut s, r, d, dp);
    let xp_unassisted = s.player(r).xp() - xp0;

    respawn_now(&mut s, d);
    s.hero(d).at(dp).stop();
    let xp1 = s.player(r).xp();
    s.hero(r).attack(d).until_hit().stop();
    s.hero(d).set_pools(1, 100);
    s.wait_death(d);
    assert!(s.player(r).xp() - xp1 > xp_unassisted);
}

#[test]
fn kill_credit_fogged_creep_finisher_still_announces_credited_hero() {
    let (mut s, [r, d]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::AXE).east(150)])
            .with_fog()
            .build();
    let dp = s.view(d).pos;
    s.hero(r).attack(d).until_hit();
    s.hero(r).at(FAR_AWAY);
    let log = s.measure(d, |s| {
        finish_with_rad_creeps(s, r, d, dp);
    });
    assert!(
        log.find(|ev| matches!(
            ev,
            EventKind::Died {
                credited_hero: Some(_),
                ..
            }
        ))
        .is_some()
    );
}

#[test]
fn ten_hero_fight_event_budget_survives_frame_roundtrip() {
    let total =
        MAX_SEATS * MAX_ORDERS_PER_TICK * (rules::REQUIEM_LINES_MAX as usize) * 2 * MAX_SEATS
            + MAX_SEATS * rules::MAX_EFFECTS_PER_UNIT * MAX_SEATS
            + MAX_STATIC_TREES
            + MAX_PLANTED_TREES
            + MAX_SEATS * MAX_ORDERS_PER_TICK
            + MAX_SEATS * usize::from(rules::HERO_MAX_LEVEL);
    assert!(total < MAX_EVENTS_PER_BATCH);

    let eid = |idx| EntityId::new(idx, 0);
    let dmg = EventKind::Damaged {
        source: Some(eid(0)),
        target: eid(1),
        amount: 1,
        kind: DamageKind::Magical,
        inflictor: None,
        removal: false,
        critical: false,
    };
    let mut events = vec![dmg; total];
    for (slot, event) in events.iter_mut().take(MAX_SEATS).enumerate() {
        *event = EventKind::Died {
            unit: eid(slot as u32),
            killer: None,
            denied: false,
            assists: 0,
            credited_hero: None,
            pose: None,
            audience: None,
        };
    }
    let message = ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord::new(
        dotaoss_proto::Tick::new(1),
        dotaoss_proto::WorldView {
            tick: dotaoss_proto::Tick::new(1),
            ..dotaoss_proto::WorldView::default()
        },
        events,
    )));
    let frame = encode_frame_to_vec(&message).expect("ten-hero budget fits a frame");
    let mut reader = FrameReader::new();
    reader.push(&frame).expect("push");
    assert_eq!(reader.next_message::<ServerMsg>().unwrap(), Some(message));
}

#[test]
fn neutral_creep_death_splits_xp_across_both_teams() {
    let (mut s, [axe, sven]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN)])
            .with_spectator()
            .build();
    let (_, khan_pos) = s.spawn_camp_neutral(axe, NeutralKind::CentaurKhan);
    s.hero(axe).at(offset(khan_pos, -200, 0));
    s.hero(sven).at(offset(khan_pos, 200, 0));
    let khan = s.require_unit(axe, |u| {
        u.neutral_creep == Some(NeutralKind::CentaurKhan.id())
    });
    let sven_xp0 = s.player(sven).xp();
    s.hero(axe).destroy(khan);
    s.wait_gone(khan);
    assert_eq!(s.player(sven).xp() - sven_xp0, 45);
}

#[test]
fn enemy_fountain_kill_awards_enemy_team_kill_gold() {
    let (mut s, [axe, sven]) = TestServer::arena_duel(HeroId::AXE, HeroId::SVEN);
    let df_pos = s.fountain_pos(Team::Dire);
    let sven_g0 = s.player(sven).gold();
    s.hero(axe).at(offset(df_pos, -450, -450));
    s.wait_death(axe);
    assert!(s.player(sven).gold() - sven_g0 >= 50);
}

#[test]
fn late_pick_gold_penalty_clamps_to_zero_without_panicking() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .starting_gold_lost(vec![(SlotId::of::<0>(), 602)])
        .seats([Seat::rad(HeroId::AXE), Seat::dire(HeroId::LION).east(500)])
        .build();
    assert_eq!(s.player(rad).gold(), 0);
    assert_eq!(s.player(rad).current_net_worth(), Some(0));
    assert_eq!(s.player(dire).gold(), rules::STARTING_GOLD);

    s.start_game();
    s.advance(2.s());
    assert!(s.player(rad).gold() > 0);
}

#[test]
fn hero_self_deny_grants_no_enemy_assists_or_galvanized_charges() {
    let (mut s, [storm, abaddon]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT).held(),
        Seat::dire(HeroId::ABADDON).east(300).passive(),
    ])
    .build();
    s.hero(storm).attack(abaddon).until_hit();
    s.hero(storm).at(arena_east(-2500)).hold();

    let died_assists = s
        .measure(storm, |s| {
            s.hero(abaddon).suicide();
            s.wait_death(abaddon);
        })
        .all()
        .find_map(|ev| match ev.kind {
            EventKind::Died { assists, .. } => Some(assists),
            _ => None,
        });
    assert_eq!((s.player(storm).assists, died_assists), (0, Some(0)));
}

fn break_fountain_invuln(s: &mut TestServer, seat: SeatHandle) {
    let pos = s.view(seat).pos;
    s.hero(seat).move_to(offset(pos, 50, 0));
    s.wait_effect_end(seat, Ef::FOUNTAIN_INVULNERABLE);
}

fn spawn_melee(
    s: &mut TestServer,
    seat: SeatHandle,
    enemy: bool,
    pos: Vec2,
) -> dotaoss_testkit::UnitHandle {
    s.spawn_wave_creeps_at(seat, enemy, pos)
        .into_iter()
        .find(|&c| s.unit_view(c).kind == Uk::CreepMelee)
        .unwrap()
}

fn died_credit(
    s: &TestServer,
    seat: SeatHandle,
    cp: Checkpoint,
    victim: EntityId,
) -> (Option<EntityId>, u16) {
    s.events_for(seat)
        .since(cp)
        .all()
        .find_map(|e| match &e.kind {
            EventKind::Died {
                unit,
                credited_hero,
                assists,
                ..
            } if *unit == victim => Some((credited_hero.as_deref().copied(), *assists)),
            _ => None,
        })
        .unwrap()
}

#[test]
fn creep_last_hit_allied_xp_split_and_deny_rules() {
    use dotaoss_core::rules;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::offset;

    let (mut s, [r0, r1, d0]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::AXE).east(100),
        Seat::dire(HeroId::SHADOW_FIEND).at(offset(ARENA_WEST, 0, 200)),
    ])
    .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(900))
    .build();

    let spot = offset(ARENA_WEST, 80, 120);
    let creep = spawn_melee(&mut s, r0, true, spot);
    let (g0, xp0, xp1) = (s.player(r0).gold(), s.player(r0).xp(), s.player(r1).xp());
    s.hero(r0).destroy(creep);
    let paid = s.player(r0).gold() - g0;
    assert!((rules::MELEE_CREEP_BOUNTY.min..=rules::MELEE_CREEP_BOUNTY.max).contains(&paid));
    assert_eq!(s.player(r0).creep_score().unwrap().last_hits, 1);
    assert_eq!(
        (s.player(r0).xp() - xp0, s.player(r1).xp() - xp1),
        (rules::MELEE_CREEP_XP / 2, rules::MELEE_CREEP_XP / 2)
    );

    let own = spawn_melee(&mut s, r0, false, spot);
    let (g0_b, xp0_b, d_xp_b) = (s.player(r0).gold(), s.player(r0).xp(), s.player(d0).xp());
    s.hero(r0).destroy(own);
    assert_eq!(
        (
            s.player(r0).creep_score().unwrap().denies,
            s.player(r0).gold(),
            s.player(r0).xp()
        ),
        (1, g0_b, xp0_b)
    );
    assert_eq!(
        s.player(d0).xp() - d_xp_b,
        rules::MELEE_CREEP_XP * rules::DENIED_XP_PCT / 100
    );
}

#[test]
fn hero_kill_bounty_first_blood_streak_and_assist_gold() {
    use dotaoss_core::assist_gold;
    use dotaoss_core::hero_kill_xp;
    use dotaoss_core::rules;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::offset;

    let (mut s, [r, d]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(150).level(4),
    ])
    .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(3000))
    .fixed_respawn(1.s())
    .build();
    let d_id = s.entity_of(r, d).unwrap();
    let (r_gold0, d_gold0) = (s.player(r).gold(), s.player(d).gold());
    let cp = s.checkpoint();
    s.hero(r).destroy(d);

    let (r_gain, d_loss) = (s.player(r).gold() - r_gold0, d_gold0 - s.player(d).gold());
    assert_eq!(d_loss, d_gold0 / rules::DEATH_GOLD_LOSS_SHARE);
    let killer_bounty = 100 + 40 + 135;
    let assist = assist_gold(
        d_gold0 - d_loss,
        1,
        i64::from(r_gold0 + killer_bounty),
        i64::from(d_gold0 - d_loss),
    );
    assert_eq!(r_gain, killer_bounty + assist);
    assert_eq!(
        (
            s.player(r).kills,
            s.player(r).creep_score().unwrap().last_hits
        ),
        (1, 0)
    );
    assert_eq!(s.player(r).xp(), hero_kill_xp(s.player(d).xp(), 0, 4));
    let died_bounty: i32 = s
        .events_for(r)
        .since(cp)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Paid {
                payment: Payment::Gold { amount, .. },
                from: Some(u),
                ..
            } if u == d_id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(died_bounty, r_gain);

    let respawn_d = |s: &mut TestServer| {
        s.wait_for_respawn(d, 3.s());
        break_fountain_invuln(s, d);
        s.hero(d).at(offset(ARENA_WEST, 150, 0));
    };
    for _ in 0..2 {
        respawn_d(&mut s);
        s.hero(r).destroy(d);
    }
    assert_eq!(s.player(r).kills, 3);
    respawn_d(&mut s);

    let (r_lvl, r_xp, d_xp0) = (s.player(r).level, s.player(r).xp(), s.player(d).xp());
    s.hero(d).destroy(r);
    assert_eq!(
        s.player(d).xp() - d_xp0,
        hero_kill_xp(r_xp, 3, i32::from(r_lvl))
    );
}

#[test]
fn kill_credit_sole_damager_and_20s_expiry_window() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::offset;

    // 1. Sole hero damager -> Radiant creep finishes Dire hero -> credited to sole damager, 0 self-assist.
    let (mut s, [_r0, r1, d0]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::AXE).east(60),
        Seat::dire(HeroId::SHADOW_FIEND).east(120),
    ])
    .with_fog()
    .build();
    let (r1_dire_id, d0_id) = (s.entity_of(d0, r1).unwrap(), s.view(d0).id);
    s.hero(r1).attack(d0).until_hit().stop();
    s.create_creeps(r1, false, offset(ARENA_WEST, 120, 0));
    s.hero(r1).at(offset(ARENA_WEST, -1200, 0));
    s.hero(d0).set_pools(1, 0);
    let cp = s.checkpoint();
    s.wait_death(d0);
    assert_eq!((s.player(r1).kills, s.player(r1).assists), (1, 0));
    assert_eq!(died_credit(&s, d0, cp, d0_id), (Some(r1_dire_id), 0));

    // 2. After 20s window expires, creep finish has no credited hero and no assists.
    let (mut s2, [r0, d0]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SHADOW_FIEND).east(120),
    ])
    .build();
    let d0_rad_id = s2.entity_of(r0, d0).unwrap();
    s2.hero(r0)
        .attack(d0)
        .until_hit()
        .stop()
        .at(offset(ARENA_WEST, -1500, 0));
    s2.advance(21.s());
    s2.create_creeps(r0, false, offset(ARENA_WEST, 120, 0));
    s2.hero(d0).set_pools(1, 0);
    let cp = s2.checkpoint();
    s2.wait_death(d0);
    assert_eq!((s2.player(r0).kills, s2.player(r0).assists), (0, 0));
    assert_eq!(died_credit(&s2, r0, cp, d0_rad_id), (None, 0));
}

#[test]
fn kill_credit_shared_creep_finish_and_respawn_clears_stale_assists() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::offset;

    let (mut s, [r0, r1, d0]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::AXE).east(60),
        Seat::dire(HeroId::SHADOW_FIEND).east(140),
    ])
    .fixed_respawn(1.s())
    .build();
    let d0_rad_id = s.entity_of(r0, d0).unwrap();
    s.hero(r0).attack(d0).until_hit().stop();
    s.hero(r1).attack(d0).until_hit().stop();
    s.create_creeps(r1, false, offset(ARENA_WEST, 140, 0));
    s.hero(r0).at(offset(ARENA_WEST, -1200, 0));
    s.hero(r1).at(offset(ARENA_WEST, -1200, 100));
    s.hero(d0).set_pools(1, 0);
    let cp = s.checkpoint();
    s.wait_death(d0);

    assert_eq!(
        (
            s.player(r0).kills,
            s.player(r1).kills,
            s.player(r0).assists,
            s.player(r1).assists
        ),
        (0, 0, 1, 1)
    );
    assert_eq!(died_credit(&s, r0, cp, d0_rad_id), (None, 0b11));

    s.wait_for_respawn(d0, 3.s());
    break_fountain_invuln(&mut s, d0);
    s.hero(d0).at(offset(ARENA_WEST, 140, 0)).set_pools(1, 0);
    s.wait_until(5.s(), "d0 dies again to creep", |s| {
        s.player(d0).deaths == 2
    });
    assert_eq!((s.player(r0).assists, s.player(r1).assists), (1, 1));
}

#[test]
fn allied_hero_deny_grants_free_tp_scroll() {
    let (mut s, [victim, ally, qop]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).at(ARENA_WEST).level(5),
        Seat::rad(HeroId::AXE)
            .at(offset(ARENA_WEST, -90, 0))
            .level(15)
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::QUEEN_OF_PAIN)
            .at(offset(ARENA_WEST, 350, 0))
            .level(5)
            .learn(Ab::SHADOW_STRIKE, 1),
    ])
    .with_spectator()
    .fixed_respawn(1.s())
    .build();
    s.start_game();

    // Control: dying to a neutral camp creep grants no free TP scroll.
    let (_kobold, cpos) = s.spawn_camp_neutral(victim, NeutralKind::Kobold);
    let tp_before_neutral = s.view(victim).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    s.hero(victim)
        .at(offset(cpos, -60, 0))
        .set_pools(1, 0)
        .hold();
    s.hero(ally).hold();
    s.hero(qop).hold();
    s.wait_for_death(victim, 15.s());
    s.wait_for_respawn(victim, 3.s());
    break_fountain_invuln(&mut s, victim);
    assert_eq!(
        s.view(victim).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        tp_before_neutral
    );

    // Live Dota 7.42a (build 7029): an allied hero deny under Shadow Strike grants +1 free TP scroll.
    s.hero(victim).at(ARENA_WEST).set_pools(10, 0).hold();
    s.hero(ally).at(offset(ARENA_WEST, -90, 0)).hold();
    s.hero(qop)
        .at(offset(ARENA_WEST, 350, 0))
        .cast_on(Ab::SHADOW_STRIKE, victim)
        .until_effect(victim, Ef::QOP_SHADOW_STRIKE);
    s.hero(qop).hold();
    s.hero(victim).set_pools(1, 0);
    let tp_before_deny = s.view(victim).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    s.hero(ally).attack(victim);
    s.wait_death(victim);
    s.wait_for_respawn(victim, 3.s());
    assert_eq!(
        s.view(victim).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        tp_before_deny + 1
    );
}

#[test]
fn free_tp_scroll_excludes_suicide_neutral_death_and_boots_of_travel() {
    for (name, boots, mode, expected_gain) in [
        ("suicide", false, "suicide", 0),
        ("neutral death", false, "neutral", 0),
        ("enemy kill", false, "enemy", 1),
        ("enemy kill with Boots of Travel", true, "enemy", 0),
    ] {
        let mut seat = Seat::rad(HeroId::SVEN).at(ARENA_WEST).level(5);
        if boots {
            seat = seat.item(ItemId::TRAVEL_BOOTS);
        }
        let (mut s, [victim, foe]) =
            TestServer::arena([seat, Seat::dire(HeroId::AXE).east(400).level(5)])
                .with_spectator()
                .fixed_respawn(1.s())
                .build();
        s.start_game();
        let before = s.view(victim).item_charges(ItemId::TOWN_PORTAL_SCROLL);
        match mode {
            "suicide" => {
                s.hero(victim).suicide();
                s.wait_death(victim);
            }
            "neutral" => {
                let (_kobold, cpos) = s.spawn_camp_neutral(victim, NeutralKind::Kobold);
                s.hero(victim)
                    .at(offset(cpos, -60, 0))
                    .set_pools(1, 0)
                    .hold();
                s.hero(foe).hold();
                s.wait_for_death(victim, 15.s());
            }
            "enemy" => {
                s.hero(foe).hit(victim, 50_000, DamageKind::Pure);
                s.wait_death(victim);
            }
            _ => unreachable!(),
        }
        s.wait_for_respawn(victim, 3.s());
        let gained = s.view(victim).item_charges(ItemId::TOWN_PORTAL_SCROLL) - before;
        assert_eq!(gained, expected_gain, "{name}");
    }
}

#[test]
fn bounty_hunter_track_pays_bonus_gold_on_aegis_and_reincarnation() {
    let (mut s, [bh, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .at(offset(ARENA_WEST, -120, 0))
            .level(12)
            .learn(Ab::TRACK, 1),
        Seat::rad(HeroId::AXE)
            .at(offset(ARENA_WEST, 80, 0))
            .level(12),
        Seat::dire(HeroId::SVEN)
            .at(ARENA_WEST)
            .level(12)
            .item(ItemId::AEGIS),
    ])
    .passive()
    .build();
    s.start_game();

    // Live Dota 7.42a (build 7029): killing a Tracked Aegis holder pays Track Lv1 bonus gold
    // (+80g to Bounty Hunter, +40g to nearby ally Axe) and removes Track.
    let bh_g0 = s.player(bh).gold();
    let axe_g0 = s.player(axe).gold();
    s.hero(bh).cast_on(Ab::TRACK, sven).until_cast();
    s.advance(100.ms());
    s.hero(axe).hit(sven, 50_000, DamageKind::Physical);
    s.advance(100.ms());
    // Control: Aegis was consumed and Sven is reincarnating (0 deaths recorded).
    assert!(!s.is_alive(sven) && s.player(sven).is_reincarnating());
    assert_eq!(s.player(sven).deaths, 0);
    // Track Lv1 self bonus is 80g; passive gold over ~0.5s is at most 2g.
    assert!(
        (80..=82).contains(&(s.player(bh).gold() - bh_g0)),
        "expected Track bonus gold ~80 on Aegis trigger, got {}",
        s.player(bh).gold() - bh_g0
    );
    assert!(
        (40..=42).contains(&(s.player(axe).gold() - axe_g0)),
        "expected ally Track bonus gold ~40 on Aegis trigger, got {}",
        s.player(axe).gold() - axe_g0
    );
}

#[test]
#[ignore = "pv3 RED: a hero credited from afar takes no experience when a creep finishes (live 0; dotaoss half)"]
fn hero_credited_from_afar_takes_no_experience_when_a_creep_finishes() {
    // Live: Slardar, 5000 units off, had hurt Lina last; a Radiant creep finished her. He got the
    // kill and its gold, and Lion, who stood near, the whole of the experience.
    let (mut s, [near, far, victim]) = TestServer::arena([
        Seat::rad(HeroId::LION).offset(0, 300),
        Seat::rad(HeroId::SLARDAR).east(60),
        Seat::dire(HeroId::LINA).east(200),
    ])
    .build();
    let fell = s.view(victim).pos;
    s.hero(far).attack(victim).until_hit().stop();
    s.hero(far).at(Vec2::from_ints(2500, 2500));
    let before = [near, far].map(|seat| s.player(seat).xp());
    s.spawn_wave_creeps_at(near, false, fell + Vec2::from_ints(70, 0));
    s.hero(victim).set_pools(1, 100);
    s.wait_death(victim);
    assert_eq!((s.player(near).kills, s.player(far).kills), (0, 1));
    let gained = [(near, before[0]), (far, before[1])].map(|(seat, xp)| s.player(seat).xp() - xp);
    assert_eq!(gained, [100, 0], "experience of Lion and of Slardar");
}

#[test]
#[ignore = "pv3 RED: a neutral killed from afar pays experience only to those near it (live 45, 0, 45; dotaoss 30 each)"]
fn neutral_killed_from_afar_pays_experience_only_to_those_near_it() {
    // Live: a Centaur Conqueror killed from 5000 units off paid 45 to the hero of either side near
    // it, none to its killer.
    let (mut s, [near, far, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::rad(HeroId::SLARDAR),
        Seat::dire(HeroId::LINA),
    ])
    .passive()
    .with_spectator()
    .build();
    let (_, camp) = s.spawn_camp_neutral(near, NeutralKind::CentaurKhan);
    s.hero(near).at(camp + Vec2::from_ints(-200, 0));
    s.hero(foe).at(camp + Vec2::from_ints(200, 0));
    s.hero(far).at(camp + Vec2::from_ints(0, 5000));
    let before = [near, far, foe].map(|seat| s.player(seat).xp());
    let centaur = s.require_unit(near, |unit| {
        unit.neutral_creep == Some(NeutralKind::CentaurKhan.id())
    });
    s.hero(far).destroy(centaur);
    s.wait_gone(centaur);
    let gained = [(near, before[0]), (far, before[1]), (foe, before[2])]
        .map(|(seat, xp)| s.player(seat).xp() - xp);
    assert_eq!(gained, [45, 0, 45], "experience of Lion, Slardar and Lina");
}

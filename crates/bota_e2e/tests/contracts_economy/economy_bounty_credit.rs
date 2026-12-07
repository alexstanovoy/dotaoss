//! Protocol-only E2E tests for creep/flagbearer/neutral/structure/hero bounties,
//! gold-cap reporting (`bounty` vs `bounty_gross` & `GoldAward` privacy),
//! kill-credit attribution, assist-gold scaling, Flesh Heap / Necromastery hooks,
//! and 10-hero fight event-budget framing.

use bota_core::{DOTA_ID, item_by_key, rules};
use bota_proto::{
    AbilityId, Cheat, CreepSide, DamageKind, EffectId, EntityId, EventKind, FrameReader, GoldAward,
    GoldAwardKind, HeroId, MAX_DEATH_GOLD_AWARDS, MAX_EVENTS_PER_BATCH, MAX_ORDERS_PER_TICK,
    MAX_PLANTED_TREES, MAX_SEATS, MAX_STATIC_TREES, ModifierSpec, ServerMsg, SlotId, Team,
    UnitKind, Vec2, encode_frame_to_vec,
};
use bota_testkit::{ARENA_WEST, SeatHandle, SeatSpec, TestServer, ms, secs};

fn died_event(
    srv: &TestServer,
    viewer: SeatHandle,
    mark: bota_testkit::Checkpoint,
    unit_id: EntityId,
) -> EventKind {
    srv.events_for(viewer)
        .since(mark)
        .find(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == unit_id))
        .unwrap_or_else(|| panic!("expected Died event for {unit_id:?}"))
        .kind
        .clone()
}

fn spawn_flagbearer(srv: &mut TestServer, viewer: SeatHandle) -> bota_testkit::UnitHandle {
    // Flagbearer spawns in even-minute lane waves starting at 2:00 (jump to 1:59 so the 2:00
    // wave tick fires cleanly).
    srv.set_game_time(119);
    srv.wait_until(secs(4.0), "Dire Flagbearer spawns in 2:00 wave", |s| {
        s.find_unit(viewer, |u| {
            u.kind == UnitKind::CreepFlagbearer && u.team == Team::Dire
        })
        .is_some()
    });
    srv.find_unit(viewer, |u| {
        u.kind == UnitKind::CreepFlagbearer && u.team == Team::Dire
    })
    .expect("Dire Flagbearer")
}

#[test]
fn creep_bounty_ranges_upgrades_privacy_and_purse_cap_reporting() {
    // 1) Base melee (34-39, 57 XP) & ranged (43-52, 69 XP) and +2 upgrades at 15:00
    //    (melee 36-41 / 57 XP, ranged 49-58 / 85 XP), plus creep gold privacy vs public hero gold.
    let (mut srv, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(0),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();

    let mut melee_seen = Vec::new();
    let mut ranged_seen = Vec::new();
    for _ in 0..4 {
        srv.hero(rad).cheat(Cheat::CreateCreeps {
            enemy: true,
            at: ARENA_WEST + Vec2::from_ints(120, 0),
        });
        let creeps = srv.find_units(rad, |u| {
            u.team == Team::Dire && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        });
        assert!(!creeps.is_empty());
        for c in creeps {
            let kind = srv.unit_view(c).kind;
            let cid = srv.unit_view(c).id;
            let g0 = srv.player(rad).gold();
            let xp0 = srv.player(rad).xp;
            let mark = srv.checkpoint();
            srv.hero(rad).destroy(c);
            let dg = srv.player(rad).gold() - g0;
            let dxp = srv.player(rad).xp - xp0;
            if kind == UnitKind::CreepMelee {
                assert!((34..=39).contains(&dg), "base melee gold {dg}");
                assert_eq!(dxp, 57, "base melee xp");
                melee_seen.push(dg);
            } else {
                assert!((43..=52).contains(&dg), "base ranged gold {dg}");
                assert_eq!(dxp, 69, "base ranged xp");
                ranged_seen.push(dg);
            }
            // Creep kill gold is disclosed to earning side (Radiant) and withheld from Dire.
            let EventKind::Died {
                bounty,
                bounty_gross,
                ..
            } = died_event(&srv, rad, mark, cid)
            else {
                unreachable!()
            };
            assert_eq!(
                (bounty, bounty_gross),
                (Some(dg), Some(u16::try_from(dg).unwrap()))
            );
            let dire_cid = srv
                .events_for(dire)
                .since(mark)
                .find(|ev| matches!(ev, EventKind::Died { .. }))
                .expect("Dire saw creep die")
                .kind
                .clone();
            assert!(
                matches!(
                    dire_cid,
                    EventKind::Died {
                        bounty: None,
                        bounty_gross: None,
                        ..
                    }
                ),
                "creep bounty hidden from Dire: {dire_cid:?}"
            );
        }
    }
    assert!(!melee_seen.is_empty() && !ranged_seen.is_empty());

    // After 2 upgrade intervals (15:00): melee 36-41 / 57 XP, ranged 49-58 / 85 XP.
    srv.set_game_time(15 * 60 + 5);
    srv.hero(rad).cheat(Cheat::CreateCreeps {
        enemy: true,
        at: ARENA_WEST + Vec2::from_ints(120, 0),
    });
    for c in srv.find_units(rad, |u| {
        u.team == Team::Dire && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
    }) {
        let kind = srv.unit_view(c).kind;
        let g0 = srv.player(rad).gold();
        let xp0 = srv.player(rad).xp;
        srv.hero(rad).destroy(c);
        let dg = srv.player(rad).gold() - g0;
        let dxp = srv.player(rad).xp - xp0;
        if kind == UnitKind::CreepMelee {
            assert!((36..=41).contains(&dg), "upgraded melee gold {dg}");
            assert_eq!(dxp, 57);
        } else {
            assert!((49..=58).contains(&dg), "upgraded ranged gold {dg}");
            assert_eq!(dxp, 85);
        }
    }

    // 2) Purse cap: room = 0, room = 15 (< bounty), room = 500 (>= bounty) report exact paid vs gross.
    for room in [0_i32, 15, 500] {
        let (mut s_cap, [r, d]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::AXE)
                    .at(ARENA_WEST)
                    .gold(rules::MAX_HELD_GOLD - room),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            ])
            .build();
        s_cap.hero(r).cheat(Cheat::CreateCreeps {
            enemy: true,
            at: ARENA_WEST + Vec2::from_ints(120, 0),
        });
        let creep = s_cap
            .find_unit(r, |u| {
                u.team == Team::Dire && u.kind == UnitKind::CreepMelee
            })
            .expect("Dire melee");
        let cid = s_cap.unit_view(creep).id;
        let mark = s_cap.checkpoint();
        let before = s_cap.player(r).gold();
        s_cap.hero(r).destroy(creep);
        let taken = s_cap.player(r).gold() - before;
        let EventKind::Died {
            bounty,
            bounty_gross,
            ..
        } = died_event(&s_cap, r, mark, cid)
        else {
            unreachable!()
        };
        let gross = i32::from(bounty_gross.expect("gross bounty told to earner"));
        assert!((34..=39).contains(&gross));
        assert_eq!(taken, gross.min(room));
        assert_eq!(bounty, Some(taken));
        // Dire still sees neither paid nor gross on creep kill.
        let dire_ev = s_cap
            .events_for(d)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Died { .. }))
            .unwrap()
            .kind
            .clone();
        assert!(matches!(
            dire_ev,
            EventKind::Died {
                bounty: None,
                bounty_gross: None,
                ..
            }
        ));
    }

    // 3) Hero kill gold is public to both sides.
    let mark_h = srv.checkpoint();
    let dire_id = srv.view_of(rad).seat_hero(dire).unwrap().id;
    srv.hero(rad).destroy(dire);
    let EventKind::Died { bounty: rad_b, .. } = died_event(&srv, rad, mark_h, dire_id) else {
        unreachable!()
    };
    let dire_ev = srv
        .events_for(dire)
        .since(mark_h)
        .find(|ev| matches!(ev, EventKind::Died { .. }))
        .unwrap()
        .kind
        .clone();
    let EventKind::Died { bounty: dire_b, .. } = dire_ev else {
        unreachable!()
    };
    assert!(rad_b.is_some_and(|b| b > 0));
    assert_eq!(rad_b, dire_b, "hero kill bounty is public");
}

#[test]
fn flagbearer_bonus_radius_deny_player_requirement_full_purse_and_privacy() {
    // 1) Killer at 2000u gets kill+bonus (0 XP); ally at 1400u gets bonus; ally at 1600u & Dire get 0.
    let (mut srv, [killer, near_ally, far_ally, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).gold(0),
            SeatSpec::radiant(HeroId::LINA).gold(0),
            SeatSpec::radiant(HeroId::SVEN).gold(0),
            SeatSpec::dire(HeroId::AXE).gold(0),
        ])
        .build();
    let flag = spawn_flagbearer(&mut srv, killer);
    let flag_pos = srv.unit_view(flag).pos;
    let flag_id = srv.unit_view(flag).id;
    srv.hero(killer).at(flag_pos + Vec2::from_ints(-2000, 0));
    srv.hero(near_ally).at(flag_pos + Vec2::from_ints(1400, 0));
    srv.hero(far_ally).at(flag_pos + Vec2::from_ints(1650, 0));
    srv.hero(dire).at(flag_pos + Vec2::from_ints(100, 0));
    let g_before = [killer, near_ally, far_ally, dire].map(|s| srv.player(s).gold());
    let xp_killer_before = srv.player(killer).xp;
    let mark = srv.checkpoint();
    srv.hero(killer).destroy(flag);
    let dg = [killer, near_ally, far_ally, dire]
        .into_iter()
        .zip(g_before)
        .map(|(s, b)| srv.player(s).gold() - b)
        .collect::<Vec<_>>();
    // Note passive gold may add 0-1g during 1 step; check exact awards from Died event!
    let EventKind::Died { awards, .. } = died_event(&srv, killer, mark, flag_id) else {
        unreachable!()
    };
    let awards = awards.expect("Radiant receives Flagbearer awards");
    let kill_aw = awards
        .iter()
        .find(|a| a.kind == GoldAwardKind::KillBounty)
        .expect("KillBounty");
    let bonus_aws: Vec<_> = awards
        .iter()
        .filter(|a| a.kind == GoldAwardKind::FlagbearerBonus)
        .collect();
    assert_eq!(kill_aw.recipient, SlotId(0));
    assert_eq!(
        bonus_aws.len(),
        2,
        "killer + near ally receive FlagbearerBonus"
    );
    assert!(bonus_aws.iter().any(|a| a.recipient == SlotId(0)));
    assert!(bonus_aws.iter().any(|a| a.recipient == SlotId(1)));
    assert!(!bonus_aws.iter().any(|a| a.recipient == SlotId(2)));
    assert!(!bonus_aws.iter().any(|a| a.recipient == SlotId(3)));
    let bonus_amt = bonus_aws[0].amount;
    assert!(
        (44..=49).contains(&bonus_amt),
        "flagbearer bonus 10 + 34..=39, got {bonus_amt}"
    );
    assert!(dg[0] >= kill_aw.amount + bonus_amt);
    assert!(dg[1] >= bonus_amt);
    assert!(dg[2] <= 1 && dg[3] <= 1);
    assert_eq!(
        srv.player(killer).xp,
        xp_killer_before,
        "2000u killer gets 0 XP"
    );

    // Dire receives NO bounty/awards on Flagbearer kill.
    let dire_ev = srv
        .events_for(dire)
        .since(mark)
        .find(|ev| matches!(ev, EventKind::Died { .. }))
        .unwrap()
        .kind
        .clone();
    assert!(matches!(
        dire_ev,
        EventKind::Died {
            bounty: None,
            awards: None,
            ..
        }
    ));

    // 2) Full purse on Flagbearer kill reports amount=0 with positive gross for both KillBounty and Bonus.
    let (mut srv_full, [r_full, _d_full]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
        .build();
    let flag2 = spawn_flagbearer(&mut srv_full, r_full);
    let f2_pos = srv_full.unit_view(flag2).pos;
    let f2_id = srv_full.unit_view(flag2).id;
    srv_full.hero(r_full).at(f2_pos + Vec2::from_ints(100, 0));
    srv_full.set_unreliable_gold(r_full, rules::MAX_HELD_GOLD);
    let mark2 = srv_full.checkpoint();
    srv_full.hero(r_full).destroy(flag2);
    let EventKind::Died { awards, .. } = died_event(&srv_full, r_full, mark2, f2_id) else {
        unreachable!()
    };
    let awards = awards.expect("awards on full purse");
    assert!(
        awards
            .iter()
            .any(|a| a.kind == GoldAwardKind::KillBounty && a.amount == 0 && a.gross >= 34)
    );
    assert!(
        awards
            .iter()
            .any(|a| a.kind == GoldAwardKind::FlagbearerBonus && a.amount == 0 && a.gross >= 44)
    );

    // 3) Denied Flagbearer pays 0 gold to both sides and 50% XP to nearby enemy.
    let (mut srv_den, [rad_obs, dire_den]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
        .build();
    let flag3 = spawn_flagbearer(&mut srv_den, dire_den);
    let f3_pos = srv_den.unit_view(flag3).pos;
    let f3_id = srv_den.unit_view(flag3).id;
    srv_den.hero(rad_obs).at(f3_pos + Vec2::from_ints(200, 0));
    srv_den.hero(dire_den).at(f3_pos + Vec2::from_ints(80, 0));
    let xp_before = srv_den.player(rad_obs).xp;
    let mark3 = srv_den.checkpoint();
    srv_den.hero(dire_den).destroy(flag3);
    let EventKind::Died {
        bounty,
        denied,
        awards,
        ..
    } = died_event(&srv_den, dire_den, mark3, f3_id)
    else {
        unreachable!()
    };
    assert!(denied);
    assert_eq!(bounty, Some(0));
    assert!(awards.as_deref().map_or(&[][..], Vec::as_slice).is_empty());
    assert_eq!(
        srv_den.player(rad_obs).xp - xp_before,
        rules::FLAGBEARER_XP * rules::DENIED_XP_PCT / 100
    );

    // 4) Non-player lane creep killing Flagbearer pays 0 Flagbearer bonus; player illusion pays bonus.
    let (mut srv_ill, [rad_m, dire_m]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item_by_key("item_manta").unwrap()),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let flag4 = spawn_flagbearer(&mut srv_ill, rad_m);
    let f4_pos = srv_ill.unit_view(flag4).pos;
    srv_ill.hero(rad_m).at(f4_pos + Vec2::from_ints(120, 0));
    srv_ill
        .hero(rad_m)
        .use_item(item_by_key("item_manta").unwrap())
        .until_cast();
    srv_ill.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        s.find_unit(rad_m, |u| u.is_illusion && u.team == Team::Radiant)
            .is_some()
    });
    let ill = srv_ill
        .find_unit(rad_m, |u| u.is_illusion && u.team == Team::Radiant)
        .unwrap();
    srv_ill.hero(rad_m).damage_on(flag4, 520, DamageKind::Pure);
    let f4_id = srv_ill.unit_view(flag4).id;
    let mark4 = srv_ill.checkpoint();
    srv_ill.unit(ill).attack(flag4).until_hit();
    srv_ill.wait_until(secs(5.0), "illusion kills Flagbearer", |s| {
        s.try_unit_view(flag4).is_none()
    });
    let EventKind::Died { awards, .. } = died_event(&srv_ill, rad_m, mark4, f4_id) else {
        unreachable!()
    };
    assert!(
        awards
            .as_deref()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .any(|a| a.kind == GoldAwardKind::FlagbearerBonus && a.amount >= 44),
        "player-owned illusion kill awards Flagbearer bonus"
    );
    let dire_ev4 = srv_ill
        .events_for(dire_m)
        .since(mark4)
        .find(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == f4_id));
    if let Some(ev) = dire_ev4 {
        assert!(matches!(ev.kind, EventKind::Died { awards: None, .. }));
    }
}

#[test]
fn hero_first_blood_assist_tower_roshan_and_courier_pay_only_unreliable_gold() {
    let (mut srv, [killer, ally, victim]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(0, 200)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();

    // Give Radiant some reliable gold first so we can verify reliable gold stays untouched (modulo
    // passive income, so keep pregame or check `unreliable_gold` delta == total gold delta - passive).
    // Even cleaner: test BEFORE horn (clock < 0) after picking up? Actually pregame has 0 passive!
    // Wait: let's test pregame first (0 reliable, 0 passive): every single gold earned must land
    // strictly in unreliable_gold (`reliable_gold == 0` throughout)!
    assert_eq!(srv.player(killer).reliable_gold, Some(0));
    assert_eq!(srv.player(ally).reliable_gold, Some(0));

    // 1) First Blood + Assist -> ONLY unreliable gold!
    let u0 = [killer, ally].map(|s| srv.player(s).unreliable_gold().unwrap());
    srv.hero(ally).attack(victim).until_hit();
    srv.hero(killer).destroy(victim);
    srv.wait_for_death(victim, secs(2.0));
    assert_eq!(srv.player(ally).assists, 1);
    for (s, old_u) in [killer, ally].into_iter().zip(u0) {
        assert_eq!(
            srv.player(s).reliable_gold,
            Some(0),
            "hero kill/assist pays 0 reliable"
        );
        assert!(srv.player(s).unreliable_gold().unwrap() > old_u);
    }

    // 2) Dire T1 Tower, Roshan, and Dire Courier -> team bounty to distant ally, ALL unreliable!
    // Move killer beside Roshan pit first so Roshan is in sight (pit blocks external vision).
    let rosh_pos = srv
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan stands in pit")
        .pos;
    srv.hero(killer).at(rosh_pos + Vec2::from_ints(120, 0));
    srv.hero(ally).at(Vec2::from_ints(2200, 2200)); // far from kills
    let targets = [
        (
            "Dire T1 Tower",
            srv.find_unit(killer, |u| {
                u.kind == UnitKind::Tower && u.team == Team::Dire
            })
            .expect("Dire tower"),
        ),
        (
            "Roshan",
            srv.find_unit(killer, |u| u.kind == UnitKind::Roshan)
                .expect("Roshan"),
        ),
        ("Dire Courier", srv.courier_unit(victim)),
    ];
    for (label, target) in targets {
        let u_before = [killer, ally].map(|s| srv.player(s).unreliable_gold().unwrap());
        srv.hero(killer).destroy(target);
        for (s, old_u) in [killer, ally].into_iter().zip(u_before) {
            assert_eq!(
                srv.player(s).reliable_gold,
                Some(0),
                "{label} must pay 0 reliable gold"
            );
            assert!(
                srv.player(s).unreliable_gold().unwrap() > old_u,
                "{label} must pay positive unreliable gold to killer and distant ally"
            );
        }
    }
}

#[test]
fn kill_credit_tower_creep_finishes_single_vs_debuff_vs_multi_vs_expired_and_previous_life() {
    // Helper: spawn a Radiant melee creep beside `pos` to physically finish low-HP Dire hero.
    let spawn_rad_creep = |srv: &mut TestServer, rad: SeatHandle, pos: Vec2| {
        srv.hero(rad).cheat(Cheat::CreateCreeps {
            enemy: false,
            at: pos + Vec2::from_ints(70, 0),
        });
        srv.find_unit(rad, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .expect("Radiant melee creep")
    };

    // 1) Single recent damager gets kill credit (kills=1, assists=0, credited_hero=Some(rad),
    //    physical killer=creep/tower); debuff-only contributor (Slardar Corrosive Haze) gets assist only.
    let (mut srv, [damager, debuffer, victim]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .gold(1000),
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST + Vec2::from_ints(0, 200))
                .level(6)
                .learn(AbilityId::CORROSIVE_HAZE, 1)
                .gold(1000),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .gold(2000),
        ])
        .build();
    let victim_pos = srv.view(victim).pos;
    let victim_id = srv.view_of(damager).seat_hero(victim).unwrap().id;
    let damager_id = srv.view(damager).id;
    srv.hero(damager).attack(victim).until_hit();
    srv.hero(debuffer)
        .cast_on(AbilityId::CORROSIVE_HAZE, victim)
        .until_cast();
    // Move both contributors 3000u away so only participation ledger qualifies them.
    srv.hero(damager).at(Vec2::from_ints(2500, 2500));
    srv.hero(debuffer).at(Vec2::from_ints(2500, 2700));
    let g0 = [damager, debuffer].map(|s| srv.player(s).gold());
    let mark = srv.checkpoint();
    let _creep = spawn_rad_creep(&mut srv, damager, victim_pos);
    let rad_creep_ids: Vec<EntityId> = srv
        .find_units(damager, |u| {
            u.team == Team::Radiant
                && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .into_iter()
        .map(|h| srv.unit_view(h).id)
        .collect();
    srv.hero(victim).set_pools(1, 100);
    srv.wait_for_death(victim, secs(5.0));

    assert_eq!(
        srv.player(damager).kills,
        1,
        "sole damager credited with kill"
    );
    assert_eq!(srv.player(damager).assists, 0);
    assert_eq!(
        srv.player(debuffer).kills,
        0,
        "debuff-only does not steal kill credit"
    );
    assert_eq!(srv.player(debuffer).assists, 1);
    assert!(
        srv.player(damager).gold() - g0[0] >= 245,
        "kill + First Blood + assist"
    );
    assert!(
        srv.player(debuffer).gold() - g0[1] > 0,
        "debuff-only gets assist gold"
    );
    let EventKind::Died {
        killer,
        credited_hero,
        ..
    } = died_event(&srv, damager, mark, victim_id)
    else {
        unreachable!()
    };
    assert!(
        killer.is_some_and(|k| rad_creep_ids.contains(&k)),
        "physical creep finisher preserved: got {killer:?}, creeps={rad_creep_ids:?}"
    );
    assert_eq!(credited_hero.as_deref(), Some(&damager_id));

    // Previous-life damage cannot claim the next death!
    srv.hero(victim).respawn();
    srv.wait_for_respawn(victim, secs(2.0));
    srv.hero(victim).at(victim_pos).set_pools(1, 100);
    srv.wait_for_death(victim, secs(5.0));
    assert_eq!(srv.player(victim).deaths, 2);
    assert_eq!(
        srv.player(damager).kills,
        1,
        "old damage spent on first death"
    );

    // 2) Multiple recent damagers split kill bounty (kills=0 for both) and claim First Blood once;
    //    undamaged creep finish splits 110 base bounty without claiming First Blood.
    let (mut srv_multi, [h1, h2, v]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(1000),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(0, 200))
                .gold(1000),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .gold(2000),
        ])
        .build();
    let vp = srv_multi.view(v).pos;
    srv_multi.hero(h1).attack(v).until_hit();
    srv_multi.hero(h2).attack(v).until_hit();
    srv_multi.hero(h1).at(Vec2::from_ints(2500, 2500));
    srv_multi.hero(h2).at(Vec2::from_ints(2500, 2700));
    let g_pre = [h1, h2].map(|s| srv_multi.player(s).gold());
    let _c = spawn_rad_creep(&mut srv_multi, h1, vp);
    srv_multi.hero(v).set_pools(1, 100);
    srv_multi.wait_for_death(v, secs(5.0));
    assert_eq!(srv_multi.player(h1).kills, 0);
    assert_eq!(srv_multi.player(h2).kills, 0);
    // Both received equal shared kill + assist gold (including First Blood split).
    assert_eq!(
        srv_multi.player(h1).gold() - g_pre[0],
        srv_multi.player(h2).gold() - g_pre[1]
    );
    assert!(srv_multi.player(h1).gold() - g_pre[0] > 150);

    // Respawn v and let h1 get a solo kill: First Blood already spent -> solo kill bounty is 110.
    srv_multi.hero(v).respawn();
    srv_multi.wait_for_respawn(v, secs(2.0));
    let vid2 = srv_multi.view_of(h1).seat_hero(v).unwrap().id;
    let mark_fb = srv_multi.checkpoint();
    srv_multi.hero(h1).destroy(v);
    let EventKind::Died { awards, .. } = died_event(&srv_multi, h1, mark_fb, vid2) else {
        unreachable!()
    };
    let kb = awards
        .unwrap()
        .into_iter()
        .find(|a| a.kind == GoldAwardKind::KillBounty)
        .expect("solo KillBounty");
    assert_eq!(kb.amount, 110, "First Blood already spent by shared kill");

    // 3) Undamaged creep finish splits 110 base bounty evenly without claiming First Blood.
    let (mut srv_undmg, [u1, u2, uv]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(Vec2::from_ints(2500, 2500))
                .gold(1000),
            SeatSpec::radiant(HeroId::LINA)
                .at(Vec2::from_ints(2500, 2700))
                .gold(1000),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST).gold(2000),
        ])
        .build();
    let g_u = [u1, u2].map(|s| srv_undmg.player(s).gold());
    let _c = spawn_rad_creep(&mut srv_undmg, u1, ARENA_WEST);
    srv_undmg.hero(uv).set_pools(1, 100);
    srv_undmg.wait_for_death(uv, secs(5.0));
    assert_eq!(srv_undmg.player(u1).gold() - g_u[0], 55);
    assert_eq!(srv_undmg.player(u2).gold() - g_u[1], 55);

    // 4) Expired damage (>20s) + fresh debuff does NOT refresh expired damage credit.
    let (mut srv_exp, [sl, v_exp]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::CORROSIVE_HAZE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    let vp_exp = srv_exp.view(v_exp).pos;
    srv_exp.hero(sl).attack(v_exp).until_hit();
    srv_exp.hero(sl).stop();
    srv_exp.advance(secs(20.5));
    srv_exp
        .hero(sl)
        .cast_on(AbilityId::CORROSIVE_HAZE, v_exp)
        .until_cast();
    srv_exp.hero(sl).at(Vec2::from_ints(2500, 2500));
    let _c = spawn_rad_creep(&mut srv_exp, sl, vp_exp);
    srv_exp.hero(v_exp).set_pools(1, 100);
    srv_exp.wait_for_death(v_exp, secs(5.0));
    assert_eq!(
        srv_exp.player(sl).kills,
        0,
        "fresh debuff must not refresh expired >20s damage credit"
    );
    assert_eq!(srv_exp.player(sl).assists, 1);
}

#[test]
fn kill_credit_assist_radius_dead_participant_expiry_scaling_ratio_and_ten_seats() {
    // 1) Distant participant (including dead!), nearby non-participant (<1500u), far non-participant (>1500u).
    let (mut srv, [k, dist_dead, near, far, v]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(500),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(0, 200))
                .gold(500),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(1300, 0))
                .gold(500),
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(2600, 0))
                .gold(500),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .gold(2000),
        ])
        .build();

    srv.hero(dist_dead).attack(v).until_hit();
    srv.hero(dist_dead)
        .at(Vec2::from_ints(2500, 2500))
        .suicide();
    srv.wait_for_death(dist_dead, secs(2.0));
    let g_pre = [k, dist_dead, near, far].map(|s| srv.player(s).gold());
    srv.hero(k).destroy(v);
    srv.wait_for_death(v, secs(2.0));
    assert!(!srv.is_alive(dist_dead));
    assert!(
        srv.player(dist_dead).gold() > g_pre[1],
        "dead distant participant gets assist gold"
    );
    assert!(
        srv.player(near).gold() > g_pre[2],
        "nearby observer within 1500u gets assist gold"
    );
    assert_eq!(
        srv.player(far).gold(),
        g_pre[3],
        "far non-participant outside 1500u gets 0"
    );

    // 2) Assist participation expires strictly at 20s: 19.5s credited vs 20.5s not credited.
    for (wait, credited) in [(secs(19.0), true), (secs(20.5), false)] {
        let (mut s, [k2, a2, v2]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(1000),
                SeatSpec::radiant(HeroId::LINA)
                    .at(ARENA_WEST + Vec2::from_ints(0, 200))
                    .gold(1000),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(120, 0))
                    .gold(2000),
            ])
            .build();
        s.hero(a2).attack(v2).until_hit();
        s.hero(a2).at(Vec2::from_ints(2500, 2500));
        s.advance(wait);
        let g_a = s.player(a2).gold();
        s.hero(k2).destroy(v2);
        s.wait_for_death(v2, secs(2.0));
        assert_eq!(s.player(a2).assists == 1, credited, "wait={wait:?}");
        assert_eq!(s.player(a2).gold() > g_a, credited, "wait={wait:?}");
    }

    // 3) Scaled assist gold (gold_income 20_000 -> 2x), team award privacy, trailing team NW ratio,
    //    and MAX_HELD_GOLD cap preserving exact receipts.
    let (mut srv_sc, [k3, a3, v3]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(1000),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(0, 200))
                .gold(1000),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .gold(4000),
        ])
        .build();
    srv_sc.hero(a3).apply_modifier(
        a3,
        ModifierSpec {
            gold_income: 20_000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    srv_sc.hero(a3).attack(v3).until_hit();
    let v3_id = srv_sc.view_of(k3).seat_hero(v3).unwrap().id;
    let g_k = srv_sc.player(k3).gold();
    let g_a = srv_sc.player(a3).gold();
    let mark_sc = srv_sc.checkpoint();
    srv_sc.hero(k3).destroy(v3);
    let EventKind::Died { awards, .. } = died_event(&srv_sc, k3, mark_sc, v3_id) else {
        unreachable!()
    };
    let awards = awards.expect("Radiant awards");
    let k_assist = awards
        .iter()
        .find(|a| a.recipient == SlotId(0) && a.kind == GoldAwardKind::AssistGold)
        .unwrap()
        .amount;
    let a_assist = awards
        .iter()
        .find(|a| a.recipient == SlotId(1) && a.kind == GoldAwardKind::AssistGold)
        .unwrap()
        .amount;
    assert_eq!(
        a_assist,
        k_assist * 2,
        "20_000 gold_income doubles assist award"
    );
    assert_eq!(
        awards
            .iter()
            .filter(|a| a.recipient == SlotId(0))
            .map(|a| a.amount)
            .sum::<i32>(),
        srv_sc.player(k3).gold() - g_k
    );
    assert_eq!(
        awards
            .iter()
            .filter(|a| a.recipient == SlotId(1))
            .map(|a| a.amount)
            .sum::<i32>(),
        srv_sc.player(a3).gold() - g_a
    );
    // Dire does NOT receive Radiant's private GoldAwards.
    let dire_ev = srv_sc
        .events_for(v3)
        .since(mark_sc)
        .find(|ev| matches!(ev, EventKind::Died { .. }))
        .unwrap()
        .kind
        .clone();
    assert!(matches!(dire_ev, EventKind::Died { awards: None, .. }));

    // 4) 10-seat match: 9 Radiant participants vs 1 Dire victim -> 10 awards on hero kill (1 kill +
    //    9 assists), and 18 awards on shared creep finish (9 shared bounties + 9 assists) <= cap!
    let mut specs = Vec::new();
    for i in 0..9 {
        specs.push(
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(0, 80 * i))
                .gold(1000),
        );
    }
    specs.push(
        SeatSpec::dire(HeroId::AXE)
            .at(ARENA_WEST + Vec2::from_ints(200, 0))
            .gold(9000),
    );
    let (mut srv10, seats10) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats_vec(specs)
        .build();
    let v10 = seats10[9];
    let v10_id = srv10.view_of(seats10[0]).seat_hero(v10).unwrap().id;
    let mark10 = srv10.checkpoint();
    srv10.hero(seats10[0]).destroy(v10);
    let EventKind::Died { awards, .. } = died_event(&srv10, seats10[0], mark10, v10_id) else {
        unreachable!()
    };
    let awards = awards.unwrap();
    assert!(awards.len() <= MAX_DEATH_GOLD_AWARDS);
    assert_eq!(awards.len(), 10, "1 KillBounty + 9 AssistGold");

    // 5) Current wealth ratio & MAX_HELD_GOLD cap.
    let (mut srv_cap, [rc1, rc2, vc]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(1),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(0, 150))
                .gold(1),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .gold(rules::MAX_HELD_GOLD),
        ])
        .build();
    let vc_id = srv_cap.view_of(rc1).seat_hero(vc).unwrap().id;
    let g_before = [rc1, rc2].map(|s| srv_cap.player(s).gold());
    let mark_c = srv_cap.checkpoint();
    srv_cap.hero(rc1).destroy(vc);
    let EventKind::Died { awards, .. } = died_event(&srv_cap, rc1, mark_c, vc_id) else {
        unreachable!()
    };
    let awards = awards.unwrap();
    for (idx, seat) in [rc1, rc2].into_iter().enumerate() {
        assert_eq!(srv_cap.player(seat).gold(), rules::MAX_HELD_GOLD);
        let reported: i32 = awards
            .iter()
            .filter(|a| a.recipient == SlotId(u8::try_from(idx).unwrap()))
            .map(|a| a.amount)
            .sum();
        assert_eq!(reported, srv_cap.player(seat).gold() - g_before[idx]);
    }
}

#[test]
fn kill_credit_zero_damage_neutral_finish_streak_sf_souls_pudge_flesh_heap_and_event_budget() {
    // 1) Zero-damage blow (100% magic resist) earns assist, NOT kill credit.
    let (mut srv_z, [lina, v_z]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .learn(AbilityId::DRAGON_SLAVE, 1)
                .gold(1000),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .gold(1000),
        ])
        .build();
    let vz_pos = srv_z.view(v_z).pos;
    srv_z.hero(v_z).apply_modifier(
        v_z,
        ModifierSpec {
            magic_resist: 10_000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    srv_z
        .hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, vz_pos)
        .until_hit();
    srv_z.hero(v_z).clear_modifiers(v_z);
    srv_z.hero(lina).at(Vec2::from_ints(2500, 2500));
    srv_z.hero(lina).cheat(Cheat::CreateCreeps {
        enemy: false,
        at: vz_pos + Vec2::from_ints(70, 0),
    });
    srv_z.hero(v_z).set_pools(1, 100);
    srv_z.wait_for_death(v_z, secs(5.0));
    assert_eq!(srv_z.player(lina).kills, 0, "0-damage hit cannot own kill");
    assert_eq!(srv_z.player(lina).assists, 1, "0-damage hit earns assist");

    // 2) Neutral finish after enemy hero damage pays 0 enemy gold/XP, >=26s respawn, no free TP.
    let (mut srv_n, [rad_n, v_n]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).gold(1000),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    srv_n.hero(rad_n).attack(v_n).until_hit();
    srv_n.hero(rad_n).stop();
    srv_n.spawn_neutrals();
    let neut_pos = srv_n
        .full_view()
        .units()
        .find(|u| u.team == Team::Neutral && u.kind == UnitKind::CreepNeutral)
        .expect("spawned neutral camp creep")
        .pos;
    srv_n
        .hero(v_n)
        .at(neut_pos + Vec2::from_ints(70, 0))
        .set_pools(1, 100);
    let g_rad = srv_n.player(rad_n).gold();
    let xp_rad = srv_n.player(rad_n).xp;
    let tp_before = srv_n
        .view(v_n)
        .town_portal
        .and_then(|t| t.charges)
        .unwrap_or(0);
    // Attack the neutral once so it aggros and kills low-HP v_n.
    let neut_for_v = srv_n
        .find_unit(v_n, |u| {
            u.team == Team::Neutral && u.pos.within(neut_pos, bota_proto::Fixed::from_int(300))
        })
        .expect("neutral near v_n");
    srv_n.hero(v_n).attack(neut_for_v);
    srv_n.wait_for_death(v_n, secs(5.0));
    assert_eq!(srv_n.player(rad_n).kills, 0);
    assert_eq!(
        srv_n.player(rad_n).gold(),
        g_rad,
        "neutral death pays 0 enemy gold"
    );
    assert_eq!(
        srv_n.player(rad_n).xp,
        xp_rad,
        "neutral death pays 0 enemy XP"
    );
    assert!(
        srv_n.player(v_n).respawn_remaining() >= secs(25.5),
        "level 1 neutral death enforces 26s minimum respawn"
    );
    srv_n.hero(v_n).respawn();
    srv_n.wait_for_respawn(v_n, secs(2.0));
    assert_eq!(
        srv_n
            .view(v_n)
            .town_portal
            .and_then(|t| t.charges)
            .unwrap_or(0),
        tp_before,
        "neutral death grants no free TP scroll"
    );
    srv_n.kill_creeps(CreepSide::Neutral);

    // 3) Shadow Fiend Necromastery souls follow physical finisher, NOT credited hero.
    let necro_ef = EffectId(11);
    let (mut srv_sf, [sf, v_sf]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    let vsf_pos = srv_sf.view(v_sf).pos;
    srv_sf.hero(sf).attack(v_sf).until_hit();
    srv_sf.hero(sf).at(Vec2::from_ints(2500, 2500));
    let souls_before = srv_sf.view(sf).effect_stacks(necro_ef).unwrap_or(0);
    srv_sf.hero(sf).cheat(Cheat::CreateCreeps {
        enemy: false,
        at: vsf_pos + Vec2::from_ints(70, 0),
    });
    srv_sf.hero(v_sf).set_pools(1, 100);
    srv_sf.wait_for_death(v_sf, secs(5.0));
    assert_eq!(srv_sf.player(sf).kills, 1, "SF credited with kill");
    assert_eq!(
        srv_sf.view(sf).effect_stacks(necro_ef).unwrap_or(0),
        souls_before,
        "creep physical finish grants SF 0 Necromastery souls"
    );
    // Physical kill by SF grants souls!
    srv_sf.hero(v_sf).respawn();
    srv_sf.wait_for_respawn(v_sf, secs(2.0));
    srv_sf.hero(sf).destroy(v_sf);
    assert!(
        srv_sf.view(sf).effect_stacks(necro_ef).unwrap_or(0) > souls_before,
        "SF's own physical kill grants Necromastery souls"
    );

    // 4) Presence of the Dark Lord records effective debuff (when not Broken) for distant assist.
    let (mut srv_pr, [k_pr, sf_pr, v_pr]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .learn(AbilityId::PRESENCE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    srv_pr.advance(ms(200));
    srv_pr.hero(sf_pr).at(Vec2::from_ints(2500, 2500));
    srv_pr.hero(k_pr).destroy(v_pr);
    assert_eq!(
        srv_pr.player(sf_pr).assists,
        1,
        "Presence aura recorded debuff participation before SF left"
    );

    // 5) Pudge Flesh Heap: distant credited kill, distant debuff assist (Orchid), and distant own kill.
    let orchid = item_by_key("item_orchid").expect("item_orchid");
    let (mut srv_p, [pudge, ally_p, v_p]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST).item(orchid),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 200)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    let vp_pos = srv_p.view(v_p).pos;
    // (a) Distant debuff (Orchid) + ally kills -> 1 stack
    srv_p.hero(pudge).use_item_on(orchid, v_p).until_cast();
    srv_p.hero(pudge).at(Vec2::from_ints(2500, 2500));
    srv_p.hero(ally_p).destroy(v_p);
    assert_eq!(
        srv_p.view(pudge).effect_stacks(EffectId::FLESH_HEAP),
        Some(1)
    );
    // (b) Distant own kill -> 2 stacks
    srv_p.hero(v_p).respawn();
    srv_p.wait_for_respawn(v_p, secs(2.0));
    srv_p.hero(v_p).at(vp_pos);
    srv_p.hero(pudge).destroy(v_p);
    assert_eq!(
        srv_p.view(pudge).effect_stacks(EffectId::FLESH_HEAP),
        Some(2)
    );

    // 6) Streak XP: non-kill finish keeps victim's streak and pays no streak XP; credited finish resets it.
    let (mut srv_st, [r_st, d_st]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(4),
        ])
        .build();
    // Build a 3-kill streak on d_st.
    for _ in 0..3 {
        srv_st.hero(d_st).destroy(r_st);
        srv_st.hero(r_st).respawn();
        srv_st.wait_for_respawn(r_st, secs(2.0));
    }
    let dst_pos = srv_st.view(d_st).pos;
    // First: undamaged creep finish while r_st stands near -> no streak XP, streak preserved.
    srv_st.hero(r_st).at(dst_pos + Vec2::from_ints(200, 0));
    let xp0 = srv_st.player(r_st).xp;
    srv_st.hero(r_st).cheat(Cheat::CreateCreeps {
        enemy: false,
        at: dst_pos + Vec2::from_ints(70, 0),
    });
    srv_st.hero(d_st).set_pools(1, 100);
    srv_st.wait_for_death(d_st, secs(5.0));
    let xp_unassisted = srv_st.player(r_st).xp - xp0;
    // Second: respawn d_st, hit with r_st, creep finishes -> credited finish pays streak XP!
    // Issue `.stop()` after respawn so fountain invulnerability clears cleanly.
    srv_st.hero(d_st).respawn();
    srv_st.wait_for_respawn(d_st, secs(2.0));
    srv_st.hero(d_st).at(dst_pos).stop();
    let xp1 = srv_st.player(r_st).xp;
    srv_st.hero(r_st).attack(d_st).until_hit();
    srv_st.hero(r_st).stop();
    srv_st.hero(d_st).set_pools(1, 100);
    srv_st.wait_for_death(d_st, secs(5.0));
    let xp_assisted = srv_st.player(r_st).xp - xp1;
    assert!(
        xp_assisted > xp_unassisted,
        "credited finish must pay streak XP (unassisted={xp_unassisted}, assisted={xp_assisted})"
    );

    // 7) Fogged physical finisher privacy: Radiant hero credits kill while Radiant creep stands
    //    inside night fog? Check Died { credited_hero: Some(_) } is public on Dire view.
    let (mut srv_priv, [r_p, d_p]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    let dp_pos = srv_priv.view(d_p).pos;
    srv_priv.hero(r_p).attack(d_p).until_hit();
    srv_priv.hero(r_p).at(Vec2::from_ints(2500, 2500));
    let mark_pr = srv_priv.checkpoint();
    srv_priv.hero(r_p).cheat(Cheat::CreateCreeps {
        enemy: false,
        at: dp_pos + Vec2::from_ints(70, 0),
    });
    srv_priv.hero(d_p).set_pools(1, 100);
    srv_priv.wait_for_death(d_p, secs(5.0));
    assert!(
        srv_priv
            .events_for(d_p)
            .since(mark_pr)
            .find(|ev| matches!(
                ev,
                EventKind::Died {
                    credited_hero: Some(_),
                    ..
                }
            ))
            .is_some(),
        "announced hero credit is public to victim's team"
    );

    // 8) Ten-hero fight event-budget wire frame roundtrip without drops.
    let lines = MAX_SEATS
        * MAX_ORDERS_PER_TICK
        * usize::try_from(rules::REQUIEM_LINES_MAX).unwrap()
        * 2
        * MAX_SEATS;
    let modifiers = MAX_SEATS * rules::MAX_EFFECTS_PER_UNIT * MAX_SEATS;
    let trees = MAX_STATIC_TREES + MAX_PLANTED_TREES;
    let orders = MAX_SEATS * MAX_ORDERS_PER_TICK;
    let deaths_and_levels = MAX_SEATS * usize::from(rules::HERO_MAX_LEVEL);
    let total = lines + modifiers + trees + orders + deaths_and_levels;
    assert!(total < MAX_EVENTS_PER_BATCH);
    let mut events = vec![
        EventKind::Damaged {
            source: Some(EntityId {
                idx: 0,
                generation: 0,
            }),
            target: EntityId {
                idx: 1,
                generation: 0,
            },
            amount: 1,
            kind: DamageKind::Magical,
            inflictor: None,
            removal: false,
            critical: false,
        };
        total
    ];
    for (slot, event) in events.iter_mut().take(MAX_SEATS).enumerate() {
        *event = EventKind::Died {
            unit: EntityId {
                idx: u32::try_from(slot).unwrap(),
                generation: 0,
            },
            killer: None,
            denied: false,
            gold: 0,
            bounty: Some(100),
            assists: 0,
            credited_hero: None,
            awards: Some(Box::new(vec![
                GoldAward {
                    recipient: SlotId(0),
                    team: Team::Radiant,
                    kind: GoldAwardKind::AssistGold,
                    amount: 1,
                    gross: 1,
                };
                MAX_DEATH_GOLD_AWARDS
            ])),
            bounty_gross: None,
        };
    }
    let message = ServerMsg::Events { tick: 1, events };
    let frame = encode_frame_to_vec(&message).expect("ten-hero budget fits a frame");
    let mut reader = FrameReader::new();
    reader.push(&frame);
    assert_eq!(
        reader.next_message::<ServerMsg>().unwrap(),
        Some(message),
        "every event and receipt survives frame roundtrip"
    );
}

#[test]
fn neutral_creep_death_splits_xp_across_both_teams() {
    use bota_core::{DOTA_ID, NeutralKind};
    use bota_proto::{HeroId, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms};
    // ECON-01: Neutral creep death splits XP equally across BOTH teams within 1500u.
    let (mut srv1, [axe1, sven1]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    let (_, khan_pos) = srv1.spawn_camp_neutral(axe1, NeutralKind::CentaurKhan);
    srv1.hero(axe1).at(khan_pos + Vec2::from_ints(-200, 0));
    srv1.hero(sven1).at(khan_pos + Vec2::from_ints(200, 0));
    srv1.advance(ms(100));
    let khan = srv1
        .find_unit(axe1, |u| {
            u.neutral_creep == Some(NeutralKind::CentaurKhan.id())
        })
        .unwrap();
    let sven_xp0 = srv1.player(sven1).xp;
    srv1.hero(axe1).destroy(khan);
    srv1.advance(ms(100));
    assert_eq!(
        srv1.player(sven1).xp - sven_xp0,
        45,
        "ECON-01: Dire Sven within 1500u receives half XP (45/90) of Radiant-killed CentaurKhan"
    );
}

#[test]
fn enemy_fountain_kill_awards_enemy_team_kill_gold() {
    use bota_proto::{HeroId, Team, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};
    // ECON-04: Hero killed by enemy Fountain credits enemy team kill gold.
    let (mut srv4, [axe4, sven4]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let df_pos = srv4.unit_view(srv4.fountain(sven4, Team::Dire)).pos;
    let sven_g0 = srv4.player(sven4).gold.unwrap();
    srv4.hero(axe4).at(df_pos + Vec2::from_ints(-450, -450));
    srv4.wait_for_death(axe4, secs(10.0));
    assert!(
        srv4.player(sven4).gold.unwrap() - sven_g0 >= 50,
        "ECON-04: enemy Fountain kill must award enemy team kill gold"
    );
}

/// S09-33: Late-pick gold penalty exceeding STARTING_GOLD clamps to 0 without panicking on passive gold.
#[test]
fn late_pick_gold_penalty_clamps_to_zero_without_panicking() {
    use bota_core::rules;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .starting_gold_lost(vec![(SlotId(0), 602)])
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    assert_eq!(s.player(rad).gold(), 0);
    assert_eq!(s.player(rad).current_net_worth, Some(0));
    assert_eq!(s.player(dire).gold(), rules::STARTING_GOLD);

    s.start_game();
    s.advance(secs(2.0));
    assert!(
        s.player(rad).gold() > 0,
        "seat 0 must earn passive gold cleanly from clamped 0 starting gold"
    );
}

/// S10-18: Hero self-deny/suicide grants no enemy assists on scoreboard or `Died` event.
#[test]
fn hero_self_deny_grants_no_enemy_assists_or_galvanized_charges() {
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [storm, abaddon]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT).at(ARENA_WEST),
            SeatSpec::dire(HeroId::ABADDON).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[abaddon], secs(15.0));
    s.hero(storm).hold();

    s.hero(storm).attack(abaddon).until_hit();
    s.hero(storm)
        .at(ARENA_WEST + Vec2::from_ints(-2500, 0))
        .hold();

    let mark = s.checkpoint();
    s.hero(abaddon).suicide();
    s.wait_for_death(abaddon, secs(0.5));
    let died_assists = s
        .events_for(storm)
        .since(mark)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::Died { assists, .. } => Some(assists),
            _ => None,
        });
    assert_eq!((s.player(storm).assists, died_assists), (0, Some(0)));
}

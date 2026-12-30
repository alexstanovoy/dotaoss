//! Deterministic host-tick Captains Mode 7029 rules, timers, reserve pool, and timeouts.

use std::collections::BTreeSet;

use dotaoss_core::{CM_DRAFT_ORDER, CaptainsModeConfig, DraftAction as CmRuleAction};
use dotaoss_proto::{CaptainsModePhase, HeroId, RulePreset, SlotId, Team};
use dotaoss_testkit::draft_match::{
    CmTimings, DraftAction, DraftPhase, DraftSeat, DraftSetup, DraftSubmitError, Match,
    MatchCommand, MatchSecrets, Phase, SubmitError, cm_tick_ms,
};

use dotaoss_scenarios::helpers::{base_setup, submit};

fn ten_seats() -> Vec<DraftSeat> {
    (0..10u8)
        .map(|i| DraftSeat {
            slot: SlotId::new(i).expect("slot"),
            team: if i % 2 == 0 {
                Team::Radiant
            } else {
                Team::Dire
            },
            bot: true,
            dummy: false,
        })
        .collect()
}

#[test]
fn captains_mode_7029_full_draft_enforces_order_roles_and_reserve() {
    let one_sec_ms: u32 = (0..30).map(cm_tick_ms).sum();
    assert_eq!(one_sec_ms, 1_000);

    let cfg = CaptainsModeConfig::standard(Team::Radiant);
    assert_eq!(cfg.captain_pick_ms, 10_000);
    assert_eq!(cfg.ban_phase1_ms, 20_000);
    assert_eq!(cfg.ban_later_ms, 30_000);
    assert_eq!(cfg.pick_ms, 30_000);
    assert_eq!(cfg.reserve_ms, 130_000);
    assert_eq!(cfg.hero_assign_ms, 60_000);

    let cm = CmTimings {
        seats: ten_seats(),
        allowed_heroes: None,
        config: Some(cfg),
        strategy_ticks: 0,
    };
    let mut m = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::CaptainsMode, DraftSetup::CaptainsMode(cm)),
        &MatchSecrets::from_seed(201),
    )
    .expect("cm match");

    let Some(DraftPhase::CaptainsMode(initial)) = m.draft_phase() else {
        panic!("expected CaptainsMode draft phase");
    };
    assert_eq!(initial.phase, CaptainsModePhase::CaptainPick);
    assert_eq!(initial.first_pick, Team::Radiant);
    assert_eq!(
        initial.radiant_reserve,
        dotaoss_proto::GameSpan::from_millis(130_000)
    );
    assert_eq!(
        initial.dire_reserve,
        dotaoss_proto::GameSpan::from_millis(130_000)
    );

    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Draft(DraftAction::SetCaptain(dotaoss_proto::SeatSlot::of::<1>()))
        ),
        Err(SubmitError::Draft(DraftSubmitError::NotApplicable))
    );
    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Draft(DraftAction::Ban(HeroId(0)))
        ),
        Err(SubmitError::Draft(DraftSubmitError::NotApplicable))
    );

    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::SetCaptain(dotaoss_proto::SeatSlot::of::<0>())),
    )
    .expect("rad captain");
    submit(
        &mut m,
        SlotId::of::<1>(),
        MatchCommand::Draft(DraftAction::SetCaptain(dotaoss_proto::SeatSlot::of::<1>())),
    )
    .expect("dire captain");

    // Advance 21 seconds (630 host ticks) on step 0: base 20s expires and burns exactly 1,000ms
    // of Radiant reserve (130,000 -> 129,000 ms).
    for _ in 0..630 {
        m.step();
    }
    let Some(DraftPhase::CaptainsMode(after_reserve)) = m.draft_phase() else {
        panic!("expected cm state");
    };
    assert_eq!(after_reserve.phase_left, dotaoss_proto::GameSpan::ZERO);
    assert_eq!(
        after_reserve.radiant_reserve,
        dotaoss_proto::GameSpan::from_millis(129_000)
    );
    assert_eq!(
        after_reserve.dire_reserve,
        dotaoss_proto::GameSpan::from_millis(130_000)
    );

    let mut expected_bans = Vec::new();
    let mut expected_rad = Vec::new();
    let mut expected_dire = Vec::new();

    for (step_idx, step_def) in CM_DRAFT_ORDER.iter().enumerate() {
        let active_team = step_def.side.team(Team::Radiant);
        let (cap, wrong_cap, non_cap) = if active_team == Team::Radiant {
            (SlotId::of::<0>(), SlotId::of::<1>(), SlotId::of::<2>())
        } else {
            (SlotId::of::<1>(), SlotId::of::<0>(), SlotId::of::<3>())
        };
        let hero = HeroId(step_idx as u16);

        if step_idx == 0 {
            assert!(
                submit(
                    &mut m,
                    non_cap,
                    MatchCommand::Draft(DraftAction::Ban(HeroId(50)))
                )
                .is_err()
            );
            assert!(
                submit(
                    &mut m,
                    wrong_cap,
                    MatchCommand::Draft(DraftAction::Ban(HeroId(51)))
                )
                .is_err()
            );
            assert!(
                submit(
                    &mut m,
                    cap,
                    MatchCommand::Draft(DraftAction::Draft(HeroId(52)))
                )
                .is_err()
            );
        } else if step_idx == 1 {
            assert!(
                submit(
                    &mut m,
                    cap,
                    MatchCommand::Draft(DraftAction::Ban(HeroId(0)))
                )
                .is_err()
            );
        } else if step_idx == 7 {
            assert!(
                submit(
                    &mut m,
                    cap,
                    MatchCommand::Draft(DraftAction::Draft(HeroId(0)))
                )
                .is_err()
            );
            assert!(
                submit(
                    &mut m,
                    cap,
                    MatchCommand::Draft(DraftAction::Ban(HeroId(60)))
                )
                .is_err()
            );
        }

        match step_def.action {
            CmRuleAction::Ban(_) => {
                submit(&mut m, cap, MatchCommand::Draft(DraftAction::Ban(hero)))
                    .expect("valid ban");
                expected_bans.push(hero);
            }
            CmRuleAction::Pick(_) => {
                submit(&mut m, cap, MatchCommand::Draft(DraftAction::Draft(hero)))
                    .expect("valid pick");
                if active_team == Team::Radiant {
                    expected_rad.push(hero);
                } else {
                    expected_dire.push(hero);
                }
            }
        }
    }

    assert_eq!(expected_bans.len(), 14);
    assert_eq!(expected_rad.len(), 5);
    assert_eq!(expected_dire.len(), 5);

    let Some(DraftPhase::CaptainsMode(assign)) = m.draft_phase() else {
        panic!("expected HeroAssign");
    };
    assert_eq!(assign.phase, CaptainsModePhase::HeroAssign);

    assert!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Draft(DraftAction::PickHero(expected_bans[0]))
        )
        .is_err()
    );
    assert!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Draft(DraftAction::PickHero(expected_dire[0]))
        )
        .is_err()
    );
    assert!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Draft(DraftAction::PickHero(HeroId(90)))
        )
        .is_err()
    );

    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::PickHero(expected_rad[0])),
    )
    .expect("assign rad 0");
    assert!(
        submit(
            &mut m,
            SlotId::of::<2>(),
            MatchCommand::Draft(DraftAction::PickHero(expected_rad[0]))
        )
        .is_err()
    );
    for (i, &hero) in expected_rad.iter().enumerate().skip(1) {
        submit(
            &mut m,
            SlotId::new((i * 2) as u8).expect("slot"),
            MatchCommand::Draft(DraftAction::PickHero(hero)),
        )
        .expect("assign rad");
    }
    for (i, &hero) in expected_dire.iter().enumerate() {
        submit(
            &mut m,
            SlotId::new((i * 2 + 1) as u8).expect("slot"),
            MatchCommand::Draft(DraftAction::PickHero(hero)),
        )
        .expect("assign dire");
    }

    m.step();
    assert_eq!(m.phase(), Phase::PreGame);
    let picks = &m.info().picks;
    assert_eq!(picks.len(), 10);
    let unique: BTreeSet<HeroId> = picks.iter().map(|p| p.hero).collect();
    assert_eq!(unique.len(), 10);
    for pick in picks {
        assert!(!expected_bans.contains(&pick.hero));
        match pick.team {
            Team::Radiant => assert!(expected_rad.contains(&pick.hero)),
            Team::Dire => assert!(expected_dire.contains(&pick.hero)),
            other => panic!("unexpected team {other:?}"),
        }
    }
}

#[test]
fn captains_mode_timeouts_auto_captain_skip_ban_auto_pick_and_auto_assign() {
    let cm_config = CaptainsModeConfig {
        first_pick: Team::Dire,
        intro_ms: 0,
        captain_pick_ms: 100,
        ban_phase1_ms: 100,
        ban_later_ms: 100,
        pick_ms: 100,
        reserve_ms: 100,
        hero_assign_ms: 100,
    };
    let cm = CmTimings {
        seats: ten_seats(),
        allowed_heroes: None,
        config: Some(cm_config),
        strategy_ticks: 0,
    };
    let mut m = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::CaptainsMode, DraftSetup::CaptainsMode(cm)),
        &MatchSecrets::from_seed(202),
    )
    .expect("cm timeout match");

    let mut saw_cm = false;
    for _ in 0..500 {
        if let Some(DraftPhase::CaptainsMode(state)) = m.draft_phase() {
            saw_cm = true;
            assert!(state.bans.is_empty(), "timed-out bans must be skipped");
        }
        m.step();
        if m.sim_tick().is_some() {
            break;
        }
    }
    assert!(saw_cm);
    assert_eq!(m.phase(), Phase::PreGame);
    assert_eq!(m.info().picks.len(), 10);
    let unique: BTreeSet<HeroId> = m.info().picks.iter().map(|p| p.hero).collect();
    assert_eq!(unique.len(), 10);
    m.step();
    assert_eq!(m.sim_tick().map(|t| t.index()), Some(1));
}

#[test]
fn captains_mode_strategy_phase_defaults_to_sixty_seconds() {
    let mut human_seats = ten_seats();
    human_seats[0].bot = false;
    let standard = CmTimings::standard(human_seats.clone());
    assert_eq!(
        standard.strategy_ticks,
        dotaoss_core::rules::CAPTAINS_MODE_TACTICAL_SECS as u32
            * dotaoss_core::rules::TICKS_PER_SECOND
    );
    assert_eq!(standard.strategy_ticks, 60 * 30);

    let fast_draft = CaptainsModeConfig {
        first_pick: Team::Radiant,
        intro_ms: 0,
        captain_pick_ms: 100,
        ban_phase1_ms: 100,
        ban_later_ms: 100,
        pick_ms: 100,
        reserve_ms: 0,
        hero_assign_ms: 100,
    };
    let cm = CmTimings {
        config: Some(fast_draft),
        ..standard
    };
    let mut m = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::CaptainsMode, DraftSetup::CaptainsMode(cm)),
        &MatchSecrets::from_seed(203),
    )
    .expect("cm strategy match");

    while matches!(m.phase(), Phase::Draft(_)) {
        m.step();
    }
    assert_eq!(m.phase(), Phase::Strategy { ticks_left: 1_800 });

    for _ in 0..1_799 {
        m.step();
        assert!(matches!(m.phase(), Phase::Strategy { .. }));
    }
    m.step();
    assert_eq!(m.phase(), Phase::PreGame);
    assert_eq!(m.sim_tick().map(|t| t.index()), Some(0));
}

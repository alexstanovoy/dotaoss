//! Deterministic host-tick All Pick rules and Dota 7029 timings.

use dotaoss_core::rules;
use dotaoss_proto::{HeroId, RulePreset, SlotId, Team};
use dotaoss_testkit::draft_match::{
    ALL_PICK_PENALTY_TICKS, ALL_PICK_SELECT_TICKS, AllPickTimings, DraftAction, DraftPhase,
    DraftSeat, DraftSetup, DraftSubmitError, Match, MatchCommand, MatchSecrets, Phase,
    STRATEGY_TICKS, Side, SubmitError,
};

use dotaoss_scenarios::helpers::{base_setup, submit};

fn two_seats(bots: bool) -> Vec<DraftSeat> {
    vec![
        DraftSeat {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            bot: bots,
            dummy: false,
        },
        DraftSeat {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            bot: bots,
            dummy: false,
        },
    ]
}

#[test]
fn all_pick_7029_timings_and_late_gold_penalty() {
    assert_eq!(ALL_PICK_SELECT_TICKS, 75 * 30);
    assert_eq!(ALL_PICK_PENALTY_TICKS, 30 * 30);
    assert_eq!(STRATEGY_TICKS, 30 * 30);

    let secrets = MatchSecrets::from_seed(101);
    let mut ap = AllPickTimings::standard(two_seats(true));
    ap.same_heroes = true;
    ap.select_ticks = 90; // 3 s
    ap.penalty_ticks = 300; // 10 s
    ap.strategy_ticks = 0;

    let mut m = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::Default, DraftSetup::AllPick(ap)),
        &secrets,
    )
    .expect("all pick match");

    assert!(matches!(m.phase(), Phase::Draft(_)));
    assert_eq!(m.sim_tick(), None);

    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    )
    .expect("slot 0 pick");
    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::SetReady(true)),
    )
    .expect("slot 0 ready");

    for t in 1..=90u32 {
        m.step();
        assert_eq!(m.tick().index(), t);
        assert_eq!(m.sim_tick(), None);
    }
    assert!(matches!(
        m.draft_phase(),
        Some(DraftPhase::AllPick {
            selecting: false,
            ticks_left: 300,
            late_ticks: 0,
        })
    ));

    // Advance 90 host ticks (exact 3 seconds) into late penalty: 3 * 2 = 6 gold lost.
    for _ in 0..90 {
        m.step();
    }
    assert!(matches!(
        m.draft_phase(),
        Some(DraftPhase::AllPick {
            selecting: false,
            ticks_left: 210,
            late_ticks: 90,
        })
    ));

    // Picking during Late immediately locks and readies the seat; all seats ready -> next step spawns.
    submit(
        &mut m,
        SlotId::of::<1>(),
        MatchCommand::Draft(DraftAction::PickHero(HeroId::PUDGE)),
    )
    .expect("slot 1 late pick");

    m.step();
    assert_eq!(m.phase(), Phase::PreGame);
    assert_eq!(m.sim_tick().map(|t| t.index()), Some(0));

    let rad_gold = m
        .side(Side::Radiant)
        .view
        .player(SlotId::of::<0>())
        .expect("slot 0")
        .gold()
        .expect("own gold");
    let dire_gold = m
        .side(Side::Dire)
        .view
        .player(SlotId::of::<1>())
        .expect("slot 1")
        .gold()
        .expect("own gold");

    assert_eq!(rad_gold, rules::STARTING_GOLD);
    assert_eq!(dire_gold, rules::STARTING_GOLD - 6);
}

#[test]
fn all_pick_strategy_phase_runs_for_humans_and_skips_for_bots() {
    let secrets = MatchSecrets::from_seed(102);

    // Bot-only skips strategy ticks completely.
    let mut bot_ap = AllPickTimings::standard(two_seats(true));
    bot_ap.same_heroes = true;
    bot_ap.strategy_ticks = STRATEGY_TICKS;
    let mut bots = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::Default, DraftSetup::AllPick(bot_ap)),
        &secrets,
    )
    .expect("bot ap");
    for slot in [SlotId::of::<0>(), SlotId::of::<1>()] {
        submit(
            &mut bots,
            slot,
            MatchCommand::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
        )
        .expect("pick");
        submit(
            &mut bots,
            slot,
            MatchCommand::Draft(DraftAction::SetReady(true)),
        )
        .expect("ready");
    }
    bots.step();
    assert_eq!(bots.phase(), Phase::PreGame);
    assert_eq!(bots.tick().index(), 1);

    // One human seat holds in Phase::Strategy for exact strategy_ticks host ticks.
    let mut mixed_seats = two_seats(true);
    mixed_seats[0].bot = false;
    let mut human_ap = AllPickTimings::standard(mixed_seats);
    human_ap.same_heroes = true;
    human_ap.strategy_ticks = 45;
    let mut human = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::Default, DraftSetup::AllPick(human_ap)),
        &secrets,
    )
    .expect("human ap");
    for slot in [SlotId::of::<0>(), SlotId::of::<1>()] {
        submit(
            &mut human,
            slot,
            MatchCommand::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
        )
        .expect("pick");
        submit(
            &mut human,
            slot,
            MatchCommand::Draft(DraftAction::SetReady(true)),
        )
        .expect("ready");
    }
    assert!(matches!(human.phase(), Phase::Strategy { ticks_left: 45 }));
    for rem in (1..=44).rev() {
        human.step();
        assert!(matches!(human.phase(), Phase::Strategy { ticks_left } if ticks_left == rem));
        assert_eq!(human.sim_tick(), None);
    }
    human.step();
    assert_eq!(human.phase(), Phase::PreGame);
    assert_eq!(human.sim_tick().map(|t| t.index()), Some(0));
}

#[test]
fn all_pick_rules_enforce_allowed_pool_uniqueness_and_lock_on_ready() {
    let secrets = MatchSecrets::from_seed(103);
    let mut ap = AllPickTimings::standard(two_seats(true));
    ap.allowed_heroes = Some(vec![HeroId::SHADOW_FIEND, HeroId::PUDGE]);
    ap.same_heroes = false;
    let mut m = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::Default, DraftSetup::AllPick(ap)),
        &secrets,
    )
    .expect("ap");

    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Draft(DraftAction::SetReady(true))
        ),
        Err(SubmitError::Draft(DraftSubmitError::NoHeroPicked))
    );
    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Draft(DraftAction::PickHero(HeroId::AXE))
        ),
        Err(SubmitError::Draft(DraftSubmitError::HeroNotAllowed(
            HeroId::AXE
        )))
    );
    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::PickHero(HeroId::PUDGE)),
    )
    .expect("pick pudge");
    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    )
    .expect("switch to sf before ready");
    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<1>(),
            MatchCommand::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND))
        ),
        Err(SubmitError::Draft(DraftSubmitError::HeroTaken(
            HeroId::SHADOW_FIEND
        )))
    );
    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::SetReady(true)),
    )
    .expect("ready");
    submit(
        &mut m,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::SetReady(false)),
    )
    .expect("unready");
    assert_eq!(
        submit(
            &mut m,
            SlotId::of::<0>(),
            MatchCommand::Draft(DraftAction::PickHero(HeroId::PUDGE))
        ),
        Err(SubmitError::Draft(DraftSubmitError::PickLocked))
    );
}

#[test]
fn all_pick_timeout_autofill_is_deterministic_and_respects_constraints() {
    let run_timeout = |seed: u64, same_heroes: bool, allowed: Option<Vec<HeroId>>| {
        let secrets = MatchSecrets::from_seed(seed);
        let mut ap = AllPickTimings::standard(two_seats(true));
        ap.same_heroes = same_heroes;
        ap.allowed_heroes = allowed;
        ap.select_ticks = 15;
        ap.penalty_ticks = 15;
        ap.strategy_ticks = 0;
        let mut m = Match::new_with(
            &dotaoss_world::KITS,
            &base_setup(RulePreset::Default, DraftSetup::AllPick(ap)),
            &secrets,
        )
        .expect("ap");
        for _ in 0..35 {
            m.step();
            if m.sim_tick().is_some() {
                return m
                    .info()
                    .picks
                    .iter()
                    .map(|p| (p.slot, p.hero))
                    .collect::<Vec<_>>();
            }
        }
        panic!("timeout draft did not start");
    };

    assert_eq!(run_timeout(77, false, None), run_timeout(77, false, None));

    let two = run_timeout(78, false, Some(vec![HeroId::SHADOW_FIEND, HeroId::PUDGE]));
    assert_ne!(two[0].1, two[1].1);

    let single = run_timeout(79, true, Some(vec![HeroId::PUDGE]));
    assert_eq!(
        single,
        vec![
            (SlotId::of::<0>(), HeroId::PUDGE),
            (SlotId::of::<1>(), HeroId::PUDGE)
        ]
    );
}

#[test]
fn all_pick_timer_and_fallback_hero_base_hp() {
    use dotaoss_core::HERO;
    use dotaoss_core::rules;

    assert_eq!(rules::PICK_SECS, 75);
    assert_eq!((rules::HERO_HP, HERO.max_hp), (200, 200));
}

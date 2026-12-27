//! Draft-vs-Fixed world-hash parity at tick 0 and at the horn.
//!
//! Draft RNG runs on its own derived stream from `MatchSecrets`, so drafting a roster
//! through All Pick, Captains Mode, or Ability Draft reaches the exact same world hash
//! as `DraftSetup::Fixed` / `DraftSetup::FixedAbilityDraft` with those identical picks.

use dotaoss_core::{CM_DRAFT_ORDER, CaptainsModeConfig, DraftAction as CmRuleAction};
use dotaoss_proto::{DraftChoice, DraftedKit, HeroId, Pick, RulePreset, SlotId, Team};
use dotaoss_testkit::draft_match::{
    AD_PICK_TIMEOUT_TICKS, AdTimings, AllPickTimings, CmTimings, DraftAction, DraftPhase,
    DraftSeat, DraftSetup, Match, MatchCommand, MatchSecrets, Phase,
};

use dotaoss_scenarios::helpers::{base_setup, submit};

fn step_until_spawned(m: &mut Match, max_host_ticks: u32) {
    for _ in 0..max_host_ticks {
        if m.sim_tick().is_some() {
            return;
        }
        m.step();
    }
    panic!("match did not spawn world within {max_host_ticks} host ticks");
}

fn step_to_horn(m: &mut Match) {
    let horn = m.horn_tick();
    assert!(horn > 0, "expected a positive horn tick");
    while m.sim_tick().is_some_and(|t| t.index() < horn) {
        m.step();
    }
    assert_eq!(m.sim_tick().map(|t| t.index()), Some(horn));
}

#[test]
fn fixed_picks_and_the_same_drafted_picks_reach_the_same_state_at_the_horn() {
    let secrets = MatchSecrets::from_seed(0xD8A7_0001);
    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let seats = vec![
        DraftSeat {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            bot: false,
            dummy: false,
        },
        DraftSeat {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            bot: false,
            dummy: false,
        },
    ];

    let mut fixed = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::SoloMid, DraftSetup::Fixed(picks)),
        &secrets,
    )
    .expect("fixed setup");
    let mut ap = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(
            RulePreset::SoloMid,
            DraftSetup::AllPick(AllPickTimings::standard(seats)),
        ),
        &secrets,
    )
    .expect("all pick setup");

    // Advance host ticks before picking to verify host-tick offset does not perturb sim state.
    for _ in 0..45 {
        ap.step();
    }
    assert_eq!(ap.sim_tick(), None);
    submit(
        &mut ap,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    )
    .expect("slot 0 picks SF");
    submit(
        &mut ap,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::SetReady(true)),
    )
    .expect("slot 0 ready");
    submit(
        &mut ap,
        SlotId::of::<1>(),
        MatchCommand::Draft(DraftAction::PickHero(HeroId::PUDGE)),
    )
    .expect("slot 1 picks Pudge");
    submit(
        &mut ap,
        SlotId::of::<1>(),
        MatchCommand::Draft(DraftAction::SetReady(true)),
    )
    .expect("slot 1 ready");

    step_until_spawned(&mut ap, 2_000);
    assert_eq!(ap.phase(), Phase::PreGame);
    assert_eq!(ap.sim_tick().map(|t| t.index()), Some(0));
    assert_eq!(
        ap.hash(),
        fixed.hash(),
        "All Pick and Fixed must match byte-for-byte at sim tick 0"
    );

    step_to_horn(&mut fixed);
    step_to_horn(&mut ap);
    assert_eq!(
        ap.hash(),
        fixed.hash(),
        "All Pick and Fixed must reach the exact same world hash at the horn"
    );

    for _ in 0..60 {
        fixed.step();
        ap.step();
    }
    assert_eq!(ap.hash(), fixed.hash());
}

#[test]
fn captains_mode_draft_and_fixed_picks_reach_the_same_state_at_the_horn() {
    let secrets = MatchSecrets::from_seed(0xCA97_0002);
    let seats: Vec<DraftSeat> = (0..10u8)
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
        .collect();
    let cm = CmTimings {
        seats,
        allowed_heroes: None,
        config: Some(CaptainsModeConfig::standard(Team::Radiant)),
        strategy_ticks: 0,
    };
    let mut drafted = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::CaptainsMode, DraftSetup::CaptainsMode(cm)),
        &secrets,
    )
    .expect("cm match");

    submit(
        &mut drafted,
        SlotId::of::<0>(),
        MatchCommand::Draft(DraftAction::SetCaptain(dotaoss_proto::SeatSlot::of::<0>())),
    )
    .expect("radiant captain");
    submit(
        &mut drafted,
        SlotId::of::<1>(),
        MatchCommand::Draft(DraftAction::SetCaptain(dotaoss_proto::SeatSlot::of::<1>())),
    )
    .expect("dire captain");

    let mut rad_heroes = Vec::new();
    let mut dire_heroes = Vec::new();
    for (idx, step_def) in CM_DRAFT_ORDER.iter().enumerate() {
        let hero = HeroId(idx as u16);
        let team = step_def.side.team(Team::Radiant);
        let cap = if team == Team::Radiant {
            SlotId::of::<0>()
        } else {
            SlotId::of::<1>()
        };
        match step_def.action {
            CmRuleAction::Ban(_) => {
                submit(
                    &mut drafted,
                    cap,
                    MatchCommand::Draft(DraftAction::Ban(hero)),
                )
                .expect("cm ban");
            }
            CmRuleAction::Pick(_) => {
                submit(
                    &mut drafted,
                    cap,
                    MatchCommand::Draft(DraftAction::Draft(hero)),
                )
                .expect("cm pick");
                if team == Team::Radiant {
                    rad_heroes.push(hero);
                } else {
                    dire_heroes.push(hero);
                }
            }
        }
        drafted.step();
    }

    let mut picks = Vec::new();
    for (i, hero) in rad_heroes.into_iter().enumerate() {
        let slot = SlotId::new((i * 2) as u8).expect("slot");
        submit(
            &mut drafted,
            slot,
            MatchCommand::Draft(DraftAction::PickHero(hero)),
        )
        .expect("assign radiant hero");
        picks.push(Pick {
            slot,
            team: Team::Radiant,
            hero,
        });
    }
    for (i, hero) in dire_heroes.into_iter().enumerate() {
        let slot = SlotId::new((i * 2 + 1) as u8).expect("slot");
        submit(
            &mut drafted,
            slot,
            MatchCommand::Draft(DraftAction::PickHero(hero)),
        )
        .expect("assign dire hero");
        picks.push(Pick {
            slot,
            team: Team::Dire,
            hero,
        });
    }
    picks.sort_by_key(|p| p.slot.index());

    step_until_spawned(&mut drafted, 10);
    assert_eq!(drafted.phase(), Phase::PreGame);
    let mut fixed = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::CaptainsMode, DraftSetup::Fixed(picks)),
        &secrets,
    )
    .expect("fixed cm match");

    assert_eq!(drafted.hash(), fixed.hash());
    step_to_horn(&mut drafted);
    step_to_horn(&mut fixed);
    assert_eq!(
        drafted.hash(),
        fixed.hash(),
        "Captains Mode draft and Fixed picks must reach the exact same world hash at the horn"
    );
}

#[test]
fn ability_draft_and_fixed_ability_draft_reach_the_same_state_at_the_horn() {
    let secrets = MatchSecrets::from_seed(0xAD00_0003);
    let seats: Vec<DraftSeat> = (0..4u8)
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
        .collect();
    let mut ad_timings = AdTimings::standard(seats);
    // Keep 1 strategy tick so we can read the final completed kits before spawning Playing.
    ad_timings.strategy_ticks = 0;

    let mut drafted = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::Default, DraftSetup::AbilityDraft(ad_timings)),
        &secrets,
    )
    .expect("ability draft match");

    let mut turns = 0u32;
    let mut chosen_basics: [Vec<dotaoss_proto::AbilityId>; 4] = Default::default();
    let mut chosen_ult: [Option<dotaoss_proto::AbilityId>; 4] = [None; 4];

    while drafted.sim_tick().is_none() {
        if let Some(DraftPhase::AbilityDraft(snap)) = drafted.draft_phase() {
            if turns == 0 {
                // Let turn 0 time out via host ticks to verify timeout RNG isolation.
                let slot0 = snap.active_slot.expect("turn 0 seat");
                for _ in 0..AD_PICK_TIMEOUT_TICKS {
                    drafted.step();
                }
                if let Some(DraftPhase::AbilityDraft(after)) = drafted.draft_phase() {
                    let s0 = after
                        .seats
                        .iter()
                        .find(|s| s.slot == slot0)
                        .expect("seat 0");
                    chosen_basics[usize::from(slot0.index())] = s0.basics.clone();
                    chosen_ult[usize::from(slot0.index())] = s0.ultimate;
                }
            } else if let Some(slot) = snap.active_slot {
                let seat = snap
                    .seats
                    .iter()
                    .find(|s| s.slot == slot)
                    .expect("active seat");
                let choice = if seat.hero.is_none() {
                    let hero = snap
                        .pool
                        .heroes
                        .iter()
                        .find(|h| h.taken_by.is_none())
                        .expect("available hero")
                        .hero;
                    DraftChoice::Hero(hero)
                } else if seat.ultimate.is_none() {
                    let ult = snap
                        .pool
                        .abilities
                        .iter()
                        .find(|a| a.is_ultimate && a.taken_by.is_none())
                        .expect("available ultimate")
                        .ability;
                    chosen_ult[usize::from(slot.index())] = Some(ult);
                    DraftChoice::Ability(ult)
                } else {
                    let basic = snap
                        .pool
                        .abilities
                        .iter()
                        .find(|a| !a.is_ultimate && a.taken_by.is_none())
                        .expect("available basic")
                        .ability;
                    chosen_basics[usize::from(slot.index())].push(basic);
                    DraftChoice::Ability(basic)
                };
                submit(
                    &mut drafted,
                    slot,
                    MatchCommand::Draft(DraftAction::TakeAbility(choice)),
                )
                .expect("valid ad choice");
                drafted.step();
            } else {
                drafted.step();
            }
            turns += 1;
        } else {
            drafted.step();
        }
    }

    let picks = drafted.info().picks.clone();
    assert_eq!(picks.len(), 4);
    let kits: Vec<DraftedKit> = (0..4usize)
        .map(|i| {
            let b = &chosen_basics[i];
            assert_eq!(b.len(), 3, "seat {i} basics: {b:?}");
            let u = chosen_ult[i].expect("seat ultimate");
            DraftedKit::from_picks(SlotId::new(i as u8).expect("slot"), [b[0], b[1], b[2]], u)
        })
        .collect();

    let mut fixed = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(
            RulePreset::Default,
            DraftSetup::FixedAbilityDraft { picks, kits },
        ),
        &secrets,
    )
    .expect("fixed ability draft match");

    assert_eq!(drafted.hash(), fixed.hash());
    step_to_horn(&mut drafted);
    step_to_horn(&mut fixed);
    assert_eq!(
        drafted.hash(),
        fixed.hash(),
        "Ability Draft and FixedAbilityDraft must reach the exact same world hash at the horn"
    );
}

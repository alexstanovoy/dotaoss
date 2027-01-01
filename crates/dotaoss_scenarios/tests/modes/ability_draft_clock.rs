//! Deterministic host-tick Ability Draft 7029 timings, snake order, quotas, and auto-pick.

use dotaoss_proto::{DraftChoice, RulePreset, SlotId, Team};
use dotaoss_testkit::draft_match::{
    AD_EXTRA_HEROES, AD_PICK_TIMEOUT_TICKS, AdTimings, DraftAction, DraftPhase, DraftSeat,
    DraftSetup, Match, MatchCommand, MatchSecrets,
};

use dotaoss_scenarios::helpers::{base_setup, submit};

fn four_seats() -> Vec<DraftSeat> {
    (0..4u8)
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
fn ability_draft_7029_timings_snake_order_and_quotas() {
    assert_eq!(AD_PICK_TIMEOUT_TICKS, 7 * 30);
    assert_eq!(AD_EXTRA_HEROES, 2);

    let mut ad = AdTimings::standard(four_seats());
    ad.strategy_ticks = 0;
    let mut m = Match::new_with(
        &dotaoss_world::KITS,
        &base_setup(RulePreset::Default, DraftSetup::AbilityDraft(ad)),
        &MatchSecrets::from_seed(301),
    )
    .expect("ad match");

    let pool = m.ability_draft_pool().expect("ad pool").clone();
    assert_eq!(pool.heroes.len(), 4 + usize::from(AD_EXTRA_HEROES));

    let Some(DraftPhase::AbilityDraft(first)) = m.draft_phase() else {
        panic!("expected AbilityDraft phase");
    };
    let active = first.active_slot.expect("first turn seat");
    let other = SlotId::new((active.index() + 1) % 4).expect("slot");
    let hero0 = pool.heroes[0].hero;
    assert!(
        submit(
            &mut m,
            other,
            MatchCommand::Draft(DraftAction::TakeAbility(DraftChoice::Hero(hero0)))
        )
        .is_err()
    );

    submit(
        &mut m,
        active,
        MatchCommand::Draft(DraftAction::TakeAbility(DraftChoice::Hero(hero0))),
    )
    .expect("first hero pick");

    let Some(DraftPhase::AbilityDraft(second)) = m.draft_phase() else {
        panic!("expected second turn");
    };
    let next = second.active_slot.expect("second seat");
    assert_ne!(next, active);
    assert!(
        submit(
            &mut m,
            next,
            MatchCommand::Draft(DraftAction::TakeAbility(DraftChoice::Hero(hero0)))
        )
        .is_err(),
        "already-taken hero body must be rejected"
    );

    let mut seen_turns = vec![active];
    while m.sim_tick().is_none() {
        if let Some(DraftPhase::AbilityDraft(snap)) = m.draft_phase()
            && let Some(slot) = snap.active_slot
        {
            seen_turns.push(slot);
            let seat = snap.seats.iter().find(|s| s.slot == slot).expect("seat");
            if seat.hero.is_some()
                && let Some(spare) = snap.pool.heroes.iter().find(|h| h.taken_by.is_none())
            {
                assert!(
                    submit(
                        &mut m,
                        slot,
                        MatchCommand::Draft(DraftAction::TakeAbility(DraftChoice::Hero(
                            spare.hero
                        )))
                    )
                    .is_err(),
                    "hero quota is 1"
                );
            }
            let choice = if seat.hero.is_none() {
                let hero = snap
                    .pool
                    .heroes
                    .iter()
                    .find(|h| h.taken_by.is_none())
                    .expect("hero")
                    .hero;
                DraftChoice::Hero(hero)
            } else if seat.ultimate.is_none() {
                let ult = snap
                    .pool
                    .abilities
                    .iter()
                    .find(|a| a.is_ultimate && a.taken_by.is_none())
                    .expect("ult")
                    .ability;
                DraftChoice::Ability(ult)
            } else {
                let basic = snap
                    .pool
                    .abilities
                    .iter()
                    .find(|a| !a.is_ultimate && a.taken_by.is_none())
                    .expect("basic")
                    .ability;
                DraftChoice::Ability(basic)
            };
            submit(
                &mut m,
                slot,
                MatchCommand::Draft(DraftAction::TakeAbility(choice)),
            )
            .expect("valid pick");
        }
        m.step();
    }

    assert_eq!(seen_turns.len(), 20, "4 seats * 5 rounds = 20 turns");
    assert_eq!(
        seen_turns[3], seen_turns[4],
        "snake reversal between rounds"
    );
    assert_eq!(m.info().picks.len(), 4);
    m.step();
    assert_eq!(m.sim_tick().map(|t| t.index()), Some(1));
}

#[test]
fn ability_draft_timeout_autofills_deterministically() {
    let run = |seed: u64| {
        let mut ad = AdTimings::standard(four_seats());
        ad.strategy_ticks = 0;
        let mut m = Match::new_with(
            &dotaoss_world::KITS,
            &base_setup(RulePreset::Default, DraftSetup::AbilityDraft(ad)),
            &MatchSecrets::from_seed(seed),
        )
        .expect("ad");
        let max_ticks = 20 * AD_PICK_TIMEOUT_TICKS + 10;
        for _ in 0..max_ticks {
            m.step();
            if m.sim_tick().is_some() {
                return (m.tick(), m.hash(), m.info().picks.clone());
            }
        }
        panic!("ability draft timeout did not complete within {max_ticks} host ticks");
    };

    let (t1, h1, p1) = run(302);
    let (t2, h2, p2) = run(302);
    assert_eq!(t1, t2);
    assert_eq!(h1, h2);
    assert_eq!(p1, p2);
    assert_eq!(t1.index(), 20 * AD_PICK_TIMEOUT_TICKS);
}

/// An Ability Draft of four seats that leave every pick to the clock.
fn idle_ability_draft() -> Match {
    let seats = [Team::Radiant, Team::Dire, Team::Radiant, Team::Dire];
    let seats = seats.iter().enumerate().map(|(index, &team)| DraftSeat {
        slot: SlotId::new(index as u8).expect("slot"),
        team,
        bot: true,
        dummy: false,
    });
    let draft = DraftSetup::AbilityDraft(AdTimings::standard(seats.collect()));
    let setup = base_setup(RulePreset::Default, draft);
    Match::new_with(&dotaoss_world::KITS, &setup, &MatchSecrets::from_seed(23)).expect("draft")
}

/// How many heroes and abilities of the pool are taken.
fn drafted(m: &Match) -> usize {
    let Some(DraftPhase::AbilityDraft(draft)) = m.draft_phase() else {
        panic!("the draft is over");
    };
    let heroes = draft
        .pool
        .heroes
        .iter()
        .filter(|hero| hero.taken_by.is_some());
    let abilities = draft
        .pool
        .abilities
        .iter()
        .filter(|slot| slot.taken_by.is_some());
    heroes.count() + abilities.count()
}

#[test]
#[ignore = "pv3 RED: Ability Draft starts its first turn at once"]
fn ability_draft_opens_with_a_minute_to_study_the_pool() {
    let mut m = idle_ability_draft();
    for _ in 0..59 * 30 {
        m.step();
    }
    assert_eq!(drafted(&m), 0);
    // Control: the first turn comes, and its clock picks.
    for _ in 0..10 * 30 {
        m.step();
    }
    assert!(drafted(&m) > 0);
}

#[test]
#[ignore = "pv3 RED: Ability Draft goes from round to round without a break"]
fn ability_draft_breaks_for_five_seconds_between_rounds() {
    let mut m = idle_ability_draft();
    let a_round = (0..120 * 30).find(|_| {
        m.step();
        drafted(&m) == 4
    });
    assert!(a_round.is_some(), "the clock picks for all four seats");
    // The next pick falls due after the break's 5 s and the turn's 7.
    for _ in 0..11 * 30 {
        m.step();
    }
    assert_eq!(drafted(&m), 4);
}

//! Comprehensive Dota 7.42 Ability Draft test suite:
//! 1. Snake-draft state machine, arbitrary pick order, quota & duplicate rejections, timeout auto-pick,
//!    1v1 / 2v2 / 5v5 scaling, and deterministic seed reproducibility.
//! 2. All-28-hero cross-kit torture matrix (all 28 hero bodies x all 112 draftable abilities, Scepter,
//!    Shard, Level 30, active casts, attacks, illusions, Break, BKB, 150 ticks, `Cheat::ResetHero`,
//!    and cloned-world `StateHash` determinism).
//! 3. Dota 7.42 Ability Draft rules verification (talent gold fallback `+250/+500/+750/+1250`,
//!    hero body innates kept at L1 & after `ResetHero`, Scepter/Shard sub-abilities following drafted
//!    parent, `Shadowraze` 3-button link, `Eclipse` without `Lucent Beam`, `Requiem of Souls` without
//!    `Necromastery`, Lotus Orb reflection of cross-hero spells, and illusions inheriting drafted
//!    passives).

use dotaoss_core::{ability_def, map_of};
use dotaoss_proto::{
    AD_DRAFT_ROUNDS, AbilityId, AbilitySlot, Cheat, DraftChoice, DraftedKit, EffectId, HeroId,
    MAX_AD_KIT_ABILITIES, MAX_AD_POOL_ABILITIES, MAX_AD_POOL_HEROES, MapId, Order, OutgoingOrder,
    Pick, SlotId, Target, Team, TickMode, Vec2,
};

use crate::game::tests::support::{HeroTestFixture, order_for, step_ticks};
use crate::game::{
    AbilityDraftConfig, AbilityDraftError, AbilityDraftSession, Command, DelayLine, DraftError,
    DraftKitError, Entity, Level, MatchConfig, MatchConfigError, MatchRng, OrderDelay, World,
    wire_id,
};
use crate::local::LocalMatch;

fn projected_abilities(world: &World, unit: crate::game::Entity) -> Vec<AbilityId> {
    world
        .view_full()
        .units
        .into_iter()
        .find(|view| view.id == wire_id(unit))
        .expect("visible unit")
        .abilities
        .into_iter()
        .map(|ability| ability.id)
        .collect()
}

fn seats_5v5() -> Vec<(SlotId, Team)> {
    (0..10u8)
        .map(|i| {
            (
                SlotId::new(i).expect("slot fits"),
                if i < 5 { Team::Radiant } else { Team::Dire },
            )
        })
        .collect()
}

pub fn ad_match_config(picks: Vec<Pick>, cheats: bool) -> MatchConfig {
    let map = MapId(1);
    MatchConfig {
        match_id: 0xAD742,
        master_key: [0x42; 32],
        stream: 7,
        picks,
        map,
        rules: dotaoss_core::default_rules(map_of(map)),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 30,
        cheats,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        economy_events: Vec::new(),
        catalogue: dotaoss_core::Catalogue::FULL,
        starting_gold_lost: Vec::new(),
    }
}

#[test]
fn snake_draft_5v5_pool_rounds_quotas_and_reproducibility() {
    let seats = seats_5v5();
    let cfg = AbilityDraftConfig::default();

    let mut rng_a = MatchRng::new(&[0x77; 32], 11);
    let mut rng_b = MatchRng::new(&[0x77; 32], 11);
    let mut session_a =
        AbilityDraftSession::new(&mut rng_a, &seats, cfg).expect("valid 5v5 session");
    let mut session_b =
        AbilityDraftSession::new(&mut rng_b, &seats, cfg).expect("valid 5v5 session");

    // 1. 5v5 pool has 12 distinct heroes (10 players + 2 extra) and 48 distinct abilities (36 basics + 12 ults).
    assert_eq!(session_a.pool().heroes.len(), MAX_AD_POOL_HEROES);
    assert_eq!(session_a.pool().abilities.len(), MAX_AD_POOL_ABILITIES);
    assert_eq!(session_a.snapshot(), session_b.snapshot());

    let basics_count = session_a
        .pool()
        .abilities
        .iter()
        .filter(|a| !a.is_ultimate)
        .count();
    let ults_count = session_a
        .pool()
        .abilities
        .iter()
        .filter(|a| a.is_ultimate)
        .count();
    assert_eq!(basics_count, 36);
    assert_eq!(ults_count, 12);

    // 2. Verify 5 rounds (50 turns) with snake reversal on odd rounds.
    assert_eq!(session_a.total_turns(), 50);
    // Base order alternates Radiant and Dire: R0(0), D0(5), R1(1), D1(6), R2(2), D2(7), R3(3), D3(8), R4(4), D4(9)
    let expected_base = [
        SlotId::of::<0>(),
        SlotId::of::<5>(),
        SlotId::of::<1>(),
        SlotId::of::<6>(),
        SlotId::of::<2>(),
        SlotId::of::<7>(),
        SlotId::of::<3>(),
        SlotId::of::<8>(),
        SlotId::of::<4>(),
        SlotId::of::<9>(),
    ];
    for round in 0..usize::from(AD_DRAFT_ROUNDS) {
        for step in 0..10 {
            let turn = round * 10 + step;
            let expected = if round % 2 == 0 {
                expected_base[step]
            } else {
                expected_base[9 - step]
            };
            assert_eq!(
                session_a.slot_for_turn(turn),
                Some(expected),
                "snake order mismatch at round {round} step {step}"
            );
        }
    }

    // Also verify radiant_first = false starts with Dire (SlotId::of::<5>(), SlotId::of::<0>(), ...).
    let mut rng_dire = MatchRng::new(&[0x77; 32], 11);
    let session_dire = AbilityDraftSession::new(
        &mut rng_dire,
        &seats,
        AbilityDraftConfig {
            radiant_first: false,
            ..cfg
        },
    )
    .expect("dire-first session");
    assert_eq!(session_dire.slot_for_turn(0), Some(SlotId::of::<5>()));
    assert_eq!(session_dire.slot_for_turn(1), Some(SlotId::of::<0>()));
    assert_eq!(session_dire.slot_for_turn(10), Some(SlotId::of::<4>()));
    assert_eq!(session_dire.slot_for_turn(19), Some(SlotId::of::<5>()));

    // 3. Arbitrary pick order: Turn 0 (SlotId::of::<0>()) picks an ULTIMATE ability first,
    //    Turn 1 (SlotId::of::<5>()) picks a HERO body first, Turn 2 (SlotId::of::<1>()) picks a BASIC ability first.
    let first_ult = session_a
        .pool()
        .abilities
        .iter()
        .find(|a| a.is_ultimate)
        .unwrap()
        .ability;
    let first_hero = session_a.pool().heroes[0].hero;
    let first_basic = session_a
        .pool()
        .abilities
        .iter()
        .find(|a| !a.is_ultimate)
        .unwrap()
        .ability;

    // Out-of-turn rejection
    assert_eq!(
        session_a.submit_pick(SlotId::of::<5>(), DraftChoice::Hero(first_hero)),
        Err(DraftError::OutOfTurn {
            expected: SlotId::of::<0>(),
            got: SlotId::of::<5>()
        })
    );
    // Unknown seat rejection
    assert_eq!(SlotId::new(99), None);
    assert_eq!(
        session_a.submit_pick(SlotId::UNOWNED, DraftChoice::Hero(first_hero)),
        Err(DraftError::UnknownSeat {
            slot: SlotId::UNOWNED
        })
    );

    // Turn 0: SlotId::of::<0>() drafts an ultimate in Round 1!
    let ev0 = session_a
        .submit_pick(SlotId::of::<0>(), DraftChoice::Ability(first_ult))
        .expect("slot 0 ult pick in round 1");
    assert_eq!(ev0.slot, SlotId::of::<0>());
    assert_eq!(ev0.round, 0);
    assert_eq!(ev0.turn, 0);
    assert!(!ev0.auto_picked);
    let _ = session_b
        .submit_pick(SlotId::of::<0>(), DraftChoice::Ability(first_ult))
        .unwrap();

    // Turn 1: SlotId::of::<5>() tries to take the same ultimate -> AbilityAlreadyTaken!
    assert_eq!(
        session_a.submit_pick(SlotId::of::<5>(), DraftChoice::Ability(first_ult)),
        Err(DraftError::AbilityAlreadyTaken {
            ability: first_ult,
            by: SlotId::of::<0>(),
        })
    );
    // Turn 1: SlotId::of::<5>() drafts a hero body!
    session_a
        .submit_pick(SlotId::of::<5>(), DraftChoice::Hero(first_hero))
        .expect("slot 5 hero pick");
    session_b
        .submit_pick(SlotId::of::<5>(), DraftChoice::Hero(first_hero))
        .unwrap();

    // Turn 2: SlotId::of::<1>() tries to take the same hero -> HeroAlreadyTaken!
    assert_eq!(
        session_a.submit_pick(SlotId::of::<1>(), DraftChoice::Hero(first_hero)),
        Err(DraftError::HeroAlreadyTaken {
            hero: first_hero,
            by: SlotId::of::<5>(),
        })
    );
    // Turn 2: SlotId::of::<1>() drafts a basic ability!
    session_a
        .submit_pick(SlotId::of::<1>(), DraftChoice::Ability(first_basic))
        .expect("slot 1 basic pick");
    session_b
        .submit_pick(SlotId::of::<1>(), DraftChoice::Ability(first_basic))
        .unwrap();

    // Premature finish() before all 50 turns complete is rejected.
    assert_eq!(
        session_a.finish(),
        Err(DraftError::DraftIncomplete {
            completed_turns: 3,
            total_turns: 50,
        })
    );

    // 4. Turn timeout via `tick()` auto-picks deterministically on turn 3.
    let timeout = cfg.pick_timeout_ticks;
    for _ in 0..(timeout - 1) {
        assert_eq!(session_a.tick(&mut rng_a), None);
        assert_eq!(session_b.tick(&mut rng_b), None);
    }
    let auto_a = session_a
        .tick(&mut rng_a)
        .expect("timeout tick must auto-pick");
    let auto_b = session_b
        .tick(&mut rng_b)
        .expect("timeout tick must auto-pick");
    assert!(auto_a.auto_picked);
    assert_eq!(auto_a, auto_b);

    // 5. Auto-complete the remaining 46 turns and verify both sessions produce identical Picks & DraftedKits.
    let rest_a = session_a.auto_complete(&mut rng_a);
    let rest_b = session_b.auto_complete(&mut rng_b);
    assert_eq!(rest_a.len(), 46);
    assert_eq!(rest_a, rest_b);
    assert!(session_a.is_complete());
    assert_eq!(
        session_a.submit_pick(SlotId::of::<0>(), DraftChoice::Hero(first_hero)),
        Err(DraftError::DraftComplete)
    );

    let (picks_a, kits_a) = session_a.finish().expect("finish completed draft");
    let (picks_b, kits_b) = session_b.finish().expect("finish completed draft");
    assert_eq!(picks_a, picks_b);
    assert_eq!(kits_a, kits_b);
    assert_eq!(picks_a.len(), 10);
    assert_eq!(kits_a.len(), 10);

    // Every seat has 1 unique hero, 3 basics + 1 ultimate (4 abilities), and no ability is shared across seats.
    let mut all_taken_heroes = Vec::new();
    let mut all_taken_abilities = Vec::new();
    for (pick, kit) in picks_a.iter().zip(&kits_a) {
        assert_eq!(pick.slot, kit.slot);
        assert!(!all_taken_heroes.contains(&pick.hero));
        all_taken_heroes.push(pick.hero);
        assert_eq!(kit.abilities.len(), 4);
        for (idx, &ab) in kit.abilities.iter().enumerate() {
            assert!(!all_taken_abilities.contains(&ab));
            all_taken_abilities.push(ab);
            let def = ability_def(ab).expect("drafted ability def");
            if idx < 3 {
                assert!(!def.ultimate, "slot 0..3 must be basic ability");
            } else {
                assert!(def.ultimate, "slot 3 must be ultimate ability");
            }
        }
    }
}

#[test]
fn snake_draft_quota_enforcement_and_1v1_2v2_scaling() {
    // 1v1 session (2 seats -> 4 heroes, 16 abilities, 10 turns).
    let seats_1v1 = vec![
        (SlotId::of::<0>(), Team::Radiant),
        (SlotId::of::<1>(), Team::Dire),
    ];
    let mut rng = MatchRng::new(&[0x11; 32], 3);
    let mut s1 = AbilityDraftSession::new(
        &mut rng,
        &seats_1v1,
        AbilityDraftConfig {
            seat_count: 2,
            radiant_first: true,
            pick_timeout_ticks: 30,
            extra_heroes: 2,
        },
    )
    .expect("1v1 session");
    assert_eq!(s1.pool().heroes.len(), 4);
    assert_eq!(s1.pool().abilities.len(), 16);
    assert_eq!(s1.total_turns(), 10);

    let h0 = s1.pool().heroes[0].hero;
    let h1 = s1.pool().heroes[1].hero;
    let h2 = s1.pool().heroes[2].hero;
    let ults: Vec<AbilityId> = s1
        .pool()
        .abilities
        .iter()
        .filter(|a| a.is_ultimate)
        .map(|a| a.ability)
        .collect();
    let basics: Vec<AbilityId> = s1
        .pool()
        .abilities
        .iter()
        .filter(|a| !a.is_ultimate)
        .map(|a| a.ability)
        .collect();

    // Round 0: Turn 0 (Slot 0) picks h0; Turn 1 (Slot 1) picks ults[0]
    s1.submit_pick(SlotId::of::<0>(), DraftChoice::Hero(h0))
        .unwrap();
    s1.submit_pick(SlotId::of::<1>(), DraftChoice::Ability(ults[0]))
        .unwrap();

    // Round 1 (snake reversed): Turn 2 is Slot 1! Slot 1 tries to pick a second ultimate -> UltimateQuotaFull!
    assert_eq!(
        s1.submit_pick(SlotId::of::<1>(), DraftChoice::Ability(ults[1])),
        Err(DraftError::UltimateQuotaFull {
            slot: SlotId::of::<1>()
        })
    );
    // Slot 1 picks basics[0] instead.
    s1.submit_pick(SlotId::of::<1>(), DraftChoice::Ability(basics[0]))
        .unwrap();

    // Turn 3 is Slot 0! Slot 0 tries to pick a second hero -> HeroQuotaFull!
    assert_eq!(
        s1.submit_pick(SlotId::of::<0>(), DraftChoice::Hero(h2)),
        Err(DraftError::HeroQuotaFull {
            slot: SlotId::of::<0>()
        })
    );
    // Slot 0 picks basics[1].
    s1.submit_pick(SlotId::of::<0>(), DraftChoice::Ability(basics[1]))
        .unwrap();

    // Round 2: Turn 4 is Slot 0 (picks basics[2]), Turn 5 is Slot 1 (picks basics[3])
    s1.submit_pick(SlotId::of::<0>(), DraftChoice::Ability(basics[2]))
        .unwrap();
    s1.submit_pick(SlotId::of::<1>(), DraftChoice::Ability(basics[3]))
        .unwrap();

    // Round 3 (snake reversed): Turn 6 is Slot 1 (picks basics[4]), Turn 7 is Slot 0 (picks basics[5])
    s1.submit_pick(SlotId::of::<1>(), DraftChoice::Ability(basics[4]))
        .unwrap();
    s1.submit_pick(SlotId::of::<0>(), DraftChoice::Ability(basics[5]))
        .unwrap();

    // Round 4: Turn 8 is Slot 0 (already has 3 basics! Tries to pick basics[6] -> BasicQuotaFull!)
    assert_eq!(
        s1.submit_pick(SlotId::of::<0>(), DraftChoice::Ability(basics[6])),
        Err(DraftError::BasicQuotaFull {
            slot: SlotId::of::<0>()
        })
    );
    // Slot 0 picks ults[1], Turn 9 is Slot 1 (already has 1 ult + 3 basics, tries basic -> BasicQuotaFull, then picks h1).
    s1.submit_pick(SlotId::of::<0>(), DraftChoice::Ability(ults[1]))
        .unwrap();
    assert_eq!(
        s1.submit_pick(SlotId::of::<1>(), DraftChoice::Ability(basics[6])),
        Err(DraftError::BasicQuotaFull {
            slot: SlotId::of::<1>()
        })
    );
    s1.submit_pick(SlotId::of::<1>(), DraftChoice::Hero(h1))
        .unwrap();
    assert!(s1.is_complete());
    let (picks_1v1, kits_1v1) = s1.finish().expect("1v1 finish");
    assert_eq!(picks_1v1.len(), 2);
    assert_eq!(kits_1v1.len(), 2);

    // 2v2 session (4 seats -> 6 heroes, 24 abilities, 20 turns).
    let seats_2v2 = vec![
        (SlotId::of::<0>(), Team::Radiant),
        (SlotId::of::<1>(), Team::Radiant),
        (SlotId::of::<2>(), Team::Dire),
        (SlotId::of::<3>(), Team::Dire),
    ];
    let mut s2 = AbilityDraftSession::new(
        &mut rng,
        &seats_2v2,
        AbilityDraftConfig {
            seat_count: 4,
            ..AbilityDraftConfig::default()
        },
    )
    .expect("2v2 session");
    assert_eq!(s2.pool().heroes.len(), 6);
    assert_eq!(s2.pool().abilities.len(), 24);
    assert_eq!(s2.total_turns(), 20);
    s2.auto_complete(&mut rng);
    let (picks_2v2, kits_2v2) = s2.finish().expect("2v2 finish");
    assert_eq!(picks_2v2.len(), 4);
    assert_eq!(kits_2v2.len(), 4);

    // Session config error checks
    assert_eq!(
        AbilityDraftSession::new(&mut rng, &[], AbilityDraftConfig::default()),
        Err(AbilityDraftError::EmptySeats)
    );
    assert_eq!(
        AbilityDraftSession::new(
            &mut rng,
            &[
                (SlotId::of::<0>(), Team::Radiant),
                (SlotId::of::<0>(), Team::Dire)
            ],
            AbilityDraftConfig {
                seat_count: 2,
                ..AbilityDraftConfig::default()
            }
        ),
        Err(AbilityDraftError::DuplicateSeat {
            slot: SlotId::of::<0>()
        })
    );
    assert_eq!(
        AbilityDraftSession::new(
            &mut rng,
            &[(SlotId::of::<0>(), Team::Radiant)],
            AbilityDraftConfig {
                seat_count: 1,
                pick_timeout_ticks: 0,
                ..AbilityDraftConfig::default()
            }
        ),
        Err(AbilityDraftError::ZeroTimeout)
    );
}

#[test]
fn world_and_local_match_reject_invalid_drafted_kits() {
    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::AXE,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            hero: HeroId::LION,
        },
    ];
    let cfg = ad_match_config(picks, true);

    // 1. Wrong kit count
    assert_eq!(
        World::new_ability_draft(&crate::KITS, &cfg, &[]).err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::KitCountMismatch {
                expected: 2,
                got: 0
            }
        })
    );

    // 2. Unknown seat
    assert_eq!(
        World::new_ability_draft(
            &crate::KITS,
            &cfg,
            &[
                DraftedKit::new(SlotId::of::<0>(), vec![AbilityId::EARTH_SPIKE]),
                DraftedKit::new(SlotId::of::<9>(), vec![AbilityId::HEX]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::UnknownSeat {
                slot: SlotId::of::<9>()
            }
        })
    );

    // 3. Duplicate seat
    assert_eq!(
        World::new_ability_draft(
            &crate::KITS,
            &cfg,
            &[
                DraftedKit::new(SlotId::of::<0>(), vec![AbilityId::EARTH_SPIKE]),
                DraftedKit::new(SlotId::of::<0>(), vec![AbilityId::HEX]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::DuplicateSeat {
                slot: SlotId::of::<0>()
            }
        })
    );

    // 4. Empty kit
    assert_eq!(
        World::new_ability_draft(
            &crate::KITS,
            &cfg,
            &[
                DraftedKit::new(SlotId::of::<0>(), vec![]),
                DraftedKit::new(SlotId::of::<1>(), vec![AbilityId::HEX]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::EmptyKit {
                slot: SlotId::of::<0>()
            }
        })
    );

    // 5. Too many abilities (> 12)
    let too_many: Vec<AbilityId> = (0..(MAX_AD_KIT_ABILITIES + 1))
        .map(|i| AbilityId(i as u16))
        .collect();
    assert_eq!(
        World::new_ability_draft(
            &crate::KITS,
            &cfg,
            &[
                DraftedKit::new(SlotId::of::<0>(), too_many),
                DraftedKit::new(SlotId::of::<1>(), vec![AbilityId::HEX]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::TooManyAbilities {
                slot: SlotId::of::<0>(),
                count: MAX_AD_KIT_ABILITIES + 1
            }
        })
    );

    // 6. Duplicate ability in kit
    assert_eq!(
        World::new_ability_draft(
            &crate::KITS,
            &cfg,
            &[
                DraftedKit::new(SlotId::of::<0>(), vec![AbilityId::HEX, AbilityId::HEX]),
                DraftedKit::new(SlotId::of::<1>(), vec![AbilityId::EARTH_SPIKE]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::DuplicateAbility {
                slot: SlotId::of::<0>(),
                ability: AbilityId::HEX
            }
        })
    );

    // 7. Invalid ability id (out-of-range or standalone linked sub-ability)
    assert_eq!(
        World::new_ability_draft(
            &crate::KITS,
            &cfg,
            &[
                DraftedKit::new(SlotId::of::<0>(), vec![AbilityId(9999)]),
                DraftedKit::new(SlotId::of::<1>(), vec![AbilityId::EARTH_SPIKE]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::InvalidAbility {
                slot: SlotId::of::<0>(),
                ability: AbilityId(9999)
            }
        })
    );
    for sub in [
        AbilityId::RAZE_MID,
        AbilityId::RAZE_FAR,
        AbilityId::FREEZING_FIELD_STOP,
    ] {
        assert_eq!(
            World::new_ability_draft(
                &crate::KITS,
                &cfg,
                &[
                    DraftedKit::new(SlotId::of::<0>(), vec![sub]),
                    DraftedKit::new(SlotId::of::<1>(), vec![AbilityId::EARTH_SPIKE]),
                ]
            )
            .err(),
            Some(MatchConfigError::DraftedKit {
                error: DraftKitError::InvalidAbility {
                    slot: SlotId::of::<0>(),
                    ability: sub
                }
            })
        );
    }

    // 8. Valid LocalMatch::new_ability_draft creation and stepping
    let valid_kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::BLADE_FURY,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [
                AbilityId::BERSERKERS_CALL,
                AbilityId::BATTLE_HUNGER,
                AbilityId::COUNTER_HELIX,
            ],
            AbilityId::CULLING_BLADE,
        ),
    ];
    let (mut local, streams) =
        LocalMatch::new_ability_draft_with(&crate::KITS, &cfg, &valid_kits, &[OrderDelay::NONE; 2])
            .expect("valid LocalMatch::new_ability_draft");
    assert_eq!(streams.len(), 2);
    let empty: [&[OutgoingOrder]; 2] = [&[], &[]];
    local.step(&empty).expect("step AD local match");
}

#[test]
fn auto_ability_draft_replaces_cfg_picks_with_drafted_hero_bodies() {
    let initial_picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let mut cfg = ad_match_config(initial_picks, true);

    // Run independent session with the isolated draft RNG stream to know the expected drafted hero bodies.
    let mut expected_rng = cfg.draft_rng();
    let seats = vec![
        (SlotId::of::<0>(), Team::Radiant),
        (SlotId::of::<1>(), Team::Dire),
    ];
    let mut session = AbilityDraftSession::new(
        &mut expected_rng,
        &seats,
        AbilityDraftConfig {
            seat_count: 2,
            ..AbilityDraftConfig::default()
        },
    )
    .unwrap();
    session.auto_complete(&mut expected_rng);
    let (expected_picks, expected_kits) = session.finish().unwrap();

    let kits = crate::game::apply_auto_ability_draft(&mut cfg).expect("apply auto ability draft");
    assert_eq!(cfg.picks, expected_picks);
    assert_eq!(kits, expected_kits);
    assert_ne!(
        cfg.picks[0].hero, cfg.picks[1].hero,
        "drafted hero bodies from pool must be distinct"
    );

    let world =
        World::new_ability_draft(&crate::KITS, &cfg, &kits).expect("AD world from auto draft");
    assert_eq!(world.seats[0].hero, expected_picks[0].hero);
    assert_eq!(world.seats[1].hero, expected_picks[1].hero);
    assert_eq!(cfg.info().picks, expected_picks);
}

fn projected_address(world: &World, hero: crate::game::Entity, id: AbilityId) -> AbilitySlot {
    let view = world.view_full();
    let position = view
        .unit(wire_id(hero))
        .unwrap()
        .abilities
        .iter()
        .position(|ability| ability.id == id)
        .expect("projected ability");
    AbilitySlot::new(position as u8).expect("slot fits")
}

fn spectre_bane_draft(basics: [AbilityId; 3], ultimate: AbilityId) -> (World, MatchConfig) {
    let cfg = ad_match_config(
        vec![
            Pick {
                slot: SlotId::of::<0>(),
                hero: HeroId::PHANTOM_ASSASSIN,
                team: Team::Radiant,
            },
            Pick {
                slot: SlotId::of::<1>(),
                hero: HeroId::AXE,
                team: Team::Dire,
            },
        ],
        true,
    );
    let kits = [
        DraftedKit::from_picks(SlotId::of::<0>(), basics, ultimate),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::MANA_DRAIN,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
    ];
    let mut world = World::new_ability_draft(&crate::KITS, &cfg, &kits).expect("draft world");
    world.all_vision = true;
    let hero = world.seats[0].unit.unwrap();
    world.level.insert(hero, Level(30));
    super::support::cheat_for(&mut world, 0, Cheat::MaxAbilities);
    for slot in 0..=1_u8 {
        super::support::cheat_for(
            &mut world,
            slot,
            Cheat::Teleport {
                at: Vec2::from_ints(9000 + 300 * i32::from(slot), 9000),
            },
        );
    }
    super::support::cheat_for(
        &mut world,
        0,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    );
    (world, cfg)
}

fn rng_drawing_heroes(seed: &[u8; 32], count: usize, required: &[HeroId]) -> MatchRng {
    let base: Vec<HeroId> = dotaoss_core::HEROES.iter().map(|h| h.id).collect();
    let mut deck = base.clone();
    for nonce in 0.. {
        let rng = MatchRng::new(seed, nonce);
        deck.copy_from_slice(&base);
        let mut stream = rng.for_ability_draft(0);
        for i in (1..deck.len()).rev() {
            let j = stream.below((i + 1) as u32) as usize;
            deck.swap(i, j);
        }
        if required.iter().all(|h| deck[..count].contains(h)) {
            return rng;
        }
    }
    unreachable!()
}

#[test]
fn snake_draft_rejects_a_pick_that_would_require_nine_slots() {
    let seat = SlotId::of::<0>();
    let config = AbilityDraftConfig {
        seat_count: 1,
        extra_heroes: 11,
        ..AbilityDraftConfig::default()
    };
    let required = [
        AbilityId::RAZE_NEAR,
        AbilityId::ILLUSORY_ORB,
        AbilityId::PSIONIC_TRAP,
    ];
    let heroes = [HeroId::SHADOW_FIEND, HeroId::PUCK, HeroId::TEMPLAR_ASSASSIN];
    let mut rng = rng_drawing_heroes(&[0x85; 32], 12, &heroes);
    let mut session = AbilityDraftSession::new(&mut rng, &[(seat, Team::Radiant)], config).unwrap();
    assert!(required.iter().all(|&id| {
        session
            .pool()
            .abilities
            .iter()
            .any(|slot| slot.ability == id)
    }));
    session
        .submit_pick(seat, DraftChoice::Ability(AbilityId::RAZE_NEAR))
        .unwrap();
    session
        .submit_pick(seat, DraftChoice::Ability(AbilityId::ILLUSORY_ORB))
        .unwrap();
    let before = session.snapshot();
    assert_eq!(
        session.submit_pick(seat, DraftChoice::Ability(AbilityId::PSIONIC_TRAP)),
        Err(DraftError::AbilitySlotBudget { slot: seat }),
    );
    assert_eq!(session.snapshot(), before);
    session.auto_complete(&mut rng);
    let (picks, kits) = session.finish().unwrap();
    assert!(crate::game::validate_drafted_kits(&picks, &kits).is_ok());
}

#[test]
fn snake_draft_reserves_a_legal_ultimate_for_the_other_seats() {
    let seats = [
        (SlotId::of::<0>(), Team::Radiant),
        (SlotId::of::<1>(), Team::Dire),
        (SlotId::of::<2>(), Team::Radiant),
    ];
    let config = AbilityDraftConfig {
        seat_count: 3,
        extra_heroes: 0,
        ..AbilityDraftConfig::default()
    };
    let required = [HeroId::SHADOW_FIEND, HeroId::PUCK, HeroId::TEMPLAR_ASSASSIN];
    let mut rng = rng_drawing_heroes(&[0xb1; 32], 3, &required);
    let mut session = AbilityDraftSession::new(&mut rng, &seats, config).unwrap();
    assert!(
        required
            .iter()
            .all(|&hero| { session.pool().heroes.iter().any(|slot| slot.hero == hero) })
    );
    for (seat, choice) in [
        (0, DraftChoice::Ability(AbilityId::RAZE_NEAR)),
        (1, DraftChoice::Hero(HeroId::PUCK)),
        (2, DraftChoice::Hero(HeroId::SHADOW_FIEND)),
        (2, DraftChoice::Ability(AbilityId::REQUIEM)),
        (1, DraftChoice::Ability(AbilityId::MELD)),
        (0, DraftChoice::Ability(AbilityId::ILLUSORY_ORB)),
        (0, DraftChoice::Hero(HeroId::TEMPLAR_ASSASSIN)),
    ] {
        session
            .submit_pick(SlotId::new(seat).expect("slot fits"), choice)
            .expect("legal setup pick");
    }
    let seat = SlotId::of::<1>();
    assert_eq!(
        session.submit_pick(seat, DraftChoice::Ability(AbilityId::DREAM_COIL)),
        Err(DraftError::AbilitySlotBudget { slot: seat }),
        "the remaining Psionic Trap would overflow seat zero's bar",
    );
    session
        .submit_pick(seat, DraftChoice::Ability(AbilityId::PSIONIC_TRAP))
        .unwrap();
    session.auto_complete(&mut rng);
    let (picks, kits) = session.finish().unwrap();
    assert!(crate::game::validate_drafted_kits(&picks, &kits).is_ok());
}

#[test]
fn a_draft_kit_cannot_overbook_simultaneous_buttons() {
    use AbilityId as Ab;
    let pick = Pick {
        slot: SlotId::of::<0>(),
        team: Team::Radiant,
        hero: HeroId::AXE,
    };
    let kit = DraftedKit::from_picks(
        pick.slot,
        [Ab::RAZE_NEAR, Ab::METAMORPHOSIS, Ab::FROSTBITE],
        Ab::NOTHL_PROJECTION,
    );
    assert_eq!(
        crate::game::validate_drafted_kits(&[pick], &[kit]),
        Err(DraftKitError::AbilitySlotBudget {
            slot: pick.slot,
            count: 9
        }),
    );
}

#[test]
pub fn lina_ticks_drafted_battle_hunger_and_procs_counter_helix() {
    use crate::game::carriers::Carrier;
    use AbilityId as Ab;
    use dotaoss_core::ModifierKind;

    let mut fixture = HeroTestFixture::draft(
        HeroId::LINA,
        [Ab::BATTLE_HUNGER, Ab::COUNTER_HELIX, Ab::BERSERKERS_CALL],
        Ab::CULLING_BLADE,
    );
    let (lina, foe) = (fixture.hero, fixture.foe);
    let hunger = usize::from(fixture.draft_slot(Ab::BATTLE_HUNGER));
    let helix = usize::from(fixture.draft_slot(Ab::COUNTER_HELIX));
    let mut levels = vec![0; hunger.max(helix) + 1];
    levels[hunger] = 1;
    levels[helix] = 4;
    fixture.set_level_and_skills(lina, 10, levels);
    fixture.world.transform.get_mut(foe).unwrap().pos = fixture.mid + Vec2::from_ints(150, 0);
    let facing = dotaoss_core::facing_towards(fixture.pos(foe), fixture.pos(lina));
    fixture.world.transform.get_mut(foe).unwrap().facing = facing;
    fixture.world.refresh_sight();
    fixture.cast_hero_projected(Ab::BATTLE_HUNGER, Target::Unit(wire_id(foe)));
    fixture.step(10);

    assert!(fixture.has_modifier(foe, |held| matches!(
        held.kind,
        ModifierKind::BattleHunger {
            facing_away: false,
            ..
        }
    )));
    fixture.world.transform.get_mut(foe).unwrap().facing.brads = facing.brads.wrapping_add(32768);
    fixture.step(1);
    assert!(fixture.has_modifier(foe, |held| matches!(
        held.kind,
        ModifierKind::BattleHunger {
            facing_away: true,
            ..
        }
    )));

    let before = fixture.hp(foe);
    // axe_counter_helix `trigger_attacks` 4 at the fourth rank: one helix of `damage` 160 (pure).
    for _ in 0..4 {
        super::support::push_attack_hit(&mut fixture.world, foe, lina, 1);
    }
    fixture.step(1);
    // At least the helix less what the foe regenerates over the five ticks, one for each attack and
    // the last; a Battle Hunger tick may land on top, which is why this is a floor.
    let regen = fixture.world.stats.get(foe).unwrap().hp_regen * dotaoss_proto::Fixed::from_int(5);
    assert!(
        before - fixture.hp(foe) >= dotaoss_proto::Fixed::from_int(160) - regen,
        "the helix takes 160: {:?}",
        before - fixture.hp(foe)
    );
    assert!(
        fixture
            .world
            .has_carriers(&[Carrier::Ability(Ab::COUNTER_HELIX)])
    );
    fixture.world.assert_carrier_index();
}

#[test]
fn carrier_index_follows_book_replacement_expiry_and_slot_reuse() {
    use crate::game::carriers::Carrier;
    use crate::game::{AbilityBook, AbilityState, Modifier, Modifiers};
    use dotaoss_core::ModifierKind;

    let mut world = World::new(&crate::KITS);
    let first = world.spawn();
    let second = world.spawn();
    let id = AbilityId::COUNTER_HELIX;
    let book = AbilityBook {
        slots: vec![AbilityState {
            id,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        }],
        ..AbilityBook::default()
    };
    world.abilities.insert(first, book.clone());
    world.abilities.insert(second, book);
    world.modifiers.insert(second, Modifiers::default());
    world.put_modifier(
        second,
        Modifier::new(ModifierKind::Stunned, None, None, Some(1)),
    );

    let hash = world.hash();
    world.assert_carrier_index();
    assert_eq!(world.hash(), hash);
    let reverse = world.snapshot_carrier(Carrier::Ability(id), true);
    assert_eq!(reverse, [second, first]);
    world.recycle_entity_snapshot(reverse);

    let mut cloned = world.clone();
    cloned.abilities.get_mut(first).unwrap().slots[0].id = AbilityId::BATTLE_HUNGER;
    cloned.modifiers.get_mut(second).unwrap()[0].ticks_left = crate::game::OptTicks::some(0);
    cloned.assert_carrier_index();
    assert!(!cloned.has_carriers(&[Carrier::Effect(EffectId::STUNNED)]));

    assert!(cloned.despawn(second));
    let replacement = cloned.spawn();
    assert_eq!(replacement.index(), second.index());
    assert_ne!(replacement, second);
    cloned.assert_carrier_index();
    assert!(!cloned.has_carriers(&[Carrier::Ability(id)]));
    assert!(world.has_carriers(&[Carrier::Effect(EffectId::STUNNED)]));
}

/// A drafted bar with X Marks the Spot and Ice Blast, the tick Return came
/// onto it as the mark was put down on the foe while the Ice Blast flies (its
/// Release on the bar too): the world, its configuration, the hero, and the
/// tick and the bar of the last view before.
fn x_marks_put_down_while_ice_blast_flies() -> (World, MatchConfig, Entity, u32, Vec<AbilityId>) {
    let (mut world, cfg) = spectre_bane_draft(
        [
            AbilityId::X_MARKS_THE_SPOT,
            AbilityId::TORRENT,
            AbilityId::TIDEBRINGER,
        ],
        AbilityId::ICE_BLAST,
    );
    let hero = world.seats[0].unit.unwrap();
    let foe = world.seats[1].unit.unwrap();
    let ice = projected_address(&world, hero, AbilityId::ICE_BLAST);
    let far = world.pos(foe).unwrap() + Vec2::from_ints(1500, 0);
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: ice,
            target: Target::Pos(far),
        },
    );
    for _ in 0..60 {
        if world.has_ice_blast_tracer(hero) {
            break;
        }
        step_ticks(&mut world, 1);
    }
    assert!(projected_abilities(&world, hero).contains(&AbilityId::ICE_BLAST_RELEASE));
    let marks = projected_address(&world, hero, AbilityId::X_MARKS_THE_SPOT);
    let at_foe = Target::Unit(wire_id(foe));
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: marks,
            target: at_foe,
        },
    );
    let (mut seen, mut before) = (world.tick, projected_abilities(&world, hero));
    for _ in 0..60 {
        if projected_abilities(&world, hero).contains(&AbilityId::KUNKKA_RETURN) {
            break;
        }
        (seen, before) = (world.tick, projected_abilities(&world, hero));
        step_ticks(&mut world, 1);
    }
    (world, cfg, hero, seen, before)
}

/// A drafted bar numbers its buttons as they stand, and Return comes onto it
/// beside X Marks the Spot as the mark is put down, pushing the buttons after
/// it along: a press given on a view from before is refused, never cast as
/// whatever stands on that button now.
#[test]
fn a_press_from_before_x_marks_return_appeared_is_refused_and_never_returns() {
    let (mut world, cfg, hero, seen, before) = x_marks_put_down_while_ice_blast_flies();
    let after = projected_abilities(&world, hero);
    assert_eq!(
        world.tick,
        seen + 1,
        "Return came onto the bar a tick after the view"
    );
    assert!(world.has_active_x_mark(hero) && world.has_ice_blast_tracer(hero));
    let button = after
        .iter()
        .position(|&id| id == AbilityId::KUNKKA_RETURN)
        .expect("Return on the bar");
    assert!(
        before
            .get(button)
            .is_some_and(|&id| id != AbilityId::KUNKKA_RETURN),
        "the button held another spell in the view the press was given on: {before:?} then {after:?}"
    );
    let press = Command::unit(
        SlotId::of::<0>(),
        None,
        Order::Cast {
            slot: AbilitySlot::new(button as u8).expect("HUD button fits"),
            target: Target::None,
        },
        dotaoss_proto::QueueMode::Now,
        7,
    );
    let mut line = DelayLine::new(&cfg, &[]).unwrap();
    assert_eq!(
        line.give(&world, press.clone(), Some(seen)),
        Err(dotaoss_proto::RejectReason::EmptySlot)
    );
    let mut refused = Vec::new();
    let (applied, _) = line.advance(&mut world, &mut refused);
    assert!(applied.is_empty() && refused.is_empty());
    step_ticks(&mut world, 5);
    assert!(
        world.has_active_x_mark(hero),
        "the stale press did not return"
    );
    // A press given on a view that shows Return is Return's.
    line.give(&world, press, Some(world.tick)).unwrap();
    let (applied, _) = line.advance(&mut world, &mut refused);
    assert_eq!(applied.len(), 1, "{refused:?}");
    step_ticks(&mut world, 5);
    assert!(!world.has_active_x_mark(hero), "a fresh press returns");
}

#[test]
fn draft_pool_offers_only_waveform_and_adaptive_strike_for_morphling() {
    let cfg = AbilityDraftConfig {
        seat_count: 1,
        extra_heroes: 0,
        ..AbilityDraftConfig::default()
    };
    let (mut session, mut rng) = (0..1024)
        .find_map(|seed| {
            let mut rng = MatchRng::new(&[0x77; 32], seed);
            let session =
                AbilityDraftSession::new(&mut rng, &[(SlotId::of::<0>(), Team::Radiant)], cfg)
                    .unwrap();
            (session.pool().heroes[0].hero == HeroId::MORPHLING).then_some((session, rng))
        })
        .expect("a deterministic Morphling draw");
    let morphling: Vec<_> = session
        .pool()
        .abilities
        .iter()
        .filter(|entry| entry.source_hero == HeroId::MORPHLING)
        .map(|entry| (entry.ability, entry.is_ultimate))
        .collect();
    assert_eq!(
        morphling,
        [
            (AbilityId::WAVEFORM, false),
            (AbilityId::ADAPTIVE_STRIKE, false)
        ]
    );
    session.auto_complete(&mut rng);
    assert!(session.finish().is_ok());
}

#[test]
fn reduced_pool_completion_handles_multiple_reduced_seats_without_duplicates() {
    // Regression test for P0-1: if two heroes in the same draft have 2-entry reduced pools
    // (e.g. Morphling + a hypothetical future 2-entry hero), each gets its OWN reduced abilities
    // (never duplicated Morphling abilities) and every seat completes with 3 distinct basics +
    // 1 distinct ultimate, even with extra_heroes == 0 or extra_heroes == 1.
    const SECOND_REDUCED: &[AbilityId] = &[AbilityId::STORM_BOLT, AbilityId::GREAT_CLEAVE];
    let reduced_of = |hero: HeroId| -> Option<&'static [AbilityId]> {
        if hero == HeroId::SVEN {
            Some(SECOND_REDUCED)
        } else {
            dotaoss_core::reduced_draft_pool(hero)
        }
    };
    let deck = [
        HeroId::MORPHLING,
        HeroId::SVEN,
        HeroId::LION,
        HeroId::AXE,
        HeroId::PUDGE,
    ];
    for extra in [0u8, 1u8] {
        let (heroes, abilities) =
            super::super::ability_draft::test_draft_pool_with_reduced(&deck, 2, extra, reduced_of);
        let seats = [
            super::super::ability_draft::test_empty_seat(SlotId::of::<0>(), Team::Radiant),
            super::super::ability_draft::test_empty_seat(SlotId::of::<1>(), Team::Dire),
        ];
        let completed = super::super::ability_draft::test_initial_completion_with_reduced(
            &seats, &heroes, &abilities, reduced_of,
        );
        assert_eq!(completed.len(), 2);
        let mut seen = std::collections::BTreeSet::new();
        for seat in &completed {
            assert_eq!(seat.basics.len(), 3, "extra={extra}: {seat:?}");
            assert!(seat.ultimate.is_some(), "extra={extra}: {seat:?}");
            for &ab in seat.basics.iter().chain(seat.ultimate.iter()) {
                assert!(seen.insert(ab), "duplicate ability {ab:?} (extra={extra})");
            }
        }
        assert!(completed[0].basics.contains(&AbilityId::WAVEFORM));
        assert!(completed[0].basics.contains(&AbilityId::ADAPTIVE_STRIKE));
        assert!(completed[1].basics.contains(&AbilityId::STORM_BOLT));
        assert!(completed[1].basics.contains(&AbilityId::GREAT_CLEAVE));
    }
}

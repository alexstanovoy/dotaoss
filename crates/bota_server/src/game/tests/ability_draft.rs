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

use bota_core::{
    AD_TALENT_GOLD, HERO_COUNT, HEROES, ability_def, draftable_kit, hero_def, hero_talent_keys,
    map_of, stat_talent, talent_slot_applies_to_abilities,
};
use bota_proto::{
    AD_DRAFT_ROUNDS, AbilityId, AbilitySlot, Aim, Cheat, DraftChoice, DraftedKit, EffectId, HeroId,
    ItemId, ItemSlot, MAX_AD_KIT_ABILITIES, MAX_AD_POOL_ABILITIES, MAX_AD_POOL_HEROES, MapId,
    Order, OutgoingOrder, Pick, SlotId, TalentSlot, Target, Team, TickMode, Vec2,
};

use crate::game::tests::hero_harness::{
    HeroTestFixture, has_effect, order_for, set_level_and_skills, step_ticks,
};
use crate::game::{
    AbilityDraftConfig, AbilityDraftError, AbilityDraftSession, Command, DelayLine, DraftError,
    DraftKitError, Entity, ItemStack, Level, MatchConfig, MatchConfigError, MatchRng, OrderDelay,
    World, wire_id,
};
use crate::local::LocalMatch;

/// What Dota's Ability Draft pays a hero for a talent of an ability it did not draft, per tier.
const TALENT_FALLBACK_GOLD: [i32; 4] = [250, 500, 750, 1250];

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

fn projected_slot(world: &World, unit: crate::game::Entity, id: AbilityId) -> AbilitySlot {
    AbilitySlot(
        projected_abilities(world, unit)
            .iter()
            .position(|&shown| shown == id)
            .expect("projected ability") as u8,
    )
}

fn seats_5v5() -> Vec<(SlotId, Team)> {
    (0..10u8)
        .map(|i| (SlotId(i), if i < 5 { Team::Radiant } else { Team::Dire }))
        .collect()
}

pub(super) fn ad_match_config(picks: Vec<Pick>, cheats: bool) -> MatchConfig {
    let map = MapId(1);
    MatchConfig {
        match_id: 0xAD742,
        master_key: [0x42; 32],
        stream: 7,
        picks,
        map,
        rules: bota_core::default_rules(map_of(map)),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 30,
        cheats,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        economy_events: Vec::new(),
        catalogue: bota_core::Catalogue::FULL,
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
        SlotId(0),
        SlotId(5),
        SlotId(1),
        SlotId(6),
        SlotId(2),
        SlotId(7),
        SlotId(3),
        SlotId(8),
        SlotId(4),
        SlotId(9),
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

    // Also verify radiant_first = false starts with Dire (SlotId(5), SlotId(0), ...).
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
    assert_eq!(session_dire.slot_for_turn(0), Some(SlotId(5)));
    assert_eq!(session_dire.slot_for_turn(1), Some(SlotId(0)));
    assert_eq!(session_dire.slot_for_turn(10), Some(SlotId(4)));
    assert_eq!(session_dire.slot_for_turn(19), Some(SlotId(5)));

    // 3. Arbitrary pick order: Turn 0 (SlotId(0)) picks an ULTIMATE ability first,
    //    Turn 1 (SlotId(5)) picks a HERO body first, Turn 2 (SlotId(1)) picks a BASIC ability first.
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
        session_a.submit_pick(SlotId(5), DraftChoice::Hero(first_hero)),
        Err(DraftError::OutOfTurn {
            expected: SlotId(0),
            got: SlotId(5)
        })
    );
    // Unknown seat rejection
    assert_eq!(
        session_a.submit_pick(SlotId(99), DraftChoice::Hero(first_hero)),
        Err(DraftError::UnknownSeat { slot: SlotId(99) })
    );

    // Turn 0: SlotId(0) drafts an ultimate in Round 1!
    let ev0 = session_a
        .submit_pick(SlotId(0), DraftChoice::Ability(first_ult))
        .expect("slot 0 ult pick in round 1");
    assert_eq!(ev0.slot, SlotId(0));
    assert_eq!(ev0.round, 0);
    assert_eq!(ev0.turn, 0);
    assert!(!ev0.auto_picked);
    let _ = session_b
        .submit_pick(SlotId(0), DraftChoice::Ability(first_ult))
        .unwrap();

    // Turn 1: SlotId(5) tries to take the same ultimate -> AbilityAlreadyTaken!
    assert_eq!(
        session_a.submit_pick(SlotId(5), DraftChoice::Ability(first_ult)),
        Err(DraftError::AbilityAlreadyTaken {
            ability: first_ult,
            by: SlotId(0),
        })
    );
    // Turn 1: SlotId(5) drafts a hero body!
    session_a
        .submit_pick(SlotId(5), DraftChoice::Hero(first_hero))
        .expect("slot 5 hero pick");
    session_b
        .submit_pick(SlotId(5), DraftChoice::Hero(first_hero))
        .unwrap();

    // Turn 2: SlotId(1) tries to take the same hero -> HeroAlreadyTaken!
    assert_eq!(
        session_a.submit_pick(SlotId(1), DraftChoice::Hero(first_hero)),
        Err(DraftError::HeroAlreadyTaken {
            hero: first_hero,
            by: SlotId(5),
        })
    );
    // Turn 2: SlotId(1) drafts a basic ability!
    session_a
        .submit_pick(SlotId(1), DraftChoice::Ability(first_basic))
        .expect("slot 1 basic pick");
    session_b
        .submit_pick(SlotId(1), DraftChoice::Ability(first_basic))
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
        session_a.submit_pick(SlotId(0), DraftChoice::Hero(first_hero)),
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
    let seats_1v1 = vec![(SlotId(0), Team::Radiant), (SlotId(1), Team::Dire)];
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
    s1.submit_pick(SlotId(0), DraftChoice::Hero(h0)).unwrap();
    s1.submit_pick(SlotId(1), DraftChoice::Ability(ults[0]))
        .unwrap();

    // Round 1 (snake reversed): Turn 2 is Slot 1! Slot 1 tries to pick a second ultimate -> UltimateQuotaFull!
    assert_eq!(
        s1.submit_pick(SlotId(1), DraftChoice::Ability(ults[1])),
        Err(DraftError::UltimateQuotaFull { slot: SlotId(1) })
    );
    // Slot 1 picks basics[0] instead.
    s1.submit_pick(SlotId(1), DraftChoice::Ability(basics[0]))
        .unwrap();

    // Turn 3 is Slot 0! Slot 0 tries to pick a second hero -> HeroQuotaFull!
    assert_eq!(
        s1.submit_pick(SlotId(0), DraftChoice::Hero(h2)),
        Err(DraftError::HeroQuotaFull { slot: SlotId(0) })
    );
    // Slot 0 picks basics[1].
    s1.submit_pick(SlotId(0), DraftChoice::Ability(basics[1]))
        .unwrap();

    // Round 2: Turn 4 is Slot 0 (picks basics[2]), Turn 5 is Slot 1 (picks basics[3])
    s1.submit_pick(SlotId(0), DraftChoice::Ability(basics[2]))
        .unwrap();
    s1.submit_pick(SlotId(1), DraftChoice::Ability(basics[3]))
        .unwrap();

    // Round 3 (snake reversed): Turn 6 is Slot 1 (picks basics[4]), Turn 7 is Slot 0 (picks basics[5])
    s1.submit_pick(SlotId(1), DraftChoice::Ability(basics[4]))
        .unwrap();
    s1.submit_pick(SlotId(0), DraftChoice::Ability(basics[5]))
        .unwrap();

    // Round 4: Turn 8 is Slot 0 (already has 3 basics! Tries to pick basics[6] -> BasicQuotaFull!)
    assert_eq!(
        s1.submit_pick(SlotId(0), DraftChoice::Ability(basics[6])),
        Err(DraftError::BasicQuotaFull { slot: SlotId(0) })
    );
    // Slot 0 picks ults[1], Turn 9 is Slot 1 (already has 1 ult + 3 basics, tries basic -> BasicQuotaFull, then picks h1).
    s1.submit_pick(SlotId(0), DraftChoice::Ability(ults[1]))
        .unwrap();
    assert_eq!(
        s1.submit_pick(SlotId(1), DraftChoice::Ability(basics[6])),
        Err(DraftError::BasicQuotaFull { slot: SlotId(1) })
    );
    s1.submit_pick(SlotId(1), DraftChoice::Hero(h1)).unwrap();
    assert!(s1.is_complete());
    let (picks_1v1, kits_1v1) = s1.finish().expect("1v1 finish");
    assert_eq!(picks_1v1.len(), 2);
    assert_eq!(kits_1v1.len(), 2);

    // 2v2 session (4 seats -> 6 heroes, 24 abilities, 20 turns).
    let seats_2v2 = vec![
        (SlotId(0), Team::Radiant),
        (SlotId(1), Team::Radiant),
        (SlotId(2), Team::Dire),
        (SlotId(3), Team::Dire),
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
            &[(SlotId(0), Team::Radiant), (SlotId(0), Team::Dire)],
            AbilityDraftConfig {
                seat_count: 2,
                ..AbilityDraftConfig::default()
            }
        ),
        Err(AbilityDraftError::DuplicateSeat { slot: SlotId(0) })
    );
    assert_eq!(
        AbilityDraftSession::new(
            &mut rng,
            &[(SlotId(0), Team::Radiant)],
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
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::AXE,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::LION,
        },
    ];
    let cfg = ad_match_config(picks, true);

    // 1. Wrong kit count
    assert_eq!(
        World::new_ability_draft(&cfg, &[]).err(),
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
            &cfg,
            &[
                DraftedKit::new(SlotId(0), vec![AbilityId::EARTH_SPIKE]),
                DraftedKit::new(SlotId(9), vec![AbilityId::HEX]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::UnknownSeat { slot: SlotId(9) }
        })
    );

    // 3. Duplicate seat
    assert_eq!(
        World::new_ability_draft(
            &cfg,
            &[
                DraftedKit::new(SlotId(0), vec![AbilityId::EARTH_SPIKE]),
                DraftedKit::new(SlotId(0), vec![AbilityId::HEX]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::DuplicateSeat { slot: SlotId(0) }
        })
    );

    // 4. Empty kit
    assert_eq!(
        World::new_ability_draft(
            &cfg,
            &[
                DraftedKit::new(SlotId(0), vec![]),
                DraftedKit::new(SlotId(1), vec![AbilityId::HEX]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::EmptyKit { slot: SlotId(0) }
        })
    );

    // 5. Too many abilities (> 12)
    let too_many: Vec<AbilityId> = (0..(MAX_AD_KIT_ABILITIES + 1))
        .map(|i| AbilityId(i as u16))
        .collect();
    assert_eq!(
        World::new_ability_draft(
            &cfg,
            &[
                DraftedKit::new(SlotId(0), too_many),
                DraftedKit::new(SlotId(1), vec![AbilityId::HEX]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::TooManyAbilities {
                slot: SlotId(0),
                count: MAX_AD_KIT_ABILITIES + 1
            }
        })
    );

    // 6. Duplicate ability in kit
    assert_eq!(
        World::new_ability_draft(
            &cfg,
            &[
                DraftedKit::new(SlotId(0), vec![AbilityId::HEX, AbilityId::HEX]),
                DraftedKit::new(SlotId(1), vec![AbilityId::EARTH_SPIKE]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::DuplicateAbility {
                slot: SlotId(0),
                ability: AbilityId::HEX
            }
        })
    );

    // 7. Invalid ability id (out-of-range or standalone linked sub-ability)
    assert_eq!(
        World::new_ability_draft(
            &cfg,
            &[
                DraftedKit::new(SlotId(0), vec![AbilityId(9999)]),
                DraftedKit::new(SlotId(1), vec![AbilityId::EARTH_SPIKE]),
            ]
        )
        .err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::InvalidAbility {
                slot: SlotId(0),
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
                &cfg,
                &[
                    DraftedKit::new(SlotId(0), vec![sub]),
                    DraftedKit::new(SlotId(1), vec![AbilityId::EARTH_SPIKE]),
                ]
            )
            .err(),
            Some(MatchConfigError::DraftedKit {
                error: DraftKitError::InvalidAbility {
                    slot: SlotId(0),
                    ability: sub
                }
            })
        );
    }

    // 8. Valid LocalMatch::new_ability_draft creation and stepping
    let valid_kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::BLADE_FURY,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::BERSERKERS_CALL,
                AbilityId::BATTLE_HUNGER,
                AbilityId::COUNTER_HELIX,
            ],
            AbilityId::CULLING_BLADE,
        ),
    ];
    let (mut local, streams) =
        LocalMatch::new_ability_draft(&cfg, &valid_kits, &[OrderDelay::NONE; 2])
            .expect("valid LocalMatch::new_ability_draft");
    assert_eq!(streams.len(), 2);
    let empty: [&[OutgoingOrder]; 2] = [&[], &[]];
    local.step(&empty).expect("step AD local match");
}

fn fitting_cross_kit(
    pick: &Pick,
    pools: &[bota_core::HeroDraftPool],
    offsets: [usize; 4],
) -> DraftedKit {
    for shift in 0..pools.len() {
        let draft = |index| &pools[(index + shift) % pools.len()];
        if offsets.iter().any(|&index| draft(index).hero == pick.hero) {
            continue;
        }
        let kit = DraftedKit::from_picks(
            pick.slot,
            std::array::from_fn(|index| draft(offsets[index]).basics[index]),
            draft(offsets[3]).ultimate,
        );
        if crate::game::validate_drafted_kits(
            std::slice::from_ref(pick),
            std::slice::from_ref(&kit),
        )
        .is_ok()
        {
            return kit;
        }
    }
    panic!("no valid foreign kit for {:?}", pick.hero);
}

#[test]
fn all_heroes_cross_kit_torture_matrix_and_determinism() {
    assert_eq!(HEROES.len(), HERO_COUNT);
    const { assert!(HERO_COUNT >= 46) };

    // Collect every registered hero's native draft pool (3 basics + 1 ultimate each).
    let pools: Vec<_> = HEROES
        .iter()
        .map(|h| draftable_kit(h.id).expect("draftable kit"))
        .collect();

    // For every registered hero body `i`, build a cross-hero kit using abilities from heroes
    // `(i + 1)`, `(i + 5)`, `(i + 11)`, and ultimate from `(i + 17)` so no hero receives any
    // ability from its own native kit and every draftable ability is exercised on foreign bodies.
    for i in 0..HEROES.len() {
        exercise_cross_kit(&pools, i);
    }
}

fn exercise_cross_kit(pools: &[bota_core::HeroDraftPool], i: usize) {
    let hero_a = HEROES[i].id;
    let hero_b = HEROES[(i + 7) % HEROES.len()].id;

    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: hero_a,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: hero_b,
        },
    ];
    let cfg = ad_match_config(picks, true);
    let kit_a = fitting_cross_kit(&cfg.picks[0], pools, [i + 1, i + 5, i + 11, i + 17]);
    let kit_b = fitting_cross_kit(&cfg.picks[1], pools, [i + 2, i + 8, i + 14, i + 19]);
    let kits = [kit_a.clone(), kit_b.clone()];

    let mut world = World::new_ability_draft(&cfg, &kits).expect("AD world");
    world.all_vision = true;
    let unit_a = world.seats[0].unit.expect("unit_a");
    let unit_b = world.seats[1].unit.expect("unit_b");
    let ally_a = world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(8850, 9000),
        SlotId(0),
        HeroId::SVEN,
    );

    // Place heroes near each other in an open arena spot
    let mid = Vec2::from_ints(9000, 9000);
    let foe_pos = Vec2::from_ints(9220, 9000);
    if let Some(t) = world.transform.get_mut(unit_a) {
        t.pos = mid;
    }
    if let Some(t) = world.transform.get_mut(unit_b) {
        t.pos = foe_pos;
    }

    // Verify innate is present at level 1 on spawn
    if let Some(innate) = hero_def(hero_a).and_then(|d| d.innate) {
        assert!(
            world.has_ability_or_innate(unit_a, innate),
            "hero {} missing innate {:?} at spawn",
            HEROES[i].key,
            innate
        );
        assert_eq!(world.carried_level(unit_a, innate), 1);
    }

    prepare_cross_kit_combat(&mut world, unit_a, unit_b, ally_a);

    // Clone the world before combat to prove deterministic StateHash equality across all 22 kits!
    let mut twin = world.clone();
    assert_eq!(world.hash(), twin.hash());

    run_cross_kit_barrage(&mut world, unit_a, unit_b, ally_a, foe_pos);
    run_cross_kit_barrage(&mut twin, unit_a, unit_b, ally_a, foe_pos);
    assert_eq!(
        world.hash(),
        twin.hash(),
        "StateHash diverged on hero {} cross-kit torture run",
        HEROES[i].key
    );
    assert_cross_kit_reset(&mut world, &kit_a, i);
}

fn prepare_cross_kit_combat(world: &mut World, unit_a: Entity, unit_b: Entity, ally_a: Entity) {
    // Level both heroes to 30, max all drafted abilities, grant Scepter + Shard + Manta + BKB + Silver Edge
    order_for(
        world,
        0,
        Order::Cheat {
            cheat: Cheat::Levels { count: 29 },
        },
    );
    order_for(
        world,
        0,
        Order::Cheat {
            cheat: Cheat::MaxAbilities,
        },
    );
    order_for(
        world,
        1,
        Order::Cheat {
            cheat: Cheat::Levels { count: 29 },
        },
    );
    order_for(
        world,
        1,
        Order::Cheat {
            cheat: Cheat::MaxAbilities,
        },
    );
    world.seats[0].upgrades.scepter_blessing = true;
    world.seats[0].upgrades.shard = true;
    world.seats[1].upgrades.scepter_blessing = true;
    world.seats[1].upgrades.shard = true;
    if let Some(bag) = world.inventory.get_mut(unit_a) {
        bag.slots[0] = Some(ItemStack::granted(ItemId::MANTA, SlotId(0), 0, 1));
        bag.slots[1] = Some(ItemStack::granted(ItemId::LOTUS_ORB, SlotId(0), 0, 1));
        bag.slots[2] = Some(ItemStack::granted(ItemId::SILVER_EDGE, SlotId(0), 0, 1));
    }
    world.sync_shard_abilities();
    world.settle();

    // Give high HP/Mana and enable immortal_heroes + wtf so every spell in the kit can fire
    world.immortal_heroes = true;
    world.wtf = true;
    for &u in &[unit_a, unit_b, ally_a] {
        if let Some(st) = world.stats.get_mut(u) {
            st.max_hp = bota_proto::Fixed::from_int(20_000);
            st.max_mana = bota_proto::Fixed::from_int(20_000);
        }
        if let Some(h) = world.health.get_mut(u) {
            h.hp = bota_proto::Fixed::from_int(20_000);
        }
        if let Some(m) = world.mana.get_mut(u) {
            m.mana = bota_proto::Fixed::from_int(20_000);
        }
    }
}

fn issue_cross_kit_order(w: &mut World, slot: u8, order: Order) {
    w.advance_trusted(&[Command {
        slot: SlotId(slot),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
}

fn run_cross_kit_barrage(
    w: &mut World,
    unit_a: Entity,
    unit_b: Entity,
    ally_a: Entity,
    foe_pos: Vec2,
) {
    cast_cross_kit_abilities(w, unit_a, unit_b, ally_a, foe_pos);
    // Use Manta Style (spawns illusions with drafted kit), Lotus Orb, and Silver Edge, then attack!
    issue_cross_kit_order(
        w,
        0,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
    );
    step_ticks(w, 5);
    issue_cross_kit_order(
        w,
        0,
        Order::Use {
            slot: ItemSlot(1),
            target: Target::Unit(wire_id(unit_a)),
        },
    );
    issue_cross_kit_order(
        w,
        0,
        Order::Use {
            slot: ItemSlot(2),
            target: Target::None,
        },
    );
    issue_cross_kit_order(
        w,
        0,
        Order::Attack {
            target: Target::Unit(wire_id(unit_b)),
        },
    );
    issue_cross_kit_order(
        w,
        1,
        Order::Attack {
            target: Target::Unit(wire_id(unit_a)),
        },
    );
    // Step 150 ticks (5.0s) so all DoTs, zones, projectiles, summons, and return waves resolve
    step_ticks(w, 150);
}

fn cast_cross_kit_abilities(
    w: &mut World,
    unit_a: Entity,
    unit_b: Entity,
    ally_a: Entity,
    foe_pos: Vec2,
) {
    for id in projected_abilities(w, unit_a) {
        let Some(def) = ability_def(id) else {
            continue;
        };
        if def.passive || def.innate || w.carried_level(unit_a, id) == 0 {
            continue;
        }
        let slot = projected_slot(w, unit_a, id);

        issue_cross_kit_order(
            w,
            0,
            Order::Cheat {
                cheat: Cheat::Refresh,
            },
        );
        let target = match def.aim {
            Aim::Own | Aim::Building => Target::None,
            Aim::Point | Aim::Tree => Target::Pos(foe_pos),
            Aim::Unit => Target::Unit(wire_id(unit_b)),
            Aim::Vector => Target::Vector {
                start: foe_pos,
                end: foe_pos + Vec2::from_ints(100, 0),
            },
        };
        issue_cross_kit_order(w, 0, Order::Cast { slot, target });
        step_ticks(w, 6);

        // Also try ally-targeted or point-targeted cast for flexible spells
        if matches!(def.aim, Aim::Unit | Aim::Point) {
            issue_cross_kit_order(
                w,
                0,
                Order::Cheat {
                    cheat: Cheat::Refresh,
                },
            );
            issue_cross_kit_order(
                w,
                0,
                Order::Cast {
                    slot,
                    target: Target::Unit(wire_id(ally_a)),
                },
            );
            step_ticks(w, 4);
        }
    }
}

fn assert_cross_kit_reset(world: &mut World, kit_a: &DraftedKit, i: usize) {
    // Execute Cheat::ResetHero on seat 0 and verify the DraftedKit + innate are preserved
    // and all active combat state owned by unit_a is torn down cleanly!
    issue_cross_kit_order(
        world,
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    let reset_unit = world.seats[0].unit.expect("reset unit");
    let reset_book = world.abilities.get(reset_unit).expect("reset book");
    for (slot_idx, &expected_ab) in kit_a.abilities.iter().enumerate() {
        assert_eq!(
            reset_book.slots[slot_idx].id, expected_ab,
            "ResetHero lost drafted ability at slot {slot_idx} for {}",
            HEROES[i].key
        );
        // A level grants some abilities (Invoke) whatever was spent.
        let granted = bota_core::ability_def(expected_ab).is_some_and(|d| d.granted_at.is_some());
        assert_eq!(reset_book.slots[slot_idx].level, u8::from(granted));
    }
    if let Some(innate) = hero_def(HEROES[i].id).and_then(|d| d.innate) {
        assert_eq!(
            world.carried_level(reset_unit, innate),
            1,
            "ResetHero must keep hero body innate {:?} at level 1 for {}",
            innate,
            HEROES[i].key
        );
    }
    assert!(
        !world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .any(|z| z.owner == reset_unit),
        "ResetHero leaked ground_zones for {}",
        HEROES[i].key
    );
    assert!(
        !world.ground_wave.iter().any(|(_, w)| w.owner == reset_unit),
        "ResetHero leaked ground waves for {}",
        HEROES[i].key
    );
    assert!(
        !world.timed_summons.0.iter().any(|s| s.owner == reset_unit),
        "ResetHero leaked timed_summons for {}",
        HEROES[i].key
    );
}

#[test]
fn dota_742_ad_talent_gold_fallback_vs_applicable_talents() {
    // Axe body with Lion's kit (EARTH_SPIKE, HEX, MANA_DRAIN, FINGER_OF_DEATH).
    // Axe owns none of his native abilities (BERSERKERS_CALL, BATTLE_HUNGER, COUNTER_HELIX,
    // CULLING_BLADE), only his innate ONE_MAN_ARMY.
    // Checking Axe's 8 talents: any talent modifying BERSERKERS_CALL / BATTLE_HUNGER /
    // COUNTER_HELIX / CULLING_BLADE is unowned and must award +250 / +500 / +750 / +1250 gold!
    // Meanwhile, a seat that drafted Axe's native kit (or learns a stat talent) gets +0 gold.
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::AXE,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::AXE,
        },
    ];
    let kits = vec![
        // Seat 0: Axe with Lion's kit (none of Axe's 4 draftable abilities)
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::MANA_DRAIN,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
        // Seat 1: Axe with Axe's own kit (all 4 of Axe's abilities owned)
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::BERSERKERS_CALL,
                AbilityId::BATTLE_HUNGER,
                AbilityId::COUNTER_HELIX,
            ],
            AbilityId::CULLING_BLADE,
        ),
    ];
    let cfg = ad_match_config(picks, true);
    let mut world = World::new_ability_draft(&cfg, &kits).expect("AD world");
    let axe_foreign = world.seats[0].unit.unwrap();
    let axe_native = world.seats[1].unit.unwrap();
    world.level.insert(axe_foreign, Level(25));
    world.level.insert(axe_native, Level(25));

    let foreign_owned = [
        AbilityId::EARTH_SPIKE,
        AbilityId::HEX,
        AbilityId::MANA_DRAIN,
        AbilityId::FINGER_OF_DEATH,
        AbilityId::ONE_MAN_ARMY,
    ];
    let axe_keys = hero_talent_keys(HeroId::AXE).expect("axe talent keys");

    // For each tier 0..4, pick a talent slot that does NOT apply to `foreign_owned` (an Axe ability talent).
    for tier in 0..4u8 {
        let left = TalentSlot(tier * 2);
        let right = TalentSlot(tier * 2 + 1);
        let unowned_slot = [left, right]
            .into_iter()
            .find(|&s| !talent_slot_applies_to_abilities(HeroId::AXE, s, &foreign_owned))
            .unwrap_or_else(|| panic!("Axe tier {tier} must have at least one ability talent"));

        let gold_before_foreign = world.seats[0].gold;
        assert!(world.learn_talent(axe_foreign, unowned_slot));
        let gold_after_foreign = world.seats[0].gold;
        assert_eq!(
            gold_after_foreign - gold_before_foreign,
            TALENT_FALLBACK_GOLD[usize::from(tier)],
            "tier {tier} unowned talent ({}) must grant +{} gold",
            axe_keys[usize::from(unowned_slot.0)],
            TALENT_FALLBACK_GOLD[usize::from(tier)]
        );

        // Seat 1 (native kit) learning the exact same talent slot gets +0 gold because it owns the ability!
        let gold_before_native = world.seats[1].gold;
        assert!(world.learn_talent(axe_native, unowned_slot));
        assert_eq!(
            world.seats[1].gold, gold_before_native,
            "owned ability talent must grant +0 gold"
        );
    }

    // Also verify a generic stat talent on a hero with foreign abilities grants +0 gold.
    // Find any hero and tier with a stat talent:
    let (stat_hero, stat_slot) = HEROES
        .iter()
        .find_map(|h| {
            let keys = hero_talent_keys(h.id)?;
            (0..8u8).find_map(|idx| {
                stat_talent(keys[usize::from(idx)]).map(|_| (h.id, TalentSlot(idx)))
            })
        })
        .expect("at least one stat talent exists");
    let stat_cfg = ad_match_config(
        vec![Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: stat_hero,
        }],
        true,
    );
    let mut stat_world = World::new_ability_draft(
        &stat_cfg,
        &[DraftedKit::new(SlotId(0), vec![AbilityId::EARTH_SPIKE])],
    )
    .unwrap();
    let stat_unit = stat_world.seats[0].unit.unwrap();
    stat_world.level.insert(stat_unit, Level(30));
    let before = stat_world.seats[0].gold;
    assert!(stat_world.learn_talent(stat_unit, stat_slot));
    assert_eq!(
        stat_world.seats[0].gold, before,
        "universal stat talent must apply normally and grant +0 fallback gold"
    );
}

#[test]
fn dota_742_ad_scepter_and_shard_sub_abilities_follow_drafted_parent() {
    let mut world = draft_with_upgrade_abilities();
    let axe = world.seats[0].unit.unwrap();
    let sven = world.seats[1].unit.unwrap();
    let lion = world.seats[2].unit.unwrap();

    // Before Scepter/Shard, sub-abilities are at level 0.
    assert_eq!(world.carried_level(axe, AbilityId::NOSE_DIVE), 0);
    assert_eq!(world.carried_level(axe, AbilityId::SIDE_GUNNER), 0);
    assert_eq!(world.carried_level(sven, AbilityId::DEPTH_SHROUD), 0);
    assert_eq!(world.carried_level(lion, AbilityId::CRYSTAL_CLONE), 0);

    // Grant Scepter to Axe -> NOSE_DIVE (from VIPER_STRIKE) and SIDE_GUNNER (from FLAK_CANNON) become level 1!
    world.seats[0].upgrades.scepter_blessing = true;
    // Grant Shard to Sven -> DEPTH_SHROUD (from SHADOW_DANCE) becomes level 1!
    world.seats[1].upgrades.shard = true;
    // Grant Shard to Lion -> CRYSTAL_CLONE (from FREEZING_FIELD) and DEATH_SEEKER (from DEATH_PULSE) become level 1!
    world.seats[2].upgrades.shard = true;
    world.sync_shard_abilities();

    assert_eq!(world.carried_level(axe, AbilityId::NOSE_DIVE), 1);
    assert_eq!(world.carried_level(axe, AbilityId::SIDE_GUNNER), 1);
    assert_eq!(world.carried_level(sven, AbilityId::DEPTH_SHROUD), 1);
    assert_eq!(world.carried_level(lion, AbilityId::CRYSTAL_CLONE), 1);
    assert_eq!(world.carried_level(lion, AbilityId::DEATH_SEEKER), 1);

    cast_drafted_sub_abilities(&mut world, axe, sven, lion);
}

fn draft_with_upgrade_abilities() -> World {
    // Seat 0 (Axe body) drafts:
    // - Basics: FROSTBITE, FLAK_CANNON, EARTH_SPIKE
    // - Ultimate: VIPER_STRIKE
    // Seat 1 (Sven body) drafts:
    // - Basics: CRYSTAL_NOVA, POUNCE, HEX
    // - Ultimate: SHADOW_DANCE
    // Seat 2 (Lion body) drafts:
    // - Basics: PARALYZING_CASK, DEATH_PULSE, SHRAPNEL
    // - Ultimate: FREEZING_FIELD
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::AXE,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Radiant,
            hero: HeroId::SVEN,
        },
        Pick {
            slot: SlotId(2),
            team: Team::Dire,
            hero: HeroId::LION,
        },
    ];
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::FROSTBITE,
                AbilityId::FLAK_CANNON,
                AbilityId::EARTH_SPIKE,
            ],
            AbilityId::VIPER_STRIKE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::CRYSTAL_NOVA, AbilityId::POUNCE, AbilityId::HEX],
            AbilityId::SHADOW_DANCE,
        ),
        DraftedKit::from_picks(
            SlotId(2),
            [
                AbilityId::PARALYZING_CASK,
                AbilityId::DEATH_PULSE,
                AbilityId::SHRAPNEL,
            ],
            AbilityId::FREEZING_FIELD,
        ),
    ];
    let cfg = ad_match_config(picks, true);
    World::new_ability_draft(&cfg, &kits).expect("AD world")
}

fn cast_drafted_sub_abilities(world: &mut World, axe: Entity, sven: Entity, lion: Entity) {
    // Cast Nose Dive on Axe, Depth Shroud on Sven, and Crystal Clone on Lion!
    let mid = Vec2::from_ints(9000, 9000);
    world.transform.get_mut(axe).unwrap().pos = mid;
    world.transform.get_mut(sven).unwrap().pos = mid + Vec2::from_ints(200, 0);
    world.transform.get_mut(lion).unwrap().pos = mid + Vec2::from_ints(400, 0);
    world.settle();

    let nose_dive_slot = wire_ability_slot(world, Team::Radiant, axe, AbilityId::NOSE_DIVE);
    order_for(
        world,
        0,
        Order::Cast {
            slot: nose_dive_slot,
            target: Target::Pos(mid + Vec2::from_ints(150, 0)),
        },
    );

    let depth_shroud_slot = wire_ability_slot(world, Team::Radiant, sven, AbilityId::DEPTH_SHROUD);
    order_for(
        world,
        1,
        Order::Cast {
            slot: depth_shroud_slot,
            target: Target::Pos(mid + Vec2::from_ints(200, 0)),
        },
    );

    let crystal_clone_slot = wire_ability_slot(world, Team::Dire, lion, AbilityId::CRYSTAL_CLONE);
    order_for(
        world,
        2,
        Order::Cast {
            slot: crystal_clone_slot,
            target: Target::Pos(mid + Vec2::from_ints(500, 0)),
        },
    );

    step_ticks(world, 25);
    assert!(
        !world.owned_effects.records.shrouds.is_empty(),
        "Sven casting Shard Depth Shroud must spawn a Depth Shroud cloud"
    );
}

#[test]
fn dota_742_ad_shadowraze_link_standalone_ultimates_innates_lotus_and_illusions() {
    // Seat 0: Sven body with Shadow Fiend's RAZE_NEAR, Luna's MOON_GLAIVE, Lion's HEX,
    //         and Luna's ECLIPSE (without LUCENT_BEAM!).
    // Seat 1: Pudge body with Crystal Maiden's BRILLIANCE_AURA, Axe's COUNTER_HELIX,
    //         Viper's CORROSIVE_SKIN, and Shadow Fiend's REQUIEM (without NECROMASTERY!).
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::SVEN,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [AbilityId::RAZE_NEAR, AbilityId::MOON_GLAIVE, AbilityId::HEX],
            AbilityId::ECLIPSE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::BRILLIANCE_AURA,
                AbilityId::COUNTER_HELIX,
                AbilityId::CORROSIVE_SKIN,
            ],
            AbilityId::REQUIEM,
        ),
    ];
    let cfg = ad_match_config(picks, true);
    let mut world = World::new_ability_draft(&cfg, &kits).expect("AD world");
    world.all_vision = true;
    let sven = world.seats[0].unit.unwrap();
    let pudge = world.seats[1].unit.unwrap();

    // 1. Shadowraze 3-button link on Sven:
    //    Drafting RAZE_NEAR automatically adds RAZE_MID and RAZE_FAR to Sven's AbilityBook.
    assert!(world.has_ability_slot(sven, AbilityId::RAZE_NEAR));
    assert!(world.has_ability_slot(sven, AbilityId::RAZE_MID));
    assert!(world.has_ability_slot(sven, AbilityId::RAZE_FAR));

    // Spending 1 skill point on slot 0 (RAZE_NEAR) levels all 3 Razes to 1 and spends only 1 point!
    assert!(world.learn(sven, 0));
    assert_eq!(world.carried_level(sven, AbilityId::RAZE_NEAR), 1);
    assert_eq!(world.carried_level(sven, AbilityId::RAZE_MID), 1);
    assert_eq!(world.carried_level(sven, AbilityId::RAZE_FAR), 1);
    assert_eq!(world.abilities.get(sven).unwrap().points_spent(), 1);

    // Position Pudge 200u east of Sven (facing east) and cast RAZE_NEAR from Sven!
    let mid = Vec2::from_ints(9000, 9000);
    world.transform.get_mut(sven).unwrap().pos = mid;
    world.transform.get_mut(sven).unwrap().facing = bota_proto::Angle { brads: 0 };
    world.transform.get_mut(pudge).unwrap().pos = mid + Vec2::from_ints(200, 0);
    world.settle();

    let pudge_hp_before_raze = world.health.get(pudge).unwrap().hp;
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(0),
            target: Target::None,
        },
    );
    step_ticks(&mut world, 25);
    assert!(
        world.health.get(pudge).unwrap().hp < pudge_hp_before_raze,
        "Sven casting drafted Shadowraze (Near) must damage enemy Pudge"
    );

    // 2. Eclipse without Lucent Beam on Sven:
    //    Level Sven to 6 and learn ECLIPSE (slot 3). Verify LUCENT_BEAM is at level 0,
    //    yet Eclipse casts and fires Level-1 Lucent Beam damage at Pudge!
    set_level_and_skills(&mut world, sven, 6, [1, 4, 1, 1]);
    assert_eq!(world.carried_level(sven, AbilityId::LUCENT_BEAM), 0);
    assert_eq!(world.carried_level(sven, AbilityId::ECLIPSE), 1);

    let pudge_hp_before_eclipse = world.health.get(pudge).unwrap().hp;
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::None,
        },
    );
    step_ticks(&mut world, 30);
    assert!(
        world.health.get(pudge).unwrap().hp < pudge_hp_before_eclipse,
        "Sven casting drafted Eclipse without Lucent Beam must fire Level-1 Lucent Beams"
    );

    // 3. Requiem of Souls without Necromastery on Pudge:
    //    Level Pudge to 6 and learn REQUIEM (slot 3). Pudge has 0 souls and does not have
    //    Necromastery, yet Requiem fires base soul lines (`requiem_lines(soul_cap(false))` = 20)
    //    and damages/fears Sven!
    set_level_and_skills(&mut world, pudge, 6, [1, 1, 1, 1]);
    assert_eq!(world.souls_of(pudge), 0);
    assert!(!world.gathers_souls(pudge));
    let sven_hp_before_requiem = world.health.get(sven).unwrap().hp;
    order_for(
        &mut world,
        1,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::None,
        },
    );
    // Requiem has a 1.67s cast point (~50 ticks) + line travel
    step_ticks(&mut world, 70);
    assert!(
        world.health.get(sven).unwrap().hp < sven_hp_before_requiem,
        "Pudge casting drafted Requiem of Souls without Necromastery must fire damaging lines"
    );

    // 4. Hero Body Keeps Innate:
    //    Pudge body still has Flesh Heap (`keeps_flesh_heap`) even with 4 foreign abilities,
    //    and Brilliance Aura drafted onto Pudge grants mana regen aura!
    assert!(world.has_ability_or_innate(pudge, AbilityId::FLESH_HEAP));
    assert!(
        world.modifiers.get(pudge).is_some_and(|m| m
            .active()
            .any(|h| h.kind.effect_id() == EffectId::BRILLIANCE_AURA_EFFECT)),
        "Pudge who drafted Crystal Maiden's Brilliance Aura must emit and receive Brilliance Aura"
    );

    // 5. Lotus Orb Echo Shell reflects a cross-hero drafted targeted spell (Sven casting Lion's Hex
    //    on Pudge wearing Echo Shell -> Sven is hexed too!).
    world.modifiers.get_mut(sven).unwrap().0.clear();
    world.transform.get_mut(sven).unwrap().pos = mid;
    world.transform.get_mut(pudge).unwrap().pos = mid + Vec2::from_ints(200, 0);
    if let Some(bag) = world.inventory.get_mut(pudge) {
        bag.slots[0] = Some(ItemStack::granted(ItemId::LOTUS_ORB, SlotId(1), 0, 1));
    }
    world.settle();
    order_for(
        &mut world,
        1,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(pudge)),
        },
    );
    step_ticks(&mut world, 2);
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    // Slot 2 on Sven is Lion's HEX
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(2),
            target: Target::Unit(wire_id(pudge)),
        },
    );
    step_ticks(&mut world, 5);
    assert!(
        world.modifiers.get(sven).is_some_and(|m| m
            .active()
            .any(|h| h.kind.effect_id() == EffectId::LION_VOODOO)),
        "Lotus Orb on Pudge must reflect Sven's drafted Lion Hex back onto Sven"
    );

    // 6. Illusions of a hero in AD inherit and apply drafted passives (Sven with drafted Moon Glaives).
    world.modifiers.get_mut(sven).unwrap().0.clear();
    if let Some(bag) = world.inventory.get_mut(sven) {
        bag.slots[0] = Some(ItemStack::granted(ItemId::MANTA, SlotId(0), 0, 1));
    }
    let second_foe = world.spawn_hero(
        Team::Dire,
        mid + Vec2::from_ints(320, 0),
        SlotId(1),
        HeroId::AXE,
    );
    world.settle();
    order_for(
        &mut world,
        0,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
    );
    step_ticks(&mut world, 6);
    let illusion = world
        .entities
        .iter()
        .find(|&e| world.wears_illusion(e))
        .expect("Manta must spawn Sven illusions");
    assert_eq!(
        world.carried_level(illusion, AbilityId::MOON_GLAIVE),
        4,
        "Sven illusion must inherit drafted Moon Glaives at level 4"
    );
    let second_foe_hp_before = world.health.get(second_foe).unwrap().hp;
    world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(illusion)),
        order: Order::Attack {
            target: Target::Unit(wire_id(pudge)),
        },
        queue: false,
        seq: 1,
    }]);
    step_ticks(&mut world, 45);
    assert!(
        world.health.get(second_foe).unwrap().hp < second_foe_hp_before,
        "Sven illusion's attacks must bounce drafted Moon Glaives onto secondary enemy"
    );
}

#[test]
fn maximal_expanded_ad_kit_projection_stays_within_max_ability_slots_and_decodes() {
    use bota_proto::game_limits::MAX_ABILITY_SLOTS;

    // Pudge body (passive innate FLESH_HEAP) drafting RAZE_NEAR (+RAZE_MID, RAZE_FAR),
    // FLAK_CANNON (+Scepter SIDE_GUNNER), DEATH_PULSE (+Shard DEATH_SEEKER),
    // and FREEZING_FIELD (+FREEZING_FIELD_STOP, +Shard CRYSTAL_CLONE).
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::AXE,
        },
    ];
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::RAZE_NEAR,
                AbilityId::FLAK_CANNON,
                AbilityId::DEATH_PULSE,
            ],
            AbilityId::FREEZING_FIELD,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::MANA_DRAIN,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
    ];
    let cfg = ad_match_config(picks, true);
    let mut world = World::new_ability_draft(&cfg, &kits).expect("AD world");
    let pudge = world.seats[0].unit.unwrap();

    // 1. Before Scepter/Shard, unacquired Scepter/Shard sub-abilities and non-channeling
    //    FREEZING_FIELD_STOP are hidden in projected UnitView.abilities.
    let view_initial = world.view(Team::Radiant);
    let pudge_view = view_initial
        .units
        .iter()
        .find(|u| u.id == wire_id(pudge))
        .expect("pudge in view");
    assert!(pudge_view.abilities.len() <= MAX_ABILITY_SLOTS);
    assert!(
        !pudge_view
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::FREEZING_FIELD_STOP),
        "FREEZING_FIELD_STOP must be hidden when not channeling Freezing Field"
    );
    assert!(
        !pudge_view.abilities.iter().any(|a| matches!(
            a.id,
            AbilityId::CRYSTAL_CLONE | AbilityId::DEATH_SEEKER | AbilityId::SIDE_GUNNER
        )),
        "unacquired Scepter/Shard sub-abilities must be hidden"
    );

    // 2. P2 #6: Learning FREEZING_FIELD (slot 3) at Level 6 immediately sets FREEZING_FIELD_STOP
    //    to level 1 on the same tick without waiting for a tick step.
    world.level.insert(pudge, Level(30));
    assert!(world.learn(pudge, 3));
    assert_eq!(world.carried_level(pudge, AbilityId::FREEZING_FIELD), 1);
    assert_eq!(
        world.carried_level(pudge, AbilityId::FREEZING_FIELD_STOP),
        1,
        "learning FREEZING_FIELD must immediately sync FREEZING_FIELD_STOP level on the same tick"
    );

    // 3. Grant Scepter + Shard + max all abilities: total slots in book.slots exceed 8
    //    (4 drafted + 2 Razes + 2 active Shard subs + FREEZING_FIELD_STOP + SIDE_GUNNER + FLESH_HEAP + 3 map = 14 slots).
    //    Verify `view_full`, `view(Radiant)`, `view(Dire)`, dead-hero `kit`, wire encode/decode,
    //    and `LocalMatch::step` all stay within `MAX_ABILITY_SLOTS` (8) and prioritize the 8
    //    active castable abilities!
    world.seats[0].upgrades.scepter_blessing = true;
    world.seats[0].upgrades.shard = true;
    world.sync_shard_abilities();
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::MaxAbilities,
        },
    );

    for v in [
        world.view_full(),
        world.view(Team::Radiant),
        world.view(Team::Dire),
    ] {
        for u in &v.units {
            assert!(
                u.abilities.len() <= MAX_ABILITY_SLOTS,
                "unit {:?} projected {} abilities (> MAX_ABILITY_SLOTS={MAX_ABILITY_SLOTS})",
                u.hero,
                u.abilities.len()
            );
        }
        let msg = bota_proto::ServerMsg::Snapshot { view: v };
        let bytes = bota_proto::encode_frame_to_vec(&msg).expect("encode snapshot");
        let decoded: bota_proto::ServerMsg =
            bota_proto::decode_payload(&bytes[bota_proto::LEN_PREFIX..])
                .expect("decode snapshot within wire limits");
        assert_eq!(decoded, msg);
    }

    let rad_view = world.view(Team::Radiant);
    let pudge_unit_view = rad_view
        .units
        .iter()
        .find(|u| u.id == wire_id(pudge))
        .expect("pudge unit view");
    assert_eq!(pudge_unit_view.abilities.len(), MAX_ABILITY_SLOTS);
    let shown_ids: Vec<AbilityId> = pudge_unit_view.abilities.iter().map(|a| a.id).collect();
    assert_eq!(
        shown_ids,
        vec![
            AbilityId::RAZE_NEAR,
            AbilityId::FLAK_CANNON,
            AbilityId::DEATH_PULSE,
            AbilityId::FREEZING_FIELD,
            AbilityId::RAZE_MID,
            AbilityId::RAZE_FAR,
            AbilityId::DEATH_SEEKER,
            AbilityId::CRYSTAL_CLONE,
        ],
        "8-slot cap must keep all 8 active castable abilities and drop passive SIDE_GUNNER / FLESH_HEAP"
    );
    // Every shown index maps to the corresponding ability even after hidden book slots.
    let book = world.abilities.get(pudge).unwrap();
    for (idx, view_ab) in pudge_unit_view.abilities.iter().enumerate() {
        let order = Order::Cast {
            slot: AbilitySlot(idx as u8),
            target: Target::None,
        };
        let Order::Cast { slot, .. } = world.map_ability_order(pudge, order, true).unwrap() else {
            panic!("mapped cast");
        };
        assert_eq!(book.slots[usize::from(slot.0)].id, view_ab.id);
    }

    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::None,
        },
    );
    step_ticks(&mut world, 16);
    assert!(world.has_freezing_field(pudge));
    let view = world.view(Team::Radiant);
    assert_eq!(
        view.unit(wire_id(pudge)).unwrap().abilities[3].id,
        AbilityId::FREEZING_FIELD_STOP
    );
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::None,
        },
    );
    assert!(!world.has_freezing_field(pudge));

    // Also verify LocalMatch::step with the maximal kit encodes/decodes cleanly.
    let (mut local, _) =
        LocalMatch::new_ability_draft(&cfg, &kits, &[OrderDelay::NONE; 2]).expect("local match");
    let empty: [&[OutgoingOrder]; 2] = [&[], &[]];
    let step_msgs = local.step(&empty).expect("local step");
    for seat_msgs in &step_msgs {
        for m in seat_msgs {
            let bytes = bota_proto::encode_frame_to_vec(m).expect("encode local msg");
            let _: bota_proto::ServerMsg =
                bota_proto::decode_payload(&bytes[bota_proto::LEN_PREFIX..])
                    .expect("decode local msg");
        }
    }
}

#[test]
fn scepter_vendetta_swaps_burrow_in_the_full_drafted_ability_bar() {
    let slot = SlotId(0);
    let cfg = ad_match_config(
        vec![Pick {
            slot,
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        }],
        false,
    );
    let kit = DraftedKit::from_picks(
        slot,
        [
            AbilityId::RAZE_NEAR,
            AbilityId::LIGHTNING_BOLT,
            AbilityId::HEX,
        ],
        AbilityId::VENDETTA,
    );
    let mut world = World::new_ability_draft(&cfg, &[kit]).expect("AD world");
    let hero = world.seats[0].unit.unwrap();
    world.seats[0].upgrades.scepter_blessing = true;
    world.sync_shard_abilities();
    assert_eq!(world.carried_level(hero, AbilityId::UNBURROW), 1);

    let shown = |world: &World| {
        world
            .view(Team::Radiant)
            .units
            .into_iter()
            .find(|unit| unit.id == wire_id(hero))
            .unwrap()
            .abilities
            .into_iter()
            .map(|ability| ability.id)
            .collect::<Vec<_>>()
    };
    let before = shown(&world);
    assert_eq!(before.len(), bota_proto::game_limits::MAX_ABILITY_SLOTS);
    assert!(before.contains(&AbilityId::NIMBUS));
    assert!(before.contains(&AbilityId::RAZE_MID));
    assert!(before.contains(&AbilityId::RAZE_FAR));
    assert!(!before.contains(&AbilityId::UNBURROW));
    let burrow = before
        .iter()
        .position(|&id| id == AbilityId::BURROW)
        .unwrap();
    let command = Command {
        slot,
        unit: None,
        order: Order::Cast {
            slot: AbilitySlot(burrow as u8),
            target: Target::None,
        },
        queue: false,
        seq: 0,
    };

    world.advance_checked(&[command]);
    step_ticks(&mut world, 50);
    assert!(world.is_burrowed(hero));
    let mut burrowed = before.clone();
    burrowed[burrow] = AbilityId::UNBURROW;
    assert_eq!(shown(&world), burrowed);

    world.advance_checked(&[Command { seq: 1, ..command }]);
    step_ticks(&mut world, 40);
    assert!(!world.is_burrowed(hero));
    assert_eq!(shown(&world), before);
}

#[test]
fn drafted_vendetta_lands_with_manual_and_autocast_poison_attack() {
    let cfg = ad_match_config(
        vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::SNIPER,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Dire,
                hero: HeroId::PUDGE,
            },
        ],
        false,
    );
    let kits = [
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::POISON_ATTACK,
                AbilityId::LIGHTNING_BOLT,
                AbilityId::HEX,
            ],
            AbilityId::VENDETTA,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::MEAT_HOOK,
                AbilityId::ROT,
                AbilityId::COUNTER_HELIX,
            ],
            AbilityId::DISMEMBER,
        ),
    ];
    let mut world = World::new_ability_draft(&cfg, &kits).expect("AD world");
    world.all_vision = true;
    let hero = world.seats[0].unit.unwrap();
    let foe = world.seats[1].unit.unwrap();
    world.set_order(hero, crate::game::UnitOrder::Stand);
    world.set_order(foe, crate::game::UnitOrder::Stand);
    world.transform.get_mut(hero).unwrap().pos = Vec2::from_ints(9000, 9000);
    world.transform.get_mut(hero).unwrap().facing = bota_proto::Angle::default();
    world.transform.get_mut(foe).unwrap().pos = Vec2::from_ints(9500, 9000);
    set_level_and_skills(&mut world, hero, 18, [1, 0, 0, 3]);
    world.settle();
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::None,
        },
    );
    assert!(has_effect(&world, hero, EffectId::NYX_VENDETTA));

    for autocast in [false, true] {
        let mut world = world.clone();
        let target = Target::Unit(wire_id(foe));
        let orb = AbilitySlot(0);
        let order = if autocast {
            order_for(&mut world, 0, Order::ToggleAuto { slot: orb });
            Order::Attack { target }
        } else {
            Order::Cast { slot: orb, target }
        };
        order_for(&mut world, 0, order);
        for _ in 0..25 {
            world.step();
            if has_effect(&world, foe, EffectId::NYX_VENDETTA_BREAK) {
                break;
            }
        }
        assert!(has_effect(&world, foe, EffectId::NYX_VENDETTA_BREAK));
        assert!(has_effect(&world, foe, EffectId::VIPER_POISON_ATTACK_SLOW));
    }
}

#[test]
fn slark_essence_shift_and_barracuda_decoupled_in_ability_draft() {
    // Seat 0: Axe body drafting Slark's DARK_PACT, POUNCE, SALTWATER_SHIV, and SHADOW_DANCE
    //         (does NOT have Slark's innate ESSENCE_SHIFT, DOES have SHADOW_DANCE Barracuda).
    // Seat 1: Slark body drafting Lion's EARTH_SPIKE, HEX, MANA_DRAIN, and FINGER_OF_DEATH
    //         (does NOT have DARK_PACT or SHADOW_DANCE, DOES have Slark's innate ESSENCE_SHIFT).
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::AXE,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::SLARK,
        },
    ];
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::DARK_PACT,
                AbilityId::POUNCE,
                AbilityId::SALTWATER_SHIV,
            ],
            AbilityId::SHADOW_DANCE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::MANA_DRAIN,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
    ];
    let cfg = ad_match_config(picks, true);
    let mut world = World::new_ability_draft(&cfg, &kits).expect("AD world");
    let axe = world.seats[0].unit.unwrap();
    let slark = world.seats[1].unit.unwrap();
    set_level_and_skills(&mut world, axe, 6, [1, 1, 1, 1]);
    set_level_and_skills(&mut world, slark, 6, [1, 1, 1, 1]);

    // (a) Axe attacks Slark: Axe has DARK_PACT & SHADOW_DANCE but NOT ESSENCE_SHIFT -> 0 Essence Shift stacks!
    world.on_attack_landed_slark(axe, slark);
    assert!(
        !world.has_effect(axe, EffectId::ESSENCE_SHIFT_BUFF),
        "non-Slark hero drafting Dark Pact / Shadow Dance must not steal Essence Shift"
    );
    assert!(!world.has_effect(slark, EffectId::ESSENCE_SHIFT_DEBUFF));

    // (b) Slark attacks Axe: Slark has neither DARK_PACT nor SHADOW_DANCE, but has innate ESSENCE_SHIFT!
    world.on_attack_landed_slark(slark, axe);
    assert!(
        world.has_effect(slark, EffectId::ESSENCE_SHIFT_BUFF),
        "Slark body without Dark Pact / Shadow Dance must still trigger innate Essence Shift"
    );
    assert!(world.has_effect(axe, EffectId::ESSENCE_SHIFT_DEBUFF));

    // (c) Neutral damage on Axe (who drafted SHADOW_DANCE) disables Axe's Barracuda passive!
    let neutral_creep = world.spawn_hero(
        Team::Neutral,
        Vec2::from_ints(5000, 5000),
        SlotId(9),
        HeroId::AXE,
    );
    world.push_hit(
        Some(neutral_creep),
        axe,
        50,
        bota_proto::DamageKind::Physical,
        None,
    );
    step_ticks(&mut world, 1);
    assert!(
        world.slark.barracuda_mut(axe).neutral_disable_ticks > 0,
        "neutral damage must disable Barracuda on any hero who drafted Shadow Dance"
    );
}

#[test]
fn auto_ability_draft_replaces_cfg_picks_with_drafted_hero_bodies() {
    let initial_picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let mut cfg = ad_match_config(initial_picks, true);

    // Run independent session with the same RNG to know the expected drafted hero bodies.
    let mut expected_rng = cfg.rng();
    let seats = vec![(SlotId(0), Team::Radiant), (SlotId(1), Team::Dire)];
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

    let world = World::new_ability_draft(&cfg, &kits).expect("AD world from auto draft");
    assert_eq!(world.seats[0].hero, expected_picks[0].hero);
    assert_eq!(world.seats[1].hero, expected_picks[1].hero);
    assert_eq!(cfg.info().picks, expected_picks);
}

#[test]
fn unlearn_abilities_cheat_does_not_double_award_ad_talent_gold_and_requiem_death_fallback() {
    // Seat 0: Axe with Lion's kit (unowned Axe ability talents)
    // Seat 1: Crystal Maiden with Requiem of Souls (no Necromastery, 0 souls)
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::AXE,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::CRYSTAL_MAIDEN,
        },
    ];
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::MANA_DRAIN,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::CRYSTAL_NOVA,
                AbilityId::FROSTBITE,
                AbilityId::BRILLIANCE_AURA,
            ],
            AbilityId::REQUIEM,
        ),
    ];
    let cfg = ad_match_config(picks, true);
    let mut world = World::new_ability_draft(&cfg, &kits).expect("AD world");
    let axe = world.seats[0].unit.unwrap();
    let cm = world.seats[1].unit.unwrap();
    world.level.insert(axe, Level(25));

    let foreign_owned = [
        AbilityId::EARTH_SPIKE,
        AbilityId::HEX,
        AbilityId::MANA_DRAIN,
        AbilityId::FINGER_OF_DEATH,
        AbilityId::ONE_MAN_ARMY,
    ];
    let mut chosen_slots = [TalentSlot(0); 4];
    for tier in 0..4u8 {
        chosen_slots[usize::from(tier)] = [TalentSlot(tier * 2), TalentSlot(tier * 2 + 1)]
            .into_iter()
            .find(|&s| !talent_slot_applies_to_abilities(HeroId::AXE, s, &foreign_owned))
            .unwrap();
    }

    let start_gold = world.seats[0].gold;
    for &slot in &chosen_slots {
        assert!(world.learn_talent(axe, slot));
    }
    assert_eq!(AD_TALENT_GOLD, [250, 500, 750, 1250]);
    let total_bonus: i32 = TALENT_FALLBACK_GOLD.iter().sum();
    assert_eq!(total_bonus, 2750);
    assert_eq!(world.seats[0].gold, start_gold + total_bonus);

    // At Level 30 (levels 27..=30 unlock the opposite talent column), learning an inapplicable
    // opposite-column talent must also award its tier's fallback gold once (`1u8 << slot.0`)!
    world.level.insert(axe, Level(30));
    let mut opposite_unowned = Vec::new();
    for tier in 0..4u8 {
        let primary = chosen_slots[usize::from(tier)];
        let opposite = TalentSlot(primary.0 ^ 1);
        let gold_before_opp = world.seats[0].gold;
        assert!(world.learn_talent(axe, opposite));
        if !talent_slot_applies_to_abilities(HeroId::AXE, opposite, &foreign_owned) {
            assert_eq!(
                world.seats[0].gold - gold_before_opp,
                TALENT_FALLBACK_GOLD[usize::from(tier)],
                "opposite-column unowned talent at L27-30 must award tier {tier} fallback gold once"
            );
            opposite_unowned.push(opposite);
        } else {
            assert_eq!(world.seats[0].gold, gold_before_opp);
        }
    }
    assert!(
        !opposite_unowned.is_empty(),
        "Axe must have at least one tier where both L and R talents are ability-specific"
    );

    // Execute Cheat::UnlearnAbilities and re-learn ALL 8 slots (both primary and opposite column)
    // -> must award +0 additional gold!
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::UnlearnAbilities,
        },
    );
    let gold_after_unlearn = world.seats[0].gold;
    for &slot in &chosen_slots {
        assert!(world.learn_talent(axe, slot));
    }
    for tier in 0..4u8 {
        let opposite = TalentSlot(chosen_slots[usize::from(tier)].0 ^ 1);
        assert!(world.learn_talent(axe, opposite));
    }
    assert_eq!(
        world.seats[0].gold, gold_after_unlearn,
        "re-learning primary or opposite-column talents after Cheat::UnlearnAbilities must not double-award AD fallback gold"
    );

    // Execute Cheat::ResetHero -> resets seat gold to STARTING_GOLD and clears the paid bitmask.
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    let reset_axe = world.seats[0].unit.unwrap();
    world.level.insert(reset_axe, Level(25));
    let gold_after_reset = world.seats[0].gold;
    assert!(world.learn_talent(reset_axe, chosen_slots[0]));
    assert_eq!(
        world.seats[0].gold - gold_after_reset,
        TALENT_FALLBACK_GOLD[0],
        "Cheat::ResetHero must clear the seat's talent_gold_paid mask along with resetting gold"
    );

    // P2 #7: Requiem on death without Necromastery (0 souls) on Crystal Maiden releases death lines!
    set_level_and_skills(&mut world, cm, 6, [1, 1, 1, 1]);
    assert_eq!(world.souls_of(cm), 0);
    assert!(!world.gathers_souls(cm));
    world.requiem_on_death(cm);
    let active_lines = world
        .entities
        .iter()
        .filter(|&e| world.requiem_line.contains(e))
        .count();
    assert!(
        active_lines > 0,
        "requiem_on_death in AD without Necromastery must release fallback death lines"
    );
}

fn draft_basic_on_wyvern(
    hero: HeroId,
    foreign_slot: usize,
) -> (World, crate::game::Entity, crate::game::Entity) {
    let mut wyvern_kit = draftable_kit(HeroId::WINTER_WYVERN).expect("wyvern draft kit");
    let mut foreign_kit = draftable_kit(hero).expect("foreign draft kit");
    std::mem::swap(
        &mut wyvern_kit.basics[0],
        &mut foreign_kit.basics[foreign_slot],
    );
    let picks = [(HeroId::WINTER_WYVERN, Team::Radiant), (hero, Team::Dire)]
        .into_iter()
        .enumerate()
        .map(|(index, (hero, team))| Pick {
            slot: SlotId(index as u8),
            hero,
            team,
        })
        .collect();
    let kits = [
        DraftedKit::from_picks(SlotId(0), wyvern_kit.basics, wyvern_kit.ultimate),
        DraftedKit::from_picks(SlotId(1), foreign_kit.basics, foreign_kit.ultimate),
    ];
    let mut world = World::new_ability_draft(&ad_match_config(picks, false), &kits)
        .expect("drafted basic on Wyvern");
    let wyvern = world.seats[0].unit.expect("wyvern");
    let foe = world.seats[1].unit.expect("enemy hero");
    let pos = Vec2::from_ints(9000, 9000);
    world
        .transform
        .get_mut(wyvern)
        .expect("wyvern position")
        .pos = pos;
    world.transform.get_mut(foe).expect("enemy position").pos = pos + Vec2::from_ints(400, 0);
    world.all_vision = true;
    world.settle();
    set_level_and_skills(&mut world, wyvern, 7, [4]);
    world.clock_shift.game = world.schedule().horn + 600 * bota_core::rules::TICKS_PER_SECOND;
    step_ticks(&mut world, 1);
    order_for(
        &mut world,
        0,
        Order::ConsumeEdda {
            slot: AbilitySlot(0),
        },
    );

    (world, wyvern, foe)
}

#[test]
fn edda_upgrades_a_drafted_basic_and_scales_its_level_five_cast() {
    use crate::game::TrackingPayload;

    let (mut world, wyvern, foe) = draft_basic_on_wyvern(HeroId::SKYWRATH_MAGE, 0);
    assert_eq!(world.carried_level(wyvern, AbilityId::ARCANE_BOLT), 5);
    let projected = world.view(Team::Radiant);
    assert_eq!(
        projected.unit(wire_id(wyvern)).expect("wyvern").abilities[0].max_level,
        5
    );
    world.fill_pools(wyvern);
    let mana = world.mana.get(wyvern).expect("mana").mana;
    assert!(world.begin_ability(wyvern, AbilitySlot(0), Target::Unit(wire_id(foe))));
    let bolt = world
        .entities
        .iter()
        .find_map(|unit| match world.tracking.get(unit)?.payload {
            TrackingPayload::SpellHit {
                ability: AbilityId::ARCANE_BOLT,
                damage,
                ..
            } => Some(damage),
            _ => None,
        });
    let intelligence = world
        .stats
        .get(wyvern)
        .expect("stats")
        .attributes
        .intelligence
        .to_int();
    assert_eq!(bolt, Some(165 + intelligence * 3 / 2));
    assert_eq!(
        world.abilities.get(wyvern).expect("book").slots[0].cooldown,
        45
    );
    assert_eq!(
        world.mana.get(wyvern).expect("mana").mana,
        mana - bota_proto::Fixed::from_int(70)
    );
}

#[test]
fn edda_scales_legacy_drafted_earth_spike_damage_and_stun() {
    use crate::game::WavePayload;

    let (mut world, wyvern, foe) = draft_basic_on_wyvern(HeroId::LION, 0);
    assert_eq!(world.carried_level(wyvern, AbilityId::EARTH_SPIKE), 5);
    world.fill_pools(wyvern);
    assert!(world.begin_ability(wyvern, AbilitySlot(0), Target::Unit(wire_id(foe))));
    let spike = world
        .entities
        .iter()
        .find_map(|unit| match world.ground_wave.get(unit)?.payload {
            WavePayload::EarthSpike {
                damage, stun_ticks, ..
            } => Some((damage, stun_ticks)),
            _ => None,
        });
    let damage = bota_core::rules::EARTH_SPIKE_DAMAGE;
    let stun = bota_core::rules::EARTH_SPIKE_STUN_TICKS;
    assert_eq!(
        spike,
        Some((
            damage[3] + (damage[3] - damage[2]) / 2,
            stun[3] + (stun[3] - stun[2]) / 2
        ))
    );
}

#[test]
fn edda_casts_a_drafted_basic_with_a_fractional_special() {
    let (mut world, wyvern, _) = draft_basic_on_wyvern(HeroId::AXE, 0);
    assert_eq!(world.carried_level(wyvern, AbilityId::BERSERKERS_CALL), 5);
    let armor = world.stats.get(wyvern).expect("stats").armor;
    world.fill_pools(wyvern);
    assert!(world.begin_ability(wyvern, AbilitySlot(0), Target::None));
    assert_eq!(
        world.stats.get(wyvern).expect("buffed stats").armor - armor,
        bota_proto::Fixed::from_int(15)
    );
}

fn wire_ability_slot(
    world: &World,
    team: Team,
    unit: crate::game::Entity,
    ability: AbilityId,
) -> AbilitySlot {
    let snapshot = bota_proto::ServerMsg::Snapshot {
        view: world.view(team),
    };
    let frame = bota_proto::encode_frame_to_vec(&snapshot).unwrap();
    let bota_proto::ServerMsg::Snapshot { view } =
        bota_proto::decode_payload(&frame[bota_proto::LEN_PREFIX..]).unwrap()
    else {
        panic!("snapshot");
    };
    let hero = view
        .units
        .iter()
        .find(|entry| entry.id == wire_id(unit))
        .unwrap();
    assert!(hero.abilities.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS);
    AbilitySlot(
        hero.abilities
            .iter()
            .position(|held| held.id == ability)
            .unwrap() as u8,
    )
}

#[test]
fn mixed_weaver_shadow_demon_draft_routes_compacted_wire_slots_to_the_book() {
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::WEAVER,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::SHADOW_DEMON,
        },
    ];
    let kits = [
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::SHADOW_POISON,
                AbilityId::LIGHTNING_BOLT,
                AbilityId::FROSTBITE,
            ],
            AbilityId::TIME_LAPSE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::THE_SWARM,
                AbilityId::SHUKUCHI,
                AbilityId::GEMINATE_ATTACK,
            ],
            AbilityId::DEMONIC_PURGE,
        ),
    ];
    let mut world = World::new_ability_draft(&ad_match_config(picks, true), &kits).unwrap();
    let weaver = world.seats[0].unit.unwrap();
    let demon = world.seats[1].unit.unwrap();
    world.level.insert(weaver, Level(18));
    world.seats[0].upgrades.shard = true;
    world.settle();
    assert!(
        world
            .abilities
            .get(weaver)
            .unwrap()
            .slots
            .iter()
            .all(|held| held.id != AbilityId::SHADOW_POISON_RELEASE)
    );
    for _ in 0..4 {
        order_for(
            &mut world,
            0,
            Order::Learn {
                slot: AbilitySlot(0),
            },
        );
    }
    assert_eq!(world.carried_level(weaver, AbilityId::SHADOW_POISON), 4);
    assert_eq!(world.points_spent(weaver), 4);

    let clone = wire_ability_slot(&world, Team::Radiant, weaver, AbilityId::CRYSTAL_CLONE);
    assert_ne!(world.ability_in(weaver, clone), AbilityId::CRYSTAL_CLONE);
    let at = world.pos(weaver).unwrap() + Vec2::from_ints(150, 0);
    let cast = Order::Cast {
        slot: clone,
        target: Target::Pos(at),
    };
    assert_eq!(world.validate_order(SlotId(0), None, &cast), Ok(()));
    order_for(&mut world, 0, cast);
    world.seats[0].upgrades.scepter_blessing = true;
    world.settle();
    step_ticks(&mut world, 35);
    assert!(
        world
            .entities
            .iter()
            .any(|unit| world.is_crystal_clone_entity(unit))
    );

    for _ in 0..3 {
        order_for(
            &mut world,
            0,
            Order::Learn {
                slot: AbilitySlot(3),
            },
        );
    }
    assert_eq!(world.carried_level(weaver, AbilityId::TIME_LAPSE_ALLY), 3);
    assert_eq!(world.points_spent(weaver), 7);
    let ally = wire_ability_slot(&world, Team::Radiant, weaver, AbilityId::TIME_LAPSE_ALLY);
    let cast = Order::Cast {
        slot: ally,
        target: Target::Unit(wire_id(weaver)),
    };
    assert_eq!(world.validate_order(SlotId(0), None, &cast), Ok(()));
    order_for(&mut world, 0, cast);
    step_ticks(&mut world, 15);
    let book = world.abilities.get(weaver).unwrap();
    let cooldown = |id| {
        book.slots
            .iter()
            .find(|held| held.id == id)
            .unwrap()
            .cooldown
    };
    assert!(cooldown(AbilityId::TIME_LAPSE) > 0);
    assert_eq!(
        cooldown(AbilityId::TIME_LAPSE_ALLY),
        cooldown(AbilityId::TIME_LAPSE)
    );

    let geminate = wire_ability_slot(&world, Team::Dire, demon, AbilityId::GEMINATE_ATTACK);
    order_for(&mut world, 1, Order::Learn { slot: geminate });
    order_for(&mut world, 1, Order::ToggleAuto { slot: geminate });
    assert!(world.ability_auto_cast(demon, AbilityId::GEMINATE_ATTACK));
}

#[test]
fn drafted_shadow_poison_releases_into_disruption_when_autocast_turns_off() {
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::WEAVER,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::SVEN,
        },
    ];
    let kit = DraftedKit::from_picks(
        SlotId(0),
        [
            AbilityId::SHADOW_POISON,
            AbilityId::DISRUPTION,
            AbilityId::FROSTBITE,
        ],
        AbilityId::TIME_LAPSE,
    );
    let foe_kit = DraftedKit::from_picks(
        SlotId(1),
        [
            AbilityId::STORM_BOLT,
            AbilityId::GREAT_CLEAVE,
            AbilityId::WARCRY,
        ],
        AbilityId::GODS_STRENGTH,
    );
    let mut world =
        World::new_ability_draft(&ad_match_config(picks, true), &[kit, foe_kit]).unwrap();
    let caster = world.seats[0].unit.unwrap();
    let target = world.seats[1].unit.unwrap();
    world.level.insert(caster, Level(18));
    for slot in [AbilitySlot(0), AbilitySlot(1)] {
        order_for(&mut world, 0, Order::Learn { slot });
    }
    let at = world.pos(caster).unwrap() + Vec2::from_ints(200, 0);
    world.transform.get_mut(target).unwrap().pos = at;
    world.settle();
    assert!(world.begin_ability(caster, AbilitySlot(1), Target::Unit(wire_id(target))));
    world.wtf = true;
    let toggle = Order::ToggleAuto {
        slot: AbilitySlot(0),
    };
    for _ in 0..2 {
        assert!(world.begin_ability(caster, AbilitySlot(0), Target::Pos(at)));
        step_ticks(&mut world, 12);
        assert!(world.is_out_of_world(target));
        assert!(has_effect(
            &world,
            target,
            EffectId::SHADOW_DEMON_SHADOW_POISON
        ));
        assert!(world.ability_auto_cast(caster, AbilityId::SHADOW_POISON));
        let hp = world.health.get(target).unwrap().hp;
        assert_eq!(world.validate_order(SlotId(0), None, &toggle), Ok(()));
        order_for(&mut world, 0, toggle);
        world.step();
        assert!(!world.ability_auto_cast(caster, AbilityId::SHADOW_POISON));
        assert!(!has_effect(
            &world,
            target,
            EffectId::SHADOW_DEMON_SHADOW_POISON
        ));
        assert!(world.is_out_of_world(target));
        assert!(world.health.get(target).unwrap().hp < hp);
    }
}

#[test]
fn wave_17a_upgrades_keep_ad_cast_and_learn_slots_stable_through_loss() {
    use AbilityId as Ab;

    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::FACELESS_VOID,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::AXE,
        },
    ];
    let base = [Ab::RAZE_NEAR, Ab::TIME_WALK, Ab::LIGHTNING_BOLT];
    let kits = [
        DraftedKit::from_picks(SlotId(0), base, Ab::WRATH_OF_NATURE),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
    ];
    let mut world = World::new_ability_draft(&ad_match_config(picks, true), &kits).unwrap();
    let hero = world.seats[0].unit.unwrap();
    set_level_and_skills(&mut world, hero, 30, [1, 1, 1, 1]);
    world.cheats = true;
    world.wtf = true;
    world.transform.get_mut(hero).unwrap().pos = Vec2::from_ints(9000, 9000);
    world.settle();
    let origin = world.pos(hero).unwrap();
    let initial = projected_abilities(&world, hero);
    let time_walk_slot = projected_slot(&world, hero, Ab::TIME_WALK);
    let wrath_slot = projected_slot(&world, hero, Ab::WRATH_OF_NATURE);

    world.seats[0].upgrades.shard = true;
    world.seats[0].upgrades.scepter_blessing = true;
    world.sync_shard_abilities();
    assert_eq!(world.carried_level(hero, Ab::CURSE_OF_THE_FOREST), 1);
    let upgraded = projected_abilities(&world, hero);
    assert_eq!(&upgraded[..initial.len()], &initial);
    assert!(upgraded.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS);
    let nimbus = Order::Cast {
        slot: projected_slot(&world, hero, Ab::NIMBUS),
        target: Target::Pos(origin + Vec2::from_ints(0, 400)),
    };
    assert_eq!(world.validate_order(SlotId(0), None, &nimbus), Ok(()));
    order_for(&mut world, 0, nimbus);
    step_ticks(&mut world, 20);
    assert!(
        world
            .timed_summons
            .iter()
            .any(|s| s.owner == hero && s.ability == Ab::NIMBUS)
    );

    let time_walk = Order::Cast {
        slot: time_walk_slot,
        target: Target::Pos(origin + Vec2::from_ints(400, 0)),
    };
    assert_eq!(world.validate_order(SlotId(0), None, &time_walk), Ok(()));
    crate::game::tests::hero_harness::face_toward(
        &mut world,
        hero,
        origin + Vec2::from_ints(400, 0),
    );
    order_for(&mut world, 0, time_walk);
    step_ticks(&mut world, 16);
    assert_eq!(
        projected_slot(&world, hero, Ab::TIME_WALK_REVERSE),
        time_walk_slot
    );
    assert_eq!(
        projected_slot(&world, hero, Ab::WRATH_OF_NATURE),
        wrath_slot
    );
    order_for(
        &mut world,
        0,
        Order::Learn {
            slot: time_walk_slot,
        },
    );
    assert_eq!(world.carried_level(hero, Ab::TIME_WALK), 2);

    let reverse = Order::Cast {
        slot: time_walk_slot,
        target: Target::None,
    };
    assert_eq!(world.validate_order(SlotId(0), None, &reverse), Ok(()));
    order_for(&mut world, 0, reverse);
    step_ticks(&mut world, 8);
    assert!(
        world
            .pos(hero)
            .unwrap()
            .within(origin, bota_proto::Fixed::from_int(50))
    );
    assert_eq!(projected_slot(&world, hero, Ab::TIME_WALK), time_walk_slot);

    crate::game::tests::hero_harness::face_toward(
        &mut world,
        hero,
        origin + Vec2::from_ints(400, 0),
    );
    order_for(&mut world, 0, time_walk);
    step_ticks(&mut world, 16);
    assert_eq!(
        projected_slot(&world, hero, Ab::TIME_WALK_REVERSE),
        time_walk_slot
    );
    world.seats[0].upgrades.shard = false;
    world.seats[0].upgrades.scepter_blessing = false;
    world.sync_shard_abilities();
    assert_eq!(world.carried_level(hero, Ab::CURSE_OF_THE_FOREST), 0);
    assert_eq!(world.carried_level(hero, Ab::TIME_WALK_REVERSE), 0);
    assert_eq!(projected_abilities(&world, hero), initial);
    assert!(world.validate_order(SlotId(0), None, &reverse).is_err());
    order_for(&mut world, 0, Order::Learn { slot: wrath_slot });
    assert_eq!(world.carried_level(hero, Ab::WRATH_OF_NATURE), 2);
}

#[test]
fn ad_backtrack_talent_pays_gold_only_without_time_walk() {
    use AbilityId as Ab;

    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::FACELESS_VOID,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::FACELESS_VOID,
        },
    ];
    let kits = [
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::TIME_WALK, Ab::TIME_DILATION, Ab::TIME_LOCK],
            Ab::CHRONOSPHERE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
    ];
    let mut world = World::new_ability_draft(&ad_match_config(picks, true), &kits).unwrap();
    for (index, expected_gold) in [0, TALENT_FALLBACK_GOLD[3]].into_iter().enumerate() {
        let hero = world.seats[index].unit.unwrap();
        let foe = world.seats[1 - index].unit.unwrap();
        world.level.insert(hero, Level(25));
        let before_gold = world.seats[index].gold;
        assert!(world.learn_talent(hero, TalentSlot(7)));
        assert_eq!(world.seats[index].gold - before_gold, expected_gold);
        let mut negated = 0;
        for _ in 0..30 {
            world.fill_pools(hero);
            let hp = world.health.get(hero).unwrap().hp;
            world.push_piercing_spell_hit(
                Some(foe),
                Ab::TIME_DILATION,
                hero,
                100,
                bota_proto::DamageKind::Pure,
                bota_core::rules::NOMINAL_BP,
            );
            world.step();
            negated += usize::from(world.health.get(hero).unwrap().hp == hp);
        }
        if expected_gold == 0 {
            assert!((1..30).contains(&negated));
        } else {
            assert_eq!(negated, 0);
        }
    }
}

#[test]
fn drafted_razes_blur_and_linked_cast_fit_and_address_the_displayed_cells() {
    let (mut world, cfg) = spectre_bane_draft(
        [
            AbilityId::RAZE_NEAR,
            AbilityId::SHADOW_STEP,
            AbilityId::NIGHTMARE,
        ],
        AbilityId::HAUNT,
    );
    let hero = world.seats[0].unit.unwrap();
    let view = world.view_full();
    let bar = &view.unit(wire_id(hero)).unwrap().abilities;
    assert_eq!(bar.len(), bota_proto::game_limits::MAX_ABILITY_SLOTS);
    for id in [
        AbilityId::RAZE_MID,
        AbilityId::RAZE_FAR,
        AbilityId::BLUR,
        AbilityId::REALITY,
    ] {
        assert!(bar.iter().any(|ability| ability.id == id));
    }
    let foe = put_draft_foe_to_sleep(&mut world, hero);
    let end = projected_address(&world, hero, AbilityId::NIGHTMARE_END);
    assert_eq!(end, AbilitySlot(2));
    let mut line = DelayLine::new(&cfg, &[]).unwrap();
    line.give(&world, draft_end_order(end), None).unwrap();
    let mut refused = Vec::new();
    let (applied, _) = line.advance(&mut world, &mut refused);
    assert_eq!(applied.len(), 1);
    assert!(refused.is_empty());
    assert!(!world.has_effect(foe, EffectId::BANE_NIGHTMARE));
}

#[test]
fn draft_cast_stays_bound_across_slot_changes_in_both_order_queues() {
    let (mut world, cfg) = spectre_bane_draft(
        [
            AbilityId::BRAIN_SAP,
            AbilityId::SHADOW_STEP,
            AbilityId::NIGHTMARE,
        ],
        AbilityId::HAUNT,
    );
    let hero = world.seats[0].unit.unwrap();
    let foe = put_draft_foe_to_sleep(&mut world, hero);
    let original = projected_address(&world, hero, AbilityId::NIGHTMARE_END);
    let away = world.pos(hero).unwrap() + Vec2::from_ints(-240, 0);
    order_for(
        &mut world,
        0,
        Order::Move {
            target: Target::Pos(away),
        },
    );

    let mut line = DelayLine::new(&cfg, &[OrderDelay { base: 3, jitter: 0 }]).unwrap();
    line.give(&world, draft_end_order(original), None).unwrap();
    toggle_draft_upgrade(&mut world, true);
    let upgraded = projected_address(&world, hero, AbilityId::NIGHTMARE_END);
    assert_ne!(upgraded, original);
    assert_eq!(
        projected_address(&world, hero, AbilityId::FAN_OF_KNIVES),
        original
    );

    let mut refused = Vec::new();
    for _ in 0..3 {
        let _ = line.advance(&mut world, &mut refused);
    }
    assert!(refused.is_empty());
    assert_eq!(
        world.view_full().unit(wire_id(hero)).unwrap().queue,
        [draft_end_order(upgraded).order],
    );

    toggle_draft_upgrade(&mut world, true);
    assert_eq!(
        projected_address(&world, hero, AbilityId::NIGHTMARE_END),
        original
    );
    assert_eq!(
        world.view_full().unit(wire_id(hero)).unwrap().queue,
        [draft_end_order(original).order],
    );
    toggle_draft_upgrade(&mut world, false);
    assert_eq!(
        projected_address(&world, hero, AbilityId::NIGHTMARE_END),
        original
    );
    assert!(!projected_abilities(&world, hero).contains(&AbilityId::FAN_OF_KNIVES));
    for _ in 0..60 {
        let _ = line.advance(&mut world, &mut refused);
    }
    assert!(!world.has_effect(foe, EffectId::BANE_NIGHTMARE));
    assert!(refused.is_empty());
}

fn put_draft_foe_to_sleep(world: &mut World, hero: crate::game::Entity) -> crate::game::Entity {
    let foe = world.seats[1].unit.unwrap();
    let nightmare = projected_address(world, hero, AbilityId::NIGHTMARE);
    order_for(
        world,
        0,
        Order::Cast {
            slot: nightmare,
            target: Target::Unit(wire_id(foe)),
        },
    );
    step_ticks(world, 18);
    assert!(world.has_effect(foe, EffectId::BANE_NIGHTMARE));
    foe
}

fn draft_end_order(slot: AbilitySlot) -> Command {
    Command {
        slot: SlotId(0),
        unit: None,
        seq: 1,
        queue: true,
        order: Order::Cast {
            slot,
            target: Target::None,
        },
    }
}

fn toggle_draft_upgrade(world: &mut World, scepter: bool) {
    order_for(
        world,
        0,
        Order::Cheat {
            cheat: Cheat::ToggleUpgrade { scepter },
        },
    );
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
    AbilitySlot(position as u8)
}

fn spectre_bane_draft(basics: [AbilityId; 3], ultimate: AbilityId) -> (World, MatchConfig) {
    let cfg = ad_match_config(
        vec![
            Pick {
                slot: SlotId(0),
                hero: HeroId::PHANTOM_ASSASSIN,
                team: Team::Radiant,
            },
            Pick {
                slot: SlotId(1),
                hero: HeroId::AXE,
                team: Team::Dire,
            },
        ],
        true,
    );
    let kits = [
        DraftedKit::from_picks(SlotId(0), basics, ultimate),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::MANA_DRAIN,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
    ];
    let mut world = World::new_ability_draft(&cfg, &kits).expect("draft world");
    world.all_vision = true;
    let hero = world.seats[0].unit.unwrap();
    world.level.insert(hero, Level(30));
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::MaxAbilities,
        },
    );
    for slot in 0..=1_u8 {
        order_for(
            &mut world,
            slot,
            Order::Cheat {
                cheat: Cheat::Teleport {
                    at: Vec2::from_ints(9000 + 300 * i32::from(slot), 9000),
                },
            },
        );
    }
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::RefreshHero {
                spells: true,
                health: true,
            },
        },
    );
    (world, cfg)
}

#[test]
fn draft_reserves_projection_slot_and_resolves_past_inactive_upgrade() {
    let cfg = ad_match_config(
        vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::AXE,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Dire,
                hero: HeroId::LION,
            },
        ],
        true,
    );
    let mut kits = [
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::RAZE_NEAR,
                AbilityId::ILLUSORY_ORB,
                AbilityId::MELD,
            ],
            AbilityId::PSIONIC_TRAP,
        ),
        DraftedKit::new(SlotId(1), vec![AbilityId::HEX]),
    ];
    assert_eq!(
        World::new_ability_draft(&cfg, &kits).err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::AbilitySlotBudget {
                slot: SlotId(0),
                count: 9
            },
        }),
    );

    kits[0].abilities[0] = AbilityId::FROSTBITE;
    let mut world = World::new_ability_draft(&cfg, &kits).expect("eight-slot draft");
    let hero = world.seats[0].unit.expect("drafted hero");
    world.seats[0].upgrades.scepter_blessing = true;
    world.refresh_stats();
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::MaxAbilities,
        },
    );

    let view = world.view_full();
    let abilities = &view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(hero))
        .unwrap()
        .abilities;
    assert!(
        !abilities
            .iter()
            .any(|ability| ability.id == AbilityId::CRYSTAL_CLONE)
    );
    let projection = abilities
        .iter()
        .position(|ability| ability.id == AbilityId::PSIONIC_PROJECTION)
        .unwrap();
    let destination = world.pos(hero).unwrap() + Vec2::from_ints(220, 0);
    assert!(world.cast_psionic_trap(hero, 0, Target::Pos(destination)));
    let cast = Order::Cast {
        slot: AbilitySlot(projection as u8),
        target: Target::Pos(destination),
    };
    let book_order = world.map_ability_order(hero, cast, true).unwrap();
    assert_ne!(
        book_order, cast,
        "the inactive Shard grant is skipped in the view"
    );
    for (slot, ability) in abilities.iter().enumerate() {
        let order = Order::Learn {
            slot: AbilitySlot(slot as u8),
        };
        let Order::Learn { slot } = world.map_ability_order(hero, order, true).unwrap() else {
            unreachable!();
        };
        assert_eq!(world.ability_in(hero, slot), ability.id);
    }
    world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: None,
        order: cast,
        queue: false,
        seq: 1,
    }]);
    assert!(world.refused.is_empty());
    step_ticks(&mut world, 100);
    assert!(
        world.templar_assassin.traps.is_empty(),
        "the wire slot cast Projection"
    );
}

fn rng_drawing_heroes(seed: &[u8; 32], count: usize, required: &[HeroId]) -> MatchRng {
    let base: Vec<HeroId> = bota_core::HEROES.iter().map(|h| h.id).collect();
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
    let seat = SlotId(0);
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
        (SlotId(0), Team::Radiant),
        (SlotId(1), Team::Dire),
        (SlotId(2), Team::Radiant),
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
            .submit_pick(SlotId(seat), choice)
            .expect("legal setup pick");
    }
    let seat = SlotId(1);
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
fn eyes_in_the_forest_casts_from_a_standard_slot_when_the_draft_bar_is_full() {
    let picks = vec![Pick {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::AXE,
    }];
    let kits = [DraftedKit::from_picks(
        SlotId(0),
        [
            AbilityId::RAZE_NEAR,
            AbilityId::DEATH_PULSE,
            AbilityId::BERSERKERS_CALL,
        ],
        AbilityId::OVERGROWTH,
    )];
    let cfg = ad_match_config(picks, true);
    let mut world = World::new_ability_draft(&cfg, &kits).expect("draft world");
    let hero = world.seats[0].unit.unwrap();
    let before = world.view(Team::Radiant);
    let before = before.unit(wire_id(hero)).unwrap();
    world.seats[0].upgrades.shard = true;
    world.sync_shard_abilities();
    let frame = bota_proto::encode_frame_to_vec(&world.view(Team::Radiant)).unwrap();
    let after: bota_proto::WorldView =
        bota_proto::decode_payload(&frame[bota_proto::LEN_PREFIX..]).unwrap();
    let bar = after.unit(wire_id(hero)).unwrap();
    assert_eq!(
        bar.abilities.len(),
        bota_proto::game_limits::MAX_ABILITY_SLOTS
    );
    for (shown, old) in bar.abilities.iter().zip(&before.abilities).take(6) {
        assert_eq!(shown.id, old.id);
    }
    assert!(
        bar.abilities
            .iter()
            .any(|held| held.id == AbilityId::OVERGROWTH)
    );
    let eyes = bar
        .abilities
        .iter()
        .position(|held| held.id == AbilityId::EYES_IN_THE_FOREST)
        .expect("Eyes is visible in the standard bar");
    let at = world.pos(hero).unwrap() + Vec2::from_ints(90, 0);
    world.trees.plant(at, world.tick + 500);
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(eyes as u8),
            target: Target::Pos(at),
        },
    );
    step_ticks(&mut world, 25);
    assert_eq!(world.treant.eyes[0].at, at);
}

#[test]
fn learn_orders_refuse_projection_end_and_shard_children_but_raise_all_three_razes() {
    let picks = vec![Pick {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::AXE,
    }];
    let kits = [DraftedKit::from_picks(
        SlotId(0),
        [
            AbilityId::RAZE_NEAR,
            AbilityId::DEATH_PULSE,
            AbilityId::BERSERKERS_CALL,
        ],
        AbilityId::NOTHL_PROJECTION,
    )];
    let mut world = World::new_ability_draft(&ad_match_config(picks, true), &kits).unwrap();
    let hero = world.seats[0].unit.unwrap();
    world.level.insert(hero, Level(20));
    world.seats[0].upgrades.shard = true;
    world.sync_shard_abilities();
    let index = |world: &World, id| {
        let view = world.view(Team::Radiant);
        let bar = &view.unit(wire_id(hero)).unwrap().abilities;
        AbilitySlot(bar.iter().position(|held| held.id == id).unwrap() as u8)
    };
    let book = world.abilities.get(hero).unwrap();
    let end = book
        .slots
        .iter()
        .position(|held| held.id == AbilityId::NOTHL_PROJECTION_END)
        .unwrap();
    assert!(!book.can_raise(end, 20));
    let id = AbilityId::DEATH_SEEKER;
    let slot = index(&world, id);
    let before = world.carried_level(hero, id);
    world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Learn { slot },
        queue: false,
        seq: 0,
    }]);
    assert_eq!(
        world.refused[0].reason,
        bota_proto::RejectReason::CannotLearn
    );
    assert_eq!(world.carried_level(hero, id), before);
    let slot = index(&world, AbilityId::RAZE_FAR);
    order_for(&mut world, 0, Order::Learn { slot });
    for id in [
        AbilityId::RAZE_NEAR,
        AbilityId::RAZE_MID,
        AbilityId::RAZE_FAR,
    ] {
        assert_eq!(world.carried_level(hero, id), 1);
    }
    let slot = index(&world, AbilityId::NOTHL_PROJECTION);
    order_for(&mut world, 0, Order::Learn { slot });
    assert_eq!(
        world.carried_level(hero, AbilityId::NOTHL_PROJECTION_END),
        1
    );
}
#[test]
fn drafted_enchantress_kit_uses_stable_projected_slots_with_both_upgrades() {
    use AbilityId as Ab;
    use bota_proto::game_limits::MAX_ABILITY_SLOTS;

    let mut cfg = ad_match_config(
        vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Dire,
                hero: HeroId::AXE,
            },
        ],
        true,
    );
    cfg.rules.objectives = bota_proto::ObjectiveSet::NONE;
    let kits = [
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::RAZE_NEAR, Ab::ENCHANT, Ab::ARC_LIGHTNING],
            Ab::UNTOUCHABLE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::FIRESTORM, Ab::PIT_OF_MALICE, Ab::ATROPHY_AURA],
            Ab::DARK_PORTAL,
        ),
    ];
    let mut over_budget = kits.clone();
    over_budget[0].abilities[2] = Ab::LIGHTNING_BOLT;
    over_budget[0].abilities[3] = Ab::THUNDERGODS_WRATH;
    assert_eq!(
        crate::game::validate_drafted_kits(&cfg.picks, &over_budget),
        Err(DraftKitError::AbilitySlotBudget {
            slot: SlotId(0),
            count: 9
        })
    );
    let mut world = World::new_ability_draft(&cfg, &kits).unwrap();
    world.all_vision = true;
    let hero = world.seats[0].unit.unwrap();
    let enemy = world.seats[1].unit.unwrap();
    let mid = Vec2::from_ints(9000, 9000);
    world.transform.get_mut(hero).unwrap().pos = mid;
    world.transform.get_mut(hero).unwrap().facing = bota_proto::Angle::default();
    world.transform.get_mut(enemy).unwrap().pos = mid + Vec2::from_ints(280, 0);
    world.set_order(enemy, crate::game::UnitOrder::Stand);
    set_level_and_skills(&mut world, hero, 30, [4, 4, 4, 2, 4, 4]);
    set_level_and_skills(&mut world, enemy, 30, [4, 4, 4, 3]);
    world.settle();
    let slots = |world: &World| {
        world
            .view(Team::Radiant)
            .unit(wire_id(hero))
            .unwrap()
            .abilities
            .iter()
            .enumerate()
            .map(|(index, held)| (held.id, AbilitySlot(index as u8)))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let initial = slots(&world);
    let parent_slot = initial[&Ab::UNTOUCHABLE];
    let reserved = world.abilities.get(hero).unwrap().slots.len();
    world.grant_upgrade_on(hero, bota_core::HeroUpgrade::Shard);
    world.sync_shard_abilities();
    let shard = slots(&world);
    assert_eq!(shard[&Ab::BUNNY_HOP], parent_slot);
    assert!(!shard.contains_key(&Ab::LITTLE_FRIENDS));
    world.grant_upgrade_on(hero, bota_core::HeroUpgrade::Scepter);
    world.sync_shard_abilities();
    let both = slots(&world);
    assert_eq!(both.len(), MAX_ABILITY_SLOTS);
    assert_eq!(world.abilities.get(hero).unwrap().slots.len(), reserved);
    for (id, slot) in initial
        .into_iter()
        .chain(shard)
        .filter(|(id, _)| !matches!(*id, Ab::UNTOUCHABLE | Ab::FLESH_HEAP | AbilityId(u16::MAX)))
    {
        assert_eq!(both[&id], slot);
    }
    let view = world.view(Team::Radiant);
    assert_eq!(
        view.unit(wire_id(hero)).unwrap().abilities[usize::from(parent_slot.0)].learnable,
        Some(true)
    );
    order_for(&mut world, 0, Order::Learn { slot: parent_slot });
    assert_eq!(world.carried_level(hero, Ab::UNTOUCHABLE), 3);

    let foe = Target::Unit(wire_id(enemy));
    for (id, target) in [
        (Ab::RAZE_NEAR, Target::None),
        (Ab::RAZE_MID, Target::None),
        (Ab::RAZE_FAR, Target::None),
        (Ab::ENCHANT, foe),
        (Ab::ARC_LIGHTNING, foe),
        (Ab::LITTLE_FRIENDS, foe),
        (Ab::LIGHTNING_HANDS, Target::None),
        (Ab::BUNNY_HOP, Target::None),
    ] {
        order_for(
            &mut world,
            0,
            Order::Cast {
                slot: both[&id],
                target,
            },
        );
        step_ticks(&mut world, 33);
        if id == Ab::LIGHTNING_HANDS {
            assert!(!world.ability_auto_cast(hero, id));
        } else {
            assert!(
                world
                    .abilities
                    .get(hero)
                    .unwrap()
                    .slots
                    .iter()
                    .find(|held| held.id == id)
                    .unwrap()
                    .cooldown
                    > 0,
                "{id:?} cast"
            );
        }
    }
}

fn ember_draft_fixture() -> (MatchConfig, Vec<DraftedKit>) {
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::EMBER_SPIRIT,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::AXE,
        },
    ];
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::RAZE_NEAR,
                AbilityId::FROSTBITE,
                AbilityId::ARC_LIGHTNING,
            ],
            AbilityId::FIRE_REMNANT,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::MANA_DRAIN,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
    ];
    let cfg = ad_match_config(picks, true);
    (cfg, kits)
}

#[test]
fn ember_draft_refuses_nine_simultaneous_commands() {
    let (cfg, kits) = ember_draft_fixture();
    assert_eq!(
        World::new_ability_draft(&cfg, &kits).err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::AbilitySlotBudget {
                slot: SlotId(0),
                count: 9
            },
        })
    );
}

#[test]
fn reserved_upgrade_commands_keep_their_indices_and_cast_from_the_bar() {
    let (cfg, mut kits) = ember_draft_fixture();
    kits[0].abilities[3] = AbilityId::CULLING_BLADE;
    let mut world = World::new_ability_draft(&cfg, &kits).unwrap();
    let hero = world.seats[0].unit.unwrap();
    let before = world.abilities.get(hero).unwrap().slots.clone();
    world.seats[0].upgrades.shard = true;
    world.sync_shard_abilities();
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::MaxAbilities,
        },
    );
    let book = world.abilities.get(hero).unwrap();
    assert!(
        before
            .iter()
            .zip(&book.slots)
            .all(|(old, new)| old.id == new.id)
    );

    let view = world.view(Team::Radiant);
    let body = view.unit(wire_id(hero)).unwrap();
    assert_eq!(
        body.abilities.len(),
        bota_proto::game_limits::MAX_ABILITY_SLOTS
    );
    for (id, target) in [
        (AbilityId::CRYSTAL_CLONE, Target::Pos(body.pos)),
        (AbilityId::LIGHTNING_HANDS, Target::None),
    ] {
        let index = before.iter().position(|held| held.id == id).unwrap();
        let display = body
            .abilities
            .iter()
            .position(|held| held.id == id)
            .unwrap();
        let slot = AbilitySlot(display as u8);
        let order = Order::Cast { slot, target };
        assert_eq!(
            world.map_ability_order(hero, order, true),
            Some(Order::Cast {
                slot: AbilitySlot(index as u8),
                target
            })
        );
        assert_eq!(
            world.validate_order(SlotId(0), None, &Order::Cast { slot, target }),
            Ok(()),
        );
    }
}

#[test]
fn freezing_field_cancel_overlays_the_parent_without_shifting_draft_slots() {
    let (cfg, mut kits) = ember_draft_fixture();
    kits[0].abilities = vec![
        AbilityId::RAZE_NEAR,
        AbilityId::DEATH_PULSE,
        AbilityId::FLAK_CANNON,
        AbilityId::FREEZING_FIELD,
    ];
    let mut world = World::new_ability_draft(&cfg, &kits).unwrap();
    let hero = world.seats[0].unit.unwrap();
    world.level.insert(hero, Level(30));
    assert!(world.learn(hero, 3));
    world.seats[0].upgrades.shard = true;
    world.sync_shard_abilities();

    let first = world
        .view(Team::Radiant)
        .unit(wire_id(hero))
        .unwrap()
        .abilities
        .clone();
    assert_eq!(first.len(), bota_proto::game_limits::MAX_ABILITY_SLOTS);
    assert_eq!(first[3].id, AbilityId::FREEZING_FIELD);
    assert!(world.freezing_field_begins(hero, Target::None).is_some());
    let active = world.view(Team::Radiant);
    let active = &active.unit(wire_id(hero)).unwrap().abilities;
    assert_eq!(active[3].id, AbilityId::FREEZING_FIELD_STOP);
    assert!(
        active
            .iter()
            .zip(&first)
            .enumerate()
            .all(|(index, (a, b))| index == 3 || a.id == b.id)
    );

    let order = Order::Cast {
        slot: AbilitySlot(3),
        target: Target::None,
    };
    assert_eq!(world.validate_order(SlotId(0), None, &order), Ok(()));
    order_for(&mut world, 0, order);
    assert!(!world.has_freezing_field(hero));
    assert_eq!(
        world
            .view(Team::Radiant)
            .unit(wire_id(hero))
            .unwrap()
            .abilities[3]
            .id,
        AbilityId::FREEZING_FIELD
    );
}

#[test]
fn manual_draft_book_appends_both_upgrade_grants_without_moving_existing_commands() {
    use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard};
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 300);
    let hero = fixture.hero;
    fixture.world.drafted_kits.enabled = true;
    let book = fixture.world.abilities.get_mut(hero).unwrap();
    book.slots[0].id = AbilityId::VIPER_STRIKE;
    book.slots[1].id = AbilityId::ARC_LIGHTNING;

    grant_shard(&mut fixture.world, hero);
    let before = fixture.world.view(Team::Radiant);
    let before = &before.unit(wire_id(hero)).unwrap().abilities;
    let lightning = before
        .iter()
        .position(|slot| slot.id == AbilityId::LIGHTNING_HANDS)
        .unwrap();
    assert_eq!(before[lightning].level, Some(1));
    grant_scepter(&mut fixture.world, hero);

    let after = fixture.world.view(Team::Radiant);
    let after = &after.unit(wire_id(hero)).unwrap().abilities;
    assert!(before.iter().zip(after).all(|(old, new)| old.id == new.id));
    assert_eq!(after[lightning].id, AbilityId::LIGHTNING_HANDS);
    assert!(
        after
            .iter()
            .any(|slot| slot.id == AbilityId::NOSE_DIVE && slot.level == Some(1))
    );
}

#[test]
fn drafted_sun_ray_and_upgrades_keep_command_indices_through_active_swaps() {
    use AbilityId as Ab;
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::AXE,
        },
    ];
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::SUN_RAY, Ab::ARC_LIGHTNING, Ab::LIGHTNING_BOLT],
            Ab::GYROSHELL,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
    ];
    let mut world = World::new_ability_draft(&ad_match_config(picks, true), &kits).unwrap();
    let hero = world.seats[0].unit.unwrap();
    set_level_and_skills(&mut world, hero, 25, [4, 4, 4, 3]);
    let projected = |world: &World| {
        world
            .view_full()
            .units
            .into_iter()
            .find(|unit| unit.id == wire_id(hero))
            .unwrap()
            .abilities
            .into_iter()
            .map(|ability| ability.id)
            .filter(|&id| id != Ab::FLESH_HEAP)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        projected(&world),
        [
            Ab::SUN_RAY,
            Ab::ARC_LIGHTNING,
            Ab::LIGHTNING_BOLT,
            Ab::GYROSHELL,
        ]
    );
    let at = world.pos(hero).unwrap();
    assert!(world.begin_ability(hero, AbilitySlot(0), Target::Pos(at)));
    world.tick_phoenix();
    world.seats[0].upgrades.scepter_blessing = true;
    world.sync_shard_abilities();
    assert_eq!(
        projected(&world),
        [
            Ab::SUN_RAY_STOP,
            Ab::ARC_LIGHTNING,
            Ab::LIGHTNING_BOLT,
            Ab::GYROSHELL,
            Ab::NIMBUS
        ]
    );
    assert!(!world.cast_sun_ray_toggle_move(hero));
    step_ticks(&mut world, 1);
    assert!(!world.phoenix.rays[0].moving);
    world.seats[0].upgrades.shard = true;
    world.sync_shard_abilities();
    assert_eq!(
        projected(&world),
        [
            Ab::SUN_RAY_STOP,
            Ab::ARC_LIGHTNING,
            Ab::LIGHTNING_BOLT,
            Ab::GYROSHELL,
            Ab::LIGHTNING_HANDS,
            Ab::NIMBUS,
            Ab::ROLLUP
        ]
    );
    assert!(world.begin_ability(hero, AbilitySlot(0), Target::None));
    assert_eq!(projected(&world)[0], Ab::SUN_RAY);
    let rollup = draft_button(&world, hero, Ab::ROLLUP).0;
    draft_cast(&mut world, rollup, Target::None);
    step_ticks(&mut world, 6);
    assert_eq!(draft_button(&world, hero, Ab::ROLLUP_STOP).0, rollup);
    draft_cast(&mut world, rollup, Target::None);
    step_ticks(&mut world, 6);
    assert_eq!(draft_button(&world, hero, Ab::ROLLUP).0, rollup);
}

#[test]
fn drafted_sun_ray_without_active_toggle_movement_keeps_the_caster_in_place() {
    let picks = vec![Pick {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::AXE,
    }];
    let kits = [DraftedKit::from_picks(
        SlotId(0),
        [
            AbilityId::SUN_RAY,
            AbilityId::ARC_LIGHTNING,
            AbilityId::FROSTBITE,
        ],
        AbilityId::CULLING_BLADE,
    )];
    for without_toggle in [false, true] {
        let mut world =
            World::new_ability_draft(&ad_match_config(picks.clone(), true), &kits).unwrap();
        let caster = world.seats[0].unit.unwrap();
        set_level_and_skills(&mut world, caster, 6, [1, 0, 0, 0]);
        if without_toggle {
            world
                .abilities
                .get_mut(caster)
                .unwrap()
                .slots
                .retain(|held| held.id != AbilityId::SUN_RAY_TOGGLE_MOVE);
        }
        let start = world.pos(caster).unwrap();
        assert!(world.begin_ability(
            caster,
            AbilitySlot(0),
            Target::Pos(start + Vec2::from_ints(400, 0))
        ));
        world.tick_phoenix();
        assert!(world.is_phoenix_sun_raying(caster));
        order_for(
            &mut world,
            0,
            Order::Move {
                target: Target::Pos(start + Vec2::from_ints(500, 0)),
            },
        );
        while world.is_phoenix_sun_raying(caster) {
            assert_eq!(world.pos(caster), Some(start));
            world.tick_phoenix();
        }
        assert_eq!(world.pos(caster), Some(start));
    }
}

#[test]
fn simultaneous_scepter_grants_fit_reserved_slots_or_reject_the_kit() {
    let mut picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::MARCI,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::AXE,
        },
    ];
    let kits = [
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::RAZE_NEAR,
                AbilityId::LIGHTNING_BOLT,
                AbilityId::HEX,
            ],
            AbilityId::SOULBIND,
        ),
        DraftedKit::new(SlotId(1), vec![AbilityId::EARTH_SPIKE]),
    ];
    let cfg = ad_match_config(picks.clone(), false);
    assert_eq!(
        World::new_ability_draft(&cfg, &kits).err(),
        Some(MatchConfigError::DraftedKit {
            error: DraftKitError::AbilitySlotBudget {
                slot: SlotId(0),
                count: 9
            }
        })
    );
    picks[0].hero = HeroId::PUDGE;
    let cfg = ad_match_config(picks, false);
    let mut world = World::new_ability_draft(&cfg, &kits).unwrap();
    let hero = world.seats[0].unit.unwrap();
    let commands = || [AbilityId::NIMBUS, AbilityId::DARK_PORTRAIT];
    let positions = |world: &World| {
        commands().map(|id| {
            world
                .abilities
                .get(hero)
                .unwrap()
                .slots
                .iter()
                .position(|slot| slot.id == id)
                .unwrap()
        })
    };
    let reserved = positions(&world);
    assert!(reserved[0] < reserved[1]);
    world.seats[0].upgrades.scepter_blessing = true;
    world.sync_shard_abilities();
    assert_eq!(positions(&world), reserved);
    let view = world.view(Team::Radiant);
    let view = view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(hero))
        .unwrap();
    assert_eq!(view.abilities.len(), 8);
    for (index, id) in reserved.into_iter().zip(commands()) {
        let slot = view
            .abilities
            .iter()
            .position(|held| held.id == id)
            .unwrap();
        assert_eq!(view.abilities[slot].level, Some(1));
        assert_eq!(
            world.map_ability_order(
                hero,
                Order::Cast {
                    slot: AbilitySlot(slot as u8),
                    target: Target::None
                },
                true
            ),
            Some(Order::Cast {
                slot: AbilitySlot(index as u8),
                target: Target::None
            }),
        );
    }
}

#[test]
fn draft_projection_end_rank_follows_parent_and_cannot_spend_points() {
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::AXE,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let cfg = ad_match_config(picks, false);
    let kits = [
        DraftedKit::new(SlotId(0), vec![AbilityId::NOTHL_PROJECTION]),
        DraftedKit::new(SlotId(1), vec![AbilityId::EARTH_SPIKE]),
    ];
    let mut world = World::new_ability_draft(&cfg, &kits).unwrap();
    let hero = world.seats[0].unit.unwrap();
    world.level.insert(hero, Level(30));
    let book = world.abilities.get(hero).unwrap();
    let child = book
        .slots
        .iter()
        .position(|slot| slot.id == AbilityId::NOTHL_PROJECTION_END)
        .unwrap();
    assert!(!book.can_raise(child, 30));
    assert!(world.learn(hero, 0));
    assert_eq!(
        world.carried_level(hero, AbilityId::NOTHL_PROJECTION_END),
        1
    );
    world.abilities.get_mut(hero).unwrap().slots[0].level = 0;
    world.sync_shard_abilities();
    assert_eq!(
        world.carried_level(hero, AbilityId::NOTHL_PROJECTION_END),
        0
    );
}

fn draft_button(
    world: &World,
    unit: crate::game::Entity,
    id: AbilityId,
) -> (AbilitySlot, bota_proto::AbilityView) {
    use bota_proto::ServerMsg;
    let snapshot = ServerMsg::Snapshot {
        view: world.view(Team::Radiant),
    };
    let frame = bota_proto::encode_frame_to_vec(&snapshot).unwrap();
    let decoded = bota_proto::decode_payload(&frame[bota_proto::LEN_PREFIX..]).unwrap();
    let ServerMsg::Snapshot { view } = decoded else {
        panic!("snapshot");
    };
    let hero = view
        .units
        .iter()
        .find(|entry| entry.id == wire_id(unit))
        .unwrap();
    let (slot, ability) = hero
        .abilities
        .iter()
        .enumerate()
        .find(|(_, held)| held.id == id)
        .unwrap_or_else(|| panic!("missing {id:?} in {:?}", hero.abilities));
    (AbilitySlot(slot as u8), *ability)
}

fn draft_cast(world: &mut World, slot: AbilitySlot, target: Target) {
    draft_player_order(world, Order::Cast { slot, target });
}

fn draft_player_order(world: &mut World, order: Order) {
    assert_eq!(
        world.validate_order(SlotId(0), None, &order),
        Ok(()),
        "{order:?}"
    );
    world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
    assert!(world.refused.is_empty(), "{:?}", world.refused);
}

#[test]
fn learning_transfiguration_button_levels_wukongs_command() {
    let mut fx = HeroTestFixture::new(HeroId::MONKEY_KING, 400);
    fx.set_level_and_skills(fx.hero, 12, [0, 0, 0, 0, 1, 1]);
    let (ultimate, _) = draft_button(&fx.world, fx.hero, AbilityId::WUKONGS_COMMAND);
    draft_cast(&mut fx.world, ultimate, Target::Pos(fx.mid));
    fx.step(35);

    let (slot, _) = draft_button(&fx.world, fx.hero, AbilityId::TRANSFIGURATION);
    assert_eq!(slot, ultimate);
    draft_player_order(&mut fx.world, Order::Learn { slot });
    assert_eq!(
        fx.world.carried_level(fx.hero, AbilityId::WUKONGS_COMMAND),
        2
    );
    assert_eq!(
        fx.world.carried_level(fx.hero, AbilityId::TRANSFIGURATION),
        1
    );
}

#[test]
fn monkey_king_draft_buttons_match_encoded_snapshots_and_player_casts() {
    let cfg = ad_match_config(
        vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::MONKEY_KING,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Dire,
                hero: HeroId::AXE,
            },
        ],
        true,
    );
    let kits = [
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::TREE_DANCE,
                AbilityId::RAZE_NEAR,
                AbilityId::WHIRLING_AXES_RANGED,
            ],
            AbilityId::WUKONGS_COMMAND,
        ),
        DraftedKit::new(SlotId(1), vec![AbilityId::BERSERKERS_CALL]),
    ];
    let mut world = World::new_ability_draft(&cfg, &kits).unwrap();
    let hero = world.seats[0].unit.unwrap();
    let center = Vec2::from_ints(9000, 9000);
    world.transform.get_mut(hero).unwrap().pos = center;
    world.all_vision = true;
    set_level_and_skills(&mut world, hero, 18, [2, 2, 2, 1, 2, 2, 2]);
    let tree = center + Vec2::from_ints(160, 0);
    world.trees.plant(tree, world.tick + 400);
    world.settle();

    let (mischief, _) = draft_button(&world, hero, AbilityId::MISCHIEF);
    let (tree_dance, _) = draft_button(&world, hero, AbilityId::TREE_DANCE);
    let (spring, _) = draft_button(&world, hero, AbilityId::PRIMAL_SPRING);
    let (raze, _) = draft_button(&world, hero, AbilityId::RAZE_FAR);
    let (ranged_axes, _) = draft_button(&world, hero, AbilityId::WHIRLING_AXES_RANGED);
    assert_ne!(mischief, spring);
    assert_eq!(mischief.0.max(spring.0), 7);

    draft_cast(&mut world, mischief, Target::None);
    assert_eq!(
        draft_button(&world, hero, AbilityId::UNTRANSFORM).0,
        mischief
    );
    draft_cast(&mut world, mischief, Target::None);
    assert_eq!(draft_button(&world, hero, AbilityId::MISCHIEF).0, mischief);

    draft_cast(&mut world, tree_dance, Target::Pos(tree));
    step_ticks(&mut world, 18);
    assert!(world.is_tree_perched(hero));
    draft_cast(
        &mut world,
        spring,
        Target::Pos(tree + Vec2::from_ints(250, 0)),
    );
    step_ticks(&mut world, 10);
    let (release, early) = draft_button(&world, hero, AbilityId::PRIMAL_SPRING_EARLY);
    assert_eq!(release, spring);
    assert_eq!(early.level, Some(2));
    draft_cast(&mut world, spring, Target::None);
    step_ticks(&mut world, 15);
    assert!(!world.is_tree_perched(hero));
    assert_eq!(
        draft_button(&world, hero, AbilityId::PRIMAL_SPRING).0,
        spring
    );

    draft_cast(&mut world, raze, Target::None);
    step_ticks(&mut world, 20);
    assert!(
        draft_button(&world, hero, AbilityId::RAZE_FAR)
            .1
            .cooldown_left
            > 0
    );
    let aim = world.pos(hero).unwrap() + Vec2::from_ints(400, 0);
    draft_cast(&mut world, ranged_axes, Target::Pos(aim));
    step_ticks(&mut world, 12);
    assert!(
        draft_button(&world, hero, AbilityId::WHIRLING_AXES_RANGED)
            .1
            .cooldown_left
            > 0
    );
    draft_player_order(&mut world, Order::ToggleAuto { slot: ranged_axes });
    let (melee_axes, melee) = draft_button(&world, hero, AbilityId::WHIRLING_AXES_MELEE);
    assert_eq!(melee_axes, ranged_axes);
    assert_eq!((melee.level, melee.cooldown_left), (Some(2), 0));
    draft_cast(&mut world, melee_axes, Target::None);
    assert!(
        draft_button(&world, hero, AbilityId::WHIRLING_AXES_MELEE)
            .1
            .cooldown_left
            > 0
    );
    draft_player_order(&mut world, Order::ToggleAuto { slot: ranged_axes });
    assert_eq!(
        draft_button(&world, hero, AbilityId::WHIRLING_AXES_RANGED).0,
        ranged_axes
    );
}

fn decoded_draft_buttons(
    world: &World,
    unit: crate::engine::Entity,
) -> Vec<bota_proto::AbilityView> {
    let frame = bota_proto::encode_frame_to_vec(&bota_proto::ServerMsg::Snapshot {
        view: world.view(Team::Radiant),
    })
    .unwrap();
    let decoded = bota_proto::decode_payload(&frame[bota_proto::LEN_PREFIX..]).unwrap();
    let bota_proto::ServerMsg::Snapshot { view } = decoded else {
        panic!("snapshot expected");
    };
    view.units
        .into_iter()
        .find(|view| view.id == wire_id(unit))
        .unwrap()
        .abilities
}

#[test]
fn draft_return_replaces_its_parent_and_shard_keeps_its_wire_slot_when_scepter_is_lost() {
    use AbilityId as Ab;
    let mut f = super::hero_harness::HeroTestFixture::new(HeroId::AXE, 750);
    let kit = DraftedKit::from_picks(
        SlotId(0),
        [Ab::RAZE_NEAR, Ab::METAMORPHOSIS, Ab::BREATHE_FIRE],
        Ab::NOTHL_PROJECTION,
    );
    let pick = Pick {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::AXE,
    };
    assert_eq!(
        crate::game::validate_drafted_kits(&[pick], std::slice::from_ref(&kit)),
        Ok(())
    );
    f.world.drafted_kits.enabled = true;
    f.world
        .abilities
        .insert(f.hero, crate::game::drafted_hero_kit(HeroId::AXE, &kit));
    f.set_level_and_skills(f.hero, 25, [4, 4, 4, 3, 4, 4]);
    super::hero_harness::grant_scepter(&mut f.world, f.hero);
    super::hero_harness::grant_shard(&mut f.world, f.hero);

    let start = f.pos(f.hero);
    f.cast(0, 3, Target::Pos(start + Vec2::from_ints(300, 0)));
    f.step(45);
    assert!(f.world.is_in_nothl_projection(f.hero));
    let buttons = decoded_draft_buttons(&f.world, f.hero);
    let ids: Vec<_> = buttons.iter().map(|button| button.id).collect();
    assert_eq!(
        ids,
        [
            Ab::RAZE_NEAR,
            Ab::METAMORPHOSIS,
            Ab::BREATHE_FIRE,
            Ab::NOTHL_PROJECTION_END,
            Ab::RAZE_MID,
            Ab::RAZE_FAR,
            Ab::TERROR_WAVE,
            Ab::THROUGH_THE_REALM,
        ]
    );
    assert_eq!(buttons[3].learnable, Some(false));
    assert_eq!(f.world.carried_level(f.hero, Ab::NOTHL_PROJECTION_END), 3);
    let book = f.world.abilities.get(f.hero).unwrap();
    let child = book
        .slots
        .iter()
        .position(|held| held.id == Ab::NOTHL_PROJECTION_END)
        .unwrap();
    assert!(!book.can_raise(child, 30));

    f.world.seats[0].upgrades.scepter_blessing = false;
    f.world.sync_shard_abilities();
    let downgraded = decoded_draft_buttons(&f.world, f.hero);
    assert!(downgraded.iter().all(|button| button.id != Ab::TERROR_WAVE));
    assert!(
        downgraded
            .iter()
            .any(|button| button.id == Ab::THROUGH_THE_REALM)
    );
    f.cast(0, 3, Target::None);
    f.step(20);
    assert!(!f.world.is_in_nothl_projection(f.hero));
    assert_eq!(
        decoded_draft_buttons(&f.world, f.hero)[3].id,
        Ab::NOTHL_PROJECTION
    );
}

#[test]
fn terrorblade_upgrades_follow_drafted_metamorphosis_and_sunder() {
    use AbilityId as Ab;
    for (ability, scepter, shard) in [
        (Ab::METAMORPHOSIS, Some(Ab::TERROR_WAVE), None),
        (Ab::SUNDER, None, Some(Ab::DEMON_ZEAL)),
        (Ab::CONJURE_IMAGE, None, None),
    ] {
        assert_eq!(bota_core::scepter_granted_ability(ability), scepter);
        assert_eq!(bota_core::shard_granted_ability(ability), shard);
    }
}

#[test]
fn a_draft_kit_cannot_overbook_simultaneous_buttons() {
    use AbilityId as Ab;
    let pick = Pick {
        slot: SlotId(0),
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
fn song_cancel_reuses_its_slot_in_an_eight_ability_draft_with_reel_in_and_death_seeker() {
    let cfg = ad_match_config(
        vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Dire,
                hero: HeroId::AXE,
            },
        ],
        true,
    );
    let kits = [
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::RAZE_NEAR,
                AbilityId::ENSNARE,
                AbilityId::DEATH_PULSE,
            ],
            AbilityId::SONG_OF_THE_SIREN,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::MANA_DRAIN,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
    ];
    let mut world = World::new_ability_draft(&cfg, &kits).expect("draft");
    let hero = world.seats[0].unit.unwrap();
    world.level.insert(hero, Level(30));
    assert!(world.learn(hero, 1));
    assert!(world.learn(hero, 3));
    assert_eq!(world.carried_level(hero, AbilityId::REEL_IN_AD), 1);
    let reel_in = bota_core::ability_def(AbilityId::REEL_IN_AD).unwrap();
    assert!(reel_in.hidden && reel_in.alt_cast());
    let ids = |world: &World| {
        world
            .view_full()
            .units
            .into_iter()
            .find(|unit| unit.id == wire_id(hero))
            .unwrap()
            .abilities
            .into_iter()
            .map(|slot| slot.id)
            .collect::<Vec<_>>()
    };
    let initial = ids(&world);
    world.seats[0].upgrades.shard = true;
    world.sync_shard_abilities();
    let upgraded = ids(&world);
    assert_eq!(upgraded.len(), bota_proto::game_limits::MAX_ABILITY_SLOTS);
    assert_eq!(&upgraded[..initial.len()], initial.as_slice());
    assert!(upgraded.contains(&AbilityId::DEATH_SEEKER));
    let toggle = Order::ToggleAuto {
        slot: AbilitySlot(1),
    };
    assert!(world.validate_order(SlotId(0), None, &toggle).is_ok());
    order_for(&mut world, 0, toggle);
    assert!(world.ability_auto_cast(hero, AbilityId::REEL_IN_AD));

    let song = Order::Cast {
        slot: AbilitySlot(3),
        target: Target::None,
    };
    assert!(world.validate_order(SlotId(0), None, &song).is_ok());
    order_for(&mut world, 0, song);
    for _ in 0..35 {
        world.advance_trusted(&[]);
    }
    let mut singing = upgraded.clone();
    singing[3] = AbilityId::SONG_OF_THE_SIREN_CANCEL;
    assert_eq!(ids(&world), singing);
    assert!(world.validate_order(SlotId(0), None, &song).is_ok());
    order_for(&mut world, 0, song);
    for _ in 0..4 {
        world.advance_trusted(&[]);
    }
    assert_eq!(ids(&world), upgraded);
}

fn shown_slot(world: &World, unit: crate::game::Entity, ability: AbilityId) -> AbilitySlot {
    let view = world.view_full();
    let abilities = &view
        .units
        .iter()
        .find(|u| u.id == wire_id(unit))
        .unwrap()
        .abilities;
    AbilitySlot(
        abilities
            .iter()
            .position(|shown| shown.id == ability)
            .unwrap_or_else(|| panic!("{ability:?} missing from {abilities:?}")) as u8,
    )
}

#[test]
fn wave_linked_buttons_swap_in_place_and_queued_casts_use_the_shown_slot() {
    let picks = vec![Pick {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::PUDGE,
    }];
    let kit = DraftedKit::from_picks(
        SlotId(0),
        [
            AbilityId::RAZE_NEAR,
            AbilityId::ANCESTRAL_SPIRIT,
            AbilityId::DEATH_PULSE,
        ],
        AbilityId::SPIRIT_FORM,
    );
    let mut world = World::new_ability_draft(&ad_match_config(picks, true), &[kit]).unwrap();
    let hero = world.seats[0].unit.unwrap();
    world.seats[0].upgrades.shard = true;
    world.seats[0].upgrades.scepter_blessing = true;
    let at = Vec2::from_ints(9000, 9000);
    world.transform.get_mut(hero).unwrap().pos = at;
    world.level.insert(hero, Level(30));
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::MaxAbilities,
        },
    );
    world.fill_pools(hero);
    let spirit_slot = shown_slot(&world, hero, AbilityId::ANCESTRAL_SPIRIT);
    let form_slot = shown_slot(&world, hero, AbilityId::SPIRIT_FORM);
    let wisp_slot = shown_slot(&world, hero, AbilityId::WILL_O_WISP);
    let aim = at + Vec2::from_ints(300, 0);
    assert!(world.cast_ancestral_spirit(hero, 3, Target::Pos(aim)));
    assert!(world.cast_spirit_form(hero, 2));
    assert_eq!(
        shown_slot(&world, hero, AbilityId::RETURN_SPIRIT),
        spirit_slot
    );
    assert_eq!(shown_slot(&world, hero, AbilityId::SOLAR_BIND), form_slot);
    let spirit = world.astral_spirit_unit(hero).unwrap();
    let move_slot = shown_slot(&world, spirit, AbilityId::MOVE_SPIRIT);
    world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(spirit)),
        order: Order::Cast {
            slot: move_slot,
            target: Target::Pos(aim + Vec2::from_ints(80, 0)),
        },
        seq: 1,
        queue: false,
    }]);
    assert!(world.refused.is_empty());
    assert_eq!(shown_slot(&world, hero, AbilityId::WILL_O_WISP), wisp_slot);
    order_for(
        &mut world,
        0,
        Order::Move {
            target: Target::Pos(at + Vec2::from_ints(120, 0)),
        },
    );
    world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Cast {
            slot: wisp_slot,
            target: Target::Pos(aim),
        },
        seq: 2,
        queue: true,
    }]);
    assert!(world.refused.is_empty());
    assert!(world.has_queued(hero));
    world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Cast {
            slot: spirit_slot,
            target: Target::None,
        },
        seq: 3,
        queue: false,
    }]);
    assert!(world.refused.is_empty(), "{:?}", world.refused);
    assert!(!world.astral_spirit_can_command(hero));
    step_ticks(&mut world, 70);
    assert_eq!(world.kotl.wisps.len(), 1);
}

#[test]
fn maximal_wave_kits_keep_their_wire_slots_through_swaps() {
    use AbilityId as A;
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::RINGMASTER,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::LARGO,
        },
    ];
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [A::RAZE_NEAR, A::TAME_THE_BEASTS, A::DEATH_PULSE],
            A::WHEEL_OF_WONDER,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [A::CATCHY_LICK, A::FROGSTOMP, A::CROAK_OF_GENIUS],
            A::AMPHIBIAN_RHAPSODY,
        ),
    ];
    let mut world = World::new_ability_draft(&ad_match_config(picks, true), &kits).unwrap();
    let ringmaster = world.seats[0].unit.unwrap();
    let largo = world.seats[1].unit.unwrap();
    world.seats[0].upgrades.shard = true;
    world.seats[1].upgrades.shard = true;
    set_level_and_skills(&mut world, ringmaster, 18, [4, 4, 4, 3]);
    set_level_and_skills(&mut world, largo, 18, [4, 4, 4, 3]);
    let slots = |world: &World, hero| {
        world
            .view_full()
            .units
            .iter()
            .find(|unit| unit.id == wire_id(hero))
            .unwrap()
            .abilities
            .iter()
            .map(|ability| ability.id)
            .collect::<Vec<_>>()
    };
    let mut active = vec![
        A::RAZE_NEAR,
        A::TAME_THE_BEASTS,
        A::DEATH_PULSE,
        A::WHEEL_OF_WONDER,
        A::RAZE_MID,
        A::RAZE_FAR,
        A::DEATH_SEEKER,
        A::SPOTLIGHT,
    ];
    assert_eq!(slots(&world, ringmaster), active);
    world.grant_souvenir_charge(ringmaster);
    world.sync_shard_abilities();
    assert_eq!(
        world
            .abilities
            .get(ringmaster)
            .unwrap()
            .slots
            .iter()
            .filter(|held| World::is_souvenir_slot(held.id))
            .count(),
        1
    );
    assert_eq!(slots(&world, ringmaster), active);

    let at = Vec2::from_ints(9000, 9000);
    let transform = world.transform.get_mut(ringmaster).unwrap();
    transform.pos = at;
    transform.facing = bota_proto::Angle::default();
    world.transform.get_mut(largo).unwrap().pos = at + Vec2::from_ints(1000, 0);
    world.settle();
    crate::game::tests::hero_harness::cast_for(
        &mut world,
        0,
        1,
        Target::Pos(at + Vec2::from_ints(200, 0)),
    );
    step_ticks(&mut world, 10);
    active[1] = A::TAME_THE_BEASTS_CRACK;
    assert_eq!(slots(&world, ringmaster), active);
    crate::game::tests::hero_harness::cast_for(&mut world, 0, 1, Target::None);
    active[1] = A::TAME_THE_BEASTS;
    assert_eq!(slots(&world, ringmaster), active);

    assert_eq!(
        &slots(&world, largo)[..4],
        &[
            A::CATCHY_LICK,
            A::FROGSTOMP,
            A::CROAK_OF_GENIUS,
            A::AMPHIBIAN_RHAPSODY
        ]
    );
    crate::game::tests::hero_harness::cast_for(&mut world, 1, 3, Target::None);
    assert_eq!(
        &slots(&world, largo)[..4],
        &[
            A::LARGO_SONG_FIGHT_SONG,
            A::LARGO_SONG_DOUBLE_TIME,
            A::LARGO_SONG_GOOD_VIBRATIONS,
            A::AMPHIBIAN_RHAPSODY
        ]
    );
    crate::game::tests::hero_harness::cast_for(&mut world, 1, 0, Target::None);
    assert_eq!(world.groovin_stacks(largo), 1);
}

fn familiar_draft_basics(hero: HeroId, basics: [AbilityId; 3]) -> World {
    let cfg = ad_match_config(
        vec![Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero,
        }],
        true,
    );
    let kit = DraftedKit::from_picks(SlotId(0), basics, AbilityId::SUMMON_FAMILIARS);
    let mut world = World::new_ability_draft(&cfg, &[kit]).expect("drafted Familiars");
    let unit = world.seats[0].unit.unwrap();
    world.transform.get_mut(unit).unwrap().pos = Vec2::from_ints(9000, 9000);
    world.level.insert(unit, Level(30));
    world.seats[0].level = 30;
    world.settle();
    order_for(
        &mut world,
        0,
        Order::Cheat {
            cheat: Cheat::MaxAbilities,
        },
    );
    world
}

fn familiar_draft(hero: HeroId, third_basic: AbilityId) -> World {
    familiar_draft_basics(
        hero,
        [
            AbilityId::GRAVEKEEPERS_CLOAK,
            AbilityId::LIGHTNING_BOLT,
            third_basic,
        ],
    )
}

fn projected_draft_slots(world: &World) -> Vec<AbilityId> {
    let unit = world.seats[0].unit.unwrap();
    world
        .view(Team::Radiant)
        .units
        .into_iter()
        .find(|u| u.id == wire_id(unit))
        .expect("drafted hero")
        .abilities
        .into_iter()
        .map(|a| a.id)
        .collect()
}

#[test]
fn draft_sync_appends_missing_grants_once_without_moving_existing_slots() {
    let mut world = familiar_draft(HeroId::VISAGE, AbilityId::GRAVE_CHILL);
    let hero = world.seats[0].unit.unwrap();
    world.abilities.get_mut(hero).unwrap().slots.truncate(4);
    let base = projected_draft_slots(&world);

    world.sync_shard_abilities();
    let linked = [base.as_slice(), &[AbilityId::STONE_FORM_SELF_CAST]].concat();
    assert_eq!(projected_draft_slots(&world), linked);
    assert_eq!(
        world.carried_level(hero, AbilityId::STONE_FORM_SELF_CAST),
        world.carried_level(hero, AbilityId::SUMMON_FAMILIARS)
    );

    world.seats[0].upgrades.shard = true;
    world.sync_shard_abilities();
    let with_shard = [linked.as_slice(), &[AbilityId::CLOAK_STONE_FORM]].concat();
    assert_eq!(projected_draft_slots(&world), with_shard);

    world.seats[0].upgrades.scepter_blessing = true;
    world.sync_shard_abilities();
    let with_both = [with_shard.as_slice(), &[AbilityId::NIMBUS]].concat();
    assert_eq!(projected_draft_slots(&world), with_both);
    world.sync_shard_abilities();
    assert_eq!(projected_draft_slots(&world), with_both);
}

#[test]
fn familiar_command_and_upgrade_slots_dispatch_in_both_acquisition_orders() {
    let dispatch = |world: &mut World, order: Order| {
        world.advance_checked(&[Command {
            slot: SlotId(0),
            unit: None,
            order,
            queue: false,
            seq: 0,
        }]);
        assert!(world.refused.is_empty(), "refused: {:?}", world.refused);
    };
    for shard_first in [true, false] {
        let mut world = familiar_draft(HeroId::VISAGE, AbilityId::GRAVE_CHILL);
        let hero = world.seats[0].unit.unwrap();
        let initial = projected_draft_slots(&world);
        let command = initial
            .iter()
            .position(|&id| id == AbilityId::STONE_FORM_SELF_CAST)
            .unwrap();
        world.seats[0].upgrades.shard = shard_first;
        world.seats[0].upgrades.scepter_blessing = !shard_first;
        world.sync_shard_abilities();
        let halfway = projected_draft_slots(&world);
        assert_eq!(&halfway[..initial.len()], initial.as_slice());
        world.seats[0].upgrades.shard = true;
        world.seats[0].upgrades.scepter_blessing = true;
        world.sync_shard_abilities();
        let final_slots = projected_draft_slots(&world);
        assert_eq!(final_slots.len(), bota_proto::MAX_ABILITY_SLOTS);
        assert_eq!(&final_slots[..initial.len()], initial.as_slice());
        for &id in &halfway {
            assert!(final_slots.contains(&id));
        }
        let cast = |slot| Order::Cast {
            slot: AbilitySlot(slot as u8),
            target: Target::None,
        };
        dispatch(&mut world, cast(3));
        dispatch(&mut world, cast(command));
        assert_eq!(world.visage.pending_stone_forms.len(), 1);
        assert_ne!(world.visage.pending_stone_forms[0].unit, hero);
        let cloak = final_slots
            .iter()
            .position(|&id| id == AbilityId::CLOAK_STONE_FORM)
            .unwrap();
        assert!(final_slots.contains(&AbilityId::NIMBUS));
        dispatch(&mut world, cast(cloak));
        assert!(
            world
                .visage
                .pending_stone_forms
                .iter()
                .any(|form| form.unit == hero)
        );
    }
}

#[test]
fn shadowraze_expansion_keeps_the_familiar_command_inside_the_wire_limit() {
    let mut world = familiar_draft_basics(
        HeroId::PUDGE,
        [
            AbilityId::GRAVEKEEPERS_CLOAK,
            AbilityId::GRAVE_CHILL,
            AbilityId::RAZE_NEAR,
        ],
    );
    let initial = projected_draft_slots(&world);
    world.seats[0].upgrades.shard = true;
    world.seats[0].upgrades.scepter_blessing = true;
    world.sync_shard_abilities();
    let upgraded = projected_draft_slots(&world);
    assert_eq!(upgraded.len(), bota_proto::MAX_ABILITY_SLOTS);
    let command = initial
        .iter()
        .position(|&id| id == AbilityId::STONE_FORM_SELF_CAST)
        .unwrap();
    assert_eq!(upgraded[command], AbilityId::STONE_FORM_SELF_CAST);
    assert_eq!(upgraded[7], AbilityId::CLOAK_STONE_FORM);
    for slot in [3u8, command as u8] {
        world.advance_checked(&[Command {
            slot: SlotId(0),
            unit: None,
            order: Order::Cast {
                slot: AbilitySlot(slot),
                target: Target::None,
            },
            queue: false,
            seq: 0,
        }]);
        assert!(world.refused.is_empty());
    }
    assert_eq!(world.visage.pending_stone_forms.len(), 1);
}

#[test]
pub(super) fn lina_ticks_drafted_battle_hunger_and_procs_counter_helix() {
    use crate::game::carriers::Carrier;
    use AbilityId as Ab;
    use bota_core::ModifierKind;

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
    let facing = bota_core::facing_towards(fixture.pos(foe), fixture.pos(lina));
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
        super::hero_harness::push_attack_hit(&mut fixture.world, foe, lina, 1);
    }
    fixture.step(1);
    // At least the helix less one tick of the foe's regeneration; a Battle Hunger tick may land
    // on top, which is why this is a floor.
    let regen = fixture.world.stats.get(foe).unwrap().hp_regen;
    assert!(
        before - fixture.hp(foe) >= bota_proto::Fixed::from_int(160) - regen,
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
    use bota_core::ModifierKind;

    let mut world = World::new();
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
    cloned.modifiers.get_mut(second).unwrap().0[0].ticks_left = Some(0);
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
    let press = Command {
        slot: SlotId(0),
        unit: None,
        seq: 7,
        queue: false,
        order: Order::Cast {
            slot: AbilitySlot(button as u8),
            target: Target::None,
        },
    };
    let mut line = DelayLine::new(&cfg, &[]).unwrap();
    assert_eq!(
        line.give(&world, press, Some(seen)),
        Err(bota_proto::RejectReason::EmptySlot)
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

/// A drafted Shadow Poison's stacks on a Sven beside its Weaver, its
/// autocast on, ready to be released by turning it off: the world, the
/// caster and the poisoned.
fn poisoned_by_a_drafted_shadow_poison() -> (World, Entity, Entity) {
    let picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::WEAVER,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::SVEN,
        },
    ];
    let kit = DraftedKit::from_picks(
        SlotId(0),
        [
            AbilityId::SHADOW_POISON,
            AbilityId::DISRUPTION,
            AbilityId::FROSTBITE,
        ],
        AbilityId::TIME_LAPSE,
    );
    let foe_kit = DraftedKit::from_picks(
        SlotId(1),
        [
            AbilityId::STORM_BOLT,
            AbilityId::GREAT_CLEAVE,
            AbilityId::WARCRY,
        ],
        AbilityId::GODS_STRENGTH,
    );
    let mut world =
        World::new_ability_draft(&ad_match_config(picks, true), &[kit, foe_kit]).unwrap();
    let caster = world.seats[0].unit.unwrap();
    let target = world.seats[1].unit.unwrap();
    world.level.insert(caster, Level(18));
    order_for(
        &mut world,
        0,
        Order::Learn {
            slot: AbilitySlot(0),
        },
    );
    let at = world.pos(caster).unwrap() + Vec2::from_ints(200, 0);
    world.transform.get_mut(target).unwrap().pos = at;
    world.settle();
    assert!(world.begin_ability(caster, AbilitySlot(0), Target::Pos(at)));
    step_ticks(&mut world, 12);
    assert!(has_effect(
        &world,
        target,
        EffectId::SHADOW_DEMON_SHADOW_POISON
    ));
    assert!(world.ability_auto_cast(caster, AbilityId::SHADOW_POISON));
    (world, caster, target)
}

#[test]
fn a_drafted_shadow_poison_is_not_released_by_its_toggle_while_stunned_silenced_or_hexed() {
    use bota_core::ModifierKind;
    let disables = [
        ModifierKind::Stunned,
        ModifierKind::Control {
            control: bota_core::Control::Silence,
            effect: EffectId::SILENCED,
        },
        ModifierKind::Hexed {
            movespeed: 100,
            effect: EffectId::POISON_TOUCH_HEX,
            breaks: false,
        },
    ];
    let toggle = Order::ToggleAuto {
        slot: AbilitySlot(0),
    };
    for disable in disables {
        let (mut world, caster, target) = poisoned_by_a_drafted_shadow_poison();
        world.put_modifier(
            caster,
            crate::game::Modifier::new(disable, None, None, Some(60)),
        );
        world.settle();
        assert_eq!(
            world.validate_order(SlotId(0), None, &toggle),
            Err(bota_proto::RejectReason::Disabled),
            "{disable:?}: Release is a cast"
        );
        let hp = world.health.get(target).unwrap().hp;
        order_for(&mut world, 0, toggle);
        world.step();
        assert!(
            world.ability_auto_cast(caster, AbilityId::SHADOW_POISON),
            "{disable:?}: the toggle did not go through"
        );
        assert!(
            has_effect(&world, target, EffectId::SHADOW_DEMON_SHADOW_POISON),
            "{disable:?}: the stacks were not released"
        );
        assert!(
            world.health.get(target).unwrap().hp >= hp,
            "{disable:?}: no detonation"
        );
        // Free of it again, the same toggle releases them.
        world.remove_modifiers_where(caster, crate::game::RemovalReason::Teardown, |held| {
            held.kind == disable
        });
        world.settle();
        assert_eq!(world.validate_order(SlotId(0), None, &toggle), Ok(()));
        let hp = world.health.get(target).unwrap().hp;
        order_for(&mut world, 0, toggle);
        world.step();
        assert!(!world.ability_auto_cast(caster, AbilityId::SHADOW_POISON));
        assert!(!has_effect(
            &world,
            target,
            EffectId::SHADOW_DEMON_SHADOW_POISON
        ));
        assert!(world.health.get(target).unwrap().hp < hp, "{disable:?}");
    }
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
                AbilityDraftSession::new(&mut rng, &[(SlotId(0), Team::Radiant)], cfg).unwrap();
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
fn kezs_sai_actions_show_on_a_foreign_ability_draft_body() {
    use AbilityId as Ab;
    let pick = Pick {
        slot: SlotId(0),
        hero: HeroId::AXE,
        team: Team::Radiant,
    };
    let kit = DraftedKit::from_picks(
        pick.slot,
        [Ab::ECHO_SLASH, Ab::GRAPPLING_CLAW, Ab::KAZURAI_KATANA],
        Ab::RAPTOR_DANCE,
    );
    let mut world = World::new_ability_draft(&ad_match_config(vec![pick], true), &[kit]).unwrap();
    let hero = world.seats[0].unit.unwrap();
    set_level_and_skills(&mut world, hero, 18, [4, 4, 4, 3]);
    world.sync_shard_abilities();
    for id in [
        Ab::FALCON_RUSH,
        Ab::TALON_TOSS,
        Ab::SHODO_SAI,
        Ab::RAVENS_VEIL,
    ] {
        assert!(projected_abilities(&world, hero).contains(&id));
        assert_eq!(
            world.carried_level(hero, id),
            if id == Ab::RAVENS_VEIL { 3 } else { 4 }
        );
    }
}

#[test]
fn planar_pocket_redirect_spends_a_charge_on_the_original_caster() {
    use super::hero_harness::{HeroTestFixture, grant_scepter};
    use bota_proto::{AbilityId as Ab, HeroId, Team};
    let mut fx = HeroTestFixture::with_foe(HeroId::BLOODSEEKER, HeroId::SPIRIT_BREAKER, 350);
    fx.set_level_and_skills(fx.hero, 12, [0, 0, 0, 2]);
    grant_scepter(&mut fx.world, fx.hero);
    let ally = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (400, 0));
    fx.world.settle();
    let aim = bota_proto::Target::Unit(crate::game::wire_id(ally));
    assert!(fx.world.cast_planar_pocket(fx.foe, 0, aim));
    assert_eq!(
        fx.world.redirect_planar_pocket(fx.hero, Ab::RUPTURE, aim),
        Some(bota_proto::Target::Unit(crate::game::wire_id(fx.foe)))
    );
    let before = fx
        .world
        .remaining_charges(fx.hero, Ab::RUPTURE)
        .expect("charge pool");
    fx.cast_hero_projected(Ab::RUPTURE, aim);
    fx.step(20);
    assert_eq!(
        fx.world.remaining_charges(fx.hero, Ab::RUPTURE),
        Some(before - 1)
    );
    assert!(fx.has_effect(fx.foe, bota_proto::EffectId::BLOODSEEKER_RUPTURE));
    assert!(!fx.has_effect(ally, bota_proto::EffectId::BLOODSEEKER_RUPTURE));
}

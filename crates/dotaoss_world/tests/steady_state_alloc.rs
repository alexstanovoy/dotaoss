//! Verifies that a warmed-up 5v5 [`dotaoss_world::Match`] executes 300 steady-state ticks
//! (stepping, omniscient spectator projection, both team side projections with castability,
//! and retained-`Arc` double-buffered `recycle_side`) with **zero** heap allocations.
//!
//! Holding the previous tick's `Arc<SideRecord>` across `step()` + `project_side()` forces
//! `Arc::strong_count > 1` so `project_side()` exercises the real `spare_sides` double-buffer
//! swap path instead of returning early via `Arc::ptr_eq`.
//!
//! Keeps strictly ONE `#[test]` in this integration binary because `#[global_allocator]`
//! counts process-wide allocations.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_core::{Catalogue, DOTA_ID, rules_for};
use dotaoss_proto::{
    AbilitySlot, AttackTarget, Cheat, EffectId, EventKind, HeroId, ItemId, ItemSlot, NavTarget,
    Order, Pick, QueueMode, RulePreset, SlotId, Target, Team, TickMode, Vec2,
};
use dotaoss_world::chat::SeatChat;
use dotaoss_world::{
    AdTimings, AllPickTimings, CmTimings, DraftAction, DraftSeat, DraftSetup, Match, MatchCommand,
    MatchSecrets, MatchSetup, Phase, Sandbox, Side, SideRecord,
};

struct CountingAlloc {
    allocs: AtomicUsize,
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc {
    allocs: AtomicUsize::new(0),
};

// SAFETY: delegates directly to `System` and only increments an atomic counter.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.allocs.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.allocs.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        self.allocs.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn five_vs_five_setup() -> MatchSetup {
    let heroes = [
        HeroId::SHADOW_FIEND,
        HeroId::SVEN,
        HeroId::CRYSTAL_MAIDEN,
        HeroId::LINA,
        HeroId::AXE,
        HeroId::PUDGE,
        HeroId::QUEEN_OF_PAIN,
        HeroId::DRAGON_KNIGHT,
        HeroId::BANE,
        HeroId::ZEUS,
    ];
    let picks = heroes
        .into_iter()
        .enumerate()
        .map(|(i, hero)| Pick {
            slot: SlotId::new(i as u8).expect("5v5 seat fits"),
            team: if i < 5 { Team::Radiant } else { Team::Dire },
            hero,
        })
        .collect();
    MatchSetup {
        map: DOTA_ID,
        rules: rules_for(DOTA_ID, RulePreset::Default),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 30,
        draft: DraftSetup::Fixed(picks),
        delays: Vec::new(),
        starting_gold_lost: Vec::new(),
        neutral_items: true,
        catalogue: Catalogue::FULL,
        sandbox: None,
        chat: SeatChat::Pings,
        disconnect_grace_ticks: None,
    }
}

#[test]
fn steady_state_step_allocates_nothing() {
    let setup = five_vs_five_setup();
    let secrets = MatchSecrets::from_seed(0x5050_5555_u64);
    let mut game = Match::new(&setup, &secrets).expect("valid 5v5 setup");

    // Issue movement orders to all 10 heroes so walking, pathing, visibility, auras,
    // and full/side projections all run during warm-up and measurement.
    for seat in 0..10u8 {
        let dest = if seat < 5 {
            Vec2::from_ints(-1000, -1000)
        } else {
            Vec2::from_ints(1000, 1000)
        };
        game.submit(
            SlotId::new(seat).expect("seat fits"),
            1,
            Some(game.tick()),
            MatchCommand::Unit {
                unit: None,
                order: Order::Move {
                    target: NavTarget::Pos(dest),
                },
                queue: QueueMode::Now,
            },
        )
        .expect("move order accepted");
    }

    // Warm up through initial spawns, movement routes, and BOTH double-buffered SideRecord slots
    // per team (holding tick N-1's Arc while tick N projects so the spare slot is populated and
    // exercised every tick).
    let mut held: [Option<Arc<SideRecord>>; 2] = [None, None];
    for _ in 0..300 {
        let _ = game.step();
        let _ = game.record();
        for side in Side::ALL {
            let next = Arc::clone(game.project_side(side, true).0);
            if let Some(prev) = held[side.index()].replace(next) {
                game.recycle_side(prev);
            }
        }
    }

    // Measure 300 steady-state 5v5 ticks holding the previous tick's Arc<SideRecord> across
    // step() + project_side() so every tick performs a real spare double-buffer swap.
    ALLOC.allocs.store(0, Ordering::SeqCst);
    let mut seen_units = 0usize;
    let mut ptr_swaps = 0usize;
    for _ in 0..300 {
        let report = game.step();
        seen_units = seen_units.wrapping_add(report.rejected.len());

        let rec = game.record();
        seen_units = seen_units.wrapping_add(rec.view.units.len());

        for side in Side::ALL {
            let (side_rec, bot_cast, _) = game.project_side(side, true);
            seen_units = seen_units.wrapping_add(side_rec.view.units.len());
            if let Some(cast) = bot_cast {
                seen_units = seen_units.wrapping_add(cast.units.len());
            }
            let next = Arc::clone(side_rec);
            if let Some(prev) = held[side.index()].replace(next) {
                // Previous tick's Arc must be a distinct allocation from the newly projected Arc,
                // proving double-buffering (not Arc::ptr_eq early return) ran on every tick.
                if !Arc::ptr_eq(&prev, held[side.index()].as_ref().expect("held")) {
                    ptr_swaps += 1;
                }
                game.recycle_side(prev);
            }
        }
    }
    let allocs = ALLOC.allocs.load(Ordering::SeqCst);

    assert!(seen_units > 0, "sanity check: projections produced units");
    assert_eq!(
        ptr_swaps, 600,
        "every tick on both sides must swap double-buffered SideRecord Arcs"
    );
    assert_eq!(
        allocs, 0,
        "300 steady-state 5v5 double-buffered ticks performed {allocs} heap allocations"
    );

    // Paused steady state (60 host ticks): zero heap allocations while paused.
    game.debug_pause(SlotId::of::<0>()).expect("debug pause");
    assert!(matches!(game.phase(), Phase::Paused { .. }));
    let _ = game.step();
    ALLOC.allocs.store(0, Ordering::SeqCst);
    for _ in 0..60 {
        let _ = game.step();
    }
    let paused_allocs = ALLOC.allocs.load(Ordering::SeqCst);
    assert_eq!(
        paused_allocs, 0,
        "60 steady-state Paused host ticks performed {paused_allocs} heap allocations"
    );

    // Draft (All Pick, Captains Mode, Ability Draft) and Strategy steady-state ticks: zero heap allocations.
    let seats: Vec<DraftSeat> = (0..10u8)
        .map(|i| {
            DraftSeat::player(
                SlotId::new(i).expect("seat fits"),
                if i < 5 { Team::Radiant } else { Team::Dire },
            )
        })
        .collect();
    let base_setup = |draft: DraftSetup| MatchSetup {
        map: DOTA_ID,
        rules: rules_for(DOTA_ID, RulePreset::Default),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 30,
        draft,
        delays: Vec::new(),
        starting_gold_lost: Vec::new(),
        neutral_items: true,
        catalogue: Catalogue::FULL,
        sandbox: None,
        chat: SeatChat::Pings,
        disconnect_grace_ticks: None,
    };

    // 1. All Pick drafting + Strategy countdown.
    let mut ap_match = Match::new(
        &base_setup(DraftSetup::AllPick(AllPickTimings::standard(seats.clone()))),
        &secrets,
    )
    .expect("ap match");
    let _ = ap_match.step();
    ALLOC.allocs.store(0, Ordering::SeqCst);
    for _ in 0..60 {
        let _ = ap_match.step();
    }
    let ap_allocs = ALLOC.allocs.load(Ordering::SeqCst);
    assert_eq!(
        ap_allocs, 0,
        "60 steady-state All Pick draft host ticks performed {ap_allocs} heap allocations"
    );
    let heroes = [
        HeroId::SHADOW_FIEND,
        HeroId::SVEN,
        HeroId::CRYSTAL_MAIDEN,
        HeroId::LINA,
        HeroId::AXE,
        HeroId::PUDGE,
        HeroId::QUEEN_OF_PAIN,
        HeroId::DRAGON_KNIGHT,
        HeroId::BANE,
        HeroId::ZEUS,
    ];
    for (idx, hero) in heroes.into_iter().enumerate() {
        let slot = SlotId::new(idx as u8).expect("seat fits");
        ap_match
            .submit(
                slot,
                0,
                None,
                MatchCommand::Draft(DraftAction::PickHero(hero)),
            )
            .expect("pick");
        ap_match
            .submit(
                slot,
                0,
                None,
                MatchCommand::Draft(DraftAction::SetReady(true)),
            )
            .expect("ready");
    }
    assert!(matches!(ap_match.phase(), Phase::Strategy { .. }));
    let _ = ap_match.step();
    ALLOC.allocs.store(0, Ordering::SeqCst);
    for _ in 0..60 {
        let _ = ap_match.step();
    }
    let strat_allocs = ALLOC.allocs.load(Ordering::SeqCst);
    assert_eq!(
        strat_allocs, 0,
        "60 steady-state Strategy host ticks performed {strat_allocs} heap allocations"
    );

    // 2. Captains Mode drafting.
    let mut cm_match = Match::new(
        &base_setup(DraftSetup::CaptainsMode(CmTimings::standard(seats.clone()))),
        &secrets,
    )
    .expect("cm match");
    let _ = cm_match.step();
    ALLOC.allocs.store(0, Ordering::SeqCst);
    for _ in 0..60 {
        let _ = cm_match.step();
    }
    let cm_allocs = ALLOC.allocs.load(Ordering::SeqCst);
    assert_eq!(
        cm_allocs, 0,
        "60 steady-state Captains Mode draft host ticks performed {cm_allocs} heap allocations"
    );

    // 3. Ability Draft drafting.
    let mut ad_match = Match::new(
        &base_setup(DraftSetup::AbilityDraft(AdTimings::standard(seats))),
        &secrets,
    )
    .expect("ad match");
    let _ = ad_match.step();
    ALLOC.allocs.store(0, Ordering::SeqCst);
    for _ in 0..60 {
        let _ = ad_match.step();
    }
    let ad_allocs = ALLOC.allocs.load(Ordering::SeqCst);
    assert_eq!(
        ad_allocs, 0,
        "60 steady-state Ability Draft host ticks performed {ad_allocs} heap allocations"
    );

    // 4. Post-warmup active combat window with spell casts, PRD procs (Butterfly evasion,
    //    Crystalys crit, Vanguard block, Skull Basher bash), and Manta Style illusion churn.
    //    Unlike the non-combat steady-state movement window above (strictly 0 allocs), fresh
    //    illusions perform bounded first-roll allocations in sparse `PrdBank` and active ranged
    //    attacks/spells box `EventKind::ProjectileLaunched` / temporary hit sets. Pin a tight
    //    upper bound so allocation regressions in real hero combat surface immediately.
    let mut combat_setup = five_vs_five_setup();
    combat_setup.sandbox = Some(Sandbox {
        cheats: true,
        immortal_heroes: true,
        ..Default::default()
    });
    let mut combat = Match::new(&combat_setup, &secrets).expect("valid combat setup");
    let mut seq = 1u32;
    let submit_order = |m: &mut Match, seat: u8, order: Order, must_accept: bool, seq: &mut u32| {
        let tick = m.tick();
        let res = m.submit(
            SlotId::new(seat).expect("seat fits"),
            *seq,
            Some(tick),
            MatchCommand::Unit {
                unit: None,
                order,
                queue: QueueMode::Now,
            },
        );
        if must_accept {
            res.expect("setup order accepted");
        }
        *seq += 1;
    };
    let submit_cheat = |m: &mut Match, seat: u8, cheat: Cheat, must_accept: bool, seq: &mut u32| {
        let tick = m.tick();
        let res = m.submit(
            SlotId::new(seat).expect("seat fits"),
            *seq,
            Some(tick),
            MatchCommand::Cheat { unit: None, cheat },
        );
        if must_accept {
            res.expect("setup cheat accepted");
        }
        *seq += 1;
    };
    submit_cheat(
        &mut combat,
        0,
        Cheat::AllVision { on: true },
        true,
        &mut seq,
    );
    submit_cheat(&mut combat, 0, Cheat::StartGame, true, &mut seq);
    const MID_X: i32 = 8400;
    const MID_Y: i32 = 8400;
    for seat in 0..10u8 {
        let x = if seat < 5 {
            MID_X - 180 + i32::from(seat) * 25
        } else {
            MID_X + 180 - i32::from(seat - 5) * 25
        };
        let y = MID_Y + (i32::from(seat % 5) - 2) * 55;
        submit_cheat(
            &mut combat,
            seat,
            Cheat::Teleport {
                at: Vec2::from_ints(x, y),
            },
            true,
            &mut seq,
        );
        submit_cheat(
            &mut combat,
            seat,
            Cheat::Levels { count: 14 },
            true,
            &mut seq,
        );
        submit_cheat(&mut combat, seat, Cheat::MaxAbilities, true, &mut seq);
        for item in [
            ItemId::MANTA,
            ItemId::BUTTERFLY,
            ItemId::CRYSTALYS,
            ItemId::VANGUARD,
            ItemId::SKULL_BASHER,
        ] {
            submit_cheat(&mut combat, seat, Cheat::Item { item }, true, &mut seq);
        }
    }
    // Step once so teleports, levels, abilities, and items are applied before issuing combat orders.
    let _ = combat.step();
    for seat in 0..10u8 {
        let dest = if seat < 5 {
            Vec2::from_ints(MID_X + 120, MID_Y)
        } else {
            Vec2::from_ints(MID_X - 120, MID_Y)
        };
        submit_order(
            &mut combat,
            seat,
            Order::Attack {
                target: AttackTarget::Pos(dest),
            },
            true,
            &mut seq,
        );
    }

    let mut combat_held: [Option<Arc<SideRecord>>; 2] = [None, None];
    let step_and_project = |m: &mut Match, held: &mut [Option<Arc<SideRecord>>; 2]| {
        let a0 = ALLOC.allocs.load(Ordering::SeqCst);
        let _ = m.step();
        let a1 = ALLOC.allocs.load(Ordering::SeqCst);
        let rec = m.record();
        let a2 = ALLOC.allocs.load(Ordering::SeqCst);
        let illusions = rec
            .view
            .units
            .iter()
            .filter(|u| u.effects.iter().any(|e| e.id == EffectId::ILLUSION))
            .count();
        let mut casts = 0usize;
        let mut crits = 0usize;
        let mut misses = 0usize;
        for ev in &rec.events {
            match ev {
                EventKind::AbilityCast { .. } => casts += 1,
                EventKind::Damaged { critical: true, .. } => crits += 1,
                EventKind::Missed { .. } => misses += 1,
                _ => {}
            }
        }
        let projectiles = rec.view.projectiles.len();
        let mut swaps = 0usize;
        let a3 = ALLOC.allocs.load(Ordering::SeqCst);
        for side in Side::ALL {
            let (side_rec, _, _) = m.project_side(side, true);
            let next = Arc::clone(side_rec);
            if let Some(prev) = held[side.index()].replace(next) {
                if !Arc::ptr_eq(&prev, held[side.index()].as_ref().expect("held")) {
                    swaps += 1;
                }
                m.recycle_side(prev);
            }
        }
        let a4 = ALLOC.allocs.load(Ordering::SeqCst);
        (
            illusions,
            casts,
            crits,
            misses,
            projectiles,
            swaps,
            a1 - a0,
            a2 - a1,
            a4 - a3,
        )
    };

    // Warm up through initial fight, first casts, initial PRD rolls, and first Manta split.
    for t in 0..180u32 {
        if t == 15 {
            for seat in [0u8, 1, 5, 7] {
                submit_order(
                    &mut combat,
                    seat,
                    Order::Use {
                        slot: ItemSlot::of::<0>(),
                        target: Target::None,
                    },
                    false,
                    &mut seq,
                );
            }
            submit_order(
                &mut combat,
                4,
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::None,
                },
                false,
                &mut seq,
            );
            submit_order(
                &mut combat,
                2,
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::Pos(Vec2::from_ints(MID_X + 100, MID_Y)),
                },
                false,
                &mut seq,
            );
            submit_order(
                &mut combat,
                3,
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::Pos(Vec2::from_ints(MID_X + 100, MID_Y)),
                },
                false,
                &mut seq,
            );
            submit_order(
                &mut combat,
                9,
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::Pos(Vec2::from_ints(MID_X - 100, MID_Y)),
                },
                false,
                &mut seq,
            );
        }
        let _ = step_and_project(&mut combat, &mut combat_held);
    }

    // Refresh cooldowns once before the measured window so spells and Manta churn fire inside it.
    for seat in 0..10u8 {
        submit_cheat(&mut combat, seat, Cheat::Refresh, false, &mut seq);
    }
    let _ = step_and_project(&mut combat, &mut combat_held);

    const COMBAT_TICKS: usize = 150;
    // Separate tight ceilings per phase so simulation (`step`) regressions cannot hide behind
    // enemy-illusion sheet cloning in side projection (`project.rs` `sheet.body.clone()`):
    // - `step`: bounded first-roll allocations in sparse `PrdBank` for newly spawned Manta
    //   illusions + `EventKind::ProjectileLaunched` boxing + combat scratch (~19 allocs/tick).
    // - `record`: omniscient spectator projection stays near-zero (<1 alloc/tick).
    // - `side`: pre-existing enemy-illusion disguise sheet cloning + side event copies.
    const MAX_COMBAT_STEP_ALLOCS: usize = 4_000;
    const MAX_COMBAT_REC_ALLOCS: usize = 300;
    const MAX_COMBAT_SIDE_ALLOCS: usize = 55_000;
    ALLOC.allocs.store(0, Ordering::SeqCst);
    let mut max_illusions = 0usize;
    let mut total_casts = 0usize;
    let mut total_crits = 0usize;
    let mut total_misses = 0usize;
    let mut total_projectiles = 0usize;
    let mut combat_swaps = 0usize;
    let mut total_step_allocs = 0usize;
    let mut total_rec_allocs = 0usize;
    let mut total_side_allocs = 0usize;
    for t in 0..COMBAT_TICKS {
        if t == 10 || t == 35 {
            for seat in [0u8, 1, 5, 7] {
                submit_order(
                    &mut combat,
                    seat,
                    Order::Use {
                        slot: ItemSlot::of::<0>(),
                        target: Target::None,
                    },
                    false,
                    &mut seq,
                );
            }
        }
        if t == 20 || t == 50 || t == 90 || t == 120 {
            submit_order(
                &mut combat,
                4,
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::None,
                },
                false,
                &mut seq,
            );
            submit_order(
                &mut combat,
                2,
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::Pos(Vec2::from_ints(MID_X + 100, MID_Y)),
                },
                false,
                &mut seq,
            );
            submit_order(
                &mut combat,
                3,
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::Pos(Vec2::from_ints(MID_X + 100, MID_Y)),
                },
                false,
                &mut seq,
            );
            submit_order(
                &mut combat,
                9,
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::Pos(Vec2::from_ints(MID_X - 100, MID_Y)),
                },
                false,
                &mut seq,
            );
        }
        let (illusions, casts, crits, misses, projectiles, swaps, sa, ra, sidea) =
            step_and_project(&mut combat, &mut combat_held);
        max_illusions = max_illusions.max(illusions);
        total_casts += casts;
        total_crits += crits;
        total_misses += misses;
        total_projectiles += projectiles;
        combat_swaps += swaps;
        total_step_allocs += sa;
        total_rec_allocs += ra;
        total_side_allocs += sidea;
    }
    assert!(
        max_illusions >= 4,
        "combat window must exercise illusion churn (saw peak {max_illusions} illusions)"
    );
    assert!(
        total_casts > 0,
        "combat window must execute active hero casts (saw {total_casts})"
    );
    assert!(
        total_crits > 0 && total_misses > 0,
        "combat window must trigger PRD crits and evasion misses (crits={total_crits}, misses={total_misses})"
    );
    assert!(
        total_projectiles > 0,
        "combat window must launch combat projectiles (saw {total_projectiles})"
    );
    assert_eq!(
        combat_swaps,
        COMBAT_TICKS * 2,
        "every combat tick on both sides must swap double-buffered SideRecord Arcs"
    );
    assert!(
        total_step_allocs <= MAX_COMBAT_STEP_ALLOCS,
        "{COMBAT_TICKS} combat/PRD/illusion step() ticks performed {total_step_allocs} allocs (budget <= {MAX_COMBAT_STEP_ALLOCS})"
    );
    assert!(
        total_rec_allocs <= MAX_COMBAT_REC_ALLOCS,
        "{COMBAT_TICKS} combat/PRD/illusion record() ticks performed {total_rec_allocs} allocs (budget <= {MAX_COMBAT_REC_ALLOCS})"
    );
    assert!(
        total_side_allocs <= MAX_COMBAT_SIDE_ALLOCS,
        "{COMBAT_TICKS} combat/PRD/illusion project_side() ticks performed {total_side_allocs} allocs (budget <= {MAX_COMBAT_SIDE_ALLOCS})"
    );
}

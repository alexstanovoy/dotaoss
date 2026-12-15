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
use dotaoss_proto::{HeroId, Order, Pick, RulePreset, SlotId, Target, Team, TickMode, Vec2};
use dotaoss_world::chat::SeatChat;
use dotaoss_world::{DraftSetup, Match, MatchCommand, MatchSecrets, MatchSetup, Side, SideRecord};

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
            slot: SlotId(i as u8),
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
            SlotId(seat),
            1,
            Some(game.tick()),
            MatchCommand::Unit {
                unit: None,
                order: Order::Move {
                    target: Target::Pos(dest),
                },
                queue: false,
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
}

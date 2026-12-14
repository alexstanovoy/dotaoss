//! Verifies that a warmed-up 5v5 [`dotaoss_world::Match`] executes 300 steady-state ticks
//! (stepping, omniscient spectator projection, both team side projections, and `recycle_side`)
//! with **zero** heap allocations.
//!
//! Keeps strictly ONE `#[test]` in this integration binary because `#[global_allocator]`
//! counts process-wide allocations.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_core::{Catalogue, DOTA_ID, rules_for};
use dotaoss_proto::{HeroId, Order, Pick, RulePreset, SlotId, Target, Team, TickMode, Vec2};
use dotaoss_world::chat::SeatChat;
use dotaoss_world::{DraftSetup, Match, MatchCommand, MatchSecrets, MatchSetup, Side};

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

    // Warm up through initial spawns, movement routes, and projection buffer high-water marks.
    for _ in 0..300 {
        let _ = game.step();
        let _ = game.record();
        let rad = Arc::clone(game.side(Side::Radiant));
        let dire = Arc::clone(game.side(Side::Dire));
        game.recycle_side(rad);
        game.recycle_side(dire);
    }

    // Measure 300 steady-state 5v5 ticks (10 seconds of live simulation + full & side projections).
    ALLOC.allocs.store(0, Ordering::SeqCst);
    let mut seen_units = 0usize;
    for _ in 0..300 {
        let report = game.step();
        seen_units = seen_units.wrapping_add(report.rejected.len());

        let rec = game.record();
        seen_units = seen_units.wrapping_add(rec.view.units.len());

        let rad = Arc::clone(game.side(Side::Radiant));
        seen_units = seen_units.wrapping_add(rad.view.units.len());

        let dire = Arc::clone(game.side(Side::Dire));
        seen_units = seen_units.wrapping_add(dire.view.units.len());

        game.recycle_side(rad);
        game.recycle_side(dire);
    }
    let allocs = ALLOC.allocs.load(Ordering::SeqCst);

    assert!(seen_units > 0, "sanity check: projections produced units");
    assert_eq!(
        allocs, 0,
        "300 steady-state 5v5 ticks (step + record + side[Radiant/Dire] + recycle_side) performed {allocs} heap allocations"
    );
}

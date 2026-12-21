//! Measures heap allocations during an active post-horn 5v5 laning window (lane creeps
//! spawning, marching, fighting, ranged projectiles launching/hitting, gold/XP, deaths)
//! with retained-`Arc` double-buffered side projections.
//!
//! Keeps strictly ONE `#[test]` in this integration binary because `#[global_allocator]`
//! counts process-wide allocations.
//!
//! Non-projectile ticks allocate zero times (pinned in `steady_state_alloc.rs`). Active
//! combat still performs bounded `Box<EntityId>` allocations inside `EventKind::ProjectileLaunched`
//! (deferred to the wire/event layout cleanup); this test pins a tight upper bound so regressions
//! in active laning cannot slip through unnoticed.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_core::{Catalogue, DOTA_ID, rules_for};
use dotaoss_proto::{HeroId, Pick, RulePreset, SlotId, Team, TickMode};
use dotaoss_world::chat::SeatChat;
use dotaoss_world::{DraftSetup, Match, MatchSecrets, MatchSetup, Side, SideRecord};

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
fn post_horn_laning_window_stays_within_alloc_budget() {
    let setup = five_vs_five_setup();
    let secrets = MatchSecrets::from_seed(0x5050_6666_u64);
    let mut game = Match::new(&setup, &secrets).expect("valid 5v5 setup");

    // Advance past the horn + 40 seconds (1200 ticks) so multiple lane waves have spawned,
    // met in all three lanes, fought, launched ranged projectiles, and warmed projection buffers.
    let warmup_ticks = game.horn_tick() + 1200;
    let mut held: [Option<Arc<SideRecord>>; 2] = [None, None];
    for tick in 0..warmup_ticks {
        let _ = game.step();
        if tick + 120 >= warmup_ticks {
            let _ = game.record();
            for side in Side::ALL {
                let next = Arc::clone(game.side(side));
                if let Some(prev) = held[side.index()].replace(next) {
                    game.recycle_side(prev);
                }
            }
        }
    }

    // Measure 300 active post-horn laning ticks (10 seconds of live lane creep combat +
    // full spectator projection + double-buffered Radiant/Dire side projections).
    const MEASURED_TICKS: usize = 300;
    // Current ceiling accounts for bounded `ProjectileLaunched` boxing during active creep waves
    // (~2-6 allocs/tick across 3 lanes of ranged creeps + towers).
    const MAX_ALLOCS_PER_WINDOW: usize = 2_400;

    ALLOC.allocs.store(0, Ordering::SeqCst);
    let mut total_projectiles = 0usize;
    let mut total_deaths = 0usize;
    let mut ptr_swaps = 0usize;
    for _ in 0..MEASURED_TICKS {
        let _ = game.step();
        let rec = game.record();
        total_projectiles += rec.view.projectiles.len();
        total_deaths += rec
            .events
            .iter()
            .filter(|e| matches!(e, dotaoss_proto::EventKind::Died { .. }))
            .count();

        for side in Side::ALL {
            let next = Arc::clone(game.side(side));
            if let Some(prev) = held[side.index()].replace(next) {
                if !Arc::ptr_eq(&prev, held[side.index()].as_ref().expect("held")) {
                    ptr_swaps += 1;
                }
                game.recycle_side(prev);
            }
        }
    }
    let allocs = ALLOC.allocs.load(Ordering::SeqCst);

    assert!(
        total_projectiles > 0,
        "sanity check: post-horn window must have active combat projectiles"
    );
    assert!(
        total_deaths > 0,
        "sanity check: post-horn window must have lane creep deaths"
    );
    assert_eq!(
        ptr_swaps,
        MEASURED_TICKS * 2,
        "every tick on both sides must swap double-buffered SideRecord Arcs"
    );
    assert!(
        allocs <= MAX_ALLOCS_PER_WINDOW,
        "300 post-horn 5v5 laning ticks performed {allocs} heap allocations (budget <= {MAX_ALLOCS_PER_WINDOW})"
    );
}

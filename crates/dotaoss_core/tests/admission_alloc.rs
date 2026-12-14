//! Proves that `dotaoss_core::admission` performs zero steady-state heap allocations across
//! `Facts::new`, `admit` (including `Order::Buy`, `Order::Cast`, `Order::Use`, `Order::Scan`),
//! `prepare`, and `Prepared::{check, check_unit, check_vector_unit}`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use dotaoss_core::admission::{Facts, ScanState, TargetQuery, Verdict, admit, prepare};
use dotaoss_core::{Catalogue, ScanLedger, default_rules, map_of};
use dotaoss_proto::{
    AbilityId, AbilitySlot, AbilityView, Aim, Angle, Attributes, EntityId, Fixed, HeroId, ItemId,
    ItemSlot, ItemView, MapId, Order, PlayerView, SlotId, StatusFlags, StockView, Target, Team,
    UnitKind, UnitView, Vec2, WorldView,
};

struct CountingAlloc;

static TRACKING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: delegates directly to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: matches allocation from `System`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: delegates directly to the system allocator.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn sample_unit(id: u32, team: Team, kind: UnitKind, pos: Vec2) -> UnitView {
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        barriers: Vec::new(),
        id: EntityId {
            idx: id,
            generation: 1,
        },
        kind,
        team,
        pos,
        facing: Angle::default(),
        hp: 600,
        max_hp: 600,
        mana: 400,
        max_mana: 400,
        move_speed: Fixed::from_int(300),
        attack_damage: 55,
        attack_damage_min: 55,
        attack_damage_max: 55,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        town_portal: None,
        neutral_creep: None,
        cast: None,
        queue: Vec::new(),
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        hit_health: None,
        vision_grant: None,
        cast_rates: None,
        gathering: None,
        lit_for: None,
        forced: None,
        channel: None,
        creep_tier: None,
        action_phase: None,
        seen_by: None,
        attack_range: Fixed::from_int(500),
        attack_time: 1700,
        attack_point: 500,
        attack_speed: 100,
        attack_speed_fraction: 0,
        ability_layout_epoch: 0,
        active_item: None,
        armor: Fixed::from_int(2),
        magic_resist: Fixed::from_ratio(25, 100),
        collision: Fixed::from_int(27),
        bound: Fixed::from_int(24),
        vision_radius: Some(Fixed::from_int(1800)),
        true_sight_radius: Some(Fixed::ZERO),
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: (kind == UnitKind::Hero).then_some(HeroId::LINA),
        owner: (team == Team::Radiant).then_some(SlotId(0)),
        level: 6,
        abilities: Vec::new(),
        items: vec![None; 9],
        effects: Vec::new(),
        controllable_by: None,
        is_illusion: false,
        model_team_override: None,
        neutral: None,
        control_host: None,
        template: None,
        summoned_by: None,
    }
}

#[test]
fn admission_performs_zero_heap_allocations_across_orders_and_prepared_queries() {
    let map = map_of(MapId(0));
    let rules = default_rules(map);
    let mut hero = sample_unit(1, Team::Radiant, UnitKind::Hero, map.fountains[0]);
    hero.abilities.push(AbilityView {
        alternate_action: None,
        enabled: None,
        visible: true,
        id: AbilityId::LAGUNA_BLADE,
        level: Some(1),
        max_level: 3,
        cooldown_left: 0,
        mana_cost: Some(280),
        range: Some(600),
        aim: Aim::Unit,
        passive: false,
        on: false,
        learnable: Some(false),
        charges: 0,
        charge_restore_left: 0,
        courier_role: None,
    });
    hero.items[0] = Some(ItemView {
        alternate_action: None,
        id: ItemId::BLINK_DAGGER,
        charges: None,
        cooldown_left: 0,
        mute_left: 0,
        mode: None,
        mana_cost: 0,
        range: 1200,
        aim: Some(Aim::Point),
        owner: SlotId(0),
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        expires_in: None,
        level: 1,
        sell_price: None,
    });
    let courier = sample_unit(2, Team::Radiant, UnitKind::Courier, map.secret_shops[0].pos);
    let enemy = sample_unit(3, Team::Dire, UnitKind::Hero, map.fountains[1]);
    let player = PlayerView {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::LINA,
        unit: Some(hero.id),
        level: 6,
        xp: 0,
        gold: Some(10_000),
        stash: Some(vec![None; 6]),
        kit: None,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: 0,
        creep_score: None,
        seen_at: Some(1),
        backpack: None,
        bought_back_at: None,
        buyback: None,
        upgrades: None,
        scepter_active: None,
        current_net_worth: None,
        courier_bag: None,
        courier_respawn_left: None,
        reliable_gold: None,
        abandoned: false,
        death_cost: None,
        death_time: None,
    };
    let view = WorldView {
        tick: 100,
        viewer: Some(Team::Radiant),
        units: vec![hero, courier, enemy],
        players: vec![player],
        glyphs: vec![dotaoss_proto::GlyphView {
            team: Team::Radiant,
            active_for: 0,
            ready_after: Some(0),
            charges: Some(1),
        }],
        stock: vec![StockView {
            team: Team::Radiant,
            item: ItemId::OBSERVER_WARD,
            left: 2,
            max: 4,
            restock_left: 0,
        }],
        ..Default::default()
    };
    let scan = ScanState::new(
        ScanLedger {
            charges: 1,
            next_charge: None,
        },
        0,
    );

    ALLOC_COUNT.store(0, Ordering::SeqCst);
    TRACKING.store(true, Ordering::SeqCst);

    let facts = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false)
        .with_scan(Some(scan));

    let mut legal_count = 0usize;
    for item in Catalogue::FULL.sold_items() {
        if admit(&facts, None, Order::Buy { item }, false) == Verdict::Legal {
            legal_count += 1;
        }
    }
    let scan_verdict = admit(
        &facts,
        None,
        Order::Scan {
            at: map.fountains[1],
        },
        false,
    );
    let glyph_verdict = admit(&facts, None, Order::Glyph, false);

    let mut prepared_checks = 0usize;
    let mut prepared_non_illegal = 0usize;
    for query in [
        TargetQuery::Move,
        TargetQuery::Attack,
        TargetQuery::Cast(AbilitySlot(0)),
        TargetQuery::Use(ItemSlot(0)),
        TargetQuery::Put(ItemSlot(0)),
        TargetQuery::Take,
    ] {
        let prep = prepare(&facts, None, query);
        prepared_non_illegal += usize::from(!prep.check(Target::None).is_illegal());
        prepared_non_illegal +=
            usize::from(!prep.check(Target::Pos(map.fountains[1])).is_illegal());
        prepared_checks += 2;
        for unit in &view.units {
            prepared_non_illegal += usize::from(!prep.check_unit(unit).is_illegal());
            prepared_non_illegal += usize::from(
                !prep
                    .check_vector_unit(unit, Vec2::from_ints(1, 0))
                    .is_illegal(),
            );
            prepared_checks += 2;
        }
    }

    TRACKING.store(false, Ordering::SeqCst);
    let allocs = ALLOC_COUNT.load(Ordering::SeqCst);

    assert!(legal_count > 0);
    assert_eq!(scan_verdict, Verdict::Legal);
    assert_eq!(glyph_verdict, Verdict::Legal);
    assert!(prepared_checks > 0 && prepared_non_illegal > 0);
    assert_eq!(
        allocs, 0,
        "dotaoss_core::admission performed {allocs} heap allocations on the hot path"
    );
}

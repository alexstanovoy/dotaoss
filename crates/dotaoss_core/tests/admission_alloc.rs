//! Proves that `dotaoss_core::admission` performs zero steady-state heap allocations across
//! `Facts::new`, `Facts::from_spectator`, non-empty `PendingOrders`, dead-hero and delegated
//! shared-control paths, stock overflow (> 32 stock shelves), `admit` (`Buy`, `Cast`, `Use`,
//! `Scan`, `Glyph`, `Sell`, `Swap`, `Learn`, `Take`, `Put`, `CraftNeutral`), `prepare`, and
//! `Prepared::{check, check_unit, check_vector_unit}`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use dotaoss_core::admission::{
    Facts, PendingOrder, PendingOrders, TargetQuery, Verdict, admit, prepare,
};
use dotaoss_core::match_info::MatchGeometry;
use dotaoss_core::projection::SpectatorRecord;
use dotaoss_core::{Catalogue, default_rules, map_of};
use dotaoss_proto::{
    AbilityId, AbilitySlot, AbilityView, Aim, Angle, Attributes, EntityId, Fixed, GameSpan,
    GlyphView, HeroId, HeroUpgrades, ItemId, ItemSlot, ItemView, Kit, MapId, MatchInfo,
    NeutralOfferView, Order, Pick, PlayerView, QueueMode, ScanView, SlotId, StatusFlags, StockView,
    Target, Team, Tick, TickMode, Ticks, UnitKind, UnitView, Vec2, WorldView,
};

thread_local! {
    /// How often this thread has allocated. The threads of the
    /// test harness allocate, too, whenever they get to run.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAlloc;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        // SAFETY: delegates directly to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: matches allocation from `System`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        // SAFETY: delegates directly to the system allocator.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn sample_unit(id: u32, team: Team, owner: Option<SlotId>, kind: UnitKind, pos: Vec2) -> UnitView {
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        barriers: Vec::new(),
        id: EntityId::new(id, 1),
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
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        hit_health: None,
        vision_grant: None,
        gathering: None,
        lit_for: None,
        forced: None,
        creep_tier: None,
        action: None,
        seen_by: None,
        attack_range: Fixed::from_int(500),
        attack_time: GameSpan::from_millis(1700),
        attack_point: GameSpan::from_millis(500),
        attack_speed: Fixed::from_int(100),
        armor: Fixed::from_int(2),
        magic_resist: Fixed::try_from_ratio(25, 100).expect("nonzero denominator"),
        collision: Fixed::from_int(27),
        bound: Fixed::from_int(24),
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: (kind == UnitKind::Hero).then_some(HeroId::LINA),
        owner,
        level: 6,
        abilities: Vec::new(),
        items: vec![None; 9],
        effects: Vec::new(),
        is_illusion: false,
        neutral: None,
        host: None,
        look: 0,
        upgrades: dotaoss_proto::UnitUpgrades::default(),
        template: None,
        summoned_by: None,
        own: Some(dotaoss_proto::OwnUnitView {
            vision_radius: Fixed::from_int(1800),
            true_sight_radius: Fixed::ZERO,
            ..Default::default()
        }),
    }
}

fn sample_player(slot: SlotId, team: Team, unit: Option<EntityId>) -> PlayerView {
    PlayerView {
        slot,
        team,
        hero: HeroId::LINA,
        unit,
        level: 6,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: Ticks::ZERO,
        seen_at: Some(Tick::new(1)),
        bought_back_at: None,
        abandoned: false,
        connected: true,
        own: Some(dotaoss_proto::OwnPlayerView {
            gold: 10_000,
            stash: Some(vec![None; 6]),
            upgrades: HeroUpgrades::default(),
            ..Default::default()
        }),
    }
}

#[test]
fn admission_performs_zero_heap_allocations_across_orders_and_prepared_queries() {
    let map = map_of(MapId(0));
    let rules = default_rules(map);
    let mut hero = sample_unit(
        1,
        Team::Radiant,
        Some(SlotId::of::<0>()),
        UnitKind::Hero,
        map.fountains[0],
    );
    hero.abilities.push(AbilityView {
        id: AbilityId::LAGUNA_BLADE,
        level: Some(1),
        max_level: 3,
        aim: Aim::Unit,
        passive: false,
        on: false,
        own: Some(dotaoss_proto::OwnAbilityView {
            cooldown: None,
            mana_cost: 280,
            range: Some(600),
            learnable: true,
            enabled: true,
            charges: 0,
            charge_restore: None,
        }),
    });
    hero.items[0] = Some(ItemView {
        id: ItemId::BLINK_DAGGER,
        level: 1,
        charges: None,
        mode: None,
        aim: Some(Aim::Point),
        owner: SlotId::of::<0>(),
        dispenser: None,
        rune: None,
        expires_in: None,
        on: None,
        own: Some(dotaoss_proto::OwnItemView {
            mana_cost: 0,
            range: Some(1200),
            ..Default::default()
        }),
    });
    let courier = sample_unit(
        2,
        Team::Radiant,
        Some(SlotId::of::<0>()),
        UnitKind::Courier,
        map.secret_shops[0].pos,
    );
    let mut shared_ally = sample_unit(
        3,
        Team::Radiant,
        Some(SlotId::of::<1>()),
        UnitKind::Hero,
        map.fountains[0],
    );
    shared_ally.set_controllable_by(Some(0b11));
    let enemy = sample_unit(
        4,
        Team::Dire,
        Some(SlotId::of::<2>()),
        UnitKind::Hero,
        map.fountains[1],
    );

    let hero_id = hero.id;
    let shared_ally_id = shared_ally.id;
    let enemy_id = enemy.id;
    let mut player0 = sample_player(SlotId::of::<0>(), Team::Radiant, Some(hero_id));
    player0.own_mut().neutral_offers = vec![NeutralOfferView {
        tier: 1,
        madstone: 10,
        madstone_cap: Some(15),
        crafted_tier: 0,
        recrafts: 0,
        offer_tier: Some(1),
        craft_cost: Some(5),
        artifacts: vec![ItemId::GRISGRIS],
        enchantments: vec![dotaoss_proto::NeutralEnchantmentView {
            item: ItemId::GRISGRIS,
            level: 1,
        }],
        selected_artifact: None,
        selected_enchantment: None,
    }];
    let player1 = sample_player(SlotId::of::<1>(), Team::Radiant, Some(shared_ally_id));
    let mut dead_player = sample_player(SlotId::of::<2>(), Team::Dire, Some(enemy_id));
    dead_player.respawn_left = Ticks::new(120);
    let mut dead_items = hero.items.clone();
    if let Some(item) = dead_items[0].as_mut() {
        item.owner = SlotId::of::<2>();
    }
    dead_player.set_kit(Some(Kit {
        abilities: hero.abilities.clone(),
        items: dead_items,
        town_portal: None,
        sellable_slots: 1,
        reincarnating: false,
        neutral: None,
        max_hp: 600,
        max_mana: 400,
        recap: None,
    }));

    // Include 38 (> INLINE_STOCK_CAP = 32) stock shelves to exercise the overflow fallback.
    let stock: Vec<StockView> = Catalogue::FULL
        .sold_items()
        .take(38)
        .map(|item| StockView {
            team: Team::Radiant,
            item,
            left: 2,
            restock_left: Ticks::ZERO,
        })
        .collect();
    let view = WorldView {
        tick: Tick::new(15_000),
        clock: dotaoss_proto::MatchClock {
            game: 15_000,
            ..Default::default()
        },
        viewer: Some(Team::Radiant),
        units: vec![hero, courier, shared_ally, enemy],
        players: vec![player0, player1, dead_player],
        glyphs: vec![GlyphView {
            team: Team::Radiant,
            active_for: Ticks::ZERO,
            ready_after: Some(Ticks::ZERO),
            charges: Some(1),
        }],
        scans: vec![ScanView {
            team: Team::Radiant,
            charges: 1,
            next_charge_in: Some(Ticks::new(900)),
            radars: Vec::new(),
        }],
        stock,
        ..Default::default()
    };
    let mut spectator_view = view.clone();
    spectator_view.viewer = None;
    let record = SpectatorRecord {
        tick: spectator_view.tick,
        view: spectator_view,
        side_facts: Default::default(),
        events: Vec::new(),
        orders: Vec::new(),
    };
    let match_info = MatchInfo {
        match_id: 1,
        map: MapId(0),
        map_edition: dotaoss_proto::MapEdition::From7023,
        tick_rate: 30,
        mode: TickMode::Lockstep,
        picks: vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::LINA,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Radiant,
                hero: HeroId::LINA,
            },
            Pick {
                slot: SlotId::of::<2>(),
                team: Team::Dire,
                hero: HeroId::LINA,
            },
        ],
        neutral_items: true,
        cheats: false,
        catalogue: Catalogue::FULL.items(),
        rules,
    };
    let geometry = MatchGeometry::new(&match_info).expect("geometry");
    let mut pending = PendingOrders::default();
    pending.bind_hero(Some(hero_id));
    pending.push(PendingOrder::unit(
        1,
        None,
        Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Unit(enemy_id),
        },
        QueueMode::Now,
    ));
    pending.push(PendingOrder::seat(2, dotaoss_proto::SeatOrder::Glyph));

    ALLOCATIONS.set(0);

    let facts = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false)
        .with_neutral_items(true)
        .with_pending(&pending);

    let mut legal_count = 0usize;
    for item in Catalogue::FULL.sold_items() {
        if !admit(&facts, None, Order::Buy { item }, QueueMode::Now).is_illegal() {
            legal_count += 1;
        }
    }
    let scan_verdict = facts.admit_seat(dotaoss_proto::SeatOrder::Scan {
        at: dotaoss_proto::MapPos::clamped(map.fountains[1]),
    });
    let glyph_verdict = facts.admit_seat(dotaoss_proto::SeatOrder::Glyph);
    let cast_verdict = admit(
        &facts,
        None,
        Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Unit(enemy_id),
        },
        QueueMode::Now,
    );
    let use_verdict = admit(
        &facts,
        None,
        Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::Pos(map.fountains[1]),
        },
        QueueMode::Now,
    );
    let mut body_admit_checks = 0usize;
    for order in [
        Order::Sell {
            slot: ItemSlot::of::<0>(),
        },
        Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::of::<1>(),
        },
        Order::Learn {
            slot: AbilitySlot::of::<0>(),
        },
        Order::Take {
            target: dotaoss_proto::TakeTarget::unit(enemy_id),
        },
        Order::Put {
            slot: ItemSlot::of::<0>(),
            target: dotaoss_proto::PutTarget::Pos(map.fountains[0]),
        },
        Order::CraftNeutral {
            artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
            enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
        },
    ] {
        if !admit(&facts, None, order, QueueMode::Now).is_illegal() {
            body_admit_checks += 1;
        }
    }

    // Delegated shared-control ally path.
    let delegated_verdict = admit(
        &facts,
        Some(shared_ally_id),
        Order::Move {
            target: dotaoss_proto::NavTarget::Pos(map.fountains[1]),
        },
        QueueMode::Now,
    );

    // Dead-hero path (on omniscient spectator view so Dire seat's kit is readable).
    let dead_facts = Facts::new(
        &record.view,
        &record.view.players[2],
        map,
        rules,
        Catalogue::FULL,
        false,
    );
    let dead_sell = admit(
        &dead_facts,
        None,
        Order::Sell {
            slot: ItemSlot::of::<0>(),
        },
        QueueMode::Now,
    );

    // SpectatorRecord oracle path (view-embedded ScanView + NeutralOfferView).
    let spec_facts = Facts::from_spectator(&record, SlotId::of::<0>(), &geometry);
    let spec_craft = spec_facts.as_ref().map(|f| {
        admit(
            f,
            None,
            Order::CraftNeutral {
                artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
                enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
            },
            QueueMode::Now,
        )
    });

    let mut prepared_checks = 0usize;
    let mut prepared_non_illegal = 0usize;
    for query in [
        TargetQuery::Move,
        TargetQuery::Attack,
        TargetQuery::Cast(AbilitySlot::of::<0>()),
        TargetQuery::Use(ItemSlot::of::<0>()),
        TargetQuery::Put(ItemSlot::of::<0>()),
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

    let allocs = ALLOCATIONS.get();

    assert!(legal_count > 0);
    assert_eq!(scan_verdict, Verdict::Legal);
    assert!(!glyph_verdict.is_illegal());
    assert!(!cast_verdict.is_illegal());
    assert!(!use_verdict.is_illegal());
    assert!(body_admit_checks > 0);
    assert_eq!(delegated_verdict, Verdict::Legal);
    assert_eq!(dead_sell, Verdict::Legal);
    assert_eq!(spec_craft, Some(Verdict::Legal));
    assert!(prepared_checks > 0 && prepared_non_illegal > 0);
    assert_eq!(
        allocs, 0,
        "dotaoss_core::admission performed {allocs} heap allocations on the hot path"
    );
}

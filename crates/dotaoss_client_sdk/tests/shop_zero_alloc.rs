//! Verifies that `shop::Buyer::{of, for_view}` and `Buyer::quote` match `purchase_availability`
//! across the full shop catalogue with zero heap allocations.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use dotaoss_client_sdk::shop::{Buyer, PurchaseAvailability, held_items, missing_for, primary_of};
use dotaoss_client_sdk::{
    ClientSession, MatchStatic, SessionOptions, purchase_availability, sold_items,
};
use dotaoss_core::{Catalogue, SHARD_ITEM, rules_for};
use dotaoss_proto::{
    Angle, Attributes, EntityId, Fixed, GameSpan, HeroId, HeroUpgrades, ItemId, ItemView,
    MapEdition, MapId, MatchInfo, MatchRules, ObjectiveSet, OwnItemView, OwnPlayerView,
    OwnUnitView, Pick, PlayerView, RulePreset, RuneSet, SideRecord, SlotId, StatusFlags, StockView,
    Team, Tick, TickMode, Ticks, UnitKind, UnitUpgrades, UnitView, Vec2, WorldView,
};

thread_local! {
    /// How often this thread has allocated. The threads of the
    /// test harness allocate, too, whenever they get to run.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAlloc;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

// SAFETY: delegates directly to `System` and only increments a counter of the thread.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn statics(free_purchases: bool) -> Arc<MatchStatic> {
    let mut rules = rules_for(MapId(0), RulePreset::SoloMid);
    rules.pregame_ticks = Ticks::ZERO;
    rules.shop_range = 200;
    rules.objectives = ObjectiveSet::NONE;
    rules.runes = RuneSet::NONE;
    rules.universal_shop = false;
    rules.free_purchases = free_purchases;
    let info = MatchInfo {
        match_id: 7,
        map: MapId(0),
        map_edition: MapEdition::From7023,
        tick_rate: 30,
        mode: TickMode::Lockstep,
        picks: vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::SHADOW_FIEND,
            },
        ],
        neutral_items: false,
        cheats: false,
        catalogue: Catalogue::FULL.items(),
        rules: MatchRules { ..rules },
    };
    MatchStatic::new(&info).expect("valid match info")
}

fn stack(id: ItemId, owner: SlotId, locked: bool) -> ItemView {
    ItemView {
        expires_in: None,
        level: 1,
        id,
        charges: None,
        mode: None,
        aim: None,
        owner,
        dispenser: None,
        rune: None,
        on: None,
        own: Some(OwnItemView {
            cooldown: None,
            mute_left: Ticks::ZERO,
            mana_cost: 0,
            range: Some(0),
            recharge_left: Ticks::ZERO,
            selling: false,
            locked,
            disassembly: None,
            sell_price: None,
            rune_left: None,
        }),
    }
}

fn unit(
    idx: u32,
    kind: UnitKind,
    team: Team,
    owner: SlotId,
    hero: Option<HeroId>,
    pos: Vec2,
) -> UnitView {
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        barriers: Vec::new(),
        id: EntityId::new(idx, 1),
        kind,
        team,
        pos,
        facing: Angle::default(),
        hp: 600,
        max_hp: 600,
        mana: 300,
        max_mana: 300,
        move_speed: Fixed::from_int(300),
        attack_damage: 50,
        attack_damage_min: 50,
        attack_damage_max: 50,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        attack_range: Fixed::from_int(150),
        attack_time: GameSpan::from_millis(1700),
        attack_point: GameSpan::from_millis(300),
        attack_speed: Fixed::from_int(100),
        armor: Fixed::ZERO,
        magic_resist: Fixed::ZERO,
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        collision: Fixed::from_int(24),
        bound: Fixed::from_int(24),
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero,
        owner: Some(owner),
        level: 1,
        abilities: Vec::new(),
        items: vec![None; 9],
        effects: Vec::new(),
        town_portal: None,
        neutral_creep: None,
        seen_by: None,
        hit_health: None,
        vision_grant: None,
        gathering: None,
        lit_for: None,
        forced: None,
        creep_tier: None,
        is_illusion: false,
        neutral: None,
        host: None,
        look: 0,
        upgrades: UnitUpgrades::default(),
        template: None,
        summoned_by: None,
        action: None,
        own: Some(OwnUnitView {
            vision_radius: Fixed::from_int(1800),
            true_sight_radius: Fixed::ZERO,
            ..Default::default()
        }),
    }
}

fn player_row(
    slot: SlotId,
    team: Team,
    hero: HeroId,
    unit: EntityId,
    gold: i32,
    stash: Vec<Option<ItemView>>,
    upgrades: HeroUpgrades,
) -> PlayerView {
    PlayerView {
        slot,
        team,
        hero,
        unit: Some(unit),
        level: 1,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: Ticks::ZERO,
        seen_at: Some(Tick::new(1)),
        bought_back_at: None,
        abandoned: false,
        connected: true,
        own: Some(OwnPlayerView {
            gold,
            stash: Some(stash),
            upgrades,
            ..Default::default()
        }),
    }
}

fn sample_view(tick: u32, viewer: Option<Team>) -> WorldView {
    let map = dotaoss_core::map_of(MapId(0));
    let mut radiant_hero = unit(
        1,
        UnitKind::Hero,
        Team::Radiant,
        SlotId::of::<0>(),
        Some(HeroId::PUDGE),
        map.fountains[0],
    );
    radiant_hero.items[0] = Some(stack(ItemId::BOOTS, SlotId::of::<0>(), false));
    radiant_hero.items[1] = Some(stack(ItemId::GLOVES, SlotId::of::<0>(), false));
    radiant_hero.items[2] = Some(stack(ItemId::CIRCLET, SlotId::of::<0>(), true));
    radiant_hero.town_portal = Some(stack(ItemId::TOWN_PORTAL_SCROLL, SlotId::of::<0>(), false));

    let mut radiant_courier = unit(
        2,
        UnitKind::Courier,
        Team::Radiant,
        SlotId::of::<0>(),
        None,
        map.secret_shops[0].pos,
    );
    radiant_courier.items[0] = Some(stack(ItemId::GAUNTLETS, SlotId::of::<0>(), false));

    let mut dire_hero = unit(
        3,
        UnitKind::Hero,
        Team::Dire,
        SlotId::of::<1>(),
        Some(HeroId::SHADOW_FIEND),
        map.fountains[1],
    );
    dire_hero.items[0] = Some(stack(ItemId::BLINK_DAGGER, SlotId::of::<1>(), false));

    let radiant = player_row(
        SlotId::of::<0>(),
        Team::Radiant,
        HeroId::PUDGE,
        radiant_hero.id,
        2500,
        vec![
            Some(stack(ItemId::BLADES_OF_ATTACK, SlotId::of::<0>(), false)),
            None,
            None,
            None,
            None,
            None,
        ],
        HeroUpgrades {
            shard: true,
            ..Default::default()
        },
    );
    let mut dire = player_row(
        SlotId::of::<1>(),
        Team::Dire,
        HeroId::SHADOW_FIEND,
        dire_hero.id,
        1200,
        vec![None; 6],
        HeroUpgrades::default(),
    );
    let (units, stock) = if viewer == Some(Team::Radiant) {
        dire.unit = None;
        dire.own = None;
        dire.seen_at = None;
        (
            vec![radiant_hero, radiant_courier],
            vec![
                StockView {
                    team: Team::Radiant,
                    item: ItemId::OBSERVER_WARD,
                    left: 2,
                    restock_left: Ticks::ZERO,
                },
                StockView {
                    team: Team::Radiant,
                    item: ItemId::SMOKE_OF_DECEIT,
                    left: 0,
                    restock_left: Ticks::new(180),
                },
            ],
        )
    } else {
        (
            vec![radiant_hero, radiant_courier, dire_hero],
            vec![
                StockView {
                    team: Team::Radiant,
                    item: ItemId::OBSERVER_WARD,
                    left: 2,
                    restock_left: Ticks::ZERO,
                },
                StockView {
                    team: Team::Radiant,
                    item: ItemId::SMOKE_OF_DECEIT,
                    left: 0,
                    restock_left: Ticks::new(180),
                },
                StockView {
                    team: Team::Dire,
                    item: ItemId::OBSERVER_WARD,
                    left: 1,
                    restock_left: Ticks::ZERO,
                },
            ],
        )
    };

    WorldView {
        tick: Tick::new(tick),
        viewer,
        units,
        players: vec![radiant, dire],
        stock,
        ..Default::default()
    }
}

struct Expected {
    item: ItemId,
    availability: PurchaseAvailability,
    parts: Vec<ItemId>,
    recipe_gold: u32,
}

fn reference_catalog(view: &WorldView, seat: SlotId, statics: &MatchStatic) -> Vec<Expected> {
    let player = view.player(seat).expect("seat in view");
    let held = held_items(view, player);
    let primary = primary_of(player);
    sold_items(statics.catalogue())
        .map(|item| {
            let parts = missing_for(item, &held, primary);
            let recipe_gold: i32 = parts
                .iter()
                .filter_map(|&part| dotaoss_client_sdk::whole_price(part))
                .sum();
            Expected {
                item,
                availability: purchase_availability(view, player, statics, item),
                parts,
                recipe_gold: u32::try_from(recipe_gold).expect("non-negative item cost"),
            }
        })
        .collect()
}

#[test]
fn buyer_quote_matches_availability_with_zero_allocs() {
    let paid_statics = statics(false);
    let mut session = ClientSession::seat(
        Arc::clone(&paid_statics),
        SlotId::of::<0>(),
        Some(HeroId::PUDGE),
        SessionOptions::default(),
    )
    .expect("seated session");

    let earlier_view = sample_view(1, Some(Team::Radiant));
    session
        .ingest_tick(
            SideRecord::new(
                earlier_view.tick,
                Team::Radiant,
                earlier_view,
                Vec::new(),
                Vec::new(),
            ),
            &mut (),
        )
        .expect("tick 1 snapshot");

    let mut current_view = sample_view(2, Some(Team::Radiant));
    current_view.players[0].set_gold(Some(600));
    session
        .ingest_tick(
            SideRecord::new(
                current_view.tick,
                Team::Radiant,
                current_view,
                Vec::new(),
                Vec::new(),
            ),
            &mut (),
        )
        .expect("tick 2 snapshot");

    let expected_current = reference_catalog(
        session.current().expect("current view"),
        SlotId::of::<0>(),
        &paid_statics,
    );
    assert!(
        expected_current.len() > 100,
        "full catalogue should contain >100 sold items, got {}",
        expected_current.len()
    );

    // Measure Buyer::of + full catalog quote pass with ZERO heap allocations.
    ALLOCATIONS.set(0);
    let buyer = Buyer::of(&session).expect("buyer for seated session");
    let mut quoted_count = 0usize;
    let mut first_mismatch: Option<(ItemId, PurchaseAvailability, PurchaseAvailability)> = None;
    let mut parts_mismatch: Option<ItemId> = None;
    let mut price_mismatch: Option<(ItemId, u32, u32, u32)> = None;
    for row in &expected_current {
        let Some(q) = buyer.quote(row.item) else {
            first_mismatch = Some((row.item, PurchaseAvailability::NotOffered, row.availability));
            break;
        };
        quoted_count += 1;
        if q.availability != row.availability && first_mismatch.is_none() {
            first_mismatch = Some((row.item, q.availability, row.availability));
        }
        if q.parts.as_slice() != row.parts.as_slice() && parts_mismatch.is_none() {
            parts_mismatch = Some(row.item);
        }
        if (q.recipe_gold != row.recipe_gold || q.gold != row.recipe_gold)
            && price_mismatch.is_none()
        {
            price_mismatch = Some((row.item, q.gold, q.recipe_gold, row.recipe_gold));
        }
    }
    let observer_ward = buyer.quote(ItemId::OBSERVER_WARD);
    let smoke = buyer.quote(ItemId::SMOKE_OF_DECEIT);
    let boots = buyer.quote(ItemId::BOOTS);
    let circlet = buyer.quote(ItemId::CIRCLET);
    let blades = buyer.quote(ItemId::BLADES_OF_ATTACK);
    let gauntlets = buyer.quote(ItemId::GAUNTLETS);
    let tp = buyer.quote(ItemId::TOWN_PORTAL_SCROLL);
    let shard = buyer.quote(SHARD_ITEM);
    let blink = buyer.quote(ItemId::BLINK_DAGGER);
    let allocs_current = ALLOCATIONS.get();

    assert_eq!(
        allocs_current, 0,
        "Buyer::of + full catalog quote performed {allocs_current} heap allocations"
    );
    assert_eq!(quoted_count, expected_current.len());
    assert_eq!(first_mismatch, None, "availability mismatch");
    assert_eq!(parts_mismatch, None, "parts mismatch");
    assert_eq!(price_mismatch, None, "price mismatch");

    let ward_q = observer_ward.expect("Observer Ward sold");
    assert_eq!(ward_q.stock, Some(2));
    assert_eq!(ward_q.availability, PurchaseAvailability::Available);
    assert!(ward_q.access.base && ward_q.access.secret);

    let smoke_q = smoke.expect("Smoke sold");
    assert_eq!(smoke_q.stock, Some(0));
    assert_eq!(smoke_q.availability, PurchaseAvailability::OutOfStock);

    assert!(boots.expect("Boots").owned);
    assert!(
        circlet.expect("Circlet").owned,
        "locked items are still owned even when excluded from recipe combining"
    );
    assert!(blades.expect("Blades of Attack in stash").owned);
    assert!(gauntlets.expect("Gauntlets on courier").owned);
    assert!(tp.expect("TP scroll in TP slot").owned);
    let shard_q = shard.expect("Aghanim's Shard");
    assert!(shard_q.owned);
    assert_eq!(shard_q.availability, PurchaseAvailability::Restricted);
    assert!(!blink.expect("Blink Dagger not owned").owned);

    // Verify Buyer::for_view on an earlier snapshot (tick 1 had 2500g vs tick 2's 600g)
    // AND on an inspected spectator seat (SlotId::of::<1>(), Dire), both with ZERO allocations.
    let spectator_view = sample_view(5, None);
    let expected_earlier = reference_catalog(
        session.previous().expect("earlier view"),
        SlotId::of::<0>(),
        &paid_statics,
    );
    let expected_dire = reference_catalog(&spectator_view, SlotId::of::<1>(), &paid_statics);

    ALLOCATIONS.set(0);
    let earlier_buyer = Buyer::for_view(
        session.previous().expect("earlier view"),
        SlotId::of::<0>(),
        &paid_statics,
    )
    .expect("earlier buyer");
    let mut earlier_ok = true;
    for row in &expected_earlier {
        if let Some(q) = earlier_buyer.quote(row.item) {
            earlier_ok &= q.availability == row.availability && q.gold == row.recipe_gold;
        } else {
            earlier_ok = false;
        }
    }
    let dire_buyer = Buyer::for_view(&spectator_view, SlotId::of::<1>(), &paid_statics)
        .expect("spectator dire buyer");
    let mut dire_ok = true;
    for row in &expected_dire {
        if let Some(q) = dire_buyer.quote(row.item) {
            dire_ok &= q.availability == row.availability && q.gold == row.recipe_gold;
        } else {
            dire_ok = false;
        }
    }
    let dire_blink_owned = dire_buyer
        .quote(ItemId::BLINK_DAGGER)
        .is_some_and(|q| q.owned);
    let dire_ward_stock = dire_buyer
        .quote(ItemId::OBSERVER_WARD)
        .and_then(|q| q.stock);
    let allocs_for_view = ALLOCATIONS.get();

    assert_eq!(
        allocs_for_view, 0,
        "Buyer::for_view + full catalog quote performed {allocs_for_view} heap allocations"
    );
    assert!(earlier_ok);
    assert!(dire_ok);
    assert!(dire_blink_owned);
    assert_eq!(dire_ward_stock, Some(1));

    // Verify free_purchases sets gold = 0 while preserving recipe_gold.
    let free_statics = statics(true);
    let free_buyer =
        Buyer::for_view(&spectator_view, SlotId::of::<1>(), &free_statics).expect("free buyer");
    let blink_free = free_buyer
        .quote(ItemId::BLINK_DAGGER)
        .expect("Blink Dagger");
    assert_eq!(blink_free.gold, 0);
    assert_eq!(
        blink_free.recipe_gold,
        u32::try_from(dotaoss_client_sdk::whole_price(ItemId::BLINK_DAGGER).unwrap()).unwrap()
    );
    assert_eq!(blink_free.availability, PurchaseAvailability::Available);
}

/// Unit contract: Invoker receives +1 bonus ability point at levels 6, 12, and 18 (7 at L6, 14 at L12,
/// 21 at L18, 33 at L30); `dotaoss_client::unspent_points` (`unit_queries.rs:23`) omits these bonus
/// points and undercounts Invoker's unspent points by up to 3.
#[test]
#[ignore = "pv3 RED: R4-043 dotaoss_client::unspent_points omits Invoker +1 bonus ability points at levels 6/12/18 (dotaoss_client/src/unit_queries.rs:23)"]
fn invoker_unspent_points_account_for_free_invoke_at_levels_6_12_18() {
    use dotaoss_proto::{
        AbilityId, AbilityView, Aim, HeroId, OwnAbilityView, TalentView, Talents, Team, UnitKind,
    };

    let mk_ab = |id: AbilityId, lvl: u8| AbilityView {
        id,
        level: Some(lvl),
        max_level: 7,
        aim: Aim::Own,
        passive: false,
        on: false,
        own: Some(OwnAbilityView {
            cooldown: None,
            mana_cost: 0,
            range: Some(0),
            learnable: true,
            enabled: true,
            charges: 0,
            charge_restore: None,
        }),
    };
    let mut base = sample_view(1, None).units[0].clone();
    base.team = Team::Radiant;
    base.kind = UnitKind::Hero;
    base.hero = Some(HeroId::INVOKER);
    base.abilities = vec![
        mk_ab(AbilityId::QUAS, 0),
        mk_ab(AbilityId::WEX, 0),
        mk_ab(AbilityId::EXORT, 0),
        mk_ab(AbilityId::INVOKE, 1),
    ];
    let talent = TalentView {
        slot: SlotId::of::<0>(),
        learned: Talents { bits: 0 },
        attribute_bonus: 0,
        may_learn: None,
        may_learn_attribute_bonus: None,
    };
    for (lvl, want) in [(6u8, 7u8), (12, 14), (18, 21), (30, 33)] {
        base.level = lvl;
        let got = dotaoss_client_sdk::ability_points(&base, Some(&talent), Team::Radiant)
            .expect("friendly hero ability points");
        assert_eq!(
            got, want,
            "Invoker at level {lvl} with 0 spent points must have {want} unspent points (got {got})"
        );
    }
}

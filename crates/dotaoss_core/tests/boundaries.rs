use dotaoss_core::{
    ABILITY_COUNT, Berth, Cadence, Catalogue, CellGrid, ChargeRule, Charges, Counts,
    PurchaseCarrier, PurchaseContext, Shelf, ShopAccess, SightBlock, ability_def,
    attribute_bonus_floor, bite, bounty_rune_gold, cheat_refusal, clamp_to_map, creep_spawn_pos,
    hero_bounty, hero_kill_xp, is_linked_sub_ability, lane_polyline, lane_route, level_floor,
    map_of, move_towards, place_shop_purchase, point_ahead, point_along,
    point_box_distance_squared, respawn_wait, rules, rune_spot, runes_due, switch_refusal,
    tree_cells, whole_points,
};
use dotaoss_proto::{
    AbilityId, Angle, Attribute, Cheat, DamageKind, Fixed, ItemId, MAX_MODIFIER_TICKS, MapId,
    RejectReason, SlotId, TalentSlot, Target, Team, Vec2,
};

#[test]
fn movement_preserves_direction_across_the_fixed_range() {
    let low = Vec2 {
        x: Fixed::MIN,
        y: Fixed::MIN,
    };
    let high = Vec2 {
        x: Fixed::MAX,
        y: Fixed::MAX,
    };
    let almost_low = Fixed { raw: i32::MIN + 1 };
    assert_eq!(
        move_towards(low, high, Fixed { raw: 2 }),
        Vec2 {
            x: almost_low,
            y: almost_low
        }
    );
    assert_eq!(
        point_along(high, low, Fixed::MAX),
        move_towards(high, low, Fixed::MAX)
    );
    assert_eq!(move_towards(low, low, Fixed::MIN), low);
    assert_eq!(
        point_box_distance_squared(high, low, low),
        high.distance_squared(low)
    );
}

#[test]
fn heading_and_signed_distance_clamp_the_final_coordinate() {
    let origin = Vec2 {
        x: Fixed { raw: i32::MAX - 1 },
        y: Fixed::ZERO,
    };
    assert_eq!(
        point_ahead(origin, Angle { brads: 0 }, Fixed::ONE).x,
        Fixed::MAX
    );
    let origin = Vec2 {
        x: Fixed { raw: i32::MIN + 1 },
        y: Fixed::ZERO,
    };
    assert_eq!(
        point_ahead(origin, Angle { brads: 32768 }, Fixed::ONE).x,
        Fixed::MIN
    );
    let origin = Vec2::from_ints(-1, 0);
    assert_eq!(
        point_along(origin, Vec2::from_ints(-2, 0), Fixed::MIN).x,
        Fixed::from_int(32767)
    );
}

#[test]
fn clamped_coordinates_have_a_cell_including_the_exact_map_edge() {
    let edge = Fixed::from_int(18432);
    let boundaries = [
        Fixed::MIN,
        Fixed { raw: i32::MIN + 1 },
        Fixed::ZERO,
        edge - Fixed::EPSILON,
        edge,
        edge + Fixed::EPSILON,
        Fixed::MAX,
    ];
    for x in boundaries {
        for y in boundaries {
            assert!(CellGrid::cell_of(clamp_to_map(Vec2 { x, y })).is_some());
        }
    }
    let last = rules::GRID_CELLS - 1;
    assert_eq!(
        CellGrid::cell_of(Vec2 { x: edge, y: edge }),
        Some((last, last))
    );
    assert_eq!(
        CellGrid::cell_of(Vec2 {
            x: edge + Fixed::EPSILON,
            y: edge
        }),
        None
    );
}

#[test]
fn invalid_cells_do_not_alias_valid_cells() {
    let mut cells = CellGrid::open();
    let sight = SightBlock::of_ground(&|_| 0);
    for (cx, cy) in [
        (rules::GRID_CELLS, 0),
        (0, rules::GRID_CELLS),
        (usize::MAX, usize::MAX),
    ] {
        assert!(!cells.cell_open(cx, cy));
        assert!(sight.stops((cx, cy), 0));
        cells.close_cell(cx, cy);
    }
    assert!(cells.cell_open(0, 1));
}

#[test]
fn trees_beyond_the_grid_cover_no_cells() {
    for x in [Fixed::MIN, Fixed::MAX] {
        assert_eq!(tree_cells(Vec2 { x, y: Fixed::ZERO }).count(), 0);
    }
}

#[test]
fn learning_floors_saturate_and_invalid_talent_slots_are_unreachable() {
    let basic = ability_def(AbilityId::MEAT_HOOK).expect("a basic ability");
    assert_eq!(level_floor(basic, 126), 253);
    for level in 127..=u8::MAX {
        assert_eq!(level_floor(basic, level), u8::MAX);
        assert_eq!(attribute_bonus_floor(level), u8::MAX);
    }
    for slot in TalentSlot::COUNT..=u8::MAX {
        assert_eq!(TalentSlot::new(slot), None);
    }
}

#[test]
fn health_and_attribute_calculations_accept_fixed_extremes() {
    assert_eq!(bite(Fixed::MIN, 10, true), 0);
    assert_eq!(whole_points(Fixed::MAX), 32768);
}

#[test]
fn economy_saturates_after_calculating_the_award() {
    assert_eq!(respawn_wait(u8::MAX, u32::MAX, true), u32::MAX);
    assert_eq!(hero_kill_xp(i32::MIN, 0, 1), -279_172_774);
    assert_eq!(hero_kill_xp(i32::MAX, i32::MAX, i32::MAX), i32::MAX);
    assert_eq!(hero_bounty(1, i32::MIN, false), 110);
    assert_eq!(hero_bounty(i32::MAX, i32::MAX, true), i32::MAX);
    assert_eq!(hero_bounty(i32::MIN, i32::MIN, false), i32::MIN);
}

#[test]
fn late_charge_deadlines_saturate_at_the_end_of_the_clock() {
    let rule = ChargeRule {
        max: 2,
        recharge: 10,
    };
    let mut charges = Charges::first_at(u32::MAX - 1);
    charges.catch_up(u32::MAX - 1, rule);
    assert_eq!(charges.next_charge, Some(u32::MAX));
    assert!(charges.spend(u32::MAX - 1, rule));
    assert_eq!(charges.next_charge, Some(u32::MAX));
    charges.catch_up(u32::MAX, rule);
    assert!(charges.spend(u32::MAX, rule));
    assert_eq!(charges.next_charge, Some(u32::MAX));
}

#[test]
fn rune_cadences_skip_unrepresentable_ticks() {
    let schedule = rules::Schedule::of(u32::MAX);
    assert_eq!(
        Cadence {
            first: 1,
            period: 1
        }
        .firing_at(u32::MAX, schedule),
        None
    );
    assert_eq!(
        Cadence {
            first: 0,
            period: 0
        }
        .firing_at(u32::MAX, schedule),
        None
    );
    assert!(runes_due(u32::MAX, schedule, true).opening_bounty);
    assert!(!runes_due(u32::MAX, schedule, false).any());
    assert_eq!(
        bounty_rune_gold(u32::MAX, rules::Schedule::of(0)),
        3_579_178
    );
}

#[test]
fn rune_search_distance_saturates_for_large_attempts() {
    assert_eq!(
        rune_spot(Vec2::default(), Angle { brads: 0 }, 1 + 9 * 100_000_000).x,
        Fixed::MAX
    );
}

#[test]
fn invalid_lanes_have_no_route_or_team_spawn() {
    let map = map_of(MapId(0));
    let center = creep_spawn_pos(map, Team::Neutral, 0);
    for lane in [3, u8::MAX] {
        assert!(lane_polyline(map, lane).is_empty());
        assert!(lane_route(map, Team::Radiant, lane).is_empty());
        assert_eq!(creep_spawn_pos(map, Team::Radiant, lane), center);
        assert_eq!(creep_spawn_pos(map, Team::Dire, lane), center);
    }
}

#[test]
fn cheat_bounds_match_the_simulation() {
    use dotaoss_proto::{
        AbilityListIndex, CheatDamage, CheatHealthPct, CheatHitDamage, CheatHp, CheatMana,
        CheatManaPct, CheatNeutralTier, LaneCreepKind, ModifierTicks,
    };
    let check = |cheat| cheat_refusal(true, cheat, Catalogue::FULL, true);
    // Out-of-domain values are unrepresentable by constructor and rejected at decode.
    assert!(CheatHealthPct::new(0).is_none());
    assert!(CheatHealthPct::new(101).is_none());
    assert!(CheatManaPct::new(101).is_none());
    assert!(CheatDamage::new(0).is_none());
    assert!(CheatDamage::new(1001).is_none());
    assert!(ModifierTicks::new(0).is_none());
    assert!(ModifierTicks::new(MAX_MODIFIER_TICKS + 1).is_none());
    assert!(AbilityListIndex::new(32).is_none());
    assert!(AbilityListIndex::new(u8::MAX).is_none());
    assert!(CheatHp::new(0).is_none());
    assert!(CheatHp::new(dotaoss_proto::MAX_CHEAT_VITALS + 1).is_none());
    assert!(CheatMana::new(-1).is_none());
    assert!(CheatMana::new(dotaoss_proto::MAX_CHEAT_VITALS + 1).is_none());
    assert!(CheatHitDamage::new(0).is_none());
    assert!(CheatHitDamage::new(dotaoss_proto::MAX_CHEAT_HIT_DAMAGE + 1).is_none());
    assert!(CheatNeutralTier::new(0).is_none());
    assert!(CheatNeutralTier::new(5).is_none());
    assert!(LaneCreepKind::new(dotaoss_proto::UnitKind::Hero).is_none());

    for cheat in [
        Cheat::SetPools {
            health: CheatHealthPct::of::<1>(),
            mana: CheatManaPct::of::<0>(),
        },
        Cheat::SetPools {
            health: CheatHealthPct::of::<100>(),
            mana: CheatManaPct::of::<100>(),
        },
        Cheat::Damage {
            target: Target::None,
            amount: CheatDamage::of::<1>(),
            kind: DamageKind::Pure,
        },
        Cheat::Damage {
            target: Target::None,
            amount: CheatDamage::of::<1000>(),
            kind: DamageKind::Pure,
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: ModifierTicks::of::<1>(),
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: ModifierTicks::of::<MAX_MODIFIER_TICKS>(),
        },
        Cheat::LearnAbility {
            slot: AbilityListIndex::of::<0>(),
        },
        Cheat::LearnAbility {
            slot: AbilityListIndex::of::<31>(),
        },
        Cheat::SetVitals {
            target: Target::None,
            vitals: dotaoss_proto::CheatVitals::Hp(CheatHp::of::<1>()),
        },
        Cheat::SetVitals {
            target: Target::None,
            vitals: dotaoss_proto::CheatVitals::Mana(CheatMana::of::<0>()),
        },
        Cheat::SetVitals {
            target: Target::None,
            vitals: dotaoss_proto::CheatVitals::Both {
                hp: CheatHp::of::<{ dotaoss_proto::MAX_CHEAT_VITALS }>(),
                mana: CheatMana::of::<{ dotaoss_proto::MAX_CHEAT_VITALS }>(),
            },
        },
        Cheat::Hit {
            target: Target::None,
            amount: CheatHitDamage::of::<1>(),
            kind: DamageKind::Pure,
            attributed: true,
        },
        Cheat::Hit {
            target: Target::None,
            amount: CheatHitDamage::of::<{ dotaoss_proto::MAX_CHEAT_HIT_DAMAGE }>(),
            kind: DamageKind::Magical,
            attributed: false,
        },
        Cheat::EquipNeutral {
            tier: Some(CheatNeutralTier::of::<1>()),
            artifact: Some(ItemId(164)),
            enchantment: None,
            curio_boost: false,
        },
        Cheat::EquipNeutral {
            tier: Some(CheatNeutralTier::of::<2>()),
            artifact: Some(ItemId(164)),
            enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
                item: ItemId(176),
                level: 1,
            }),
            curio_boost: true,
        },
        Cheat::SpawnUnit {
            unit: dotaoss_proto::DemoUnit::LaneCreep {
                kind: LaneCreepKind::MELEE,
                tier: dotaoss_proto::CreepTier::Normal,
            },
            team: Team::Radiant,
            at: Vec2::from_ints(1000, 1000),
        },
    ] {
        assert_eq!(check(cheat), Ok(()), "{cheat:?}");
    }
    assert_eq!(dotaoss_proto::CheatVitals::from_options(None, None), None);
    for bad in [
        Cheat::EquipNeutral {
            tier: Some(CheatNeutralTier::of::<1>()),
            artifact: Some(ItemId::BLINK_DAGGER),
            enchantment: None,
            curio_boost: false,
        },
        Cheat::EquipNeutral {
            tier: Some(CheatNeutralTier::of::<1>()),
            artifact: Some(ItemId(182)),
            enchantment: None,
            curio_boost: false,
        },
        Cheat::EquipNeutral {
            tier: Some(CheatNeutralTier::of::<1>()),
            artifact: Some(ItemId(164)),
            enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
                item: ItemId::BLINK_DAGGER,
                level: 1,
            }),
            curio_boost: false,
        },
        Cheat::EquipNeutral {
            tier: None,
            artifact: None,
            enchantment: None,
            curio_boost: false,
        },
    ] {
        assert_eq!(check(bad), Err(RejectReason::BadCheat), "{bad:?}");
    }
}

#[test]
fn ward_switch_rejects_every_slot_outside_the_bag() {
    for at in [
        dotaoss_core::BAG_SLOTS,
        rules::TOWN_PORTAL_SLOT,
        dotaoss_proto::NEUTRAL_SLOT,
        usize::MAX,
    ] {
        assert_eq!(
            switch_refusal(at, Some(ItemId::WARD_DISPENSER), false),
            Err(RejectReason::NotInBag)
        );
    }
}

#[test]
fn a_purchase_plan_reserves_charges_across_all_parts() {
    let buyer = SlotId::of::<0>();
    let tango = ItemId::TANGO;
    let held = (
        Counts {
            id: tango,
            charges: 249,
            sentries: 0,
        },
        buyer,
        None,
    );
    let bag = [Some(held), None];
    let context = PurchaseContext {
        hero: Some(PurchaseCarrier {
            bag: Shelf {
                slots: &bag,
                town_portal: None,
                combines: true,
            },
            shops: ShopAccess {
                base: true,
                secret: false,
            },
        }),
        courier: None,
        stash: Shelf {
            slots: &[],
            town_portal: None,
            combines: false,
        },
        universal_shop: false,
        respawning: false,
        shard_waits_for_choice: false,
    };
    assert_eq!(
        place_shop_purchase(buyer, &[tango; 4], &context),
        Ok(vec![
            Berth::Bag(0),
            Berth::Bag(0),
            Berth::Bag(1),
            Berth::Bag(1)
        ])
    );
}

type Held = (Counts, SlotId, Option<Attribute>);

fn purchase_context(
    bag: &[Option<Held>],
    at_home_shop: bool,
    shard_waits_for_choice: bool,
) -> PurchaseContext<'_, Held> {
    PurchaseContext {
        hero: Some(PurchaseCarrier {
            bag: Shelf {
                slots: bag,
                town_portal: None,
                combines: true,
            },
            shops: ShopAccess {
                base: at_home_shop,
                secret: false,
            },
        }),
        courier: None,
        stash: Shelf {
            slots: &[],
            town_portal: None,
            combines: false,
        },
        universal_shop: false,
        respawning: false,
        shard_waits_for_choice,
    }
}

/// Dota 7.42a (build 6997), real client: an Invoker's Shard, bought at the home shop or far from
/// every shop, took the first free bag slot and waited there for the option to be chosen; every
/// other hero's was consumed at once.
#[test]
fn a_shard_takes_a_bag_slot_only_for_a_hero_whose_shard_offers_numbered_options() {
    let buyer = SlotId::of::<0>();
    let shard = [dotaoss_core::SHARD_ITEM];
    let free_slots = [None, None];
    for at_home_shop in [true, false] {
        assert_eq!(
            place_shop_purchase(
                buyer,
                &shard,
                &purchase_context(&free_slots, at_home_shop, false)
            ),
            Ok(vec![Berth::Consumed]),
            "consumed at once, at home shop {at_home_shop}"
        );
        assert_eq!(
            place_shop_purchase(
                buyer,
                &shard,
                &purchase_context(&free_slots, at_home_shop, true)
            ),
            Ok(vec![Berth::Bag(0)]),
            "waits in the first free slot, at home shop {at_home_shop}"
        );
    }
    assert_eq!(
        place_shop_purchase(buyer, &shard, &purchase_context(&[], true, true)),
        Err(RejectReason::InventoryFull),
        "a waiting Shard needs a place to wait"
    );
}

#[test]
fn linked_abilities_match_the_existing_draft_exclusions() {
    let linked: Vec<_> = (0..ABILITY_COUNT as u16)
        .filter(|&id| is_linked_sub_ability(AbilityId(id)))
        .collect();
    assert_eq!(
        linked,
        [
            10, 11, 188, 266, 294, 343, 352, 358, 364, 367, 372, 396, 432, 438, 446, 457, 465, 478,
            485, 493, 507, 535, 561, 591, 596, 601, 607, 614, 644, 655, 657, 658, 659, 666, 667,
            682, 683, 686, 688, 691, 710, 713, 723, 736, 743, 744, 749, 755, 758, 763, 766, 771,
            774, 776, 777, 778, 779, 785, 786, 787, 798, 799, 801, 806, 812, 846, 855, 860, 903,
            932,
        ]
    );
    assert!(!is_linked_sub_ability(AbilityId(u16::MAX)));
}

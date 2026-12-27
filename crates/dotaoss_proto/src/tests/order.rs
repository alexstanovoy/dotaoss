//! The bounds an applied modifier spec must stay within.

use crate::*;

/// One spec per scale field, all others nominal, the named one set to `scale`.
fn with_scale(scale: i32) -> [ModifierSpec; 9] {
    let mut specs = [ModifierSpec::NOMINAL; 9];
    specs[0].physical_damage = scale;
    specs[1].magic_damage = scale;
    specs[2].pure_damage = scale;
    specs[3].cooldown_rate = scale;
    specs[4].mana_cost_rate = scale;
    specs[5].move_speed = scale;
    specs[6].max_hp = scale;
    specs[7].max_mana = scale;
    specs[8].gold_income = scale;
    specs
}

#[test]
fn a_nominal_spec_is_bounded_and_changes_nothing() {
    assert!(ModifierSpec::NOMINAL.is_bounded());
    assert!(ModifierSpec::NOMINAL.is_nominal());
}

#[test]
fn a_resistance_delta_at_its_farthest_is_still_bounded() {
    let mut spec = ModifierSpec::NOMINAL;
    spec.magic_resist = ModifierSpec::MAX_RESIST;
    assert!(spec.is_bounded());
    spec.magic_resist = -ModifierSpec::MAX_RESIST;
    assert!(spec.is_bounded());
    spec = ModifierSpec::NOMINAL;
    spec.status_resist = ModifierSpec::MAX_STATUS_RESIST;
    assert!(spec.is_bounded());
}

#[test]
fn a_resistance_delta_beyond_its_bound_is_rejected() {
    let mut spec = ModifierSpec::NOMINAL;
    spec.magic_resist = ModifierSpec::MAX_RESIST + 1;
    assert!(!spec.is_bounded(), "{spec:?} must be rejected");
    spec.magic_resist = -ModifierSpec::MAX_RESIST - 1;
    assert!(!spec.is_bounded(), "{spec:?} must be rejected");
    spec = ModifierSpec::NOMINAL;
    spec.status_resist = -1;
    assert!(!spec.is_bounded(), "{spec:?} must be rejected");
    spec.status_resist = ModifierSpec::MAX_STATUS_RESIST + 1;
    assert!(!spec.is_bounded(), "{spec:?} must be rejected");
}

#[test]
fn a_scale_at_either_bound_is_bounded_in_every_field() {
    for scale in [ModifierSpec::MIN_SCALE, ModifierSpec::MAX_SCALE] {
        for spec in with_scale(scale) {
            assert!(spec.is_bounded(), "{spec:?} must be accepted");
        }
    }
}

#[test]
fn a_scale_beyond_its_bounds_is_rejected_in_every_field() {
    for scale in [ModifierSpec::MIN_SCALE - 1, ModifierSpec::MAX_SCALE + 1] {
        for spec in with_scale(scale) {
            assert!(!spec.is_bounded(), "{spec:?} must be rejected");
        }
    }
}

#[test]
fn out_of_domain_slots_indices_and_registered_ids_fail_decode() {
    for index in 0..=u8::MAX {
        let raw = postcard::to_allocvec(&index).expect("encode u8");

        assert_eq!(
            postcard::from_bytes::<AbilitySlot>(&raw).is_ok(),
            usize::from(index) < MAX_ABILITY_SLOTS
        );
        assert_eq!(
            postcard::from_bytes::<ItemSlot>(&raw).is_ok(),
            usize::from(index) <= NEUTRAL_SLOT
        );
        assert_eq!(
            postcard::from_bytes::<TalentSlot>(&raw).is_ok(),
            index < TalentSlot::COUNT
        );
        assert_eq!(
            postcard::from_bytes::<SeatSlot>(&raw).is_ok(),
            usize::from(index) < MAX_SEATS
        );
        assert_eq!(
            postcard::from_bytes::<SlotId>(&raw).is_ok(),
            usize::from(index) < MAX_SEATS || index == u8::MAX
        );
        assert_eq!(
            postcard::from_bytes::<StashSlot>(&raw).is_ok(),
            (HERO_ITEM_SLOTS..(HERO_ITEM_SLOTS + STASH_SLOTS)).contains(&usize::from(index))
        );
        assert_eq!(
            postcard::from_bytes::<ArtifactIndex>(&raw).is_ok(),
            usize::from(index) < MAX_NEUTRAL_ARTIFACTS
        );
        assert_eq!(
            postcard::from_bytes::<EnchantmentIndex>(&raw).is_ok(),
            usize::from(index) < MAX_NEUTRAL_ENCHANTMENTS
        );
        assert_eq!(
            postcard::from_bytes::<AbilityListIndex>(&raw).is_ok(),
            usize::from(index) < MAX_ABILITY_LIST_SLOTS
        );
    }

    // ChooseUpgrade option 0 fails decode; 1..=255 succeeds.
    let bad_upgrade = postcard::to_allocvec(&(20u8, UpgradeKind::Scepter, 0u8)).expect("encode");
    assert_eq!(
        decode_payload::<Order>(&bad_upgrade),
        Err(CodecError::Malformed)
    );
    let ok_upgrade = postcard::to_allocvec(&(20u8, UpgradeKind::Scepter, 1u8)).expect("encode");
    assert_eq!(
        decode_payload::<Order>(&ok_upgrade),
        Ok(Order::ChooseUpgrade {
            upgrade: UpgradeKind::Scepter,
            option: core::num::NonZeroU8::new(1).expect("nonzero"),
        })
    );

    // Unregistered ItemId, HeroId, NeutralId fail decode.
    let bad_item = postcard::to_allocvec(&u16::MAX).expect("encode");
    assert_eq!(
        decode_payload::<ItemId>(&bad_item),
        Err(CodecError::Malformed)
    );
    assert_eq!(
        decode_payload::<HeroId>(&bad_item),
        Err(CodecError::Malformed)
    );
    assert_eq!(
        decode_payload::<NeutralId>(&bad_item),
        Err(CodecError::Malformed)
    );
    // Order::Buy with unregistered ItemId fails decode.
    let bad_buy = postcard::to_allocvec(&(6u8, u16::MAX)).expect("encode");
    assert_eq!(
        decode_payload::<Order>(&bad_buy),
        Err(CodecError::Malformed)
    );
    // DraftAction::{PickHero, Ban, Draft} with unregistered HeroId and SetCaptain with 255 fail decode.
    for variant in [0u8, 3u8, 4u8] {
        let bad_draft = postcard::to_allocvec(&(variant, u16::MAX)).expect("encode");
        assert_eq!(
            decode_payload::<DraftAction>(&bad_draft),
            Err(CodecError::Malformed)
        );
    }
    let bad_captain = postcard::to_allocvec(&(2u8, u8::MAX)).expect("encode");
    assert_eq!(
        decode_payload::<DraftAction>(&bad_captain),
        Err(CodecError::Malformed)
    );
    // ClientMsg::ViewAs with Some(255) fails decode.
    let bad_view_as = postcard::to_allocvec(&(5u8, Some(u8::MAX))).expect("encode");
    assert_eq!(
        decode_payload::<ClientMsg>(&bad_view_as),
        Err(CodecError::Malformed)
    );
    // Body::Text past MAX_CHAT_BYTES fails decode.
    let over_chat = Body::Text("a".repeat(MAX_CHAT_BYTES + 1));
    let raw_over_chat = postcard::to_allocvec(&over_chat).expect("encode oversized chat");
    assert_eq!(
        decode_payload::<Body>(&raw_over_chat),
        Err(CodecError::Malformed)
    );
    let exact_chat = Body::Text("a".repeat(MAX_CHAT_BYTES));
    let raw_exact_chat = postcard::to_allocvec(&exact_chat).expect("encode exact chat");
    assert_eq!(decode_payload::<Body>(&raw_exact_chat), Ok(exact_chat));
}

#[test]
fn narrowed_order_targets_and_map_pos_reject_out_of_domain_wire_values() {
    // Vector (3) and VectorUnit (4) tags must fail decode for NavTarget, AttackTarget, PutTarget.
    let vector = Target::Vector {
        start: Vec2::from_ints(100, 200),
        end: Vec2::from_ints(300, 400),
    };
    let vector_unit = Target::VectorUnit {
        unit: EntityId::new(1, 1),
        end: Vec2::from_ints(300, 400),
    };
    for bad_target in [vector, vector_unit] {
        let raw = postcard::to_allocvec(&bad_target).expect("encode target");
        assert_eq!(
            decode_payload::<NavTarget>(&raw),
            Err(CodecError::Malformed)
        );
        assert_eq!(
            decode_payload::<AttackTarget>(&raw),
            Err(CodecError::Malformed)
        );
        assert_eq!(
            decode_payload::<PutTarget>(&raw),
            Err(CodecError::Malformed)
        );
        assert!(NavTarget::try_from(bad_target).is_err());
        assert!(AttackTarget::try_from(bad_target).is_err());
        assert!(PutTarget::try_from(bad_target).is_err());
        assert!(TakeTarget::try_from(bad_target).is_err());
    }
    assert!(TakeTarget::try_from(Target::None).is_err());
    assert!(TakeTarget::try_from(Target::Pos(Vec2::ZERO)).is_err());
    let id = EntityId::new(7, 2);
    assert_eq!(TakeTarget::try_from(Target::Unit(id)), Ok(TakeTarget(id)));

    // MapPos rejects negative or past-extent coordinates on decode and construction.
    let max = Fixed::from_int(MAP_EXTENT);
    for ok_pos in [
        Vec2::ZERO,
        Vec2::from_ints(MAP_EXTENT, MAP_EXTENT),
        Vec2 {
            x: max,
            y: Fixed::ZERO,
        },
    ] {
        let map_pos = MapPos::new(ok_pos).expect("in-map");
        let raw = postcard::to_allocvec(&map_pos).expect("encode map pos");
        assert_eq!(decode_payload::<MapPos>(&raw), Ok(map_pos));
    }
    for bad_pos in [
        Vec2::from_ints(-1, 0),
        Vec2::from_ints(0, -1),
        Vec2::from_ints(MAP_EXTENT + 1, 0),
        Vec2::from_ints(0, MAP_EXTENT + 1),
        Vec2 {
            x: Fixed { raw: max.raw + 1 },
            y: Fixed::ZERO,
        },
    ] {
        assert_eq!(MapPos::new(bad_pos), None);
        let raw = postcard::to_allocvec(&bad_pos).expect("encode raw vec2");
        assert_eq!(decode_payload::<MapPos>(&raw), Err(CodecError::Malformed));
        // SeatOrder::Scan (variant 2) with off-map Vec2 must fail decode.
        let raw_scan = postcard::to_allocvec(&(2u8, bad_pos)).expect("encode bad scan");
        assert_eq!(
            decode_payload::<SeatOrder>(&raw_scan),
            Err(CodecError::Malformed)
        );
    }

    // OutgoingOrder routes Unit / Seat / Cheat onto distinct ClientMsg variants.
    let seen = Tick::new(42);
    assert!(matches!(
        OutgoingOrder::unit(1, None, Order::LearnAttributeBonus, seen, QueueMode::Now).message(),
        ClientMsg::Order { seq: 1, .. }
    ));
    assert!(matches!(
        OutgoingOrder::seat(2, SeatOrder::Glyph, seen).message(),
        ClientMsg::SeatOrder {
            seq: 2,
            order: SeatOrder::Glyph,
            ..
        }
    ));
    assert!(matches!(
        OutgoingOrder::cheat(3, None, Cheat::Refresh, seen).message(),
        ClientMsg::Cheat { seq: 3, .. }
    ));
}

#[test]
fn out_of_domain_cheats_and_demo_units_fail_decode() {
    // Economy bounds
    for bad_gold in [-MAX_CHEAT_GOLD - 1, MAX_CHEAT_GOLD + 1, i32::MIN, i32::MAX] {
        for tag in [0u8, 54u8] {
            let bytes = postcard::to_allocvec(&(tag, bad_gold)).expect("encode");
            assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
        }
    }
    for bad_xp in [0u32, MAX_CHEAT_EXPERIENCE + 1, u32::MAX] {
        let bytes = postcard::to_allocvec(&(32u8, bad_xp)).expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
    }
    for bad_madstone in [0u16, MAX_CHEAT_MADSTONE + 1, u16::MAX] {
        let bytes = postcard::to_allocvec(&(36u8, bad_madstone)).expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
    }

    // Modifier spec and duration bounds
    let bad_spec = ModifierSpec {
        magic_resist: ModifierSpec::MAX_RESIST + 1,
        ..ModifierSpec::NOMINAL
    };
    let bad_spec_bytes =
        postcard::to_allocvec(&(4u8, Target::None, bad_spec, Ticks::new(30))).expect("encode");
    assert_eq!(
        decode_payload::<Cheat>(&bad_spec_bytes),
        Err(CodecError::Malformed)
    );
    for bad_ticks in [0u32, MAX_MODIFIER_TICKS + 1] {
        let bytes =
            postcard::to_allocvec(&(30u8, Target::None, Ticks::new(bad_ticks))).expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
        let bytes =
            postcard::to_allocvec(&(26u8, Target::None, Ticks::new(bad_ticks))).expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
        let bytes =
            postcard::to_allocvec(&(31u8, Target::None, ControlKind::Stun, Ticks::new(bad_ticks)))
                .expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
    }

    // Vitals, damage, restore, refresh, game time, neutral tier, ability list index
    for (hp, mana) in [(0u8, 50u8), (101, 50), (50, 101)] {
        let bytes = postcard::to_allocvec(&(24u8, hp, mana)).expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
    }
    for bad_dmg in [0u16, MAX_CHEAT_DAMAGE + 1] {
        let bytes = postcard::to_allocvec(&(25u8, Target::None, bad_dmg, DamageKind::Pure))
            .expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
    }
    for bad_hit in [0u32, MAX_CHEAT_HIT_DAMAGE + 1] {
        let bytes = postcard::to_allocvec(&(51u8, Target::None, bad_hit, DamageKind::Pure, false))
            .expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
    }
    for (tag, bp, t) in [
        (0u8, 0u16, 10u32),
        (0u8, 10_001, 10),
        (1u8, 0, 10),
        (1u8, 10_001, 10),
        (0u8, 100, 0),
    ] {
        let bytes = postcard::to_allocvec(&(33u8, tag, bp, Ticks::new(t))).expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
    }
    let bad_refresh = postcard::to_allocvec(&(39u8, 3u8)).expect("encode");
    assert_eq!(
        decode_payload::<Cheat>(&bad_refresh),
        Err(CodecError::Malformed)
    );
    for (tag, val) in [
        (0u8, 0i32),
        (0u8, MAX_CHEAT_VITALS + 1),
        (1u8, -1i32),
        (1u8, MAX_CHEAT_VITALS + 1),
        (3u8, 100i32),
    ] {
        let bytes = postcard::to_allocvec(&(47u8, Target::None, tag, val)).expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
    }
    let bad_time = postcard::to_allocvec(&(37u8, MAX_CHEAT_GAME_TIME_SECS + 1)).expect("encode");
    assert_eq!(
        decode_payload::<Cheat>(&bad_time),
        Err(CodecError::Malformed)
    );
    let bad_ability_idx = postcard::to_allocvec(&(35u8, 32u8)).expect("encode");
    assert_eq!(
        decode_payload::<Cheat>(&bad_ability_idx),
        Err(CodecError::Malformed)
    );
    for bad_tier in [0u8, MAX_NEUTRAL_TIER + 1] {
        let bytes = postcard::to_allocvec(&(
            50u8,
            Some(bad_tier),
            Some(ItemId(164)),
            None::<NeutralEnchantmentView>,
            false,
        ))
        .expect("encode");
        assert_eq!(decode_payload::<Cheat>(&bytes), Err(CodecError::Malformed));
    }
    // DemoUnit: non-lane-creep UnitKind and unregistered NeutralId fail decode.
    let bad_creep =
        postcard::to_allocvec(&(0u8, UnitKind::Hero, CreepTier::Normal)).expect("encode");
    assert_eq!(
        decode_payload::<DemoUnit>(&bad_creep),
        Err(CodecError::Malformed)
    );
    let bad_neutral = postcard::to_allocvec(&(1u8, u16::MAX)).expect("encode");
    assert_eq!(
        decode_payload::<DemoUnit>(&bad_neutral),
        Err(CodecError::Malformed)
    );
}

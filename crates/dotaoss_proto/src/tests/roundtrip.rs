//! Every message survives a trip through the wire format unchanged.

use super::fixtures::*;
use crate::limits::{MAX_SIDE_BARS, MAX_SIDE_IMAGES};
use crate::*;

fn roundtrip<T>(value: &T) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned,
{
    let frame = encode_frame_to_vec(value).expect("encode");
    let mut reader = FrameReader::new();
    reader.push(&frame).expect("push");
    reader
        .next_message::<T>()
        .expect("decode")
        .expect("one whole frame was pushed")
}

#[test]
fn client_messages_survive() {
    for msg in all_client_msgs() {
        assert_eq!(roundtrip(&msg), msg, "{}", client_msg_name(&msg));
    }
}

#[test]
fn server_messages_survive() {
    for msg in all_server_msgs() {
        assert_eq!(roundtrip(&msg), msg, "{}", server_msg_name(&msg));
    }
}

#[test]
fn attack_launch_appends_event_tag_twenty_six_and_maps_only_disclosed_handles() {
    let mut event = EventKind::AttackLaunched {
        attacker: entity(7),
        target: Some(entity(9)),
    };
    assert_eq!(postcard::to_allocvec(&event).expect("encode")[0], 26);
    event.visit_ids(&mut |id| *id = EntityId::new(id.index() + 100, id.generation()));
    assert_eq!(
        event,
        EventKind::AttackLaunched {
            attacker: entity(107),
            target: Some(entity(109))
        }
    );
    assert_eq!(roundtrip(&event), event);
    let concealed = EventKind::AttackLaunched {
        attacker: entity(7),
        target: None,
    };
    assert_eq!(roundtrip(&concealed), concealed);
}

#[test]
fn orders_survive() {
    for order in all_orders() {
        assert_eq!(roundtrip(&order), order, "{order:?}");
    }
}

#[test]
fn events_survive() {
    for event in all_events() {
        assert_eq!(roundtrip(&event), event, "{event:?}");
    }
}

#[test]
fn replay_records_survive() {
    for record in all_replay_records() {
        assert_eq!(roundtrip(&record), record, "{record:?}");
    }
}

#[test]
fn extreme_scalars_survive() {
    for raw in [0, 1, -1, i32::MIN, i32::MAX] {
        let value = Fixed { raw };
        assert_eq!(roundtrip(&value), value, "{value:?}");
    }
    for brads in [0u16, 1, 16384, 32768, 65535] {
        let angle = Angle { brads };
        assert_eq!(roundtrip(&angle), angle);
    }
}

#[test]
fn absent_optionals_stay_absent() {
    let mut view = player_view(0);
    view.set_gold(None);
    view.unit = None;
    view.set_courier_respawn_left(None);
    let decoded = roundtrip(&view);
    assert_eq!(decoded.gold(), None, "enemy gold must not appear");
    assert_eq!(
        decoded.unit, None,
        "a hero kept from a side must not appear"
    );
    assert_eq!(
        decoded.courier_respawn_left(),
        None,
        "absent courier respawn timer must stay absent"
    );
}

#[test]
fn empty_collections_survive() {
    let view = empty_world_view();
    assert_eq!(roundtrip(&view), view);
}

#[test]
fn replay_seat_names_are_bounded_in_utf8_bytes() {
    for name in [
        String::new(),
        "x".repeat(MAX_SHOWN_NAME_BYTES),
        "🙂".repeat(MAX_SHOWN_NAME_BYTES / 4),
    ] {
        let record = ReplayRecord::SeatName {
            slot: SlotId::of::<0>(),
            name,
            bot: false,
        };
        assert_eq!(roundtrip(&record), record);
    }
    for name in [
        "x".repeat(MAX_SHOWN_NAME_BYTES + 1),
        "🙂".repeat(MAX_SHOWN_NAME_BYTES / 4 + 1),
    ] {
        let record = ReplayRecord::SeatName {
            slot: SlotId::of::<0>(),
            name,
            bot: true,
        };
        let bytes = encode_frame_to_vec(&record).expect("encode hostile record");
        assert_eq!(
            decode_payload::<ReplayRecord>(&bytes[LEN_PREFIX..]),
            Err(CodecError::Malformed)
        );
    }
}

/// A frame of side facts, whatever their size, as a hostile server could write it.
fn side_facts_frame(images: usize, bars: usize, bar_len: usize) -> Vec<u8> {
    let record = ReplayRecord::SideFacts(SideFacts {
        tick: Tick::new(1),
        images: vec![(entity(1), entity(2)); images],
        enemy_bars: vec![(entity(3), vec![AbilityId(4); bar_len]); bars],
    });
    let bytes = encode_frame_to_vec(&record).expect("encode hostile record");
    bytes[LEN_PREFIX..].to_vec()
}

#[test]
fn side_facts_at_their_bounds_survive() {
    let record = ReplayRecord::SideFacts(SideFacts {
        tick: Tick::new(1),
        images: vec![(entity(1), entity(2)); MAX_SIDE_IMAGES],
        enemy_bars: vec![(entity(3), vec![AbilityId(4); MAX_ABILITY_SLOTS]); MAX_SIDE_BARS],
    });
    assert_eq!(roundtrip(&record), record);
}

#[test]
fn side_facts_past_a_bound_are_refused_before_they_are_held() {
    let refused = [
        ("images", side_facts_frame(MAX_SIDE_IMAGES + 1, 0, 0)),
        ("bars", side_facts_frame(0, MAX_SIDE_BARS + 1, 1)),
        (
            "abilities of one bar",
            side_facts_frame(0, 1, MAX_ABILITY_SLOTS + 1),
        ),
    ];
    for (what, payload) in refused {
        assert_eq!(
            decode_payload::<ReplayRecord>(&payload),
            Err(CodecError::Malformed),
            "side facts with too many {what}"
        );
    }
}

#[test]
fn side_facts_cut_short_are_refused() {
    let payload = side_facts_frame(2, 1, 3);
    for len in 1..payload.len() {
        assert_eq!(
            decode_payload::<ReplayRecord>(&payload[..len]),
            Err(CodecError::Malformed),
            "side facts cut after {len} of {} bytes",
            payload.len()
        );
    }
}

#[test]
fn match_departures_cannot_allocate_more_entries_than_seats() {
    let mut stats = match_stats();
    stats.leaves = vec![
        MatchLeave {
            slot: SlotId::of::<0>(),
            tick: Tick::new(12),
        };
        MAX_SEATS
    ];
    assert_eq!(roundtrip(&stats), stats);
    stats.leaves.push(MatchLeave {
        slot: SlotId::of::<0>(),
        tick: Tick::new(13),
    });
    let bytes = encode_frame_to_vec(&stats).expect("encode hostile result");
    assert_eq!(
        decode_payload::<MatchStats>(&bytes[LEN_PREFIX..]),
        Err(CodecError::Malformed)
    );
}

#[test]
fn secret_shop_sequences_are_bounded_before_decoding() {
    for (shops, corners) in [(MAX_SECRET_SHOPS + 1, 3), (1, MAX_SHOP_ZONE_CORNERS + 1)] {
        let mut info = match_info();
        info.secret_shops = vec![
            ShopZoneView {
                pos: Vec2::ZERO,
                corners: vec![Vec2::ZERO; corners]
            };
            shops
        ];
        let bytes = encode_frame_to_vec(&ServerMsg::MatchStart {
            info: Box::new(info),
        })
        .expect("encode invalid server data");
        let mut reader = FrameReader::new();
        reader.push(&bytes).expect("push");
        assert!(
            matches!(
                reader.next_message::<ServerMsg>(),
                Err(CodecError::Malformed)
            ),
            "shops={shops} corners={corners}"
        );
    }
}

#[test]
fn death_gold_awards_are_bounded_before_decoding() {
    let award = GoldAward {
        recipient: SlotId::of::<0>(),
        team: Team::Radiant,
        kind: GoldAwardKind::FlagbearerBonus,
        amount: 49,
        gross: 49,
    };
    let death = |count| EventKind::Died {
        credited_hero: None,
        unit: entity(100),
        killer: Some(entity(7)),
        denied: false,
        gold: 0,
        bounty: Some(86),
        assists: 0,
        awards: Some(Box::new(vec![award; count])),
        bounty_gross: None,
    };
    let maximum = death(MAX_DEATH_GOLD_AWARDS);
    assert_eq!(roundtrip(&maximum), maximum);
    let bytes =
        encode_frame_to_vec(&death(MAX_DEATH_GOLD_AWARDS + 1)).expect("encode invalid award list");
    let mut reader = FrameReader::new();
    reader.push(&bytes).expect("push");
    assert!(matches!(
        reader.next_message::<EventKind>(),
        Err(CodecError::Malformed)
    ));
}

#[test]
fn assist_gold_appends_tag_two_without_changing_existing_award_tags() {
    assert_eq!(
        postcard::to_allocvec(&GoldAwardKind::KillBounty).expect("kill tag"),
        [0]
    );
    assert_eq!(
        postcard::to_allocvec(&GoldAwardKind::FlagbearerBonus).expect("flag tag"),
        [1]
    );
    let kind: GoldAwardKind = postcard::from_bytes(&[2]).expect("append-only assist gold tag");
    let award = GoldAward {
        recipient: SlotId::of::<2>(),
        team: Team::Radiant,
        kind,
        amount: 77,
        gross: 77,
    };
    assert_eq!(roundtrip(&award), award);
}

#[test]
fn death_gold_awards_hold_each_component_for_every_seat() {
    let mut awards = Vec::new();
    for seat in 0..MAX_SEATS {
        for kind in [
            GoldAwardKind::KillBounty,
            GoldAwardKind::AssistGold,
            GoldAwardKind::FlagbearerBonus,
        ] {
            awards.push(GoldAward {
                recipient: SlotId::new(seat as u8).expect("fixture seat"),
                team: Team::Radiant,
                kind,
                amount: 66,
                gross: 66,
            });
        }
    }
    let death = EventKind::Died {
        credited_hero: None,
        unit: entity(100),
        killer: None,
        denied: false,
        gold: 0,
        bounty: Some(133),
        assists: 0,
        awards: Some(Box::new(awards)),
        bounty_gross: None,
    };
    assert_eq!(roundtrip(&death), death);
    let mut oversized = death;
    if let EventKind::Died {
        awards: Some(awards),
        ..
    } = &mut oversized
    {
        awards.push(awards[0]);
    }
    let bytes = encode_frame_to_vec(&oversized).expect("encode excess awards");
    let mut reader = FrameReader::new();
    reader.push(&bytes).expect("push");
    assert!(
        matches!(
            reader.next_message::<EventKind>(),
            Err(CodecError::Malformed)
        ),
        "the expanded list remains bounded"
    );
}

#[test]
fn gross_bounty_is_appended_after_the_credited_hero() {
    let original = (
        3u32,
        entity(100),
        Some(entity(7)),
        false,
        0i32,
        Some(0i32),
        0u16,
        None::<Box<Vec<GoldAward>>>,
        None::<Box<EntityId>>,
    );
    let mut payload = postcard::to_allocvec(&original).expect("the death before the gross bounty");
    payload.extend(postcard::to_allocvec(&Some(40u16)).expect("the gross bounty"));
    let (death, rest) =
        postcard::take_from_bytes::<EventKind>(&payload).expect("decode the extended death");
    assert!(rest.is_empty(), "the gross bounty is field 8, the last");
    assert!(matches!(
        death,
        EventKind::Died {
            bounty: Some(0),
            bounty_gross: Some(40),
            ..
        }
    ));
    assert_eq!(postcard::to_allocvec(&death).unwrap(), payload);
}

#[test]
fn gold_award_gross_is_appended_after_the_amount() {
    let original = (
        SlotId::of::<2>(),
        Team::Dire,
        GoldAwardKind::KillBounty,
        0i32,
    );
    let mut payload = postcard::to_allocvec(&original).expect("the award before the gross");
    payload.extend(postcard::to_allocvec(&123i32).expect("the gross"));
    let (award, rest) =
        postcard::take_from_bytes::<GoldAward>(&payload).expect("decode the extended award");
    assert!(rest.is_empty(), "the gross is field 4, the last");
    assert_eq!((award.amount, award.gross), (0, 123));
    assert_eq!(postcard::to_allocvec(&award).unwrap(), payload);
}

#[test]
fn credited_hero_is_appended_after_legacy_death_fields_and_remapped() {
    // Died remains variant 3; its original fields 0..6 retain their byte order.
    let original = (
        3u32,
        entity(100),
        Some(entity(7)),
        false,
        0i32,
        Some(133i32),
        0u16,
        None::<Box<Vec<GoldAward>>>,
    );
    let mut payload = postcard::to_allocvec(&original).expect("legacy death prefix");
    payload.extend(postcard::to_allocvec(&Some(entity(8))).expect("new optional hero"));
    payload.extend(postcard::to_allocvec(&None::<u16>).expect("the gross bounty after it"));
    let (mut death, rest) =
        postcard::take_from_bytes::<EventKind>(&payload).expect("decode extended death");
    assert!(
        rest.is_empty(),
        "the new hero is field 7, immediately after the old fields"
    );
    assert!(matches!(death, EventKind::Died { killer: Some(killer), .. } if killer == entity(7)));
    let mut visited = Vec::new();
    death.visit_ids(&mut |id| visited.push(*id));
    assert_eq!(visited, [entity(100), entity(7), entity(8)]);
    assert_eq!(postcard::to_allocvec(&death).unwrap(), payload);
}

#[test]
fn death_credit_event_batches_keep_the_decoded_memory_limit() {
    assert!(
        MAX_EVENTS_PER_BATCH * size_of::<EventKind>() + 3 * MAX_PAYLOAD_LEN <= MAX_DECODED_BYTES
    );
    // The minimum-size event makes both the exact-cap and over-cap payloads
    // fit the wire budget. Reading an extra entry must fail, never truncate.
    #[derive(serde::Deserialize, serde::Serialize, Debug, PartialEq)]
    struct Batch(
        #[serde(deserialize_with = "crate::bounded::seq::<_, _, { MAX_EVENTS_PER_BATCH }>")]
        Vec<EventKind>,
    );
    let mut batch = Batch(vec![
        EventKind::TreeGrew { at: Vec2::ZERO };
        MAX_EVENTS_PER_BATCH
    ]);
    assert_eq!(roundtrip(&batch), batch);
    batch.0.push(EventKind::TreeGrew { at: Vec2::ZERO });
    let bytes = postcard::to_allocvec(&batch).unwrap();
    assert!(bytes.len() <= MAX_PAYLOAD_LEN);
    assert_eq!(
        postcard::from_bytes::<Batch>(&bytes).unwrap_err(),
        postcard::Error::SerdeDeCustom
    );
}

#[test]
fn a_snapshot_lair_list_is_bounded_before_it_is_folded() {
    let mut view = empty_world_view();
    let lair = LairView {
        predicted_respawn_at: None,
        lair: 0,
        fell_at: None,
        falls: 0,
        alive_known_by: SeenBy {
            radiant: false,
            dire: false,
        },
    };
    view.lairs = vec![lair; limits::MAX_LAIRS];
    assert_eq!(roundtrip(&view), view);
    view.lairs.push(lair);
    let frame = encode_frame_to_vec(&view).expect("small encoded frame");
    let mut reader = FrameReader::new();
    reader.push(&frame).expect("push");
    assert_eq!(
        reader.next_message::<WorldView>(),
        Err(CodecError::Malformed)
    );
}

#[test]
fn mega_creeps_use_claimed_event_tag_twenty_eight() {
    for team in [Team::Radiant, Team::Dire] {
        let event = EventKind::MegaCreeps { team };
        assert_eq!(
            postcard::to_allocvec(&event).expect("encode mega creeps")[0],
            28
        );
        assert_eq!(roundtrip(&event), event);
    }
}

#[test]
fn action_phases_keep_their_wire_tags_and_counters_without_entity_handles() {
    for (tag, phase) in [
        UnitActionPhase::IdleMove,
        UnitActionPhase::AttackWindup,
        UnitActionPhase::AttackBackswing,
        UnitActionPhase::CastPoint,
        UnitActionPhase::Channel,
        UnitActionPhase::CastBackswing,
    ]
    .into_iter()
    .enumerate()
    {
        let value = ActionPhaseView {
            phase,
            elapsed: Ticks::new(7),
        };
        assert_eq!(
            postcard::to_allocvec(&value).expect("encode"),
            vec![tag as u8, 7]
        );
        assert_eq!(roundtrip(&value), value);
    }
    let maximum = ActionPhaseView {
        phase: UnitActionPhase::Channel,
        elapsed: Ticks::new(u32::MAX - 1),
    };
    assert_eq!(roundtrip(&maximum), maximum);
}

#[test]
fn scan_view_roundtrips_and_enforces_radar_bounds() {
    let order = SeatOrder::Scan {
        at: MapPos::from_ints(7000, 9000).expect("scan pos"),
    };
    assert_eq!(postcard::to_allocvec(&order).expect("encode order")[0], 2);
    assert_eq!(roundtrip(&order), order);
    let radar = RadarView {
        at: Vec2::from_ints(7000, 9000),
        ticks_left: Ticks::new(120),
        found: true,
    };
    let scan = |count: usize| ScanView {
        team: Team::Dire,
        charges: 1,
        next_charge_in: Some(Ticks::new(30)),
        radars: vec![radar; count],
    };
    let ok = scan(MAX_SCAN_RADARS);
    assert_eq!(roundtrip(&ok), ok);
    let too_many = postcard::to_allocvec(&scan(MAX_SCAN_RADARS + 1)).expect("encode scan");
    assert!(postcard::from_bytes::<ScanView>(&too_many).is_err());
}

#[test]
fn neutral_offer_view_roundtrips_and_enforces_offer_bounds() {
    let order = Order::CraftNeutral {
        artifact: ArtifactIndex::of::<2>(),
        enchantment: EnchantmentIndex::of::<1>(),
    };
    assert_eq!(postcard::to_allocvec(&order).expect("encode order")[0], 16);
    assert_eq!(roundtrip(&order), order);
    let view = |artifacts: usize, enchantments: usize| NeutralOfferView {
        madstone: 10,
        madstone_cap: Some(16),
        crafted_tier: 1,
        recrafts: 0,
        offer_tier: Some(2),
        craft_cost: Some(10),
        artifacts: vec![ItemId(164); artifacts],
        enchantments: vec![
            NeutralEnchantmentView {
                item: ItemId(176),
                level: 2,
            };
            enchantments
        ],
    };
    let ok = view(MAX_NEUTRAL_ARTIFACTS, MAX_NEUTRAL_ENCHANTMENTS);
    assert_eq!(roundtrip(&ok), ok);
    let too_many_artifacts =
        postcard::to_allocvec(&view(MAX_NEUTRAL_ARTIFACTS + 1, 1)).expect("encode");
    assert!(postcard::from_bytes::<NeutralOfferView>(&too_many_artifacts).is_err());
    let too_many_enchantments =
        postcard::to_allocvec(&view(1, MAX_NEUTRAL_ENCHANTMENTS + 1)).expect("encode");
    assert!(postcard::from_bytes::<NeutralOfferView>(&too_many_enchantments).is_err());
}

#[test]
fn zero_copy_tick_and_spectate_encoders_match_owned_server_msg_bytes() {
    let mut rec = SideRecord::with_pool_owner(42, Team::Radiant);
    rec.tick = Tick::new(123);
    rec.view = world_view(2);
    rec.events = all_events();
    rec.orders = vec![slot_order(0)];
    let fast = ServerMsg::encode_tick_without_orders_frame(&rec).expect("encode fast tick");
    let mut owned_rec = rec.clone();
    owned_rec.orders.clear();
    let owned =
        encode_frame_to_vec(&ServerMsg::Tick(Box::new(owned_rec))).expect("encode owned tick");
    assert_eq!(fast, owned);

    let fast_spec = ServerMsg::encode_spectate_frame(rec.tick, &rec.view, &rec.events)
        .expect("encode fast spectate");
    let owned_spec = encode_frame_to_vec(&ServerMsg::Spectate(Box::new(FullRecord {
        tick: rec.tick,
        view: rec.view,
        events: rec.events,
    })))
    .expect("encode owned spectate");
    assert_eq!(fast_spec, owned_spec);
}

#[test]
fn neutral_equipment_roundtrips_with_optional_enchantment_and_private_cost() {
    let equipment = NeutralEquipmentView {
        artifact: ItemId(164),
        enchantment: Some(NeutralEnchantmentView {
            item: ItemId(176),
            level: 1,
        }),
        cooldown_left: Ticks::new(900),
        mana_cost: Some(40),
        active: true,
    };
    assert_eq!(roundtrip(&equipment), equipment);
    let unenchanted = NeutralEquipmentView {
        enchantment: None,
        cooldown_left: Ticks::ZERO,
        mana_cost: None,
        active: false,
        ..equipment
    };
    assert_eq!(roundtrip(&unenchanted), unenchanted);
}

#[test]
fn lobby_state_heroes_and_slot_name_are_bounded_on_decode() {
    let oversized_heroes = ServerMsg::LobbyState {
        slots: Vec::new(),
        same_heroes: false,
        pick: Box::new(PickPhase::Waiting),
        heroes: vec![HeroId(0); 257],
    };
    let bytes = postcard::to_allocvec(&oversized_heroes).expect("encode");
    assert!(
        postcard::from_bytes::<ServerMsg>(&bytes).is_err(),
        "LobbyState.heroes past bound must be rejected on decode"
    );
    let oversized_name = ServerMsg::LobbyState {
        slots: vec![LobbySlot {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            name: "x".repeat(MAX_SHOWN_NAME_BYTES + 1),
            role: None,
            hero: None,
            ready: false,
        }],
        same_heroes: false,
        pick: Box::new(PickPhase::Waiting),
        heroes: Vec::new(),
    };
    let bytes = postcard::to_allocvec(&oversized_name).expect("encode");
    assert!(
        postcard::from_bytes::<ServerMsg>(&bytes).is_err(),
        "LobbySlot.name past MAX_SHOWN_NAME_BYTES must be rejected on decode"
    );
}

#[test]
fn captains_mode_state_roundtrips_and_enforces_decode_bounds() {
    let valid_cm = CaptainsModeState {
        phase: CaptainsModePhase::Ban {
            index: 5,
            team: Team::Dire,
        },
        first_pick: Team::Radiant,
        radiant_captain: Some(SlotId::of::<0>()),
        dire_captain: Some(SlotId::of::<5>()),
        bans: (0..limits::MAX_CM_BANS as u16).map(HeroId).collect(),
        radiant_picks: (20..20 + limits::MAX_CM_TEAM_PICKS as u16)
            .map(HeroId)
            .collect(),
        dire_picks: (30..30 + limits::MAX_CM_TEAM_PICKS as u16)
            .map(HeroId)
            .collect(),
        phase_left: GameSpan::from_millis(20_000),
        radiant_reserve: GameSpan::from_millis(130_000),
        dire_reserve: GameSpan::from_millis(112_500),
    };
    let lobby = ServerMsg::LobbyState {
        slots: Vec::new(),
        same_heroes: false,
        pick: Box::new(PickPhase::CaptainsMode(Box::new(valid_cm.clone()))),
        heroes: Vec::new(),
    };
    assert_eq!(roundtrip(&lobby), lobby);
    assert_eq!(
        roundtrip(&RulePreset::CaptainsMode),
        RulePreset::CaptainsMode
    );
    assert_eq!(
        RulePreset::parse("captains_mode"),
        Ok(RulePreset::CaptainsMode)
    );
    assert!(RulePreset::CaptainsMode.is_standard_dota());
    assert!(RulePreset::Default.is_standard_dota());
    assert!(!RulePreset::SoloMid.is_standard_dota());

    let too_many_bans = CaptainsModeState {
        bans: vec![HeroId(0); limits::MAX_CM_BANS + 1],
        ..valid_cm.clone()
    };
    let bytes = postcard::to_allocvec(&too_many_bans).expect("encode");
    assert!(
        postcard::from_bytes::<CaptainsModeState>(&bytes).is_err(),
        "CaptainsModeState.bans past MAX_CM_BANS must fail decode"
    );

    let too_many_rad = CaptainsModeState {
        radiant_picks: vec![HeroId(0); limits::MAX_CM_TEAM_PICKS + 1],
        ..valid_cm.clone()
    };
    let bytes = postcard::to_allocvec(&too_many_rad).expect("encode");
    assert!(
        postcard::from_bytes::<CaptainsModeState>(&bytes).is_err(),
        "CaptainsModeState.radiant_picks past MAX_CM_TEAM_PICKS must fail decode"
    );

    let too_many_dire = CaptainsModeState {
        dire_picks: vec![HeroId(0); limits::MAX_CM_TEAM_PICKS + 1],
        ..valid_cm
    };
    let bytes = postcard::to_allocvec(&too_many_dire).expect("encode");
    assert!(
        postcard::from_bytes::<CaptainsModeState>(&bytes).is_err(),
        "CaptainsModeState.dire_picks past MAX_CM_TEAM_PICKS must fail decode"
    );
}

#[test]
fn vector_targets_append_wire_tags_and_visit_spots_and_unit() {
    let start = Vec2::from_ints(600, 400);
    let end = Vec2::from_ints(600, 700);
    assert_eq!(postcard::to_allocvec(&Aim::Vector).unwrap(), [5]);
    for (tag, target, expected_spots, expected_ids) in [
        (3, Target::Vector { start, end }, vec![start, end], vec![]),
        (
            4,
            Target::VectorUnit {
                unit: entity(9),
                end,
            },
            vec![end],
            vec![entity(9)],
        ),
    ] {
        assert_eq!(postcard::to_allocvec(&target).unwrap()[0], tag);
        let mut order = Order::Cast {
            slot: AbilitySlot::of::<3>(),
            target,
        };
        assert_eq!(roundtrip(&order), order);
        let mut spots = Vec::new();
        order.visit_spots(&mut |spot| {
            spots.push(*spot);
            *spot = Vec2::ZERO;
        });
        assert_eq!(spots, expected_spots);
        let mut ids = Vec::new();
        order.visit_ids(&mut |id| {
            ids.push(*id);
            *id = entity(10);
        });
        assert_eq!(ids, expected_ids);
        let target = match target {
            Target::Vector { .. } => Target::Vector {
                start: Vec2::ZERO,
                end: Vec2::ZERO,
            },
            Target::VectorUnit { .. } => Target::VectorUnit {
                unit: entity(10),
                end: Vec2::ZERO,
            },
            other => panic!("unexpected vector target {other:?}"),
        };
        assert_eq!(
            order,
            Order::Cast {
                slot: AbilitySlot::of::<3>(),
                target
            }
        );
    }
}

#[test]
fn a_snapshot_ground_zone_list_is_bounded_before_it_is_folded() {
    let mut view = world_view(0);
    let zone = view.ground_zones[0];
    view.ground_zones.resize(MAX_GROUND_ZONES_VIEW, zone);
    assert_eq!(roundtrip(&view), view);
    view.ground_zones.push(zone);
    let frame = encode_frame_to_vec(&view).expect("small encoded frame");
    let mut reader = FrameReader::new();
    reader.push(&frame).expect("push");
    assert_eq!(
        reader.next_message::<WorldView>(),
        Err(CodecError::Malformed)
    );
}

#[test]
fn pause_controls_roundtrip_and_ability_slot_cap_holds() {
    for msg in [
        ClientMsg::Match(MatchAction::Pause),
        ClientMsg::Match(MatchAction::Unpause),
        ClientMsg::Match(MatchAction::Leave),
        ClientMsg::Match(MatchAction::DebugPause),
    ] {
        assert_eq!(roundtrip(&msg), msg);
    }
    assert_eq!(MAX_ABILITY_SLOTS, 8);
}

#[test]
fn hello_fields_and_compressed_payload_enforce_wire_decode_bounds() {
    let ok_hello = ClientMsg::Hello {
        role: Role::Bot,
        name: "n".repeat(MAX_ANNOUNCED_NAME_BYTES),
        key: None,
        agent: Some("v".repeat(MAX_VERSION_LEN)),
    };
    assert_eq!(roundtrip(&ok_hello), ok_hello);

    let oversized_name = ClientMsg::Hello {
        role: Role::Player,
        name: "n".repeat(MAX_ANNOUNCED_NAME_BYTES + 1),
        key: None,
        agent: None,
    };
    let name_bytes = postcard::to_allocvec(&oversized_name).expect("encode oversized name");
    assert_eq!(
        decode_payload::<ClientMsg>(&name_bytes),
        Err(CodecError::Malformed),
        "Hello.name above MAX_ANNOUNCED_NAME_BYTES must be rejected on decode"
    );

    let oversized_agent = ClientMsg::Hello {
        role: Role::Bot,
        name: "bot".into(),
        key: None,
        agent: Some("v".repeat(MAX_VERSION_LEN + 1)),
    };
    let agent_bytes = postcard::to_allocvec(&oversized_agent).expect("encode oversized agent");
    assert_eq!(
        decode_payload::<ClientMsg>(&agent_bytes),
        Err(CodecError::Malformed),
        "Hello.agent above MAX_VERSION_LEN must be rejected on decode"
    );

    let ok_compressed = ServerMsg::Compressed(vec![1, 2, 3, 4]);
    assert_eq!(roundtrip(&ok_compressed), ok_compressed);

    // Synthesize a ServerMsg::Compressed payload whose byte slice exceeds MAX_PAYLOAD_LEN.
    let oversized_compressed = ServerMsg::Compressed(vec![0u8; MAX_PAYLOAD_LEN + 1]);
    let compressed_bytes =
        postcard::to_allocvec(&oversized_compressed).expect("encode oversized compressed");
    assert_eq!(
        decode_payload::<ServerMsg>(&compressed_bytes),
        Err(CodecError::Malformed),
        "ServerMsg::Compressed above MAX_PAYLOAD_LEN must be rejected on decode"
    );
}

#[test]
fn hello_agent_rejects_invalid_version_at_decode() {
    for bad in ["", " v1", "v1 ", "v1\nline", "v1\u{200b}", "v1\0"] {
        let msg = ClientMsg::hello_with_agent(Role::Bot, "engine", None, Some(bad.into()));
        let bytes = postcard::to_allocvec(&msg).expect("encode invalid Hello.agent");
        assert_eq!(
            decode_payload::<ClientMsg>(&bytes),
            Err(CodecError::Malformed),
            "invalid Hello.agent {bad:?} must be rejected at decode"
        );
    }
    let valid =
        ClientMsg::hello_with_agent(Role::Bot, "engine", None, Some("v1.0.0 (sample)".into()));
    assert_eq!(roundtrip(&valid), valid);
}

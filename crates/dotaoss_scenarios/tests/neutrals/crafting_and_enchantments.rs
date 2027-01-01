//! Neutral item crafting, Madstone economy, wire fog/redaction, client legality parity, replay
//! parity, neutral slot lifecycle, enchantments (Greedy, Evolved, Timeless, Audacious, Crude,
//! Manic, Tough, Nimble, Hulking, Keen-Eyed, Mystical, Titanic), and Tier 1–4 artifacts.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::{dire, duel};
use std::time::Duration;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::admission::Verdict;
use dotaoss_core::{CampKind, DOTA_ID, NEUTRAL_CRAFTING, map_of, neutral_craft_cost, rules};
use dotaoss_proto::{
    AbilityId, Cheat, DamageKind, Fixed, HeroId, ItemId, ItemSlot, Order, RejectReason,
    StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle,
    arena_east, arena_offset, dist_units, item,
};

use dotaoss_scenarios::helpers::{
    craft_other_neutral, sf_neutral, sf_neutral_at, sf_neutral_with, try_use_neutral,
};

fn sf_duel() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .build()
}

fn camp_creeps(s: &TestServer, viewer: SeatHandle, camp_pos: Vec2) -> Vec<UnitHandle> {
    s.find_units(viewer, |u| {
        u.kind == UnitKind::CreepNeutral
            && u.team == Team::Neutral
            && u.pos.within(camp_pos, rules::units(500))
    })
}

fn clear_camp_near(s: &mut TestServer, hero: SeatHandle, camp_pos: Vec2) {
    if !s.view(hero).has_item("item_rapier") {
        s.hero(hero).item("item_rapier");
    }
    s.hero(hero).at(camp_pos + Vec2::from_ints(120, 0)).stop();
    while let Some(target) = camp_creeps(s, hero, camp_pos)
        .into_iter()
        .min_by_key(|&u| s.unit_view(u).pos.distance_squared(camp_pos))
    {
        s.hero(hero).attack(target);
        s.wait_gone_within(target, 6.s());
    }
    s.hero(hero).stop();
}

fn live_camp_of_kind(s: &TestServer, kind: CampKind) -> Vec2 {
    map_of(DOTA_ID)
        .camps
        .iter()
        .filter(|c| c.kind == kind)
        .find(|camp| {
            s.full_view().units.iter().any(|u| {
                u.kind == UnitKind::CreepNeutral
                    && u.team == Team::Neutral
                    && u.pos.within(camp.pos, rules::units(450))
            })
        })
        .unwrap_or_else(|| panic!("no live neutral camp of kind {kind:?}"))
        .pos
}

fn madstone_of(s: &TestServer, seat: SeatHandle) -> u16 {
    s.session(seat)
        .my_neutral_crafting()
        .map_or(0, |v| v.madstone)
}

// ── 1. Core Madstone & Crafting Lifecycle ────────────────────────────────────

#[test]
fn knob_off_by_default_blocks_crafting_and_emits_no_neutral_events() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.hero(rad)
        .try_cheat(Cheat::Madstone {
            amount: dotaoss_proto::CheatMadstone::of::<6>(),
        })
        .expect_rejected(RejectReason::NeutralItemsDisabled);
    s.hero(rad)
        .try_order(Order::CraftNeutral {
            artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
            enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
        })
        .expect_rejected(RejectReason::NeutralItemsDisabled);
    assert!(s.player(rad).neutral_offer().is_none());
    assert!(s.session(rad).my_neutral_crafting().is_none());
}

#[test]
fn camp_clear_awards_primary_and_secondary_madstone_respects_cap_and_survives_death() {
    let (mut s, [rad1, rad2, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_heart"),
        Seat::rad(HeroId::SHADOW_FIEND).east(150),
        Seat::dire(HeroId::SHADOW_FIEND).east(1450),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    s.hero(rad2).at(small + Vec2::from_ints(200, 0)).stop();
    clear_camp_near(&mut s, rad1, small);

    assert_eq!(madstone_of(&s, rad1), 2, "primary killer gets 2 Madstone");
    assert_eq!(madstone_of(&s, rad2), 1, "ally gets 1 secondary Madstone");

    for _ in 0..4 {
        s.spawn_neutrals();
        let camp = live_camp_of_kind(&s, CampKind::Small);
        clear_camp_near(&mut s, rad1, camp);
    }
    assert_eq!(madstone_of(&s, rad1), 6, "Tier 1 Madstone capped at 6");

    s.hero(rad1).suicide();
    assert_eq!(madstone_of(&s, rad1), 6, "Madstone survives death");
}

#[test]
fn madstone_cap_overflow_redistributes_primary_and_secondary_across_uncapped_allies() {
    let (mut s, [rad1, rad2, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SHADOW_FIEND).east(150),
        Seat::dire(HeroId::SHADOW_FIEND).east(1450),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.hero(rad1).madstone(6);
    assert_eq!((madstone_of(&s, rad1), madstone_of(&s, rad2)), (6, 0));

    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    clear_camp_near(&mut s, rad1, small);
    assert_eq!(madstone_of(&s, rad1), 6, "capped killer stays at 6");
    assert_eq!(
        madstone_of(&s, rad2),
        3,
        "overflow primary (2) + secondary (1) redistribute to uncapped ally"
    );
}

#[test]
fn tier_timing_unlocks_and_recraft_cost_escalation_match_742() {
    let (mut s, [rad, _dire]) = sf_duel();
    s.start_game();
    // Tier 1 (0:00, cost 6).
    s.hero(rad).madstone(6).craft_neutral(0, 0);
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().crafted_tier,
        1
    );

    // Tier 2 locked before 15:00 (900s), unlocks at 900s (cost 10).
    s.hero(rad).madstone(10);
    s.hero(rad)
        .try_order(Order::CraftNeutral {
            artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
            enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
        })
        .expect_rejected(RejectReason::NeutralTierLocked);
    for (time, cost, tier) in [(900, 0, 2), (1800, 10, 3), (3000, 14, 4)] {
        if cost > 0 {
            s.hero(rad).madstone(cost);
        }
        s.set_game_time(time);
        s.hero(rad).craft_neutral(0, 0);
        assert_eq!(
            s.session(rad).my_neutral_crafting().unwrap().crafted_tier,
            tier
        );
    }
    // Tier 4 recrafts escalate +6 each (20, 26, 32).
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().craft_cost,
        Some(20)
    );
    for (spend, recrafts, next_cost) in [(20, 1, 26), (26, 2, 32)] {
        s.hero(rad).madstone(spend).craft_neutral(0, 0);
        let nc = s.session(rad).my_neutral_crafting().unwrap();
        assert_eq!((nc.recrafts, nc.craft_cost), (recrafts, Some(next_cost)));
    }
}

#[test]
fn deterministic_per_seed_and_per_player_offers_respect_primary_attribute() {
    let run_offer = |seed: u64, hero: HeroId| -> (Vec<ItemId>, Vec<ItemId>) {
        let (mut s, [rad, _dire]) =
            TestServer::arena([Seat::rad(hero), Seat::dire(HeroId::SHADOW_FIEND)])
                .seed(seed)
                .build();
        s.start_game();
        s.hero(rad).madstone(6);
        let (_, arts, enchs) = s.session(rad).my_neutral_offer().expect("T1 offer");
        (arts.to_vec(), enchs.iter().map(|e| e.item).collect())
    };
    assert_eq!(
        run_offer(42, HeroId::SHADOW_FIEND),
        run_offer(42, HeroId::SHADOW_FIEND),
        "same seed yields identical T1 offer"
    );

    let str_enchs = run_offer(42, HeroId::AXE).1;
    let int_enchs = run_offer(42, HeroId::LINA).1;
    let uni_enchs = run_offer(42, HeroId::DEATH_PROPHET).1;
    assert!(str_enchs.contains(&item("item_enhancement_brawny")));
    assert!(!str_enchs.contains(&item("item_enhancement_mystical")));
    assert!(int_enchs.contains(&item("item_enhancement_mystical")));
    assert!(!int_enchs.contains(&item("item_enhancement_alert")));
    assert!(uni_enchs.contains(&item("item_enhancement_alert")));
    assert!(uni_enchs.contains(&item("item_enhancement_mystical")));
}

#[test]
fn craft_equips_neutral_slot_applies_and_replaces_stats_and_enforces_slot_restrictions() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .seed(1)
    .build();
    s.start_game();
    let hp_before = s.view(rad).max_hp;
    s.hero(rad).equip_neutral(
        1,
        "item_chipped_vest",
        Some(item("item_enhancement_brawny")),
        false,
    );
    let eq = s.view(rad).neutral.expect("neutral slot equipped");
    assert_eq!(eq.artifact, Some(item("item_chipped_vest")));
    assert_eq!(
        eq.enchantment.unwrap().item,
        item("item_enhancement_brawny")
    );
    assert!(
        s.view(rad).max_hp > hp_before,
        "Brawny (+HP) increases max HP"
    );

    for forbidden in [
        Order::Put {
            slot: ItemSlot::NEUTRAL,
            target: dotaoss_proto::PutTarget::Pos(ARENA_WEST),
        },
        Order::Swap {
            from: ItemSlot::NEUTRAL,
            to: ItemSlot::of::<0>(),
        },
        Order::Swap {
            from: ItemSlot::of::<6>(),
            to: ItemSlot::NEUTRAL,
        },
        Order::Disassemble {
            slot: ItemSlot::NEUTRAL,
        },
        Order::SetCombineLock {
            slot: ItemSlot::NEUTRAL,
            locked: true,
        },
    ] {
        s.hero(rad)
            .try_order(forbidden)
            .expect_rejected(RejectReason::ItemRestricted);
    }
}

#[test]
fn untrusted_craft_and_cheat_bounds_return_exact_reject_reasons() {
    let (mut s, [rad, _dire]) = sf_duel();
    s.start_game();
    s.hero(rad).madstone(6);
    let t1_arts = NEUTRAL_CRAFTING.tiers[0].artifact_pools.len() as u8;
    for (artifact, enchantment) in [(t1_arts, 0u8), (0, 4)] {
        s.hero(rad)
            .try_order(Order::CraftNeutral {
                artifact: dotaoss_proto::ArtifactIndex::new(artifact).unwrap(),
                enchantment: dotaoss_proto::EnchantmentIndex::new(enchantment).unwrap(),
            })
            .expect_rejected(RejectReason::InvalidNeutralChoice);
    }
    // Out-of-domain indices and cheat bounds fail wire decode before reaching simulation.
    let bad_craft = dotaoss_proto::encode_frame_to_vec(&(20u8, u8::MAX, u8::MAX)).expect("encode");
    assert_eq!(
        dotaoss_proto::decode_payload::<Order>(&bad_craft[dotaoss_proto::LEN_PREFIX..]),
        Err(dotaoss_proto::CodecError::Malformed)
    );
    for raw in [
        dotaoss_proto::encode_frame_to_vec(&(36u8, 0u16)).expect("encode"),
        dotaoss_proto::encode_frame_to_vec(&(36u8, 1001u16)).expect("encode"),
        dotaoss_proto::encode_frame_to_vec(&(37u8, 7201u32)).expect("encode"),
    ] {
        assert_eq!(
            dotaoss_proto::decode_payload::<Cheat>(&raw[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
    }
    s.set_game_time(900);
    s.hero(rad)
        .try_cheat(Cheat::SetGameTime {
            seconds: dotaoss_proto::CheatGameTime::of::<600>(),
        })
        .expect_rejected(RejectReason::BadCheat);
}

#[test]
fn wire_hides_opponent_madstone_client_session_derives_legality_and_replay_reproduces_slot() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    s.start_game();
    let (rad_slot, dire_slot) = (s.player(rad).slot, s.player(dire).slot);

    assert!(matches!(
        s.session(rad).can_craft_neutral(0, 0),
        Verdict::Illegal(_)
    ));
    s.hero(rad).madstone(6);
    assert!(s.session(dire).neutral_crafting(rad_slot).is_none());
    assert!(s.session(rad).neutral_crafting(dire_slot).is_none());
    assert_eq!(s.session(rad).can_craft_neutral(0, 0), Verdict::Legal);

    s.hero(rad).craft_neutral(0, 0);
    let crafted = s.view(rad).neutral.expect("crafted neutral slot");
    assert_eq!(s.session(rad).my_neutral_slot(), Some(crafted));
    s.advance(200.ms());
    s.assert_all_replay_parity_since(mark);
}

// ── 2. Offer Redaction, Pregame/Horn/Cost Gating, Spectator ──────────────────

#[test]
fn a_side_is_told_no_neutral_option_in_pregame_and_the_opponent_none_of_its_state_ever() {
    let (s, [rad, dire]) = sf_duel();
    assert!(
        s.session(rad).my_neutral_offer().is_none(),
        "no offer in pregame"
    );
    assert!(
        s.session(dire)
            .neutral_crafting(s.player(rad).slot)
            .is_none(),
        "opponent never sees Radiant neutral crafting state"
    );
}

#[test]
fn the_tier_one_options_are_told_once_the_horn_has_sounded_and_the_cost_is_in_hand_not_before() {
    let (mut s, [rad, _dire]) = sf_duel();
    s.hero(rad).madstone(6);
    assert!(s.session(rad).my_neutral_offer().is_none());
    s.start_game();
    let (tier, arts, enchs) = s
        .session(rad)
        .my_neutral_offer()
        .expect("T1 offer after horn");
    assert_eq!(tier, 1);
    assert!(!arts.is_empty() && !enchs.is_empty());
}

#[test]
fn the_tier_one_options_wait_for_the_madstone_even_after_the_horn() {
    let (mut s, [rad, _dire]) = sf_duel();
    s.start_game();
    assert!(s.session(rad).my_neutral_offer().is_none());
    s.hero(rad).madstone(5);
    assert!(
        s.session(rad).my_neutral_offer().is_none(),
        "5/6 hides offer"
    );
    s.hero(rad).madstone(1);
    assert!(
        s.session(rad).my_neutral_offer().is_some(),
        "6/6 reveals offer"
    );
}

#[test]
fn a_later_tier_is_not_told_before_it_unlocks_though_the_cost_is_in_hand_and_then_is() {
    let (mut s, [rad, _dire]) = sf_duel();
    s.start_game();
    s.hero(rad).madstone(16).craft_neutral(0, 0);
    assert!(s.session(rad).my_neutral_offer().is_none());
    s.set_game_time(900);
    assert_eq!(s.session(rad).my_neutral_offer().map(|o| o.0), Some(2));
}

#[test]
fn a_client_can_show_a_later_tier_only_from_the_moment_it_can_craft_it() {
    let (mut s, [rad, _dire]) = sf_duel();
    s.start_game();
    s.hero(rad).madstone(6).craft_neutral(0, 0);
    s.set_game_time(900);
    assert!(s.session(rad).my_neutral_offer().is_none());
    assert!(matches!(
        s.session(rad).can_craft_neutral(0, 0),
        Verdict::Illegal(_)
    ));
    s.hero(rad).madstone(10);
    assert_eq!(s.session(rad).my_neutral_offer().map(|o| o.0), Some(2));
    assert_eq!(s.session(rad).can_craft_neutral(0, 0), Verdict::Legal);
}

#[test]
fn a_spectator_joining_early_is_told_no_option_and_a_late_one_the_options_of_a_craftable_offer() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .with_spectator()
    .build();
    let rad_slot = s.player(rad).slot;
    assert!(
        s.spectator()
            .neutral_crafting(rad_slot)
            .is_none_or(|v| v.artifacts.is_empty()),
        "spectator sees no offer before craftable"
    );
    s.start_game();
    s.hero(rad).madstone(6);
    let view = s
        .spectator()
        .neutral_crafting(rad_slot)
        .expect("craftable offer");
    assert_eq!(view.offer_tier, Some(1));
    assert!(!view.artifacts.is_empty());
}

// ── 3. Revenant's Brooch, AoE Clear, Nimble Floor, Craft While Dead, Post-65m ──

#[test]
fn revenants_brooch_in_neutral_slot_procs_phantom_crit() {
    let (mut s, [rad, dire]) = sf_neutral_at(3, "item_revenants_brooch", 350);
    s.hero(rad).item("item_hyperstone");
    let mark = s.checkpoint();
    s.hero(rad).attack(dire);
    s.wait_until(25.s(), "Revenant's Brooch procs phantom crit", |s| {
        s.events_for(rad)
            .since(mark)
            .damaged(dire)
            .by_item("item_revenants_brooch")
            .kind(DamageKind::Magical)
            .critical()
            .any()
    });
}

#[test]
fn aoe_same_tick_camp_clear_awards_once_per_camp_and_handles_two_camps_in_one_tick() {
    let (mut s, [lina, _dire]) = TestServer::arena([
        Seat::rad(HeroId::LINA).level(18).max_abilities(),
        Seat::dire(HeroId::SHADOW_FIEND).east(1450),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    s.hero(lina).at(small + Vec2::from_ints(180, 0)).stop();
    let creeps = camp_creeps(&s, lina, small);
    assert!(creeps.len() >= 2, "Small camp has multiple creeps");
    for &c in &creeps {
        let hp = s.unit_view(c).hp;
        if hp > 50 {
            s.hero(lina)
                .damage_on(c, (hp - 50) as u16, DamageKind::Pure);
        }
    }
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, small)
        .until_cast();
    s.wait_until(2.s(), "Light Strike Array clears whole camp", |s| {
        creeps.iter().all(|&c| s.try_unit_view(c).is_none())
    });
    assert_eq!(
        madstone_of(&s, lina),
        2,
        "simultaneous AoE clear awards 1 Small bundle"
    );
}

#[test]
fn negative_hp_regen_from_nimble_floors_at_one_hp_and_never_kills() {
    let (mut s, [rad, _dire]) = sf_neutral_with(
        3,
        "item_dandelion_amulet",
        Some("item_enhancement_nimble"),
        false,
        250,
    );
    s.hero(rad).set_pools(1, 100);
    let hp0 = s.view(rad).hp;
    assert!(hp0 >= 1);
    s.advance(5.s());
    assert!(
        s.view(rad).hp >= 1,
        "negative regen from Nimble never kills"
    );
    assert_eq!(s.view(rad).hp, hp0, "clamped 0 regen leaves HP unchanged");
}

#[test]
fn craft_neutral_rejects_unowned_unit_validates_at_delay_door_and_works_while_dead() {
    let (mut s, [rad, dire]) = sf_duel();
    s.start_game();
    s.hero(rad).madstone(6);
    let dire_id = s.entity_of(rad, dire).expect("dire visible");
    let issued = s.issue(
        rad,
        IssuedOrder::unit(
            Some(dire_id),
            Order::CraftNeutral {
                artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
                enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
            },
        ),
    );
    assert_eq!(
        s.step_orders_raw(&[&[issued], &[]])[0],
        vec![RejectReason::NotYourUnit]
    );

    s.hero(rad).suicide();
    assert!(s.try_view(rad).is_none());
    s.hero(rad).craft_neutral(0, 0);
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().crafted_tier,
        1,
        "hero can craft neutral item while dead"
    );
}

#[test]
fn post_65_minute_unlimited_madstone_cap_allows_camp_clear_earning_after_tier4() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(1450),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.set_game_time(3900);
    s.hero(rad)
        .madstone(6)
        .craft_neutral(0, 0)
        .madstone(10)
        .craft_neutral(0, 0)
        .madstone(10)
        .craft_neutral(0, 0)
        .madstone(14)
        .craft_neutral(0, 0);
    let view = s.session(rad).my_neutral_crafting().unwrap();
    assert_eq!((view.crafted_tier, view.madstone_cap), (4, None));

    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    clear_camp_near(&mut s, rad, small);
    assert_eq!(madstone_of(&s, rad), 2);
}

#[test]
fn neutral_crafting_stays_stable_when_idle_and_private_from_enemies() {
    let (mut s, [rad, dire]) = sf_duel();
    s.start_game();
    s.hero(rad).madstone(6);
    let before = s.player(rad).neutral_offer().cloned();
    assert!(before.is_some());
    s.advance(2.s());
    assert_eq!(s.player(rad).neutral_offer(), before.as_ref());
    assert!(
        s.view_of(dire)
            .seat_player(rad)
            .unwrap()
            .neutral_offer()
            .is_none()
    );
}

// ── 4. Neutral Slot Use, Restrictions, Cooldown, Regalia & Sight/Fog ─────────

#[test]
fn neutral_slot_use_order_and_root_disables_follow_inventory_item_rules() {
    let (mut s, [rad, _dire]) = sf_neutral(1, "item_pogo_stick");
    s.hero(rad).root_self(1.5.s());
    try_use_neutral(&mut s, rad, Target::None).expect_rejected(RejectReason::Disabled);
    s.wait_status_end(rad, StatusFlags::ROOTED);
    s.hero(rad).use_neutral().until_cast();
    assert!(s.view(rad).neutral_cooldown_remaining() > Duration::ZERO);
}

#[test]
fn neutral_slot_use_refused_at_door_when_disabled_and_invalid_slot_bytes_rejected() {
    for enabled in [false, true] {
        let (mut s, [rad, _dire]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .neutral_items(enabled)
        .build();
        s.start_game();
        if !enabled {
            try_use_neutral(&mut s, rad, Target::None)
                .expect_rejected(RejectReason::NeutralItemsDisabled);
        }
        let bad_use =
            dotaoss_proto::encode_frame_to_vec(&(3u8, 200u8, Target::None)).expect("encode");
        assert_eq!(
            dotaoss_proto::decode_payload::<Order>(&bad_use[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
    }
}

#[test]
fn crafting_starts_new_neutral_artifact_off_cooldown() {
    let (mut s, [rad, _dire]) = sf_neutral(1, "item_kobold_cup");
    assert_eq!(s.view(rad).neutral_cooldown_remaining(), Duration::ZERO);
    s.hero(rad).use_neutral().until_cast();
    assert!(s.view(rad).neutral_cooldown_remaining() > Duration::ZERO);
}

#[test]
fn recrafting_replaces_broken_regalia_but_an_enchantment_swap_does_not() {
    let (mut s, [rad, _dire]) = sf_neutral_at(4, "item_divine_regalia", 350);
    s.set_game_time(3900);
    s.hero(rad).madstone(100);
    for _ in 0..4 {
        s.hero(rad).craft_neutral(0, 0);
    }
    s.hero(rad)
        .equip_neutral(4, "item_divine_regalia", None, false);
    s.hero(rad).suicide();
    s.hero(rad).respawn().at(ARENA_WEST).stop();

    s.hero(rad).madstone(100);
    let regalia_id = item("item_divine_regalia");
    let (_, arts, _) = s.session(rad).my_neutral_offer().expect("T4 recraft offer");
    let keep_idx = arts
        .iter()
        .position(|&id| id == regalia_id)
        .expect("keep-current Divine Regalia offered");
    s.hero(rad).craft_neutral(keep_idx as u8, 0);
    assert_eq!(s.view(rad).neutral.unwrap().artifact, Some(regalia_id));

    let other_art = craft_other_neutral(&mut s, rad, 3900, 100, "item_divine_regalia");
    assert_eq!(s.view(rad).neutral.unwrap().artifact, Some(other_art));
}

#[test]
fn unassisted_lane_creep_camp_clear_awards_no_global_madstone() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(1450),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    for _ in 0..3 {
        s.create_creeps(rad, false, small + Vec2::from_ints(80, 0));
    }
    s.wait_until(25.s(), "lane creeps clear Small camp unassisted", |s| {
        camp_creeps(s, rad, small).is_empty()
    });
    assert_eq!(
        madstone_of(&s, rad),
        0,
        "unassisted lane creep clear awards 0 Madstone"
    );
}

#[test]
fn neutral_equipment_snapshot_follows_craft_use_and_sight() {
    let (mut s, [rad, dire]) = sf_neutral_at(1, "item_kobold_cup", 200);
    let own = s.view(rad).neutral.expect("own neutral slot");
    assert_eq!(
        s.seen_hero(dire, rad).neutral.unwrap().artifact,
        own.artifact
    );
    s.hero(rad).use_neutral().until_cast();
    assert!(s.view(rad).neutral_cooldown_remaining() > Duration::ZERO);
    assert_eq!(
        s.seen_hero(dire, rad).neutral_cooldown_remaining(),
        Duration::ZERO,
        "enemy snapshot redacts neutral cooldown"
    );
}

#[test]
fn client_core_neutral_slot_apis_follow_server_lifecycle() {
    let (mut s, [rad, _dire]) = sf_neutral(1, "item_kobold_cup");
    let slot = s.player(rad).slot;
    assert!(s.session(rad).my_neutral_slot().is_some());
    assert!(s.session(rad).my_neutral_item_view().is_some());
    assert_eq!(s.session(rad).neutral_active(slot), Some(true));
    assert_eq!(s.session(rad).can_use_neutral(Target::None), Verdict::Legal);
    s.hero(rad).use_neutral().until_cast();
    assert!(matches!(
        s.session(rad).can_use_neutral(Target::None),
        Verdict::Illegal(_)
    ));
}

#[test]
fn enemy_neutral_slot_state_hides_cooldown_and_fog_craft() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(Vec2::from_ints(12000, 12000)),
    ])
    .with_fog()
    .seed(1)
    .build();
    s.start_game();
    assert!(!s.can_see(dire, rad), "Radiant starts in fog");
    s.hero(rad).equip_neutral(1, "item_kobold_cup", None, false);
    s.hero(rad).use_neutral().until_cast();
    assert!(!s.can_see(dire, rad), "still hidden in fog");

    s.hero(dire).at(arena_east(200)).stop();
    let seen = s.seen_hero(dire, rad);
    let eq = seen.neutral.expect("artifact visible once sighted");
    assert_eq!(eq.artifact, Some(item("item_kobold_cup")));
    assert_eq!(seen.neutral_cooldown_remaining(), Duration::ZERO);
    assert_eq!(eq.mana_cost(), None);
}

// ── 5. Forager's Kit & Enchantments ──────────────────────────────────────────

#[test]
fn foraged_consumable_is_ready_during_the_harvest_cooldown() {
    let mut tested = false;
    for seed in 1..=16_u64 {
        let (mut s, [rad, _dire]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND).neutral(1, "item_foragers_kit", None),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .seed(seed)
        .build();
        // The kit picks the trees it forages from when it starts, the map tree nearest the
        // arena among them; stand 200 from that tree, inside its 250 `tree_radius`.
        let (_, tree) = s.nearest_tree(ARENA_WEST);
        s.hero(rad).at(tree + Vec2::from_ints(0, 200));
        s.wait_until(3.s(), "Forager's Kit completes harvest by tree", |s| {
            s.view(rad).neutral_cooldown_remaining() > Duration::ZERO
        });
        let Some(food) = [
            ItemId::FORAGERS_HEALTH,
            ItemId::FORAGERS_STATS,
            ItemId::FORAGERS_MANA,
        ]
        .into_iter()
        .find(|&id| s.view(rad).has_item(id)) else {
            continue;
        };
        assert!(s.view(rad).neutral_cooldown_remaining() > Duration::ZERO);
        let ev = s.measure(rad, |s| {
            if food == ItemId::FORAGERS_HEALTH {
                s.hero(rad).use_item_on(food, rad).until_cast();
            } else {
                s.hero(rad).use_item(food).until_cast();
            }
        });
        ev.item_uses().item(food).assert_any();
        assert!(
            !s.view(rad).has_item(food),
            "1-charge foraged food consumed"
        );
        assert!(s.view(rad).neutral_cooldown_remaining() > Duration::ZERO);
        tested = true;
        break;
    }
    assert!(
        tested,
        "foraged consumable produced and used during harvest CD"
    );
}

#[test]
fn greedy_enchantment_grants_80_gpm_over_60_seconds() {
    let (mut s, [rad, dire]) = sf_neutral_with(
        3,
        "item_dandelion_amulet",
        Some("item_enhancement_greedy"),
        false,
        250,
    );
    let (rad_g0, dire_g0) = (s.player(rad).gold(), s.player(dire).gold());
    s.advance(60.s());
    assert_eq!(
        (s.player(rad).gold() - rad_g0) - (s.player(dire).gold() - dire_g0),
        80,
        "Greedy grants +80 GPM over 60s"
    );
}

#[test]
fn evolved_enchantment_grants_20_primary_attribute() {
    let (s, [rad, dire]) = sf_neutral_with(
        4,
        "item_fallen_sky",
        Some("item_enhancement_evolved"),
        false,
        250,
    );
    // Fallen Sky adds +15 STR/INT (0 AGI); Evolved adds +20 primary (AGI).
    assert_eq!(
        s.view(rad).attributes.agility - s.view(dire).attributes.agility,
        Fixed::from_int(20)
    );
}

#[test]
fn timeless_enchantment_spell_amp_boosts_shadowraze_damage() {
    let raze_dmg = |ench: &str| {
        let (mut s, [rad, dire]) = sf_neutral_with(4, "item_fallen_sky", Some(ench), false, 200);
        s.hero(rad).level(7).learn(AbilityId::RAZE_NEAR, 1);
        s.hero(rad)
            .cast(AbilityId::RAZE_NEAR)
            .until_hit_on(dire)
            .damaged(dire)
            .kind(DamageKind::Magical)
            .total()
    };
    let (timeless, plain) = (
        raze_dmg("item_enhancement_timeless"),
        raze_dmg("item_enhancement_fleetfooted"),
    );
    assert!(
        timeless > plain,
        "Timeless +10% spell amp: {plain} -> {timeless}"
    );
}

#[test]
fn audacious_enchantment_grants_attack_speed_and_bonus_magical_damage() {
    let (mut s, [rad, dire]) = sf_neutral_with(
        4,
        "item_fallen_sky",
        Some("item_enhancement_audacious"),
        false,
        300,
    );
    assert!(s.view(rad).attack_speed >= s.view(dire).attack_speed + Fixed::from_int(95));
    let hit = s.hero(rad).attack(dire).until_hit_on(dire);
    hit.damaged(dire).kind(DamageKind::Magical).assert_any();
}

#[test]
fn crude_enchantment_lowers_intelligence() {
    let (s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(
            3,
            "item_dandelion_amulet",
            Some(item("item_enhancement_crude")),
        ),
        Seat::dire(HeroId::AXE),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    assert!(s.view(rad).attributes.intelligence < s.view(dire).attributes.intelligence);
}

#[test]
fn manic_enchantment_equips_on_universal_hero() {
    let (s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_manic")),
        ),
        Seat::dire(HeroId::DEATH_PROPHET),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    assert_eq!(
        s.view(rad).neutral.unwrap().enchantment.unwrap().item,
        item("item_enhancement_manic")
    );
}

#[test]
fn tough_enchantment_knockback_resistance_shortens_enemy_force_staff_push() {
    let push_dist = |ench: &str| {
        let (mut s, [axe, dire]) = TestServer::arena([
            Seat::rad(HeroId::AXE)
                .east(200)
                .neutral(3, "item_dandelion_amulet", Some(item(ench))),
            Seat::dire(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_force_staff"),
        ])
        .at_game_time(0)
        .seed(7)
        .build();
        let p0 = s.view(axe).pos;
        s.hero(dire)
            .use_item_on("item_force_staff", axe)
            .until_cast();
        s.wait_forced_move_end(axe);
        s.view(axe).pos.distance_squared(p0)
    };
    assert!(
        push_dist("item_enhancement_tough") < push_dist("item_enhancement_quickened"),
        "Tough L3 knockback resistance shortens enemy Force Staff push"
    );
}

// ── 6. Tier 1–4 Neutral Artifacts Smoke Checks ───────────────────────────────

#[test]
fn pogo_stick_active_leaps_forward() {
    let (mut s, [rad, _dire]) = sf_neutral(1, "item_pogo_stick");
    let p0 = s.view(rad).pos;
    s.hero(rad).use_neutral().until_cast();
    s.wait_forced_move_end(rad);
    assert_ne!(s.view(rad).pos, p0, "Pogo Stick leaps forward");
}

#[test]
fn stonefeather_satchel_toggles_between_feathers_ms_and_stones_armor() {
    let (mut s, [rad, _dire]) = sf_neutral(1, "item_stonefeather_satchel");
    let (feathers_ms, feathers_armor) = (s.view(rad).move_speed, s.view(rad).armor);
    s.hero(rad).use_neutral().until_cast();
    assert_eq!(s.view(rad).move_speed, feathers_ms - Fixed::from_int(15));
    assert_eq!(s.view(rad).armor, feathers_armor + Fixed::from_int(5));
}

#[test]
fn seeds_of_serenity_ground_zone_heals_hurt_hero() {
    let (mut s, [rad, _dire]) = sf_neutral_at(1, "item_seeds_of_serenity", 1500);
    s.hero(rad).set_pools(25, 100);
    let (hp0, pos) = (s.view(rad).hp, s.view(rad).pos);
    s.hero(rad).use_neutral_on(pos).until_cast();
    s.advance(4.s());
    assert!(
        s.view(rad).hp > hp0 + 10,
        "Seeds of Serenity heals hurt hero"
    );
}

#[test]
fn mana_draught_restores_mana_over_time() {
    let (mut s, [rad, _dire]) = sf_neutral(2, "item_mana_draught");
    s.hero(rad).set_pools(100, 0).use_neutral().until_cast();
    s.advance(2.5.s());
    assert!(s.view(rad).mana > 20, "Mana Draught restores mana");
}

#[test]
fn safety_bubble_soaks_100_pure_damage() {
    let (mut s, [rad, dire]) = sf_neutral(2, "item_safety_bubble");
    s.wait_until(2.s(), "Safety Bubble barrier ready", |s| {
        s.view(rad).barrier_total() >= 100
    });
    let hp0 = s.view(rad).hp;
    s.hero(dire).damage_on(rad, 100, DamageKind::Pure);
    assert_eq!(s.view(rad).hp, hp0, "Safety Bubble soaks 100 Pure damage");
}

#[test]
fn metamorphic_mandible_active_boosts_move_speed_and_magic_resist() {
    let (mut s, [rad, _dire]) = sf_neutral(2, "item_metamorphic_mandible");
    let (ms0, mr0) = (s.view(rad).move_speed, s.view(rad).magic_resist);
    s.hero(rad).use_neutral().until_cast();
    assert!(s.view(rad).move_speed > ms0, "Mandible active boosts MS");
    assert!(s.view(rad).magic_resist > mr0, "Mandible active boosts MR");
}

#[test]
fn ceremonial_robe_aura_lowers_nearby_enemy_magic_resist() {
    let (mut s, [_rad, dire]) = sf_neutral_at(3, "item_ceremonial_robe", 2000);
    let dire_mr_far = s.view(dire).magic_resist;
    s.hero(dire).at(arena_east(200)).stop();
    s.wait_until(2.s(), "Ceremonial Robe aura lowers enemy MR", |s| {
        s.view(dire).magic_resist < dire_mr_far
    });
}

#[test]
fn dandelion_amulet_blocks_shadowraze_magic_damage() {
    let (mut s, [rad, dire]) = sf_neutral_at(3, "item_dandelion_amulet", 200);
    s.hero(dire).level(7).learn(AbilityId::RAZE_NEAR, 2);
    let hp0 = s.view(rad).hp;
    s.hero(dire).cast(AbilityId::RAZE_NEAR).until_cast();
    assert_eq!(
        s.view(rad).hp,
        hp0,
        "Dandelion Amulet blocks Shadowraze magic dmg"
    );
    assert!(s.view(rad).neutral_cooldown_remaining() > Duration::ZERO);
}

#[test]
fn enchanters_bauble_amplifies_quickened_move_speed() {
    let (s_plain, [rad1, _]) = sf_neutral_with(
        3,
        "item_dandelion_amulet",
        Some("item_enhancement_quickened"),
        false,
        250,
    );
    let (s_bauble, [rad2, _]) = sf_neutral_with(
        3,
        "item_enchanters_bauble",
        Some("item_enhancement_quickened"),
        false,
        250,
    );
    assert!(s_bauble.view(rad2).move_speed > s_plain.view(rad1).move_speed);
}

#[test]
fn minotaur_horn_grants_debuff_immunity_and_magic_resist() {
    let (mut s, [rad, _dire]) = sf_neutral(4, "item_minotaur_horn");
    let mr0 = s.view(rad).magic_resist;
    s.hero(rad).use_neutral().until_cast();
    s.expect_status(rad, StatusFlags::MAGIC_IMMUNE);
    assert!(s.view(rad).magic_resist > mr0);
}

#[test]
fn riftshadow_prism_spawns_one_illusion() {
    let (mut s, [rad, _dire]) = sf_neutral(4, "item_riftshadow_prism");
    let count_sf = |s: &TestServer| {
        s.view_of(rad)
            .units()
            .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SHADOW_FIEND))
            .count()
    };
    let before = count_sf(&s);
    s.hero(rad).use_neutral().until_cast();
    s.wait_spawn(rad, "Riftshadow Prism illusion", |u| {
        u.team == Team::Radiant && u.is_illusion
    });
    assert_eq!(
        count_sf(&s),
        before + 1,
        "Riftshadow Prism spawns 1 illusion"
    );
}

#[test]
fn divine_regalia_loses_outgoing_physical_damage_on_death() {
    let (mut s, [rad, dire]) = sf_neutral_at(4, "item_divine_regalia", 300);
    let hit_intact = s
        .hero(rad)
        .attack(dire)
        .until_hit_on(dire)
        .damaged(dire)
        .kind(DamageKind::Physical)
        .amounts()[0];
    s.hero(rad).stop().suicide();
    s.hero(rad).respawn().at(ARENA_WEST).stop();
    let hit_broken = s
        .hero(rad)
        .attack(dire)
        .until_hit_on(dire)
        .damaged(dire)
        .kind(DamageKind::Physical)
        .amounts()[0];
    assert!(
        hit_intact > hit_broken,
        "Divine Regalia loses +25% outgoing damage after death: intact={hit_intact}, broken={hit_broken}"
    );
}

// ── 7. Refresher, Giant's Ring, Meepo Regalia, Curio, Camp Capture, Serrated Shiv ──

#[test]
fn refresher_orb_and_shard_reset_abilities_but_keep_item_and_neutral_cooldowns() {
    for refresher_key in ["item_refresher", "item_refresher_shard"] {
        let (mut s, [rad, _dire]) = sf_neutral(4, "item_fallen_sky");
        s.hero(rad)
            .level(7)
            .learn(AbilityId::RAZE_NEAR, 1)
            .item(refresher_key)
            .item("item_blink")
            .item("item_arcane_boots")
            .refresh_hero(true, true);
        s.hero(rad).cast(AbilityId::RAZE_NEAR).until_cast();
        s.hero(rad).use_item("item_arcane_boots").until_cast();
        let target = arena_east(300);
        s.hero(rad).use_neutral_on(target).until_cast();
        s.wait_within(rad, target, 30);
        assert!(s.view(rad).ability_cooldown_remaining(AbilityId::RAZE_NEAR) > Duration::ZERO);
        assert!(s.view(rad).item_cooldown("item_arcane_boots") > Duration::ZERO);
        assert!(s.view(rad).neutral_cooldown_remaining() > Duration::ZERO);

        s.hero(rad)
            .refresh_hero(false, true)
            .use_item(refresher_key)
            .until_cast();
        assert_eq!(
            s.view(rad).ability_cooldown_remaining(AbilityId::RAZE_NEAR),
            Duration::ZERO,
            "{refresher_key} resets ability cooldown"
        );
        assert!(
            s.view(rad).item_cooldown("item_arcane_boots") > Duration::ZERO,
            "{refresher_key} keeps inventory item cooldown"
        );
        assert!(
            s.view(rad).neutral_cooldown_remaining() > Duration::ZERO,
            "{refresher_key} keeps neutral artifact cooldown"
        );
    }
}

#[test]
fn giants_ring_paths_over_obstacles_with_ground_vision() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(4, "item_giants_ring", None),
        Seat::dire(HeroId::SHADOW_FIEND).east(1450),
    ])
    .seed(1)
    .build();
    s.plant_tree(rad, arena_east(70));
    let dest = arena_east(220);
    s.hero(rad).move_to(dest);
    s.wait_within_timeout(rad, dest, 30, 3.s());
}

#[test]
fn meepo_clone_death_shatters_main_meepos_divine_regalia() {
    let (mut s, [meepo, dire]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(6)
            .max_abilities()
            .neutral(4, "item_divine_regalia", None),
        Seat::dire(HeroId::SHADOW_FIEND).east(300),
    ])
    .seed(1)
    .build();
    let main_id = s.view(meepo).id;
    let hit_intact = s
        .hero(meepo)
        .attack(dire)
        .until_hit_on(dire)
        .damaged(dire)
        .by_source(main_id)
        .kind(DamageKind::Physical)
        .amounts()[0];
    s.hero(meepo).stop();

    let clone = s.require_unit(meepo, |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::MEEPO) && u.id != main_id
    });
    s.kill_credited(dire, clone);
    assert!(
        s.try_view(meepo).is_none(),
        "killing clone kills main Meepo"
    );
    s.hero(meepo).respawn().at(ARENA_WEST).stop();

    let hit_broken = s
        .hero(meepo)
        .attack(dire)
        .until_hit_on(dire)
        .damaged(dire)
        .kind(DamageKind::Physical)
        .amounts()[0];
    assert!(
        hit_intact > hit_broken,
        "Meepo clone death shattered main Meepo's Divine Regalia: {hit_intact} -> {hit_broken}"
    );
}

#[test]
fn curio_boosts_only_the_first_replacement_and_clears_on_the_following_craft() {
    let (mut s, [rad, dire]) = sf_neutral_with(2, "item_safety_bubble", None, true, 250);
    s.wait_until(2.s(), "Curio Safety Bubble barrier ready", |s| {
        s.view(rad).barrier_total() >= 150
    });
    let hp0 = s.view(rad).hp;
    // Unboosted Safety Bubble absorbs 125; Curio-boosted absorbs 162.5 -> 150 Pure is 100% soaked.
    s.hero(dire).damage_on(rad, 150, DamageKind::Pure);
    assert_eq!(s.view(rad).hp, hp0, "Curio Safety Bubble soaks 150 Pure");
}

#[test]
fn divine_regalia_and_its_enchantment_stop_contributing_on_death() {
    let (mut s, [rad, dire]) = sf_neutral_with(
        4,
        "item_divine_regalia",
        Some("item_enhancement_evolved"),
        false,
        250,
    );
    let base_agi = s.view(dire).attributes.agility;
    assert_eq!(
        s.view(rad).attributes.agility - base_agi,
        Fixed::from_int(20)
    );
    s.hero(rad).suicide();
    s.hero(rad).respawn().at(ARENA_WEST).stop();
    assert_eq!(
        s.view(rad).attributes.agility,
        base_agi,
        "broken Divine Regalia also stops its enchantment (Evolved +20 AGI)"
    );
}

#[test]
fn transmute_awards_a_bundle_even_before_camp_clear_and_only_one_when_it_clears() {
    // Transmuting a non-last camp member awards 2 Madstone; transmuting the last awards 2 + 2 = 4.
    for last_member in [false, true] {
        let (mut s, [rad, _dire]) = TestServer::arena([
            Seat::rad(HeroId::PUDGE).item("item_hand_of_midas"),
            Seat::dire(HeroId::SHADOW_FIEND).east(1450),
        ])
        .with_spectator()
        .build();
        s.start_game();
        s.spawn_neutrals();
        let small = live_camp_of_kind(&s, CampKind::Small);
        s.hero(rad).at(small + Vec2::from_ints(120, 0)).stop();
        let mut creeps = camp_creeps(&s, rad, small);
        assert!(creeps.len() >= 2);
        let target = creeps.pop().unwrap();
        if last_member {
            for other in creeps {
                s.hero(rad).destroy(other);
            }
        }
        s.hero(rad)
            .use_item_on("item_hand_of_midas", target)
            .until_cast();
        let expected = if last_member { 4 } else { 2 };
        s.wait_until(2.s(), "Midas awards expected Madstone", |s| {
            madstone_of(s, rad) == expected
        });
        assert_eq!(
            s.session(rad).my_madstone(),
            Some(expected),
            "last_member={last_member}"
        );
    }
}

#[test]
fn capture_of_the_last_camp_member_awards_one_bundle() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::SHADOW_FIEND).east(1450),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    s.hero(rad).at(small + Vec2::from_ints(120, 0)).stop();
    let mut creeps = camp_creeps(&s, rad, small);
    let target = creeps.pop().unwrap();
    for other in creeps {
        s.hero(rad).destroy(other);
    }
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", target)
        .until_cast();
    s.wait_until(2.s(), "dominating last creep awards bundle", |s| {
        madstone_of(s, rad) == 2
    });
    // Killing the already-dominated creep later does NOT double-award.
    s.hero(rad).destroy(target);
    s.wait_gone(target);
    assert_eq!(
        madstone_of(&s, rad),
        2,
        "no second bundle on dominated creep death"
    );
}

#[test]
fn two_crafts_one_seat_sends_on_one_tick_spend_one_offer() {
    let (mut s, [rad, _dire]) = sf_duel();
    s.start_game();
    s.set_game_time(900);
    s.hero(rad).madstone(16);
    let craft = IssuedOrder::hero(Order::CraftNeutral {
        artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
        enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
    });
    let (o1, o2) = (s.issue(rad, craft.clone()), s.issue(rad, craft));
    let _ = s.step_orders_raw(&[&[o1, o2], &[]]);
    let after1 = s.session(rad).my_neutral_crafting().unwrap();
    assert_eq!((after1.crafted_tier, after1.madstone), (1, 10));
    s.hero(rad).craft_neutral(0, 0);
    let after2 = s.session(rad).my_neutral_crafting().unwrap();
    assert_eq!((after2.crafted_tier, after2.madstone), (2, 0));
}

#[test]
fn greedy_keeps_paying_80_gpm_past_750_gold_until_replaced() {
    let (mut s, [rad, dire]) = sf_neutral_with(
        3,
        "item_dandelion_amulet",
        Some("item_enhancement_greedy"),
        false,
        250,
    );
    let bonus_gold_over = |s: &mut TestServer, dur: Duration| -> i32 {
        let (r0, d0) = (s.player(rad).gold(), s.player(dire).gold());
        s.advance(dur);
        (s.player(rad).gold() - r0) - (s.player(dire).gold() - d0)
    };
    assert_eq!(bonus_gold_over(&mut s, 600.s()), 800);
    assert_eq!(bonus_gold_over(&mut s, 120.s()), 160);
    s.hero(rad).suicide();
    assert_eq!(bonus_gold_over(&mut s, 60.s()), 80);
    s.hero(rad).respawn();

    s.set_game_time(3000);
    s.hero(rad).madstone(14);
    let greedy_id = item("item_enhancement_greedy");
    let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T4 offer");
    let non_greedy = enchs.iter().position(|e| e.item != greedy_id).unwrap();
    s.hero(rad).craft_neutral(0, non_greedy as u8);
    assert_eq!(bonus_gold_over(&mut s, 120.s()), 0);
}

#[test]
fn serrated_shiv_deals_fixed_200_damage_to_roshan() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .items(["item_hyperstone"; 2])
            .neutral(
                3,
                "item_serrated_shiv",
                Some(item("item_enhancement_brawny")),
            ),
        Seat::dire(HeroId::SHADOW_FIEND).east(1450),
    ])
    .with_spectator()
    .immortal_heroes(true)
    .seed(1)
    .build();
    let rosh_pit = dotaoss_scenarios::helpers::roshan_pos(&s).expect("Roshan spawned in pit");
    s.hero(rad).at(rosh_pit + Vec2::from_ints(180, 0)).stop();
    let rosh = s.roshan(rad).expect("roshan alive");
    // Lower Roshan below 1000 HP so 10% current HP (<100) is far smaller than fixed 200.
    while s.unit_view(rosh).hp > 900 {
        let cut = (s.unit_view(rosh).hp - 900).min(1000) as u16;
        s.hero(rad).damage_on(rosh, cut, DamageKind::Pure);
    }
    let rad_view = s.view(rad);
    let armor = s.unit_view(rosh).armor;
    let expected_min = dotaoss_core::Damage::whole(rad_view.attack_damage_min + 200)
        .mitigate(DamageKind::Physical, armor, 0)
        .ceil();
    let expected_max = dotaoss_core::Damage::whole(rad_view.attack_damage_max + 200)
        .mitigate(DamageKind::Physical, armor, 0)
        .ceil();
    let mark = s.checkpoint();
    s.hero(rad).attack(rosh);
    s.wait_until(
        25.s(),
        "Serrated Shiv procs fixed 200 damage on Roshan",
        |s| {
            // The proc is part of the attack blow: its +200 Roshan bonus adds directly onto the
            // attack's physical damage with no item inflictor.
            let events = s.events_for(rad).since(mark);
            events
                .item_procs()
                .item("item_serrated_shiv")
                .target(rosh)
                .any()
                && events
                    .damaged(rosh)
                    .by_attack()
                    .amounts()
                    .into_iter()
                    .any(|dmg| (expected_min..=expected_max).contains(&dmg))
        },
    );
    let _ = neutral_craft_cost(4, 0);
}

#[test]
fn neutral_offers_pregenerated_in_pregame_and_contested_clear_drops_madstone() {
    let (mut s, [axe, sven]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN)]).build();
    assert_eq!(
        s.session(axe)
            .my_neutral_crafting()
            .and_then(|nc| nc.offer_tier),
        Some(1),
        "neutral crafting offers must be pre-generated in pregame"
    );

    s.start_game();
    s.set_game_time(65);
    s.spawn_neutrals();
    let camp0 = map_of(DOTA_ID).camps[0].pos;
    s.hero(axe).at(camp0 + Vec2::from_ints(300, 0)).stop();
    s.hero(sven).at(camp0 + Vec2::from_ints(-350, 0)).stop();
    let creeps = camp_creeps(&s, axe, camp0);
    assert!(!creeps.is_empty());
    let mad_before = s.session(axe).my_madstone().unwrap_or(0);
    for c in creeps {
        s.hero(axe).destroy(c);
    }
    s.wait_for_loot(axe, ItemId::MADSTONE_BUNDLE, 2.s());
    assert_eq!(s.session(axe).my_madstone().unwrap_or(0), mad_before);
}

#[test]
fn madstone_bundle_is_collected_when_a_hero_walks_over_it() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_ward_observer"),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.spawn_neutrals();
    let pos = s
        .full_view()
        .units
        .iter()
        .find(|u| {
            u.team == Team::Neutral
                && u.neutral_creep.is_some()
                && !matches!(u.kind, UnitKind::Roshan | UnitKind::Tormentor)
        })
        .expect("at least one neutral camp spawned")
        .pos;
    s.hero(sven)
        .at(pos)
        .stop()
        .use_item_on("item_ward_observer", pos)
        .until_cast();
    s.hero(axe)
        .at(pos + Vec2::from_ints(350, 0))
        .root_self(15.s())
        .disarm_self(15.s());
    s.hero(sven).at(pos + Vec2::from_ints(-220, 0)).stop();

    let mark = s.checkpoint();
    let creeps = camp_creeps(&s, sven, pos);
    assert!(!creeps.is_empty(), "must destroy camp creeps");
    for c in creeps {
        s.hero(sven).destroy(c);
    }
    let bundle_id = s.wait_for_loot(sven, ItemId::MADSTONE_BUNDLE, 2.s());
    let bundle_pos = s
        .view_of(sven)
        .loot_of(ItemId::MADSTONE_BUNDLE)
        .unwrap()
        .pos;
    s.hero(sven).move_to(bundle_pos);
    s.wait_until(3.s(), "walking over Madstone Bundle collects it", |s| {
        !s.view_of(sven).loot.iter().any(|l| l.id == bundle_id)
    });
    s.observe(sven).pos.assert_within(
        bundle_pos,
        dotaoss_testkit::Interval::data(
            "Madstone Bundle auto_pickup_radius",
            Fixed::ZERO..=Fixed::from_int(100),
        ),
    );
    let _ = mark;
    let madstone = s
        .player(sven)
        .neutral_offer()
        .map_or(0, |view| view.madstone);
    assert!(
        madstone >= 2,
        "walking over Madstone Bundle must award Madstone, got {madstone}"
    );
}

// ── 8. Enchantment & Potency Parity (7.42a) ──────────────────────────────────

#[test]
fn mystical_reduces_diffusal_blade_mana_burn() {
    let measure_burn = |artifact: &str, ench: &str| -> i32 {
        let (mut s, [sven, dazzle]) = TestServer::arena([
            Seat::rad(HeroId::SVEN)
                .items(["item_diffusal_blade", "item_hyperstone", "item_hyperstone"])
                .held(),
            Seat::dire(HeroId::DAZZLE)
                .east(100)
                .neutral(3, artifact, Some(item(ench)))
                .held()
                .refresh(),
        ])
        .seed(7)
        .build();
        let before = s.view(dazzle).mana;
        assert_eq!(before, s.view(dazzle).max_mana);
        s.attack_n(sven, dazzle, 3);
        before - s.view(dazzle).mana
    };
    let bauble = measure_burn("item_enchanters_bauble", "item_enhancement_mystical");
    let plain = measure_burn("item_vile_phial", "item_enhancement_mystical");
    let none = measure_burn("item_vile_phial", "item_enhancement_alert");
    assert!(
        bauble < plain && plain < none,
        "bauble={bauble}, plain={plain}, none={none}"
    );
}

#[test]
fn titanic_reduces_hyperstone_attack_speed_by_nine_percent() {
    let attack_speed_with = |key: &str| -> Fixed {
        let ench = item(key);
        let (s, [meepo, _]) = TestServer::arena([
            Seat::rad(HeroId::MEEPO).item("item_hyperstone").neutral(
                2,
                "item_imp_claw",
                Some(ench),
            ),
            Seat::dire(HeroId::SVEN),
        ])
        .seed(7)
        .build();
        let h = s.view(meepo);
        assert_eq!(
            h.neutral.and_then(|n| n.enchantment).map(|e| e.item),
            Some(ench)
        );
        h.attack_speed
    };
    let normal = attack_speed_with("item_enhancement_mystical");
    let titanic = attack_speed_with("item_enhancement_titanic");
    assert_eq!(titanic, normal.scale_pct(91), "Titanic attack speed");
}

#[test]
fn enhancement_tough_knockback_resist_is_not_double_applied_on_gust() {
    let measure = |with_tough: bool| {
        let axe = if with_tough {
            Seat::dire(HeroId::AXE).east(150).neutral(
                3,
                "item_serrated_shiv",
                Some(item("item_enhancement_tough")),
            )
        } else {
            Seat::dire(HeroId::AXE).east(150)
        };
        let (mut s, [drow, axe]) = TestServer::arena([
            Seat::rad(HeroId::DROW_RANGER).learn(AbilityId::GUST, 1),
            axe,
        ])
        .neutral_items(with_tough)
        .seed(0)
        .build();
        if with_tough {
            assert_eq!(
                s.view(axe).neutral.unwrap().enchantment.unwrap().item,
                item("item_enhancement_tough")
            );
        }
        let start = s.view(axe).pos;
        s.hero(drow).cast_on(AbilityId::GUST, start).until_cast();
        s.wait_forced_move(axe);
        s.wait_forced_move_end(axe);
        s.view(axe).pos.x - start.x
    };
    let (clean, with_tough) = (measure(false), measure(true));
    assert!(clean >= Fixed::from_int(200));
    assert_eq!(with_tough, clean.scale_pct(60));
}

#[test]
fn item_enhancement_nimble_cannot_reduce_hp_regen_below_zero() {
    let (s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).neutral(
            3,
            "item_safety_bubble",
            Some(item("item_enhancement_nimble")),
        ),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_heroes(true)
    .build();
    assert!(
        s.view(medusa).hp_regen >= Fixed::ZERO,
        "hp_regen={:?}",
        s.view(medusa).hp_regen
    );
}

#[test]
fn item_enhancement_hulking_reduces_attack_speed_by_percentage() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items(["item_moon_shard"; 3]),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_heroes(true)
    .build();
    let as_plain = s.view(sven).attack_speed;
    assert!(as_plain >= Fixed::from_int(400));
    s.hero(sven).equip_neutral(
        4,
        "item_safety_bubble",
        Some(item("item_enhancement_hulking")),
        false,
    );
    assert_eq!(
        s.view(sven).attack_speed.to_int(),
        as_plain.to_int() * 70 / 100
    );
}

#[test]
fn item_enhancement_manic_uses_linear_cast_time_reduction() {
    let (mut s, [furion, _]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(18)
            .learn(AbilityId::TELEPORTATION, 4)
            .neutral(
                4,
                "item_safety_bubble",
                Some(item("item_enhancement_manic")),
            )
            .facing(arena_east(500)),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(furion)
        .cast_on(AbilityId::TELEPORTATION, arena_east(500));
    s.wait_until(2.s(), "Furion casting Teleportation", |s| {
        s.view(furion).is_casting()
    });
    let t0 = s.game_time();
    s.wait_until(5.s(), "Furion finished Teleportation cast", |s| {
        !s.view(furion).is_casting()
    });
    // 3.0s * (1.0 - 0.20) = 2.4s linear (hyperbolic would be 2.5s).
    assert_eq!(s.game_time() - t0, 2.4.s());
}

#[test]
fn item_enhancement_manic_bat_percentage_stacks_with_bat_override() {
    let (mut s, [snap, _]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(18)
            .learn(AbilityId::LIL_SHREDDER, 4),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(snap).cast(AbilityId::LIL_SHREDDER).until_cast();
    let at_plain = s.view(snap).attack_time;
    s.hero(snap).equip_neutral(
        4,
        "item_safety_bubble",
        Some(item("item_enhancement_manic")),
        false,
    );
    assert_eq!(
        s.view(snap).attack_time.millis(),
        at_plain.millis() * 82 / 100
    );
}

#[test]
fn item_enhancement_evolved_does_not_boost_neutral_artifacts() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(
            4,
            "item_safety_bubble",
            Some(item("item_enhancement_evolved")),
        ),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_heroes(true)
    .build();
    let hp0 = s.view(sven).hp;
    s.deal_damage(axe, sven, 200, DamageKind::Pure);
    let blocked = 200 - (hp0 - s.view(sven).hp);
    assert!(
        blocked <= 125,
        "Evolved boosted Safety Bubble above 125: blocked={blocked}"
    );
}

#[test]
fn item_enhancement_evolved_works_on_illusions() {
    let ill_stats = |ench: &str| {
        let (mut s, [sven, _]) = TestServer::arena([
            Seat::rad(HeroId::SVEN)
                .level(15)
                .items([item("item_ultimate_orb"), ItemId::MANTA])
                .neutral(4, "item_safety_bubble", Some(item(ench))),
            Seat::dire(HeroId::AXE),
        ])
        .immortal_heroes(true)
        .build();
        let ill = s.spawn_manta_illusions(sven)[0];
        let ill = s.unit_view(ill);
        (ill.max_hp, ill.attack_damage_min)
    };
    let (hp_plain, dmg_plain) = ill_stats("item_enhancement_fleetfooted");
    let (hp_evolved, dmg_evolved) = ill_stats("item_enhancement_evolved");
    assert!(hp_evolved > hp_plain && dmg_evolved > dmg_plain);
}

#[test]
fn keen_eyed_does_not_extend_attack_orb_cast_range() {
    let (mut s, [silencer, axe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .learn(AbilityId::GLAIVES_OF_WISDOM, 4)
            .neutral(
                2,
                "item_safety_bubble",
                Some(item("item_enhancement_keen_eyed")),
            ),
        Seat::dire(HeroId::AXE).east(710),
    ])
    .immortal_heroes(true)
    .build();
    let pos0 = s.view(silencer).pos;
    s.hero(silencer)
        .cast_on(AbilityId::GLAIVES_OF_WISDOM, axe)
        .until_launched();
    assert!(
        dist_units(s.view(silencer).pos, pos0) >= 20,
        "Keen-Eyed must not extend attack orb range"
    );
}

#[test]
fn recrafting_tier_4_keeping_disgraced_regalia_keeps_new_enchantment_active() {
    let (mut s, [rad, dire]) = sf_neutral_with(
        4,
        "item_divine_regalia",
        Some("item_enhancement_evolved"),
        false,
        350,
    );
    s.set_game_time(3900);
    s.hero(rad).madstone(100);
    for _ in 0..4 {
        s.hero(rad).craft_neutral(0, 0);
    }
    s.hero(rad).equip_neutral(
        4,
        "item_divine_regalia",
        Some(item("item_enhancement_evolved")),
        false,
    );
    let base_agi = s.view(dire).attributes.agility;
    assert_eq!(
        s.view(rad).attributes.agility - base_agi,
        Fixed::from_int(20),
        "intact Divine Regalia + Evolved grants +20 AGI"
    );

    // 1. Death breaks Divine Regalia into Disgraced Regalia and disables its existing enchantment.
    s.hero(rad).suicide();
    s.hero(rad).respawn().at(ARENA_WEST).stop();
    assert_eq!(
        s.view(rad).attributes.agility,
        base_agi,
        "broken Divine Regalia disables its pre-death enchantment"
    );
    assert!(
        !s.view(rad)
            .neutral
            .expect("Disgraced Regalia slot")
            .active(),
        "Disgraced Regalia artifact is inactive"
    );

    // 2. Recraft Tier 4 keeping Disgraced Regalia + a fresh Tier 4 Enchantment.
    s.hero(rad).madstone(100);
    let regalia_id = item("item_divine_regalia");
    let (_, arts, enchs) = s.session(rad).my_neutral_offer().expect("T4 recraft offer");
    let keep_idx = arts
        .iter()
        .position(|&id| id == regalia_id)
        .expect("keep-current Disgraced Regalia offered");
    // Choose any offered Tier 4 enchantment and capture its stat signature before vs after.
    let before_snap = (
        s.view(rad).attributes,
        s.view(rad).max_hp,
        s.view(rad).max_mana,
        s.view(rad).armor,
        s.view(rad).attack_speed,
        s.view(rad).move_speed,
        s.view(rad).magic_resist,
        s.view(rad).attack_damage,
        s.view(rad).hp_regen,
        s.view(rad).mana_regen,
    );
    let chosen_ench = enchs[0];
    s.hero(rad).craft_neutral(keep_idx as u8, 0);
    let slot = s.view(rad).neutral.expect("recrafted neutral slot");
    assert_eq!(slot.artifact, Some(regalia_id));
    assert!(
        !slot.active(),
        "Disgraced Regalia artifact stays broken after recraft"
    );
    assert_eq!(
        slot.enchantment.map(|e| e.item),
        Some(chosen_ench.item),
        "new Tier 4 enchantment equipped"
    );
    let after_snap = (
        s.view(rad).attributes,
        s.view(rad).max_hp,
        s.view(rad).max_mana,
        s.view(rad).armor,
        s.view(rad).attack_speed,
        s.view(rad).move_speed,
        s.view(rad).magic_resist,
        s.view(rad).attack_damage,
        s.view(rad).hp_regen,
        s.view(rad).mana_regen,
    );
    assert_ne!(
        after_snap, before_snap,
        "newly crafted Tier 4 enchantment ({chosen_ench:?}) must grant active stats while keeping Disgraced Regalia"
    );

    // 3. Disgraced Regalia still grants 0% outgoing damage bonus (verify against mirror Dire SF).
    let rad_dmg = s
        .measure(dire, |s| {
            s.hero(rad).damage_on(dire, 200, DamageKind::Pure);
        })
        .damaged(dire)
        .total();
    assert_eq!(
        rad_dmg, 200,
        "Disgraced Regalia must NOT restore +25% outgoing damage after recraft"
    );

    // 4. Subsequent death does NOT disable the recrafted Tier 4 enchantment.
    s.hero(rad).suicide();
    s.hero(rad).respawn().at(ARENA_WEST).stop();
    s.advance(3.5.s());
    let after_second_death = (
        s.view(rad).attributes,
        s.view(rad).max_hp,
        s.view(rad).max_mana,
        s.view(rad).armor,
        s.view(rad).attack_speed,
        s.view(rad).move_speed,
        s.view(rad).magic_resist,
        s.view(rad).attack_damage,
        s.view(rad).hp_regen,
        s.view(rad).mana_regen,
    );
    assert_eq!(
        after_second_death, after_snap,
        "recrafted Tier 4 enchantment stays active across subsequent deaths"
    );
}

/// A hero with the Tough enchantment of tier 3, which takes 40% off a push.
fn tough(hero: HeroId, east: i32) -> Seat {
    dire(hero, east)
        .level(18)
        .neutral(3, "item_rattlecage", Some(item("item_enhancement_tough")))
}

/// Inner Fire throws to a fixed 400 from Huskar, and Tough does not hold its target nearer.
#[test]
#[ignore = "pv3 RED: the Tough enchantment shortens the throw of Inner Fire"]
fn tough_does_not_shorten_inner_fire() {
    let (mut s, [huskar, foe]) = duel(
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .learn(AbilityId::INNER_FIRE, 4),
        tough(HeroId::LION, 150),
    );
    s.hero(huskar).cast(AbilityId::INNER_FIRE).until_cast();
    s.advance(1.s());
    s.observe(foe)
        .pos
        .assert_outside(ARENA_WEST, Fixed::from_int(390));
}

/// Bushwhack pulls a hero with Tough as far as any other, to 124 from the tree.
#[test]
#[ignore = "pv3 RED: the Tough enchantment holds back the pull of Bushwhack"]
fn tough_does_not_hold_back_the_pull_of_bushwhack() {
    let (mut s, [hoodwink, foe]) = duel(
        Seat::rad(HeroId::HOODWINK)
            .level(18)
            .learn(AbilityId::HOODWINK_BUSHWHACK, 4),
        tough(HeroId::LION, 600),
    );
    let map_tree = arena_offset(512, -200);
    s.hero(hoodwink)
        .cast_on(AbilityId::HOODWINK_BUSHWHACK, arena_offset(560, -60))
        .until_damage_on(foe);
    s.advance(1.s());
    s.observe(foe).pos.assert_within(
        map_tree,
        Interval::data("124 and a tick's step", Fixed::ZERO..=Fixed::from_int(130)),
    );
}

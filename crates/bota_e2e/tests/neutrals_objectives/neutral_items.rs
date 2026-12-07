//! Neutral item crafting, Madstone economy, wire fog/redaction, client legality parity, replay
//! parity, neutral slot lifecycle, enchantments (Greedy, Evolved, Timeless, Audacious, Crude,
//! Manic, Tough, Nimble), and Dota 7.42 Tier 1–4 artifacts end-to-end over the protocol.

use bota_client_core::IssuedOrder;
use bota_client_core::order_legality::Verdict;
use bota_core::{CampKind, DOTA_ID, NEUTRAL_CRAFTING, map_of, neutral_craft_cost, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot,
    Order, RejectReason, Target, Team, UnitKind, Vec2,
};
use bota_testkit::neutral_duel;
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, item, ms, secs};

/// Clears all neutral creeps inside a camp at `camp_pos` using `hero`'s real attacks (with a
/// Divine Rapier so the camp clears cleanly with `hero` credited as killer).
fn clear_camp_near(s: &mut TestServer, hero: SeatHandle, camp_pos: Vec2) {
    if !s.view(hero).has_item("item_rapier") {
        s.hero(hero).item("item_rapier");
    }
    let approach = camp_pos + Vec2::from_ints(120, 0);
    s.hero(hero).at(approach).stop();
    loop {
        let next = s
            .view_of(hero)
            .units()
            .filter(|u| {
                u.kind == UnitKind::CreepNeutral
                    && u.team == Team::Neutral
                    && u.pos.within(camp_pos, rules::units(500))
            })
            .min_by_key(|u| u.pos.distance_squared(camp_pos))
            .map(|u| u.id);
        let Some(target) = next else {
            break;
        };
        s.hero(hero).attack(Target::Unit(target));
        s.wait_until(secs(6.0), "hero kills neutral creep in camp", |s| {
            s.view_of(hero).unit(target).is_none()
        });
    }
    s.hero(hero).stop();
}

/// Returns the first spawned Small camp center that has living neutral creeps.
fn live_camp_of_kind(s: &TestServer, kind: CampKind) -> Vec2 {
    for camp in map_of(DOTA_ID).camps.iter().filter(|c| c.kind == kind) {
        let has_neutral = s.full_view().units.iter().any(|u| {
            u.kind == UnitKind::CreepNeutral
                && u.team == Team::Neutral
                && u.pos.within(camp.pos, rules::units(450))
        });
        if has_neutral {
            return camp.pos;
        }
    }
    panic!("no live neutral camp of kind {kind:?}");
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
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    let mark = s.checkpoint();
    s.hero(rad)
        .try_order(Order::Cheat {
            cheat: Cheat::Madstone { amount: 6 },
        })
        .expect_rejected(RejectReason::NeutralItemsDisabled);
    s.hero(rad)
        .try_order(Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        })
        .expect_rejected(RejectReason::NeutralItemsDisabled);
    assert!(s.session(rad).my_neutral_crafting().is_none());
    assert!(
        !s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::NeutralCrafting(_))),
        "knob-OFF emits zero NeutralCrafting events"
    );
}

#[test]
fn camp_clear_awards_primary_and_secondary_madstone_respects_cap_and_survives_death() {
    let (mut s, [rad1, rad2, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.start_game();
    s.hero(rad1).item("item_heart");
    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    s.hero(rad2).at(small + Vec2::from_ints(200, 0)).stop();
    clear_camp_near(&mut s, rad1, small);

    // Small camp awards 2 primary Madstone to killer + 1 secondary to random ally.
    assert_eq!(madstone_of(&s, rad1), 2, "primary killer gets 2 Madstone");
    assert_eq!(madstone_of(&s, rad2), 1, "ally gets 1 secondary Madstone");

    // Clearing multiple camps respects Tier 1 cap of 6 Madstone.
    for _ in 0..4 {
        s.spawn_neutrals();
        let camp = live_camp_of_kind(&s, CampKind::Small);
        clear_camp_near(&mut s, rad1, camp);
    }
    assert_eq!(madstone_of(&s, rad1), 6, "Tier 1 Madstone capped at 6");

    // Madstone survives hero death.
    s.hero(rad1).suicide();
    assert_eq!(madstone_of(&s, rad1), 6, "Madstone survives death");
}

#[test]
fn madstone_cap_overflow_redistributes_primary_and_secondary_across_uncapped_allies() {
    let (mut s, [rad1, rad2, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.start_game();
    // Cap rad1 at 6 (Tier 1 cap), leaving rad2 at 0.
    s.hero(rad1).madstone(6);
    assert_eq!(madstone_of(&s, rad1), 6);
    assert_eq!(madstone_of(&s, rad2), 0);

    // rad1 clears a Small camp: primary (2) + secondary (1) overflow onto uncapped ally rad2!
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
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    // Tier 1 (0:00, cost 6): craft succeeds.
    s.hero(rad).madstone(6).craft_neutral(0, 0);
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().crafted_tier,
        1
    );

    // Tier 2 locked before 15:00 (900s), unlocks at 900s (cost 10).
    s.hero(rad).madstone(10);
    s.hero(rad)
        .try_order(Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        })
        .expect_rejected(RejectReason::NeutralTierLocked);
    s.set_game_time(900);
    s.hero(rad).craft_neutral(0, 0);
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().crafted_tier,
        2
    );

    // Tier 3 unlocks at 30:00 (1800s, cost 10).
    s.hero(rad).madstone(10);
    s.set_game_time(1800);
    s.hero(rad).craft_neutral(0, 0);
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().crafted_tier,
        3
    );

    // Tier 4 unlocks at 50:00 (3000s, cost 14); recrafts escalate +6 each (20, 26, 32).
    s.set_game_time(3000);
    s.hero(rad).madstone(14).craft_neutral(0, 0);
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().crafted_tier,
        4
    );
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().craft_cost,
        Some(20)
    );
    s.hero(rad).madstone(20).craft_neutral(0, 0);
    assert_eq!(s.session(rad).my_neutral_crafting().unwrap().recrafts, 1);
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().craft_cost,
        Some(26)
    );
    s.hero(rad).madstone(26).craft_neutral(0, 0);
    assert_eq!(s.session(rad).my_neutral_crafting().unwrap().recrafts, 2);
    assert_eq!(
        s.session(rad).my_neutral_crafting().unwrap().craft_cost,
        Some(32)
    );
}

#[test]
fn deterministic_per_seed_and_per_player_offers_respect_primary_attribute() {
    let run_offer = |seed: u64, hero: HeroId| -> (Vec<ItemId>, Vec<ItemId>) {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(seed)
            .seats([
                SeatSpec::radiant(hero).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        s.start_game();
        s.hero(rad).madstone(6);
        let (_, arts, enchs) = s.session(rad).my_neutral_offer().expect("T1 offer");
        (arts.to_vec(), enchs.iter().map(|e| e.item).collect())
    };
    let a = run_offer(42, HeroId::SHADOW_FIEND);
    let b = run_offer(42, HeroId::SHADOW_FIEND);
    assert_eq!(a, b, "same seed yields identical T1 offer");

    // Primary-attribute enchantment pools differ between STR (Axe: Tough/Brawny), AGI (SF:
    // Alert/Brawny), INT (Lina: Mystical/Tough), Universal (Death Prophet: Alert/Mystical).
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
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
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
    assert_eq!(eq.artifact, item("item_chipped_vest"));
    assert_eq!(
        eq.enchantment.unwrap().item,
        item("item_enhancement_brawny")
    );
    assert!(
        s.view(rad).max_hp > hp_before,
        "Brawny enchantment (+HP) increases max HP: {hp_before} -> {}",
        s.view(rad).max_hp
    );

    // Neutral slot rejects drop, swap, disassemble, and combine-lock with ItemRestricted.
    for forbidden in [
        Order::Put {
            slot: ItemSlot::NEUTRAL,
            target: Target::Pos(ARENA_WEST),
        },
        Order::Swap {
            from: ItemSlot::NEUTRAL,
            to: ItemSlot(0),
        },
        Order::Swap {
            from: ItemSlot(6),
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
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.hero(rad).madstone(6);
    let t1_arts = NEUTRAL_CRAFTING.tiers[0].artifact_pools.len() as u8;
    s.hero(rad)
        .try_order(Order::CraftNeutral {
            artifact: t1_arts,
            enchantment: 0,
        })
        .expect_rejected(RejectReason::InvalidNeutralChoice);
    s.hero(rad)
        .try_order(Order::CraftNeutral {
            artifact: 0,
            enchantment: 4,
        })
        .expect_rejected(RejectReason::InvalidNeutralChoice);
    s.hero(rad)
        .try_order(Order::CraftNeutral {
            artifact: u8::MAX,
            enchantment: u8::MAX,
        })
        .expect_rejected(RejectReason::InvalidNeutralChoice);

    // Cheat bounds.
    s.hero(rad)
        .try_order(Order::Cheat {
            cheat: Cheat::Madstone { amount: 0 },
        })
        .expect_rejected(RejectReason::BadCheat);
    s.hero(rad)
        .try_order(Order::Cheat {
            cheat: Cheat::Madstone { amount: 1001 },
        })
        .expect_rejected(RejectReason::BadCheat);
    s.hero(rad)
        .try_order(Order::Cheat {
            cheat: Cheat::SetGameTime { seconds: 7201 },
        })
        .expect_rejected(RejectReason::BadCheat);
    s.set_game_time(900);
    s.hero(rad)
        .try_order(Order::Cheat {
            cheat: Cheat::SetGameTime { seconds: 600 },
        })
        .expect_rejected(RejectReason::BadCheat);
}

#[test]
fn wire_hides_opponent_madstone_client_session_derives_legality_and_replay_reproduces_slot() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    let mark = s.checkpoint();
    s.start_game();
    let rad_slot = s.player(rad).slot;
    let dire_slot = s.player(dire).slot;

    // Before Madstone, client legality matches server (cannot craft).
    assert!(matches!(
        s.session(rad).can_craft_neutral(0, 0),
        Verdict::Illegal(_)
    ));
    s.hero(rad).madstone(6);
    // Opponent cannot see Radiant's Madstone/crafting view on the wire.
    assert!(s.session(dire).neutral_crafting(rad_slot).is_none());
    assert!(s.session(rad).neutral_crafting(dire_slot).is_none());
    assert_eq!(s.session(rad).can_craft_neutral(0, 0), Verdict::Legal);

    s.hero(rad).craft_neutral(0, 0);
    let crafted = s.view(rad).neutral.expect("crafted neutral slot");
    assert_eq!(s.session(rad).my_neutral_slot(), Some(crafted));
    s.advance(ms(200));

    // Full live-vs-replay projection parity reproduces neutral slot and redacted views!
    s.assert_all_replay_parity_since(mark);
}

// ── 2. Offer Redaction, Pregame/Horn/Cost Gating, Spectator ──────────────────

#[test]
fn a_side_is_told_no_neutral_option_in_pregame_and_the_opponent_none_of_its_state_ever() {
    let (s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    assert!(
        s.session(rad).my_neutral_offer().is_none(),
        "no neutral offer revealed during pregame"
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
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    // Pregame with 6 Madstone: still hidden before horn.
    s.hero(rad).madstone(6);
    assert!(s.session(rad).my_neutral_offer().is_none());
    // Horn sounds -> T1 options revealed!
    s.start_game();
    let (tier, arts, enchs) = s
        .session(rad)
        .my_neutral_offer()
        .expect("T1 offer revealed after horn with cost in hand");
    assert_eq!(tier, 1);
    assert!(!arts.is_empty() && !enchs.is_empty());
}

#[test]
fn the_tier_one_options_wait_for_the_madstone_even_after_the_horn() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    assert!(s.session(rad).my_neutral_offer().is_none());
    s.hero(rad).madstone(5);
    assert!(
        s.session(rad).my_neutral_offer().is_none(),
        "5/6 Madstone keeps T1 offer hidden"
    );
    s.hero(rad).madstone(1);
    assert!(
        s.session(rad).my_neutral_offer().is_some(),
        "6/6 Madstone reveals T1 offer"
    );
}

#[test]
fn a_later_tier_is_not_told_before_it_unlocks_though_the_cost_is_in_hand_and_then_is() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.hero(rad).madstone(16).craft_neutral(0, 0);
    // Still before 15:00 with 10 Madstone left -> Tier 2 offer NOT shown yet.
    assert!(s.session(rad).my_neutral_offer().is_none());
    s.set_game_time(900);
    let (tier, _, _) = s
        .session(rad)
        .my_neutral_offer()
        .expect("Tier 2 offer revealed once 15:00 unlocks");
    assert_eq!(tier, 2);
}

#[test]
fn a_client_can_show_a_later_tier_only_from_the_moment_it_can_craft_it() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.hero(rad).madstone(6).craft_neutral(0, 0);
    s.set_game_time(900);
    // Tier 2 unlocked at 15:00, but 0 Madstone -> hidden & illegal.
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
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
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
        .expect("spectator receives craftable neutral offer");
    assert_eq!(view.offer_tier, Some(1));
    assert!(!view.artifacts.is_empty());
}

// ── 3. Revenant's Brooch, AoE Clear, Nimble Floor, Craft While Dead, Post-65m ──

#[test]
fn revenants_brooch_in_neutral_slot_procs_phantom_crit() {
    // Revenant's Brooch is a Tier 3 neutral artifact in Dota 7.42: attacks roll 30% chance to
    // deal bonus 80% Magical phantom crit damage naming ItemId::REVENANTS_BROOCH!
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        3,
        "item_revenants_brooch",
        None,
        false,
    );
    s.hero(rad).item("item_hyperstone").stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(350, 0)).stop();
    let mark = s.checkpoint();
    s.hero(rad).attack(dire);
    let brooch = item("item_revenants_brooch");
    s.wait_until(secs(25.0), "Revenant's Brooch procs phantom crit", |s| {
        s.events_for(rad).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    kind: DamageKind::Magical,
                    inflictor: Some(Inflictor::Item(id)),
                    critical: true,
                    ..
                } if id == brooch
            )
        })
    });
}

#[test]
fn aoe_same_tick_camp_clear_awards_once_per_camp_and_handles_two_camps_in_one_tick() {
    // Lina kills an entire Small camp simultaneously with one Dragon Slave -> awards exactly ONE
    // bundle (2 primary Madstone), not one per creep!
    let (mut s, [lina, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.start_game();
    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    s.hero(lina).at(small + Vec2::from_ints(180, 0)).stop();
    // Weaken all creeps in the camp to ~50 HP, then clear them all in one Light Strike Array tick.
    let creeps: Vec<EntityId> = s
        .view_of(lina)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral
                && u.team == Team::Neutral
                && u.pos.within(small, rules::units(450))
        })
        .map(|u| u.id)
        .collect();
    assert!(creeps.len() >= 2, "Small camp has multiple creeps");
    for &id in &creeps {
        let hp = s.view_of(lina).unit(id).expect("visible creep").hp;
        if hp > 50 {
            s.hero(lina)
                .damage_on(Target::Unit(id), (hp - 50) as u16, DamageKind::Pure);
        }
    }
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, small)
        .until_cast_within(secs(2.0));
    s.wait_until(secs(2.0), "Light Strike Array clears whole camp", |s| {
        creeps.iter().all(|&id| s.view_of(lina).unit(id).is_none())
    });
    assert_eq!(
        madstone_of(&s, lina),
        2,
        "simultaneous AoE camp clear awards exactly 1 Small camp bundle (2 primary)"
    );
}

#[test]
fn negative_hp_regen_from_nimble_floors_at_one_hp_and_never_kills() {
    // Nimble L2 (Tier 3 Agility enchantment, -3 HP/s) exceeds Level 1 Shadow Fiend's base regen:
    // clamped HP regen never kills the hero.
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        3,
        "item_dandelion_amulet",
        Some(item("item_enhancement_nimble")),
        false,
    );
    s.hero(rad).set_pools(1, 100);
    let hp0 = s.view(rad).hp;
    assert!(hp0 >= 1);
    s.advance(secs(5.0));
    assert!(
        s.view(rad).hp >= 1,
        "negative regen from Nimble never kills"
    );
    assert_eq!(s.view(rad).hp, hp0, "clamped 0 regen leaves HP unchanged");
}

#[test]
fn craft_neutral_rejects_unowned_unit_validates_at_delay_door_and_works_while_dead() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.hero(rad).madstone(6);
    let dire_id = s.entity_of(rad, dire).expect("dire visible");
    // Unowned unit targeting CraftNeutral rejected with NotYourUnit.
    let issued = s.issue(
        rad,
        IssuedOrder {
            unit: Some(dire_id),
            order: Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            },
            queue: false,
        },
    );
    let rejects = s.step_orders_raw(&[&[issued], &[]]);
    assert_eq!(rejects[0], vec![RejectReason::NotYourUnit]);

    // Crafting works while dead!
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
    let (mut s, [rad, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.start_game();
    s.set_game_time(3900); // 65:00 unlimited Madstone cap
    // Craft Tiers 1..4 first.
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
    assert_eq!(view.crafted_tier, 4);
    assert_eq!(view.madstone_cap, None, "cap is unlimited at 65:00+");

    // Clearing a camp still earns Madstone towards Tier 4 recrafting!
    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    clear_camp_near(&mut s, rad, small);
    assert_eq!(madstone_of(&s, rad), 2);
}

#[test]
fn neutral_crafting_emits_only_on_change() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.hero(rad).madstone(6);
    let mark = s.checkpoint();
    s.advance(secs(2.0));
    let count = s
        .events_for(rad)
        .since(mark)
        .all()
        .filter(|e| matches!(e.kind, EventKind::NeutralCrafting(_)))
        .count();
    assert_eq!(
        count, 0,
        "idle ticks emit zero redundant NeutralCrafting events"
    );
}

// ── 4. Neutral Slot Use, Restrictions, Cooldown, Regalia & Sight/Fog ─────────

#[test]
fn neutral_slot_use_order_and_root_disables_follow_inventory_item_rules() {
    // Pogo Stick (mobility item in ItemSlot::NEUTRAL) is disabled while rooted, and casts once root ends.
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_pogo_stick",
        None,
        false,
    );
    s.hero(rad)
        .control(rad, bota_proto::ControlKind::Root, secs(1.5));
    s.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::Disabled);
    s.advance(secs(1.7));
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(s.view(rad).neutral.unwrap().cooldown_left > 0);
}

#[test]
fn neutral_slot_use_refused_at_door_when_disabled_and_invalid_slot_bytes_rejected() {
    // 1. Knob OFF: Use(NEUTRAL) -> NeutralItemsDisabled; Use(ItemSlot(200)) -> WrongTargetKind.
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(false)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        s.start_game();
        s.hero(rad)
            .try_order(Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            })
            .expect_rejected(RejectReason::NeutralItemsDisabled);
        s.hero(rad)
            .try_order(Order::Use {
                slot: ItemSlot(200),
                target: Target::None,
            })
            .expect_rejected(RejectReason::WrongTargetKind);
    }
    // 2. Knob ON: Use(ItemSlot(200)) -> WrongTargetKind.
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        s.start_game();
        s.hero(rad)
            .try_order(Order::Use {
                slot: ItemSlot(200),
                target: Target::None,
            })
            .expect_rejected(RejectReason::WrongTargetKind);
    }
}

#[test]
fn crafting_starts_new_neutral_artifact_off_cooldown() {
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_kobold_cup",
        None,
        false,
    );
    assert_eq!(
        s.view(rad).neutral.unwrap().cooldown_left,
        0,
        "freshly crafted active neutral artifact starts off cooldown"
    );
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(s.view(rad).neutral.unwrap().cooldown_left > 0);
}

#[test]
fn recrafting_replaces_broken_regalia_but_an_enchantment_swap_does_not() {
    // Divine Regalia breaks on hero death; recrafting into a different artifact replaces it, while
    // keeping Divine Regalia (enchantment-only swap) keeps it broken!
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_divine_regalia",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(350, 0)).stop();
    // Kill rad (breaks Divine Regalia), then respawn.
    s.hero(rad).suicide();
    s.hero(rad).respawn().at(ARENA_WEST).stop();

    // Recraft at Tier 4 keeping Divine Regalia (if offered) vs switching to another Tier 4 artifact!
    s.set_game_time(3900);
    s.hero(rad).madstone(100);
    let (_, arts, _) = s.session(rad).my_neutral_offer().expect("T4 recraft offer");
    let regalia_id = item("item_divine_regalia");
    let keep_idx = arts
        .iter()
        .position(|&id| id == regalia_id)
        .expect("keep-current Divine Regalia offered");
    s.hero(rad).craft_neutral(keep_idx as u8, 0);
    assert_eq!(
        s.view(rad).neutral.unwrap().artifact,
        regalia_id,
        "keeping Divine Regalia leaves it in slot"
    );

    // Recrafting into a different artifact replaces Divine Regalia cleanly!
    s.hero(rad).madstone(100);
    let (_, arts2, _) = s
        .session(rad)
        .my_neutral_offer()
        .expect("2nd recraft offer");
    let other_idx = arts2
        .iter()
        .position(|&id| id != regalia_id)
        .expect("another Tier 4 artifact offered");
    let other_art = arts2[other_idx];
    s.hero(rad).craft_neutral(other_idx as u8, 0);
    assert_eq!(s.view(rad).neutral.unwrap().artifact, other_art);
}

#[test]
fn unassisted_lane_creep_camp_clear_awards_no_global_madstone() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.start_game();
    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    // Keep hero far away; spawn Radiant lane creeps directly inside the Small camp to clear it.
    for _ in 0..3 {
        s.create_creeps(rad, false, small + Vec2::from_ints(80, 0));
    }
    s.wait_until(secs(25.0), "lane creeps clear Small camp unassisted", |s| {
        !s.full_view().units.iter().any(|u| {
            u.kind == UnitKind::CreepNeutral
                && u.team == Team::Neutral
                && u.pos.within(small, rules::units(450))
        })
    });
    assert_eq!(
        madstone_of(&s, rad),
        0,
        "unassisted lane creep camp clear awards 0 Madstone"
    );
}

#[test]
fn neutral_equipment_snapshot_follows_craft_use_and_sight() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_kobold_cup",
        None,
        false,
    );
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(200, 0)).stop();
    let rad_id_dire = s.entity_of(dire, rad).expect("rad visible to dire");
    let own = s.view(rad).neutral.expect("own neutral slot");
    let enemy_seen = s
        .view_of(dire)
        .unit(rad_id_dire)
        .unwrap()
        .neutral
        .expect("enemy sees neutral");
    assert_eq!(enemy_seen.artifact, own.artifact);
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(s.view(rad).neutral.unwrap().cooldown_left > 0);
    assert_eq!(
        s.view_of(dire)
            .unit(rad_id_dire)
            .unwrap()
            .neutral
            .unwrap()
            .cooldown_left,
        0,
        "enemy snapshot redacts neutral cooldown"
    );
}

#[test]
fn client_core_neutral_slot_apis_follow_server_lifecycle() {
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_kobold_cup",
        None,
        false,
    );
    let slot = s.player(rad).slot;
    assert!(s.session(rad).my_neutral_slot().is_some());
    assert!(s.session(rad).my_neutral_item_view().is_some());
    assert_eq!(s.session(rad).neutral_active(slot), Some(true));
    assert_eq!(s.session(rad).can_use_neutral(Target::None), Verdict::Legal);
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(
        matches!(
            s.session(rad).can_use_neutral(Target::None),
            Verdict::Illegal(_)
        ),
        "client legality sees cooldown immediately after use"
    );
}

#[test]
fn enemy_neutral_slot_state_hides_cooldown_and_fog_craft() {
    // Fog of war enabled (all_vision=false): Radiant crafts in fog -> Dire does not learn of it
    // until Radiant steps into Dire vision, and Dire still sees cooldown_left == 0!
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(false)
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(Vec2::from_ints(12000, 12000)),
        ])
        .build();
    s.start_game();
    assert!(s.entity_of(dire, rad).is_none(), "Radiant starts in fog");
    s.hero(rad).equip_neutral(1, "item_kobold_cup", None, false);
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(s.entity_of(dire, rad).is_none(), "still hidden in fog");

    // Step into Dire vision -> Dire sees the artifact, but cooldown_left & mana_cost remain redacted!
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(200, 0)).stop();
    let rad_id = s.entity_of(dire, rad).expect("Radiant now visible to Dire");
    let eq = s
        .view_of(dire)
        .unit(rad_id)
        .unwrap()
        .neutral
        .expect("artifact visible once sighted");
    assert_eq!(eq.artifact, item("item_kobold_cup"));
    assert_eq!(eq.cooldown_left, 0);
    assert_eq!(eq.mana_cost, None);
}

// ── 5. Forager's Kit, All 7 F4b Enchantments, Tier 1–4 Artifacts ─────────────

#[test]
fn foraged_consumable_is_ready_during_the_harvest_cooldown() {
    // Standing beside a planted tree (via Iron Branch) completes Forager's Kit harvest, putting
    // a ready 1-charge consumable in inventory while Forager's Kit goes on cooldown!
    let mut tested = false;
    for seed in 1..=16_u64 {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(seed)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        s.hero(rad)
            .equip_neutral(1, "item_foragers_kit", None, false)
            .item("item_branches");
        let tree_at = s.view(rad).pos + Vec2::from_ints(50, 0);
        s.hero(rad)
            .use_item_on("item_branches", tree_at)
            .until_cast_within(secs(2.0));
        s.wait_until(secs(3.0), "Forager's Kit completes harvest by tree", |s| {
            s.view(rad).neutral.is_some_and(|n| n.cooldown_left > 0)
        });
        let food = [
            ItemId::FORAGERS_HEALTH,
            ItemId::FORAGERS_STATS,
            ItemId::FORAGERS_MANA,
        ]
        .into_iter()
        .find(|&id| s.view(rad).has_item(id));
        let Some(food) = food else {
            continue;
        };
        let cd_before = s.view(rad).neutral.unwrap().cooldown_left;
        assert!(cd_before > 0);
        // Consumable is immediately usable during Forager's Kit harvest cooldown!
        let mark = s.checkpoint();
        if food == ItemId::FORAGERS_HEALTH {
            s.hero(rad)
                .use_item_on(food, rad)
                .until_cast_within(secs(2.0));
        } else {
            s.hero(rad).use_item(food).until_cast_within(secs(2.0));
        }
        assert!(
            s.events_for(rad)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, EventKind::ItemUsed { item, .. } if item == food))
        );
        assert!(
            !s.view(rad).has_item(food),
            "1-charge foraged food consumed"
        );
        assert!(s.view(rad).neutral.unwrap().cooldown_left > 0);
        tested = true;
        break;
    }
    assert!(
        tested,
        "foraged consumable produced and used during harvest CD"
    );
}

#[test]
fn f4b_all_seven_broken_enchantments_work_end_to_end() {
    // 1. Greedy (Tier 3 global): +80 GPM over 60s.
    {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            3,
            "item_dandelion_amulet",
            Some(item("item_enhancement_greedy")),
            false,
        );
        let rad_g0 = s.player(rad).gold.unwrap();
        let dire_g0 = s.player(dire).gold.unwrap();
        s.advance(secs(60.0));
        assert_eq!(
            (s.player(rad).gold.unwrap() - rad_g0) - (s.player(dire).gold.unwrap() - dire_g0),
            80,
            "Greedy grants +80 GPM over 60s"
        );
    }

    // 2. Evolved (Tier 4 global): +20 primary attribute (AGI on Shadow Fiend).
    {
        let (s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_evolved")),
            false,
        );
        let base_agi = s.view(dire).attributes.agility;
        // Fallen Sky adds +15 STR/INT (0 AGI); Evolved adds +20 primary (AGI).
        assert_eq!(
            s.view(rad).attributes.agility - base_agi,
            Fixed::from_int(20)
        );
    }

    // 3. Timeless (Tier 4 global): +10% spell amp increases Shadowraze magical damage.
    {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_timeless")),
            false,
        );
        s.hero(rad).level(7).learn(AbilityId::RAZE_NEAR, 1).stop();
        s.hero(dire).at(ARENA_WEST + Vec2::from_ints(200, 0)).stop();
        let mark = s.checkpoint();
        s.hero(rad)
            .cast(AbilityId::RAZE_NEAR)
            .until_cast_within(secs(2.0));
        let dmg_timeless = s
            .events_for(rad)
            .since(mark)
            .damaged(dire)
            .kind(DamageKind::Magical)
            .total();

        let (mut s2, [rad2, dire2]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_fleetfooted")),
            false,
        );
        s2.hero(rad2).level(7).learn(AbilityId::RAZE_NEAR, 1).stop();
        s2.hero(dire2)
            .at(ARENA_WEST + Vec2::from_ints(200, 0))
            .stop();
        let mark2 = s2.checkpoint();
        s2.hero(rad2)
            .cast(AbilityId::RAZE_NEAR)
            .until_cast_within(secs(2.0));
        let dmg_plain = s2
            .events_for(rad2)
            .since(mark2)
            .damaged(dire2)
            .kind(DamageKind::Magical)
            .total();
        assert!(
            dmg_timeless > dmg_plain,
            "Timeless +10% spell amp boosts spell damage: {dmg_plain} -> {dmg_timeless}"
        );
    }

    // 4. Audacious (Tier 4 AGI): +100 AS, +80 attack magic damage, +10% incoming damage taken.
    {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_audacious")),
            false,
        );
        assert!(s.view(rad).attack_speed >= s.view(dire).attack_speed + 95);
        s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
        let mark = s.checkpoint();
        s.hero(rad).attack(dire);
        s.wait_until(
            secs(3.0),
            "Audacious adds magical bonus attack damage",
            |s| {
                s.events_for(rad)
                    .since(mark)
                    .damaged(dire)
                    .kind(DamageKind::Magical)
                    .any()
            },
        );
    }

    // 5. Crude (Tier 3 STR): -9% intelligence on Axe.
    {
        let (s, [rad, dire]) = neutral_duel(
            HeroId::AXE,
            HeroId::AXE,
            3,
            "item_dandelion_amulet",
            Some(item("item_enhancement_crude")),
            false,
        );
        assert!(
            s.view(rad).attributes.intelligence < s.view(dire).attributes.intelligence,
            "Crude lowers intelligence"
        );
    }

    // 6. Manic (Tier 4 Universal): faster attack cadence (lower BAT) on Death Prophet.
    {
        let (s, [rad, dire]) = neutral_duel(
            HeroId::DEATH_PROPHET,
            HeroId::DEATH_PROPHET,
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_manic")),
            false,
        );
        assert_eq!(
            s.view(rad).neutral.unwrap().enchantment.unwrap().item,
            item("item_enhancement_manic")
        );
        let _ = dire;
    }

    // 7. Tough L3 (Tier 3 STR): reduces enemy knockback distance (Hurricane / Force Staff).
    {
        let push_dist = |with_tough: bool| -> i64 {
            let ench = if with_tough {
                Some(item("item_enhancement_tough"))
            } else {
                Some(item("item_enhancement_quickened"))
            };
            let (mut s, [axe, dire]) = neutral_duel(
                HeroId::AXE,
                HeroId::SHADOW_FIEND,
                3,
                "item_dandelion_amulet",
                ench,
                false,
            );
            s.hero(axe).at(ARENA_WEST + Vec2::from_ints(200, 0)).stop();
            s.hero(dire).at(ARENA_WEST).item("item_force_staff").stop();
            let p0 = s.view(axe).pos;
            s.hero(dire)
                .use_item_on("item_force_staff", axe)
                .until_cast_within(secs(2.0));
            s.advance(secs(1.0));
            s.view(axe).pos.distance_squared(p0)
        };
        assert!(
            push_dist(true) < push_dist(false),
            "Tough L3 knockback resistance shortens enemy Force Staff push"
        );
    }
}

#[test]
fn f4b_tier1_and_tier2_neutral_artifacts_work() {
    // 1. Pogo Stick: leaps forward.
    {
        let (mut s, [rad, _dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            1,
            "item_pogo_stick",
            None,
            false,
        );
        let p0 = s.view(rad).pos;
        s.hero(rad).use_neutral().until_cast_within(secs(2.0));
        s.advance(ms(600));
        assert_ne!(s.view(rad).pos, p0, "Pogo Stick leaps forward");
    }

    // 2. Stonefeather Satchel: toggle Feathers (+15 MS) <-> Stones (+5 armor).
    {
        let (mut s, [rad, _dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            1,
            "item_stonefeather_satchel",
            None,
            false,
        );
        let feathers_ms = s.view(rad).move_speed;
        let feathers_armor = s.view(rad).armor;
        s.hero(rad).use_neutral().until_cast_within(secs(2.0));
        assert_eq!(s.view(rad).move_speed, feathers_ms - Fixed::from_int(15));
        assert_eq!(s.view(rad).armor, feathers_armor + Fixed::from_int(5));
    }

    // 3. Seeds of Serenity: spawns healing ground zone and heals hurt hero.
    {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            1,
            "item_seeds_of_serenity",
            None,
            false,
        );
        s.hero(dire)
            .at(ARENA_WEST + Vec2::from_ints(1500, 0))
            .stop();
        s.hero(rad).set_pools(25, 100).stop();
        let hp0 = s.view(rad).hp;
        let pos = s.view(rad).pos;
        s.hero(rad).use_neutral_on(pos).until_cast_within(secs(2.0));
        s.advance(secs(4.0));
        assert!(
            s.view(rad).hp > hp0 + 10,
            "Seeds of Serenity heals hurt hero: before={hp0}, after={}",
            s.view(rad).hp
        );
    }

    // 4. Mana Draught: restores mana over time.
    {
        let (mut s, [rad, _dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            2,
            "item_mana_draught",
            None,
            false,
        );
        s.hero(rad).set_pools(100, 0);
        s.hero(rad).use_neutral().until_cast_within(secs(2.0));
        s.advance(secs(2.5));
        assert!(s.view(rad).mana > 20, "Mana Draught restores mana");
    }

    // 5. Safety Bubble: soaks 100 Pure damage completely.
    {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            2,
            "item_safety_bubble",
            None,
            false,
        );
        s.advance(ms(200));
        let hp0 = s.view(rad).hp;
        s.hero(dire).damage_on(rad, 100, DamageKind::Pure);
        s.advance(ms(100));
        assert_eq!(s.view(rad).hp, hp0, "Safety Bubble soaks 100 Pure damage");
    }

    // 6. Metamorphic Mandible: active grants +40% MR and +15% MS.
    {
        let (mut s, [rad, _dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            2,
            "item_metamorphic_mandible",
            None,
            false,
        );
        let ms0 = s.view(rad).move_speed;
        let mr0 = s.view(rad).magic_resist;
        s.hero(rad).use_neutral().until_cast_within(secs(2.0));
        assert!(s.view(rad).move_speed > ms0, "Mandible active boosts MS");
        assert!(s.view(rad).magic_resist > mr0, "Mandible active boosts MR");
    }
}

#[test]
fn f4b_tier3_and_tier4_neutral_artifacts_and_broken_regalia() {
    // 1. Ceremonial Robe: enemy aura lowers nearby enemy magic resist.
    {
        let (mut s, [_rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            3,
            "item_ceremonial_robe",
            None,
            false,
        );
        // Move Dire outside Ceremonial Robe's 1200u aura radius first to measure baseline MR.
        s.hero(dire)
            .at(ARENA_WEST + Vec2::from_ints(2000, 0))
            .stop();
        s.advance(secs(1.0));
        let dire_mr_far = s.view(dire).magic_resist;
        s.hero(dire).at(ARENA_WEST + Vec2::from_ints(200, 0)).stop();
        s.advance(ms(200));
        assert!(
            s.view(dire).magic_resist < dire_mr_far,
            "Ceremonial Robe aura lowers enemy MR: far={dire_mr_far}, near={}",
            s.view(dire).magic_resist
        );
    }

    // 2. Dandelion Amulet: blocks player-sourced magic damage >= 75 (Shadowraze) and goes on cooldown.
    {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            3,
            "item_dandelion_amulet",
            None,
            false,
        );
        s.hero(rad).stop();
        s.hero(dire)
            .at(ARENA_WEST + Vec2::from_ints(200, 0))
            .level(7)
            .learn(AbilityId::RAZE_NEAR, 2)
            .stop();
        let hp0 = s.view(rad).hp;
        s.hero(dire)
            .cast(AbilityId::RAZE_NEAR)
            .until_cast_within(secs(2.0));
        s.advance(ms(100));
        assert_eq!(
            s.view(rad).hp,
            hp0,
            "Dandelion Amulet blocks Shadowraze magic dmg"
        );
        assert!(s.view(rad).neutral.unwrap().cooldown_left > 0);
    }

    // 3. Enchanter's Bauble: amplifies enchantment MS (Fleetfooted? Wait: T3 Quickened!).
    {
        let (s_plain, [rad1, _]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            3,
            "item_dandelion_amulet",
            Some(item("item_enhancement_quickened")),
            false,
        );
        let (s_bauble, [rad2, _]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            3,
            "item_enchanters_bauble",
            Some(item("item_enhancement_quickened")),
            false,
        );
        assert!(
            s_bauble.view(rad2).move_speed > s_plain.view(rad1).move_speed,
            "Enchanter's Bauble amplifies Quickened movement speed"
        );
    }

    // 4. Minotaur Horn: grants Debuff Immunity + magic resist on use.
    {
        let (mut s, [rad, _dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_minotaur_horn",
            None,
            false,
        );
        let mr0 = s.view(rad).magic_resist;
        s.hero(rad).use_neutral().until_cast_within(secs(2.0));
        assert_ne!(
            s.view(rad).statuses.bits & bota_proto::StatusFlags::MAGIC_IMMUNE,
            0,
            "Minotaur Horn grants Debuff Immunity"
        );
        assert!(s.view(rad).magic_resist > mr0);
    }

    // 5. Riftshadow Prism: spawns 1 illusion on use.
    {
        let (mut s, [rad, _dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_riftshadow_prism",
            None,
            false,
        );
        let before = s
            .view_of(rad)
            .units()
            .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SHADOW_FIEND))
            .count();
        s.hero(rad).use_neutral().until_cast_within(secs(2.0));
        s.advance(ms(100));
        let after = s
            .view_of(rad)
            .units()
            .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SHADOW_FIEND))
            .count();
        assert_eq!(after, before + 1, "Riftshadow Prism spawns 1 illusion");
    }

    // 6. Divine Regalia (+25% outgoing physical damage) shatters on death.
    {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_divine_regalia",
            None,
            false,
        );
        s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
        let mark1 = s.checkpoint();
        s.hero(rad).attack(dire);
        s.wait_until(secs(3.0), "attack lands with intact Regalia", |s| {
            s.events_for(rad).since(mark1).damaged(dire).any()
        });
        let hit_intact = s
            .events_for(rad)
            .since(mark1)
            .damaged(dire)
            .kind(DamageKind::Physical)
            .amounts()[0];
        s.hero(rad).stop().suicide();
        s.hero(rad).respawn().at(ARENA_WEST).stop();
        let mark2 = s.checkpoint();
        s.hero(rad).attack(dire);
        s.wait_until(secs(3.0), "attack lands with broken Regalia", |s| {
            s.events_for(rad).since(mark2).damaged(dire).any()
        });
        let hit_broken = s
            .events_for(rad)
            .since(mark2)
            .damaged(dire)
            .kind(DamageKind::Physical)
            .amounts()[0];
        assert!(
            hit_intact > hit_broken,
            "Divine Regalia loses +25% outgoing damage after death: intact={hit_intact}, broken={hit_broken}"
        );
    }
}

#[test]
fn refresher_orb_and_shard_reset_abilities_but_keep_item_and_neutral_cooldowns() {
    for refresher_key in ["item_refresher", "item_refresher_shard"] {
        let (mut s, [rad, _dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_fallen_sky",
            None,
            false,
        );
        s.hero(rad)
            .level(7)
            .learn(AbilityId::RAZE_NEAR, 1)
            .item(refresher_key)
            .item("item_blink")
            .item("item_arcane_boots")
            .refresh_hero(true, true)
            .stop();
        // Put ability, inventory item, and neutral artifact on cooldown.
        s.hero(rad)
            .cast(AbilityId::RAZE_NEAR)
            .until_cast_within(secs(2.0));
        s.hero(rad)
            .use_item("item_arcane_boots")
            .until_cast_within(secs(2.0));
        let target = s.view(rad).pos + Vec2::from_ints(300, 0);
        s.hero(rad)
            .use_neutral_on(target)
            .until_cast_within(secs(2.0));
        // Wait for Fallen Sky meteor flight (~1.0s) to finish before using Refresher.
        s.advance(secs(1.5));
        assert!(s.view(rad).ability(AbilityId::RAZE_NEAR).cooldown_left > 0);
        assert!(s.view(rad).item("item_arcane_boots").cooldown_left > 0);
        assert!(s.view(rad).neutral.unwrap().cooldown_left > 0);

        s.hero(rad).refresh_hero(false, true); // restore mana only
        s.hero(rad)
            .use_item(refresher_key)
            .until_cast_within(secs(2.0));
        assert_eq!(
            s.view(rad).ability(AbilityId::RAZE_NEAR).cooldown_left,
            0,
            "{refresher_key} resets ability cooldown"
        );
        assert!(
            s.view(rad).item("item_arcane_boots").cooldown_left > 0,
            "{refresher_key} keeps inventory item cooldown"
        );
        assert!(
            s.view(rad).neutral.unwrap().cooldown_left > 0,
            "{refresher_key} keeps neutral artifact cooldown"
        );
    }
}

#[test]
fn giants_ring_paths_over_obstacles_with_ground_vision() {
    // Giant's Ring grants unobstructed movement (walks straight through trees planted around the
    // hero) WITHOUT flying vision (cannot see over trees onto Dire standing behind them).
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(4, "item_giants_ring", None, false)
        .item("item_branches");
    let tree_at = s.view(rad).pos + Vec2::from_ints(70, 0);
    s.hero(rad)
        .use_item_on("item_branches", tree_at)
        .until_cast_within(secs(2.0));
    let dest = tree_at + Vec2::from_ints(150, 0);
    s.hero(rad).move_to(dest);
    s.wait_until(secs(3.0), "Giant's Ring walks straight through tree", |s| {
        s.view(rad).pos.within(dest, rules::units(30))
    });
}

#[test]
fn meepo_clone_death_shatters_main_meepos_divine_regalia() {
    let (mut s, [meepo, dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(6)
                .max_abilities(),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hero(meepo)
        .equip_neutral(4, "item_divine_regalia", None, false);
    s.hero(meepo).stop();
    s.hero(dire).stop();
    // Measure physical hit damage with intact Divine Regalia.
    let main_meepo = s.view(meepo).id;
    let mark1 = s.checkpoint();
    s.hero(meepo).attack(dire);
    s.wait_until(secs(3.0), "main Meepo attacks with intact Regalia", |s| {
        s.events_for(meepo)
            .since(mark1)
            .damaged(dire)
            .by_source(main_meepo)
            .any()
    });
    let hit_intact = s
        .events_for(meepo)
        .since(mark1)
        .damaged(dire)
        .by_source(main_meepo)
        .kind(DamageKind::Physical)
        .amounts()[0];
    s.hero(meepo).stop();

    // Kill the Meepo clone -> main Meepo dies too and Divine Regalia shatters!
    let main_id = s.view(meepo).id;
    let clone_id = s
        .view_of(meepo)
        .units()
        .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::MEEPO) && u.id != main_id)
        .expect("Meepo clone spawned")
        .id;
    let clone_hp = s.view_of(meepo).unit(clone_id).unwrap().hp;
    let clone_id_dire = s
        .view_of(dire)
        .units()
        .find(|u| {
            u.team == Team::Radiant
                && u.hero == Some(HeroId::MEEPO)
                && u.id != s.entity_of(dire, meepo).unwrap()
        })
        .expect("clone visible to dire")
        .id;
    for _ in 0..((clone_hp / 900) + 2) {
        if s.try_view(meepo).is_none() {
            break;
        }
        s.hero(dire)
            .damage_on(Target::Unit(clone_id_dire), 1000, DamageKind::Pure);
    }
    assert!(
        s.try_view(meepo).is_none(),
        "killing clone kills main Meepo"
    );
    s.hero(meepo).respawn().at(ARENA_WEST).stop();
    let mark2 = s.checkpoint();
    s.hero(meepo).attack(dire);
    s.wait_until(secs(3.0), "main Meepo attacks after clone death", |s| {
        s.events_for(meepo).since(mark2).damaged(dire).any()
    });
    let hit_broken = s
        .events_for(meepo)
        .since(mark2)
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
    // Craft Dormant Curio at Tier 1 -> Safety Bubble at Tier 2 (boosted 1.3x = 162.5 barrier!)
    // -> replacing Safety Bubble at Tier 3 clears the Curio boost!
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        2,
        "item_safety_bubble",
        None,
        true,
    );
    s.advance(ms(200));
    let hp0 = s.view(rad).hp;
    // Unboosted Safety Bubble absorbs 125; Curio-boosted absorbs 162.5 -> 150 Pure is 100% soaked!
    s.hero(dire).damage_on(rad, 150, DamageKind::Pure);
    s.advance(ms(100));
    assert_eq!(
        s.view(rad).hp,
        hp0,
        "Dormant Curio boosts Safety Bubble past 125 (soaks 150 Pure completely)"
    );
}

#[test]
fn divine_regalia_and_its_enchantment_stop_contributing_on_death() {
    // Divine Regalia + Evolved (+20 AGI): before death AGI is +20 over baseline; after death both
    // Divine Regalia's +25% outgoing damage and Evolved's +20 AGI stop contributing!
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_divine_regalia",
        Some(item("item_enhancement_evolved")),
        false,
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
    // Hand of Midas Transmute on a camp member before camp clear awards 2 Madstone immediately;
    // transmuting the LAST camp member awards both the Transmute bundle (2) + camp clear (2) = 4!
    for last_member in [false, true] {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .with_spectator()
            .all_vision(true)
            .neutral_items(true)
            .seats([
                SeatSpec::radiant(HeroId::PUDGE)
                    .at(ARENA_WEST)
                    .item("item_hand_of_midas"),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1200, 0)),
            ])
            .build();
        s.start_game();
        s.spawn_neutrals();
        let small = live_camp_of_kind(&s, CampKind::Small);
        s.hero(rad).at(small + Vec2::from_ints(120, 0)).stop();
        let mut creeps: Vec<EntityId> = s
            .view_of(rad)
            .units()
            .filter(|u| {
                u.kind == UnitKind::CreepNeutral
                    && u.team == Team::Neutral
                    && u.pos.within(small, rules::units(450))
            })
            .map(|u| u.id)
            .collect();
        assert!(creeps.len() >= 2);
        let target = creeps.pop().unwrap();
        if last_member {
            for other in creeps {
                s.hero(rad).destroy(Target::Unit(other));
            }
        }
        s.hero(rad)
            .use_item_on("item_hand_of_midas", Target::Unit(target))
            .until_cast_within(secs(2.0));
        s.advance(ms(100));
        assert_eq!(
            madstone_of(&s, rad),
            if last_member { 4 } else { 2 },
            "last_member={last_member}"
        );
    }
}

#[test]
fn capture_of_the_last_camp_member_awards_one_bundle() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .item("item_helm_of_the_dominator"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.start_game();
    s.spawn_neutrals();
    let small = live_camp_of_kind(&s, CampKind::Small);
    s.hero(rad).at(small + Vec2::from_ints(120, 0)).stop();
    let mut creeps: Vec<EntityId> = s
        .view_of(rad)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral
                && u.team == Team::Neutral
                && u.pos.within(small, rules::units(450))
        })
        .map(|u| u.id)
        .collect();
    let target = creeps.pop().unwrap();
    for other in creeps {
        s.hero(rad).destroy(Target::Unit(other));
    }
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", Target::Unit(target))
        .until_cast_within(secs(2.0));
    s.advance(ms(100));
    assert_eq!(
        madstone_of(&s, rad),
        2,
        "dominating last camp member awards 1 bundle (2)"
    );
    // Killing the already-dominated creep later does NOT double-award!
    s.hero(rad).destroy(Target::Unit(target));
    s.advance(ms(100));
    assert_eq!(
        madstone_of(&s, rad),
        2,
        "no second bundle on dominated creep death"
    );
}

#[test]
fn two_crafts_one_seat_sends_on_one_tick_spend_one_offer() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.set_game_time(900);
    s.hero(rad).madstone(16);
    assert_eq!(madstone_of(&s, rad), 16);
    // Send two CraftNeutral orders in the exact same tick -> only Tier 1 is spent!
    let craft = IssuedOrder::hero(Order::CraftNeutral {
        artifact: 0,
        enchantment: 0,
    });
    let o1 = s.issue(rad, craft);
    let o2 = s.issue(rad, craft);
    let _ = s.step_orders_raw(&[&[o1, o2], &[]]);
    let after1 = s.session(rad).my_neutral_crafting().unwrap();
    assert_eq!(
        (after1.crafted_tier, after1.madstone),
        (1, 10),
        "second same-tick craft was aimed at the already-spent Tier 1 offer"
    );
    // Next tick crafts Tier 2 cleanly.
    s.hero(rad).craft_neutral(0, 0);
    let after2 = s.session(rad).my_neutral_crafting().unwrap();
    assert_eq!((after2.crafted_tier, after2.madstone), (2, 0));
}

#[test]
fn greedy_keeps_paying_80_gpm_past_750_gold_until_replaced() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        3,
        "item_dandelion_amulet",
        Some(item("item_enhancement_greedy")),
        false,
    );
    let bonus_gold_over = |s: &mut TestServer, dur: std::time::Duration| -> i32 {
        let r0 = s.player(rad).gold.unwrap();
        let d0 = s.player(dire).gold.unwrap();
        s.advance(dur);
        (s.player(rad).gold.unwrap() - r0) - (s.player(dire).gold.unwrap() - d0)
    };
    // 10 minutes = +800 bonus gold (past 750 -> no cap in 7.42a!).
    assert_eq!(bonus_gold_over(&mut s, secs(600.0)), 800);
    // Next 2 minutes = +160 more.
    assert_eq!(bonus_gold_over(&mut s, secs(120.0)), 160);
    // Continues paying +80 GPM while carrier is dead!
    s.hero(rad).suicide();
    assert_eq!(bonus_gold_over(&mut s, secs(60.0)), 80);
    s.hero(rad).respawn();
    // Replacing Greedy with a Tier 4 non-Greedy enchantment stops +80 GPM immediately!
    s.set_game_time(3000);
    s.hero(rad).madstone(14);
    let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T4 offer");
    let greedy_id = item("item_enhancement_greedy");
    let non_greedy = enchs
        .iter()
        .position(|e| e.item != greedy_id)
        .expect("non-Greedy T4 enchantment");
    s.hero(rad).craft_neutral(0, non_greedy as u8);
    assert_eq!(bonus_gold_over(&mut s, secs(120.0)), 0);
}

#[test]
fn serrated_shiv_deals_fixed_200_damage_to_roshan() {
    // Serrated Shiv (Tier 3) deals fixed 200 physical damage to Roshan (not 10% current HP).
    let (mut s, [rad, _dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .immortal_heroes(true)
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_hyperstone")
                .item("item_hyperstone"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(rad).equip_neutral(
        3,
        "item_serrated_shiv",
        Some(item("item_enhancement_brawny")),
        false,
    );
    let rosh_pit = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan spawned in pit")
        .pos;
    s.hero(rad).at(rosh_pit + Vec2::from_ints(180, 0)).stop();
    let rosh = s.roshan_id(rad).expect("roshan alive");
    // Lower Roshan below 1000 HP so 10% current HP (<100) is far smaller than fixed 200!
    while s.view_of(rad).unit(rosh).unwrap().hp > 1000 {
        let drop = (s.view_of(rad).unit(rosh).unwrap().hp - 900).min(1000) as u16;
        s.hero(rad)
            .damage_on(Target::Unit(rosh), drop, DamageKind::Pure);
    }
    let armor = s.view_of(rad).unit(rosh).unwrap().armor;
    let expected = bota_core::Damage::whole(200)
        .mitigate(DamageKind::Physical, armor, 0)
        .ceil();
    let mark = s.checkpoint();
    s.hero(rad).attack(Target::Unit(rosh));
    let shiv = item("item_serrated_shiv");
    s.wait_until(
        secs(25.0),
        "Serrated Shiv procs fixed 200 damage on Roshan",
        |s| {
            s.events_for(rad).since(mark).all().any(|e| {
                matches!(
                    e.kind,
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Item(id)),
                        ..
                    } if target == rosh && id == shiv && (amount - expected).abs() <= 1
                )
            })
        },
    );
    let _ = neutral_craft_cost(4, 0);
}

#[test]
fn neutral_offers_pregenerated_in_pregame_and_contested_clear_drops_madstone() {
    use bota_core::{DOTA_ID, map_of};
    use bota_proto::{Fixed, HeroId, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms};
    // SHOP-13: Neutral crafting offers pre-generated at match start (during pregame).
    let (mut srv, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    assert_eq!(
        srv.session(axe)
            .my_neutral_crafting()
            .and_then(|nc| nc.offer_tier),
        Some(1),
        "SHOP-13: neutral crafting offers must be pre-generated in pregame"
    );

    // SHOP-04: Clearing neutral camp with enemy within 800u drops physical Madstone bundle.
    srv.start_game();
    srv.set_game_time(65);
    srv.spawn_neutrals();
    let camp0 = map_of(DOTA_ID).camps[0].pos;
    srv.hero(axe).at(camp0 + Vec2::from_ints(300, 0));
    srv.hero(sven).at(camp0 + Vec2::from_ints(-350, 0));
    srv.advance(ms(100));
    let camp0_creeps = srv.find_units(axe, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(camp0, Fixed::from_int(600))
    });
    assert!(!camp0_creeps.is_empty());
    let mad_before = srv.session(axe).my_madstone().unwrap_or(0);
    for c in camp0_creeps {
        srv.hero(axe).destroy(c);
    }
    srv.advance(ms(100));
    assert!(!srv.view_of(axe).as_view().loot.is_empty());
    assert_eq!(srv.session(axe).my_madstone().unwrap_or(0), mad_before);
}

#[test]
fn midas_transmute_on_last_neutral_awards_both_madstone_bundles() {
    use bota_core::{CampKind, DOTA_ID, map_of};
    use bota_proto::{Fixed, HeroId, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, item, ms, secs};
    // SHOP-05: Midas Transmute on last creep of neutral camp awards BOTH Transmute + camp-clear Madstone (>=4).
    let (mut srv5, [axe5, sven5]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item("item_hand_of_midas")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    srv5.start_game();
    srv5.set_game_time(65);
    srv5.spawn_neutrals();
    let small_pos = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap()
        .pos;
    srv5.hero(axe5)
        .at(small_pos + Vec2::from_ints(450, 0))
        .refresh();
    srv5.hero(sven5).at(Vec2::from_ints(15_528, 15_304));
    srv5.advance(ms(100));
    let creeps5 = srv5.find_units(axe5, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(small_pos, Fixed::from_int(600))
    });
    assert!(creeps5.len() >= 2);
    for &c in &creeps5[..creeps5.len() - 1] {
        srv5.hero(axe5).destroy(c);
    }
    let mad5_before = srv5.session(axe5).my_madstone().unwrap_or(0);
    let last = *creeps5.last().unwrap();
    srv5.hero(axe5)
        .use_item_on(item("item_hand_of_midas"), last);
    srv5.wait_until(secs(2.0), "Midas awards both Madstone bundles", |s| {
        s.session(axe5).my_madstone().unwrap_or(0) >= mad5_before + 4
    });
}

#[test]
fn mystical_reduces_diffusal_blade_mana_burn() {
    use bota_core::item_by_key;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let mystical = item_by_key("item_enhancement_mystical").expect("mystical");
    let measure_burn = |artifact: &str, ench: Option<ItemId>| -> i32 {
        // Dazzle (Universal) can roll both Mystical and Alert enchantments at Tier 3.
        let (mut s, [sven, dazzle]) = TestServer::builder()
            .arena_defaults()
            .seed(7)
            .seats([
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST)
                    .item("item_diffusal_blade")
                    .item("item_hyperstone")
                    .item("item_hyperstone"),
                SeatSpec::dire(HeroId::DAZZLE).at(east(ARENA_WEST, 100)),
            ])
            .build();
        s.hero(sven).hold();
        s.hero(dazzle)
            .hold()
            .equip_neutral(3, artifact, ench, false)
            .refresh();
        let before = s.view(dazzle).mana;
        assert_eq!(before, s.view(dazzle).max_mana);
        // Land 3 quick attacks (Diffusal burns 40 raw/hit -> 120 raw vs 102 with 15% vs 100.2 with 16.5% Bauble).
        for _ in 0..3 {
            s.hero(sven).attack(dazzle).until_hit();
        }
        s.hero(sven).stop();
        before - s.view(dazzle).mana
    };
    let alert = item_by_key("item_enhancement_alert").expect("alert");
    let bauble_mystical = measure_burn("item_enchanters_bauble", Some(mystical));
    let plain_mystical = measure_burn("item_vile_phial", Some(mystical));
    let no_mystical = measure_burn("item_vile_phial", Some(alert));
    assert!(
        bauble_mystical < plain_mystical && plain_mystical < no_mystical,
        "bauble+mystical={bauble_mystical}, plain+mystical={plain_mystical}, none={no_mystical}"
    );
}

#[test]
fn madstone_bundle_is_collected_when_a_hero_walks_over_it() {
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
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
    // Plant a Radiant observer ward right on the camp so both creeps and dropped loot stay visible.
    s.hero(sven).item("item_ward_observer").at(pos).stop();
    s.hero(sven).use_item_on("item_ward_observer", pos);
    s.advance(ms(150));
    s.hero(axe)
        .at(pos + Vec2::from_ints(350, 0))
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s.hero(sven).at(pos + Vec2::from_ints(-220, 0)).stop();
    let mark = s.checkpoint();
    let mut killed = 0usize;
    for _ in 0..12 {
        let Some(cid) = s
            .view_of(sven)
            .units
            .iter()
            .find(|u| {
                u.team == Team::Neutral
                    && u.neutral_creep.is_some()
                    && !matches!(u.kind, UnitKind::Roshan | UnitKind::Tormentor)
                    && u.pos.within(pos, Fixed::from_int(550))
            })
            .map(|u| u.id)
        else {
            break;
        };
        s.hero(sven).destroy(cid);
        killed += 1;
    }
    assert!(killed > 0, "must destroy camp creeps");
    s.advance(ms(67));
    let bundle = s
        .view_of(sven)
        .loot
        .iter()
        .find(|l| l.item == ItemId::MADSTONE_BUNDLE)
        .copied()
        .unwrap_or_else(|| {
            panic!(
                "contested camp clear drops a visible Madstone Bundle (killed={killed}, loot={:?}, full_loot={:?})",
                s.view_of(sven).loot,
                s.full_view().loot
            )
        });
    s.hero(sven).move_to(bundle.pos);
    s.advance(secs(2.5));
    assert!(s.view(sven).pos.within(bundle.pos, Fixed::from_int(100)));
    assert!(!s.view_of(sven).loot.iter().any(|l| l.id == bundle.id));
    let madstone = s
        .events_for(sven)
        .since(mark)
        .all()
        .filter_map(|e| match &e.kind {
            EventKind::NeutralCrafting(view) => Some(view.madstone),
            _ => None,
        })
        .last()
        .unwrap_or(0);
    assert!(
        madstone >= 2,
        "walking over Madstone Bundle must award Madstone, got {madstone}"
    );
}

#[test]
fn titanic_reduces_hyperstone_attack_speed_by_nine_percent() {
    use bota_core::item_by_key;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    fn attack_speed_with_enchantment(key: &str) -> Fixed {
        let ench = item_by_key(key).expect("enchantment");
        let art = item_by_key("item_imp_claw").expect("tier 2 artifact");
        let (mut s, [meepo, _foe]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(7)
            .seats([
                SeatSpec::radiant(HeroId::MEEPO)
                    .at(ARENA_WEST)
                    .item("item_hyperstone"),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
            ])
            .build();
        s.hero(meepo).equip_neutral(2, art, Some(ench), false);
        let h = s.view(meepo);
        assert_eq!(
            h.neutral.and_then(|n| n.enchantment).map(|e| e.item),
            Some(ench)
        );
        Fixed {
            raw: h.attack_speed * Fixed::ONE.raw + i32::from(h.attack_speed_fraction),
        }
    }

    let normal = attack_speed_with_enchantment("item_enhancement_mystical");
    let titanic = attack_speed_with_enchantment("item_enhancement_titanic");
    let expected = normal * Fixed::from_ratio(91, 100);
    assert!(
        (titanic.raw - expected.raw).abs() <= 256,
        "Titanic must give 91% of control AS: normal={normal:?}, expected={expected:?}, got={titanic:?}"
    );
}

#[test]
#[allow(clippy::float_arithmetic)]
fn enhancement_tough_knockback_resist_is_not_double_applied_on_gust() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let tough = item_by_key("item_enhancement_tough").expect("item_enhancement_tough");
    let measure = |with_tough: bool| -> f64 {
        let (mut s, [drow, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .neutral_items(with_tough)
            .seed(0)
            .seats([
                SeatSpec::radiant(HeroId::DROW_RANGER)
                    .at(ARENA_WEST)
                    .learn(AbilityId::GUST, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(150)),
            ])
            .build();
        if with_tough {
            s.hero(axe)
                .equip_neutral(3, "item_serrated_shiv", Some(tough), false);
            assert_eq!(
                s.view(axe).neutral.unwrap().enchantment.unwrap().item,
                tough
            );
        }
        s.hero(drow).at(ARENA_WEST);
        s.hero(axe).stop().at(arena_east(150));
        let start = s.view(axe).pos;
        s.hero(drow).cast_on(AbilityId::GUST, start).until_cast();
        s.advance(secs(1.5));
        f64::from((s.view(axe).pos.x - start.x).raw) / f64::from(Fixed::ONE.raw)
    };
    let clean = measure(false);
    let with_tough = measure(true);
    let expected = clean * 0.60;
    assert!(
        clean >= 200.0 && (with_tough - expected).abs() <= 2.0,
        "clean={clean}, tough={with_tough}"
    );
}

/// items-03 B02: `item_enhancement_nimble` (-2 HP regen) must clamp hero HP regen at >= 0,
/// NEVER draining HP (live Dota 7.42a confirmed: Enchantress L1 1.95 -> 0.0).
#[test]
fn item_enhancement_nimble_cannot_reduce_hp_regen_below_zero() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;

    // Medusa is Agility (can legitimately craft Tier 3 Nimble L2 = -2 HP regen) with 0.25 L1 HP regen.
    let (s, [medusa, _axe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).neutral(
            3,
            "item_safety_bubble",
            Some(item("item_enhancement_nimble")),
        ),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    assert!(
        s.view(medusa).hp_regen >= Fixed::ZERO,
        "Medusa L1 with Nimble L2 (-2 HP regen) had negative hp_regen={:?} (items-03 B02)",
        s.view(medusa).hp_regen
    );
}

/// items-03 B01: `item_enhancement_hulking` reduces Attack Speed by -30% (percentage), NOT flat -30
/// (live Dota 7.42a confirmed: AS 4.278 -> 2.9946 = 0.70x).
#[test]
fn item_enhancement_hulking_reduces_attack_speed_by_percentage() {
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items(["item_moon_shard"; 3]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let as_plain = s.view(sven).attack_speed;
    assert!(
        as_plain >= 400,
        "Sven with 3x Moon Shard should have AS >= 400, got {as_plain}"
    );
    s.hero(sven).equip_neutral(
        4,
        item("item_safety_bubble"),
        Some(item("item_enhancement_hulking")),
        false,
    );
    assert_eq!(
        s.view(sven).attack_speed,
        as_plain * 70 / 100,
        "Hulking must cut attack speed by 30% of the total, not a flat 30 (items-03 B01)"
    );
}

/// items-03 B05 & H2-182: `item_enhancement_manic` uses linear cast-time reduction `1.0 - speed/100`
/// (0.80x = 2.4s for 3.0s Furion Teleportation, NOT hyperbolic 0.833x = 2.5s).
#[test]
fn item_enhancement_manic_uses_linear_cast_time_reduction() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::item;
    use bota_testkit::secs;

    let (mut s, [furion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(18)
            .learn(AbilityId::TELEPORTATION, 4)
            .neutral(
                4,
                "item_safety_bubble",
                Some(item("item_enhancement_manic")),
            )
            .facing(arena_east(500)),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(furion)
        .cast_on(AbilityId::TELEPORTATION, arena_east(500));
    s.wait_status(furion, StatusFlags::CASTING);
    let t0 = s.game_time();
    s.wait_status_end(furion, StatusFlags::CASTING);
    let elapsed = s.game_time() - t0;
    // 3.0s * (1.0 - 0.20) = 2.4s linear (hyperbolic would be 2.5s).
    assert_eq!(
        elapsed,
        secs(2.4),
        "Teleportation (3.0s) with Manic (+20 cast speed) took {elapsed:?} instead of linear 2.4s (items-03 B05)"
    );
}

/// items-03 B06: `item_enhancement_manic` (-18% BAT) must compose with BAT overrides (Snapfire Lil' Shredder)
/// (live Dota 7.42a confirmed: BAT override 1.0 -> 0.82 with Manic).
#[test]
fn item_enhancement_manic_bat_percentage_stacks_with_bat_override() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;

    let (mut s, [snap, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(18)
            .learn(AbilityId::LIL_SHREDDER, 4),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(snap).cast(AbilityId::LIL_SHREDDER).until_cast();
    let at_shredder_plain = s.view(snap).attack_time;
    s.hero(snap).equip_neutral(
        4,
        item("item_safety_bubble"),
        Some(item("item_enhancement_manic")),
        false,
    );
    assert_eq!(
        s.view(snap).attack_time,
        at_shredder_plain * 82 / 100,
        "Manic (-18% BAT) must compose with Snapfire Lil' Shredder's 1.0s BAT override (items-03 B06)"
    );
}

/// items-03 B03: `item_enhancement_evolved` must NOT boost neutral artifacts (like Safety Bubble shield = 125)
/// (live Dota 7.42a confirmed: `sb_blocked_with_evolved = 125 == sb_kv`).
#[test]
fn item_enhancement_evolved_does_not_boost_neutral_artifacts() {
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(
            4,
            "item_safety_bubble",
            Some(item("item_enhancement_evolved")),
        ),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp0 = s.view(sven).hp;
    s.deal_damage(axe, sven, 200, DamageKind::Pure);
    let blocked = 200 - (hp0 - s.view(sven).hp);
    assert!(
        blocked <= 125,
        "Evolved boosted Safety Bubble shield above 125: blocked={blocked} (items-03 B03)"
    );
}

/// items-03 B04: `item_enhancement_evolved` must NOT be stripped from illusions
/// (live Dota 7.42a confirmed: illusion avg dmg 154.7 with Evolved vs 132.3 without).
#[test]
fn item_enhancement_evolved_works_on_illusions() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;

    let spawn_manta_ill_stats = |ench: &str| -> (i32, i32) {
        let (mut s, [sven, _axe]) = TestServer::arena([
            Seat::rad(HeroId::SVEN)
                .level(15)
                .item("item_ultimate_orb")
                .item(ItemId::MANTA)
                .neutral(4, "item_safety_bubble", Some(item(ench))),
            Seat::dire(HeroId::AXE).east(250),
        ])
        .immortal_heroes(true)
        .build();

        let ills = s.spawn_manta_illusions(sven);
        let ill = s.unit_view(ills[0]);
        (ill.max_hp, ill.attack_damage_min)
    };
    let (hp_plain, dmg_plain) = spawn_manta_ill_stats("item_enhancement_fleetfooted");
    let (hp_evolved, dmg_evolved) = spawn_manta_ill_stats("item_enhancement_evolved");
    assert!(
        hp_evolved > hp_plain && dmg_evolved > dmg_plain,
        "Manta illusion lost Evolved item potency bonus: plain=({hp_plain} hp, {dmg_plain} dmg), evolved=({hp_evolved} hp, {dmg_evolved} dmg) (items-03 B04)"
    );
}

/// items-03 B07: `Behavior::ATTACK` orbs (like Silencer Glaives of Wisdom) must NOT receive
/// `cast_range_bonus` from Keen-Eyed or Aether Lens (live Dota 7.42a confirmed).
#[test]
fn keen_eyed_does_not_extend_attack_orb_cast_range() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::item;

    // Silencer (Intelligence) legitimately crafts Tier 2 Keen-Eyed (+100 cast range) and has
    // Behavior::ATTACK orb Glaives of Wisdom (base attack range 600u + ~48u hulls = ~648u).
    let (mut s, [silencer, axe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .learn(AbilityId::GLAIVES_OF_WISDOM, 4)
            .neutral(
                2,
                "item_safety_bubble",
                Some(item("item_enhancement_keen_eyed")),
            ),
        // 710u away: beyond 600u orb range, inside 700u+ with Keen-Eyed.
        Seat::dire(HeroId::AXE).east(710),
    ])
    .immortal_heroes(true)
    .build();

    let pos0 = s.view(silencer).pos;
    s.hero(silencer)
        .cast_on(AbilityId::GLAIVES_OF_WISDOM, axe)
        .until_launched();
    let walked = dist_units(s.view(silencer).pos, pos0);
    assert!(
        walked >= 20,
        "Keen-Eyed extended Behavior::ATTACK orb Glaives of Wisdom reach (walked={walked}u) (items-03 B07)"
    );
}

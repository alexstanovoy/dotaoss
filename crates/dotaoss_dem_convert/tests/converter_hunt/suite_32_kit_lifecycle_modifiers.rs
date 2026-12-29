//! Converter RED tests (`DC-328`..`DC-337`):
//! - `DC-328`: Empty death-charge items (`URN_OF_SHADOWS`, `SPIRIT_VESSEL`, `ESSENCE_DISTILLER`)
//!   project `charges: Some(0)` instead of `None` so admission returns `NoCharges`, not `Legal`.
//! - `DC-329`: Activated or partially spent items within the 10s purchase window drop to 50% `sell_price`.
//! - `DC-330`: Active `recast_blocking_effect` (`HOODWINK_SCURRY_ACTIVE`, `DARK_WILLOW_BEDLAM`) and
//!   `EffectId::BALL_LIGHTNING` clear `AbilityView::enabled` to `Some(false)`.
//! - `DC-331`: Bex's `BEX_SHRIEK` switches `AbilityView::aim` from `Aim::Point` to `Aim::Own`
//!   during `EffectId::BEX_HOWLING_MASS`.
//! - `DC-332`: Io Tether and Elder Titan Astral Spirit recompute `ActivityView::rate_bp` and
//!   `ActivityFlags::HASTE` after `finalize_built_units` updates their `move_speed`.
//! - `DC-333`: Planted Observer and Sentry Ward `EventKind::UnitSpawned` retains planter `source`.
//! - `DC-334`: Naturally expired non-hero wards deleted without `EventKind::Died` do not emit
//!   spurious `EventKind::UnitDeathPose`.
//! - `DC-335`: Relocated living units reappearing after a hidden/banished tick emit
//!   `EventKind::PositionDiscontinuity`.
//! - `DC-336`: Killed Arc Warden Tempest Double (`MODIFIER_REMOVE` at health 0 + `GOLD(12)`)
//!   emits `EventKind::Died` with killer and bounty.
//! - `DC-337`: Pudge Meat Shield (`modifier_pudge_flesh_heap_block`) and Regeneration Rune
//!   (`modifier_rune_regen`) project `EffectView::stacks`.

use crate::support::*;
use dotadem::Handle;
use dotaoss_core::admission::{Facts, Verdict};
use dotaoss_core::match_info::MatchGeometry;
use dotaoss_proto::{
    AbilityId, ActivityFlags, Aim, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot,
    Order, QueueMode, RejectReason, SlotId, Target, Team, UnitKind, UnitView, WorldView,
};

fn find_hero(view: &WorldView, team: Team) -> &UnitView {
    view.units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == team)
        .expect("hero present")
}

fn add_cl_name(demo: &mut SyntheticDemo, name: &'static str) -> u32 {
    let idx = demo.combat_log_names.len() as u32;
    demo.combat_log_names.push(name);
    idx
}

const HERO_WISP: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Wisp",
    valve_id: 91,
};
const HERO_HOODWINK: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Hoodwink",
    valve_id: 123,
};
const HERO_STORM_SPIRIT: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_StormSpirit",
    valve_id: 17,
};

const S2_EF_NODRAW: u32 = 1 << 5;
const S2_UNTARGETABLE: u64 = 1 << 37;

/// DC-328: `dotaoss_core::ItemDef::tracks_charges()` includes `self.death_charge.is_some()` so
/// empty Urn of Shadows, Spirit Vessel, and Essence Distiller project `charges: Some(0)`.
/// `kit::read_item_view_in` omits `def.death_charge.is_some()` from `has_charges`, emitting
/// `charges: None` when `m_iCurrentCharges == 0` and causing `dotaoss_core::admission` to admit
/// an empty Spirit Vessel cast as `Verdict::Legal` instead of `RejectReason::NoCharges`.
#[test]
fn empty_death_charge_items_report_zero_charges_instead_of_none() {
    let run = |charges: i32| {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.give_rad_item(30, 0, "item_urn_of_shadows");
        demo.items.last_mut().unwrap().current_charges = charges;
        demo.give_rad_item(31, 1, "item_spirit_vessel");
        demo.items.last_mut().unwrap().current_charges = charges;
        demo.give_rad_item(32, 2, "item_essence_distiller");
        demo.items.last_mut().unwrap().current_charges = charges;
        convert_and_validate(demo.build())
    };

    let charged = run(2);
    let charged_hero = find_hero(&charged.snapshots[0], Team::Radiant);
    assert_eq!(
        [0, 1, 2].map(|s| charged_hero.items[s].unwrap().charges),
        [Some(2), Some(2), Some(2)],
        "sanity: charged death-charge items must project Some(2)"
    );

    let empty = run(0);
    let snap = &empty.snapshots[0];
    let empty_hero = find_hero(snap, Team::Radiant);
    let empty_charges = [0, 1, 2].map(|s| empty_hero.items[s].unwrap().charges);
    let geometry = MatchGeometry::new(empty.match_info.as_ref().expect("match info"))
        .expect("valid MatchGeometry");
    let dire_id = find_hero(snap, Team::Dire).id;
    let facts = Facts::for_seat(snap, SlotId::of::<0>(), &geometry).expect("slot 0 facts");
    let verdict = facts.admit(
        None,
        Order::Use {
            slot: ItemSlot::of::<1>(),
            target: Target::Unit(dire_id),
        },
        QueueMode::Now,
    );

    assert_eq!(
        empty_charges,
        [Some(0), Some(0), Some(0)],
        "empty Urn of Shadows, Spirit Vessel, and Essence Distiller must project charges=Some(0), got {empty_charges:?} (admission verdict={verdict:?})"
    );
    assert_eq!(
        verdict,
        Verdict::Illegal(RejectReason::NoCharges),
        "empty Spirit Vessel use must be rejected as NoCharges rather than Legal, got {verdict:?}"
    );
}

/// DC-329: When an item is used or partially spent inside its refund window, Source 2 pushes
/// `m_flPurchaseTime` backward to 10 seconds ago (or 40 seconds ago during pregame). Both on
/// the exact transition tick post-pregame and throughout the 40-second pregame grace window,
/// `sell_price` must immediately drop to 50% (including for items with no cooldown or charge
/// change when the server ends their pregame refund).
#[test]
fn used_or_partially_spent_fresh_item_drops_to_half_sell_price() {
    // Part 1: Post-pregame activation and charge spend push `m_flPurchaseTime` to `now - 10.0`.
    {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.base_server_tick = 3000; // now_secs = 100.0
        demo.give_rad_item(30, 0, "item_blink");
        {
            let blink = demo.items.last_mut().unwrap();
            blink.purchased_price = 2250;
            blink.purchase_time = 98.0; // 2s ago (inside 10s refund window)
            blink.cooldown = 0.0;
        }
        demo.give_rad_item(31, 1, "item_tango");
        {
            let tango = demo.items.last_mut().unwrap();
            tango.purchased_price = 90;
            tango.purchase_time = 98.0;
            tango.current_charges = 3;
        }
        // Tick 3030 (t=101.0s): Blink activated (`m_fCooldown = 15.0`) and 1 Tango charge spent
        // (`m_iCurrentCharges = 2`); Source 2 pushes both `m_flPurchaseTime` back to `now - 10.0` (91.0).
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3030,
            ops: vec![
                DeltaEnt::Update(30, vec![(&[2], Val::F32(15.0)), (&[8], Val::F32(91.0))]),
                DeltaEnt::Update(31, vec![(&[4], Val::I32(2)), (&[8], Val::F32(91.0))]),
            ],
            msgs: Vec::new(),
        });
        let decoded = convert_and_validate(demo.build());
        let hero0 = find_hero(&decoded.snapshots[0], Team::Radiant);
        assert_eq!(
            (
                hero0.items[0].unwrap().sell_price(),
                hero0.items[1].unwrap().sell_price(),
            ),
            (Some(2250), Some(90)),
            "sanity: untouched fresh Blink and 3-charge Tango within 10s must refund in full"
        );
        let hero1 = find_hero(&decoded.snapshots[1], Team::Radiant);
        assert_eq!(
            (
                hero1.items[0].unwrap().sell_price(),
                hero1.items[1].unwrap().sell_price(),
            ),
            (Some(1125), Some(30)),
            "activated Blink and partially spent 2/3 Tango must drop to 50% sell_price (1125 and 30) on the transition tick"
        );
    }

    // Part 2: Pregame grace (40s window from pregame opening) must NOT mask Source 2's 40s
    // backward jump in `m_flPurchaseTime`, even for items with no cooldown or charge change.
    {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.initial_game_state = 4; // PRE_GAME
        demo.game_start_time = 270.0; // pregame_since = 180.0; free grace runs until 220.0
        demo.base_server_tick = 5430; // t = 181.0s (1s into pregame)

        demo.give_rad_item(30, 0, "item_quelling_blade");
        {
            let qb = demo.items.last_mut().unwrap();
            qb.purchased_price = 100;
            qb.purchase_time = 180.5;
            qb.cooldown = 0.0;
        }
        demo.give_rad_item(31, 1, "item_ward_sentry");
        {
            let sentry = demo.items.last_mut().unwrap();
            sentry.purchased_price = 50;
            sentry.purchase_time = 180.5;
            sentry.current_charges = 1;
        }

        // Tick 5850 (t = 195.0s, still well inside 40s pregame grace): Source 2 ends refunds on
        // both items by moving `m_flPurchaseTime` back to `now - 40.0` (155.0). Notice Sentry
        // Ward has zero cooldown and unchanged charges!
        demo.extra_ticks.push(ExtraTick {
            server_tick: 5850,
            ops: vec![
                DeltaEnt::Update(30, vec![(&[2], Val::F32(4.0)), (&[8], Val::F32(155.0))]),
                DeltaEnt::Update(31, vec![(&[8], Val::F32(155.0))]),
            ],
            msgs: Vec::new(),
        });
        // Tick 6150 (t = 205.0s, still inside 40s pregame grace): cooldown over, stays 50%.
        demo.extra_ticks.push(ExtraTick {
            server_tick: 6150,
            ops: vec![DeltaEnt::Update(30, vec![(&[2], Val::F32(0.0))])],
            msgs: Vec::new(),
        });
        // Tick 8100 (t = 270.0s): Horn sounds (`GAME_IN_PROGRESS`) to flush pregame buffer.
        demo.extra_ticks.push(ExtraTick {
            server_tick: 8100,
            ops: vec![DeltaEnt::Update(1, vec![(&[0, 0], Val::I32(5))])],
            msgs: Vec::new(),
        });

        let decoded = convert_and_validate(demo.build());
        let prices_at = |idx: usize| {
            let hero = find_hero(&decoded.snapshots[idx], Team::Radiant);
            (
                hero.items[0].unwrap().sell_price(),
                hero.items[1].unwrap().sell_price(),
            )
        };
        assert_eq!(
            prices_at(0),
            (Some(100), Some(50)),
            "sanity: untouched pregame items must refund in full"
        );
        assert_eq!(
            prices_at(1),
            (Some(50), Some(25)),
            "pregame 40s m_flPurchaseTime pushback must immediately end full refund despite pregame grace"
        );
        assert_eq!(
            prices_at(2),
            (Some(50), Some(25)),
            "pregame items with ended refunds must stay at 50% throughout the rest of pregame grace"
        );
    }
}

#[test]
fn fresh_tp_scroll_under_shared_cooldown_keeps_full_sell_price() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.base_server_tick = 3000; // now_secs = 100.0
    let tp_name = demo.add_entity_name("item_tpscroll");
    let mut hero_tp = ItemSpec::new(30, tp_name, 0);
    hero_tp.purchased_price = 100;
    hero_tp.purchase_time = 98.0;
    hero_tp.current_charges = 1;
    hero_tp.cooldown = 60.0; // inherited player-wide TP cooldown
    demo.items.push(hero_tp);
    demo.rad_hero.items.push((15, Handle::new(30, 1).raw()));

    let mut courier_tp = ItemSpec::new(31, tp_name, 0);
    courier_tp.purchased_price = 100;
    courier_tp.purchase_time = 98.0;
    courier_tp.current_charges = 1;
    courier_tp.cooldown = 60.0;
    demo.items.push(courier_tp);

    let mut courier = NpcSpec::new(40, CLS_COURIER, TEAM_RADIANT, (-200.0, 0.0));
    courier.owner_handle = Handle::new(demo.rad_hero.idx, 1).raw();
    courier.player_id = 0;
    courier.items.push((0, Handle::new(31, 1).raw()));
    demo.npcs.push(courier);

    // Tick 1: also buy a second fresh TP scroll on the courier mid-match while cooldown runs.
    let mut late_tp = ItemSpec::new(32, tp_name, 0);
    late_tp.purchased_price = 100;
    late_tp.purchase_time = 102.0;
    late_tp.current_charges = 1;
    late_tp.cooldown = 58.0;
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3060,
        ops: vec![
            DeltaEnt::Create(32, CLS_ITEM, late_tp.fields()),
            DeltaEnt::Update(40, vec![(&[15, 1], Val::U32(Handle::new(32, 1).raw()))]),
        ],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let snap0 = &decoded.snapshots[0];
    let hero0 = find_hero(snap0, Team::Radiant);
    assert_eq!(
        hero0.town_portal.and_then(|tp| tp.sell_price()),
        Some(100),
        "unused TP scroll bought under an existing shared cooldown must refund in full (100)"
    );
    let courier0 = snap0
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Courier && u.team == Team::Radiant)
        .expect("courier present on tick 0");
    assert_eq!(
        courier0.items[0].and_then(|tp| tp.sell_price()),
        Some(100),
        "fresh TP scroll carried by courier under shared cooldown must refund in full (100)"
    );
    let snap1 = decoded.snapshots.last().expect("tick 1 snapshot");
    let courier1 = snap1
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Courier && u.team == Team::Radiant)
        .expect("courier present on tick 1");
    assert_eq!(
        courier1.items[1].and_then(|tp| tp.sell_price()),
        Some(100),
        "mid-match TP scroll bought on courier while shared cooldown runs must refund in full (100)"
    );
}

#[test]
fn tp_scroll_inheriting_cooldown_after_arriving_keeps_full_sell_price() {
    // A TP scroll can arrive in the scroll slot ready (`m_fCooldown == 0.0`) and inherit the
    // player's running TP cooldown on the very next snapshot while `m_flPurchaseTime` stays
    // unchanged. It must retain 100% sell price until actually used (when Source 2 pushes
    // `m_flPurchaseTime` backward).
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.base_server_tick = 3000; // t = 100.0s
    let tp_name = demo.add_entity_name("item_tpscroll");
    let mut hero_tp = ItemSpec::new(30, tp_name, 0);
    hero_tp.purchased_price = 100;
    hero_tp.purchase_time = 100.0;
    hero_tp.current_charges = 1;
    hero_tp.cooldown = 0.0;
    demo.items.push(hero_tp);
    demo.rad_hero.items.push((15, Handle::new(30, 1).raw()));

    // Tick 3002 (t = 100.067s): player-wide TP cooldown appears on the scroll, purchase time unchanged.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(30, vec![(&[2], Val::F32(60.0))])],
        msgs: Vec::new(),
    });
    // Tick 3060 (t = 102.0s): cooldown still running, purchase time still unchanged.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3060,
        ops: vec![DeltaEnt::Update(30, vec![(&[2], Val::F32(58.0))])],
        msgs: Vec::new(),
    });
    // Tick 3090 (t = 103.0s): TP scroll is actually used; Source 2 pushes `m_flPurchaseTime` back
    // to `now - 10.0` (93.0).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3090,
        ops: vec![DeltaEnt::Update(
            30,
            vec![(&[2], Val::F32(80.0)), (&[8], Val::F32(93.0))],
        )],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let tp_price_at = |idx: usize| {
        find_hero(&decoded.snapshots[idx], Team::Radiant)
            .town_portal
            .and_then(|tp| tp.sell_price())
    };
    assert_eq!(tp_price_at(0), Some(100), "fresh TP scroll arrives at 100%");
    assert_eq!(
        tp_price_at(1),
        Some(100),
        "TP scroll inheriting player-wide cooldown 1 snapshot after arriving must stay at 100%"
    );
    assert_eq!(
        tp_price_at(2),
        Some(100),
        "TP scroll under inherited cooldown with unchanged m_flPurchaseTime must stay at 100%"
    );
    assert_eq!(
        tp_price_at(3),
        Some(50),
        "TP scroll drops to 50% once Source 2 pushes m_flPurchaseTime backward on real use"
    );
}

#[test]
fn used_item_keeps_half_sell_price_after_cooldown_expires() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.base_server_tick = 3000; // now_secs = 100.0
    demo.give_rad_item(30, 0, "item_quelling_blade");
    {
        let qb = demo.items.last_mut().unwrap();
        qb.purchased_price = 100;
        qb.purchase_time = 99.0;
        qb.cooldown = 0.0;
    }
    // Tick 1 (t=101s): Quelling Blade is used (4s cooldown starts, Source 2 pushes
    // `m_flPurchaseTime` back to `now - 10.0` = 91.0).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030,
        ops: vec![DeltaEnt::Update(
            30,
            vec![(&[2], Val::F32(4.0)), (&[8], Val::F32(91.0))],
        )],
        msgs: Vec::new(),
    });
    // Tick 2 (t=106s, still inside original 10s purchase window): cooldown returns to 0.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3180,
        ops: vec![DeltaEnt::Update(30, vec![(&[2], Val::F32(0.0))])],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let price_at = |idx: usize| {
        find_hero(&decoded.snapshots[idx], Team::Radiant).items[0]
            .expect("Quelling Blade")
            .sell_price()
    };
    assert_eq!(
        price_at(0),
        Some(100),
        "sanity: untouched Quelling Blade must refund in full"
    );
    assert_eq!(
        price_at(1),
        Some(50),
        "activated Quelling Blade must drop to 50% sell price on the transition tick"
    );
    assert_eq!(
        price_at(2),
        Some(50),
        "used Quelling Blade must stay permanently at 50% sell price after its cooldown finishes"
    );
}

/// DC-330: In `dotaoss_world` (`cast_admission.rs:197, 312-319`), `AbilityView::enabled` is
/// `Some(false)` whenever the caster wears an active `dotaoss_core::admission::recast_blocking_effect`
/// (`HOODWINK_SCURRY_ACTIVE` for `HOODWINK_SCURRY`, `DARK_WILLOW_BEDLAM` for `TERRORIZE`) or
/// `EffectId::BALL_LIGHTNING` for `BALL_LIGHTNING`. `kit.rs:1276` and `tick_passes.rs:2107` never
/// consult active effects when computing `AbilityView::enabled`, leaving `enabled == Some(true)`.
#[test]
fn recast_blocking_effect_and_ball_lightning_disable_ability_enabled() {
    let run_scurry = |active: bool| -> Option<bool> {
        let mut demo = SyntheticDemo::new(HERO_HOODWINK, HERO_ANTIMAGE);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let scurry_ab = demo.give_rad_ability(30, "hoodwink_scurry", 4);
        if active {
            let mod_cls = demo.add_modifier_name("modifier_hoodwink_scurry_active");
            let mut m = ModSpec::new(rad_h, 0, mod_cls);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(scurry_ab);
            m.ability_level = 4;
            m.creation_time = 98.0;
            m.duration = 4.0;
            demo.modifiers.push(m);
        }
        let decoded = convert_and_validate(demo.build());
        let hero = find_hero(&decoded.snapshots[0], Team::Radiant);
        if active {
            assert!(
                hero.effects
                    .iter()
                    .any(|e| e.id == EffectId::HOODWINK_SCURRY_ACTIVE),
                "sanity: HOODWINK_SCURRY_ACTIVE effect must project on Hoodwink"
            );
        }
        hero.abilities
            .iter()
            .find(|a| a.id == AbilityId::HOODWINK_SCURRY)
            .expect("HOODWINK_SCURRY on bar")
            .enabled()
    };

    let run_ball = |active: bool| -> Option<bool> {
        let mut demo = SyntheticDemo::new(HERO_STORM_SPIRIT, HERO_ANTIMAGE);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let ball_ab = demo.give_rad_ability(30, "storm_spirit_ball_lightning", 3);
        if active {
            let mod_cls = demo.add_modifier_name("modifier_storm_spirit_ball_lightning");
            let mut m = ModSpec::new(rad_h, 0, mod_cls);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(ball_ab);
            m.ability_level = 3;
            m.creation_time = 98.0;
            m.duration = 2.0;
            demo.modifiers.push(m);
        }
        let decoded = convert_and_validate(demo.build());
        let hero = find_hero(&decoded.snapshots[0], Team::Radiant);
        if active {
            assert!(
                hero.effects
                    .iter()
                    .any(|e| e.id == EffectId::BALL_LIGHTNING),
                "sanity: BALL_LIGHTNING effect must project on Storm Spirit"
            );
        }
        hero.abilities
            .iter()
            .find(|a| a.id == AbilityId::BALL_LIGHTNING)
            .expect("BALL_LIGHTNING on bar")
            .enabled()
    };

    assert_eq!(
        (run_scurry(false), run_ball(false)),
        (Some(true), Some(true)),
        "sanity: idle HOODWINK_SCURRY and BALL_LIGHTNING must project enabled=Some(true)"
    );
    assert_eq!(
        (run_scurry(true), run_ball(true)),
        (Some(false), Some(false)),
        "active HOODWINK_SCURRY_ACTIVE and BALL_LIGHTNING must disable AbilityView::enabled to Some(false)"
    );
}

/// DC-331: During `EffectId::BEX_HOWLING_MASS`, Bex's `BEX_SHRIEK` becomes a radial no-target
/// cast (`Aim::Own`, matching `dotaoss_world::bex_effective_targeting` and live replays where
/// Bex issues `CAST_NO_TARGET`). `kit::read_hero_kit` leaves `BEX_SHRIEK.aim == Aim::Point`,
/// causing `dotaoss_core::admission` to reject live `Target::None` casts as `WrongTargetKind`.
#[test]
fn bex_shriek_switches_aim_to_own_during_howling_mass() {
    let run = |howling: bool| -> Aim {
        let mut demo = SyntheticDemo::new(HERO_BEX, HERO_ANTIMAGE);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        demo.give_rad_ability(30, "bex_shriek", 4);
        let mass_ab = demo.give_rad_ability(31, "bex_howling_mass", 1);
        if howling {
            let mass_mod = demo.add_modifier_name("modifier_bex_howling_mass");
            let mut m = ModSpec::new(rad_h, 0, mass_mod);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(mass_ab);
            m.ability_level = 1;
            m.creation_time = 98.0;
            m.duration = 14.0;
            demo.modifiers.push(m);
        }
        let decoded = convert_and_validate(demo.build());
        let hero = find_hero(&decoded.snapshots[0], Team::Radiant);
        if howling {
            assert!(
                hero.effects
                    .iter()
                    .any(|e| e.id == EffectId::BEX_HOWLING_MASS),
                "sanity: BEX_HOWLING_MASS effect must project on transformed Bex"
            );
        }
        hero.abilities
            .iter()
            .find(|a| a.id == AbilityId::BEX_SHRIEK)
            .expect("BEX_SHRIEK on bar")
            .aim
    };

    assert_eq!(
        run(false),
        Aim::Point,
        "sanity: untransformed Bex BEX_SHRIEK must be Aim::Point"
    );
    assert_eq!(
        run(true),
        Aim::Own,
        "transformed Bex under BEX_HOWLING_MASS must project BEX_SHRIEK aim as Aim::Own"
    );
}

/// DC-332: `tick_passes` calls `derive_unit_activity` in Pass 3 before `finalize_built_units`
/// updates Io's tethered `move_speed` (to match its faster ally) and Elder Titan's Astral Spirit
/// `move_speed` (to match its owner), leaving `ActivityView::rate_bp` computed from the stale
/// pre-tether / pre-owner speed.
#[test]
fn tethered_io_and_astral_spirit_activity_rate_uses_final_move_speed() {
    let run_io = |tethered: bool| -> (Fixed, u32, u32) {
        let mut demo = SyntheticDemo::new(HERO_WISP, HERO_ANTIMAGE);
        demo.rad_hero.move_speed = 320;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let tether_ab = demo.give_rad_ability(30, "wisp_tether", 4);

        // Add a fast allied Radiant Lina (Haste rune -> 550 MS).
        let lina_cls = demo.register_hero_class(HERO_LINA);
        let mut ally = HeroSpec::new(12, lina_cls, TEAM_RADIANT, 2);
        ally.move_speed = 550;
        ally.pos = (-900.0, 0.0);
        let ally_h = Handle::new(ally.idx, 1).raw();
        demo.extra_heroes.push(ally);

        let haste_mod = demo.add_modifier_name("modifier_rune_haste");
        let mut mh = ModSpec::new(ally_h, 0, haste_mod);
        mh.caster_handle = Some(ally_h);
        mh.creation_time = 95.0;
        mh.duration = 22.0;
        demo.modifiers.push(mh);

        if tethered {
            let tether_mod = demo.add_modifier_name("modifier_wisp_tether");
            let mut mt = ModSpec::new(rad_h, 1, tether_mod);
            mt.caster_handle = Some(rad_h);
            mt.ability_handle = Some(tether_ab);
            mt.ability_level = 4;
            mt.creation_time = 98.0;
            mt.duration = 12.0;
            demo.modifiers.push(mt);

            let haste_tether = demo.add_modifier_name("modifier_wisp_tether_haste");
            let mut mth = ModSpec::new(ally_h, 2, haste_tether);
            mth.caster_handle = Some(rad_h);
            mth.ability_handle = Some(tether_ab);
            mth.ability_level = 4;
            mth.creation_time = 98.0;
            mth.duration = 12.0;
            demo.modifiers.push(mth);
        }

        let decoded = convert_and_validate(demo.build());
        let io = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::WISP))
            .expect("Io unit present");
        (
            io.move_speed,
            io.activity.rate_bp,
            io.activity.modifiers.bits,
        )
    };

    let (base_ms, base_rate, base_bits) = run_io(false);
    let (tether_ms, tether_rate, tether_bits) = run_io(true);
    assert!(
        tether_ms > base_ms + Fixed::from_int(150),
        "sanity: finalize_built_units must raise tethered Io move_speed to match fast ally (base={base_ms:?}, tethered={tether_ms:?})"
    );
    assert_eq!(
        base_bits & ActivityFlags::HASTE,
        0,
        "sanity: untethered 320-MS Io must not carry ActivityFlags::HASTE"
    );
    assert!(
        tether_rate > 17_000,
        "tethered Io ActivityView must reflect finalized 550 MS (rate_bp > 17000), got rate_bp={tether_rate} (base={base_rate}), bits={tether_bits:#x}"
    );
    assert_eq!(
        tether_bits & ActivityFlags::HASTE,
        0,
        "tethered Io inherits ally move_speed without copying ally Haste Rune hasted flag (matching dotaoss_sim), bits={tether_bits:#x}"
    );
}

/// DC-333: In `dotaoss_world::spawn_ward`, planting an Observer or Sentry Ward emits
/// `EventKind::UnitSpawned { source: Some(planter_hero), inflictor: Some(Item(WARD)), .. }`.
/// In `dotaoss_dem_convert`, `tick_passes::is_nobodys` strips `unit.owner = None` on Wards before
/// `LifecycleAndJumpTracker::step` computes `unit.summoned_by.and(unit.owner)`, wiping
/// `UnitSpawned::source` to `None` even when `m_hOwnerEntity` and `modifier_item_buff_ward`
/// identify the planter hero.
#[test]
fn planted_ward_unit_spawned_event_retains_planter_source() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let obs_cls = demo.register_npc_class("CDOTA_NPC_Observer_Ward");
    let obs_name = demo.add_entity_name("npc_dota_observer_wards");
    let ward_mod_cls = demo.add_modifier_name("modifier_item_buff_ward");

    let mut ward = NpcSpec::new(40, obs_cls, TEAM_RADIANT, (-900.0, 100.0));
    ward.hp = 200;
    ward.max_hp = 200;
    ward.owner_handle = rad_h;
    ward.player_id = 0;
    ward.entity_name_idx = Some(obs_name);

    let ward_h = Handle::new(ward.idx, 1).raw();
    let mut m_ward = ModSpec::new(ward_h, 0, ward_mod_cls);
    m_ward.caster_handle = Some(rad_h);
    m_ward.creation_time = 100.0;
    m_ward.duration = 360.0;

    // Spawn the ward on tick 2 so `LifecycleAndJumpTracker` is initialized and emits `UnitSpawned`.
    let mod_payload = update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&m_ward.encode()))]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![DeltaEnt::Create(ward.idx, obs_cls, ward.fields())],
        msgs: vec![(SVC_UPDATE_STRING_TABLE, mod_payload)],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(decoded.snapshots.len() >= 2, "sanity: need 2 ticks");
    let rad_id = find_hero(&decoded.snapshots[1], Team::Radiant).id;
    let ward_unit = decoded.snapshots[1]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Ward)
        .expect("sanity: planted observer ward must appear on tick 2");
    assert_eq!(
        ward_unit.owner, None,
        "sanity: ward UnitView::owner is None"
    );

    let spawned = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::UnitSpawned {
                unit,
                kind: UnitKind::Ward,
                source,
                inflictor,
                ..
            } if *unit == ward_unit.id => Some((source.as_deref().copied(), *inflictor)),
            _ => None,
        })
        .expect("sanity: planted ward must emit EventKind::UnitSpawned");

    assert_eq!(
        spawned.1,
        Some(Inflictor::Item(ItemId::OBSERVER_WARD)),
        "sanity: ward UnitSpawned must carry OBSERVER_WARD inflictor"
    );
    assert_eq!(
        spawned.0,
        Some(rad_id),
        "planted Observer Ward EventKind::UnitSpawned must attribute source to planter hero {rad_id:?}, got {:?}",
        spawned.0
    );
}

/// DC-334: In `dotaoss_world`, `tick_expiries` calls `self.despawn(entity)` when a Ward or timed
/// summon expires naturally, emitting neither `EventKind::Died` nor `EventKind::UnitDeathPose`.
/// `LifecycleAndJumpTracker::step` emits `UnitDeathPose` whenever `reported_dead || prev.kind != UnitKind::Hero`,
/// spuriously emitting `UnitDeathPose` on naturally expired wards deleted without death.
#[test]
fn expired_non_hero_unit_without_death_does_not_emit_unit_death_pose() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let obs_cls = demo.register_npc_class("CDOTA_NPC_Observer_Ward");
    let obs_name = demo.add_entity_name("npc_dota_observer_wards");

    let mut ward = NpcSpec::new(40, obs_cls, TEAM_RADIANT, (-900.0, 100.0));
    ward.hp = 200;
    ward.max_hp = 200;
    ward.owner_handle = rad_h;
    ward.entity_name_idx = Some(obs_name);
    demo.npcs.push(ward);

    // Tick 2: Ward expires naturally (entity deleted, no combat log death).
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![DeltaEnt::Delete(40)],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    assert!(decoded.snapshots.len() >= 2, "sanity: need 2 snapshots");
    let ward_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Ward)
        .expect("sanity: ward must stand on tick 1")
        .id;
    assert!(
        decoded.snapshots[1].unit(ward_id).is_none(),
        "sanity: expired ward must be absent on tick 2"
    );
    assert!(
        !decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == ward_id)),
        "sanity: naturally expired ward must not emit EventKind::Died"
    );

    let spurious_pose =
        decoded.events.iter().flat_map(|(_, evs)| evs.iter()).any(
            |ev| matches!(ev, EventKind::Died { unit, pose: Some(_), .. } if *unit == ward_id),
        );
    assert!(
        !spurious_pose,
        "naturally expired Observer Ward deleted without death must NOT emit EventKind::UnitDeathPose"
    );
}

/// DC-335: When a living non-primary unit disappears from `view.units` for one or more ticks
/// while banished/hidden (`EF_NODRAW | OUT_OF_GAME | INVULNERABLE | UNTARGETABLE`, e.g. a Meepo
/// clone carried in Tusk Snowball or Pudge Shard Dismember), `LifecycleAndJumpTracker::step`
/// retains `PrevUnit { present: false, pos }`, and then skips jump detection via
/// `if !prev.present { continue; }` when the unit reappears at a relocated position, dropping
/// `EventKind::PositionDiscontinuity`.
#[test]
fn relocated_unit_reappearing_after_hidden_tick_emits_position_discontinuity() {
    let run = |banish_middle_tick: bool| -> bool {
        let mut demo = SyntheticDemo::new(HERO_MEEPO, HERO_ANTIMAGE);
        let meepo_cls = demo.rad_hero.class_id;
        let clone_idx = 40u32;
        let mut clone = HeroSpec::new(clone_idx, meepo_cls, TEAM_RADIANT, 0);
        clone.pos = (-1000.0, 0.0);
        demo.extra_heroes.push(clone);

        let (cx2, cy2, vx2, vy2) = s2_pos(500.0, 0.0);

        if banish_middle_tick {
            // Tick 2: living Meepo clone hidden while banished -> omitted from view.units while still_alive=true.
            demo.extra_ticks.push(ExtraTick {
                server_tick: demo.base_server_tick + 2,
                ops: vec![DeltaEnt::Update(
                    clone_idx,
                    vec![
                        (&[3], Val::U32(S2_EF_NODRAW)),
                        (
                            &[4],
                            Val::U64(S2_OUT_OF_GAME | S2_INVULNERABLE | S2_UNTARGETABLE),
                        ),
                    ],
                )],
                msgs: Vec::new(),
            });
            // Tick 3: Meepo clone emerges 1500 units away.
            demo.extra_ticks.push(ExtraTick {
                server_tick: demo.base_server_tick + 4,
                ops: vec![DeltaEnt::Update(
                    clone_idx,
                    vec![
                        (&[0, 0], Val::U32(cx2)),
                        (&[0, 1], Val::U32(cy2)),
                        (&[0, 2], Val::F32(vx2)),
                        (&[0, 3], Val::F32(vy2)),
                        (&[3], Val::U32(0)),
                        (&[4], Val::U64(0)),
                    ],
                )],
                msgs: Vec::new(),
            });
        } else {
            // Control: direct 1500-unit relocation without a banished middle tick.
            demo.extra_ticks.push(ExtraTick {
                server_tick: demo.base_server_tick + 2,
                ops: vec![DeltaEnt::Update(
                    clone_idx,
                    vec![
                        (&[0, 0], Val::U32(cx2)),
                        (&[0, 1], Val::U32(cy2)),
                        (&[0, 2], Val::F32(vx2)),
                        (&[0, 3], Val::F32(vy2)),
                    ],
                )],
                msgs: Vec::new(),
            });
        }

        let decoded = convert_and_validate(demo.build());
        let primary_id = find_hero(&decoded.snapshots[0], Team::Radiant).id;
        let clone_id = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::MEEPO) && u.id != primary_id)
            .expect("sanity: Meepo clone must stand on tick 1")
            .id;
        if banish_middle_tick {
            assert!(
                decoded.snapshots[1].unit(clone_id).is_none(),
                "sanity: banished Meepo clone must be absent from middle snapshot"
            );
            assert!(
                decoded.snapshots[2].unit(clone_id).is_some(),
                "sanity: emerged Meepo clone must reappear on tick 3"
            );
        }
        decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| {
                matches!(ev, EventKind::PositionDiscontinuity { entity, .. } if *entity == clone_id)
            })
    };

    assert!(
        run(false),
        "sanity: direct 1500-unit relocation without a banished tick must emit PositionDiscontinuity"
    );
    assert!(
        run(true),
        "living unit reappearing 1500 units away after a banished/hidden tick must emit EventKind::PositionDiscontinuity"
    );
}

#[test]
fn simultaneous_killed_lane_creeps_both_emit_died_while_expired_timed_life_summon_does_not() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let creep_name = demo.add_unit_name("npc_dota_creep_badguys_melee");
    let skel_name = demo.add_unit_name("npc_dota_wraith_king_skeleton_warrior");
    let skel_mod_cls = demo.add_modifier_name("modifier_skeleton_king_bone_guard_summon");

    let mut creep_a = NpcSpec::new(40, CLS_CREEP_LANE, TEAM_DIRE, (200.0, 0.0));
    creep_a.hp = 14;
    creep_a.max_hp = 550;
    creep_a.unit_name_idx = Some(creep_name);
    demo.npcs.push(creep_a);

    let mut creep_b = NpcSpec::new(41, CLS_CREEP_LANE, TEAM_DIRE, (230.0, 0.0));
    creep_b.hp = 28;
    creep_b.max_hp = 550;
    creep_b.unit_name_idx = Some(creep_name);
    demo.npcs.push(creep_b);

    let mut skeleton = NpcSpec::new(42, CLS_SUMMON, TEAM_DIRE, (300.0, 0.0));
    skeleton.hp = 250;
    skeleton.max_hp = 250;
    skeleton.unit_name_idx = Some(skel_name);
    demo.npcs.push(skeleton);

    // Alive summon/web/filler deleted directly while m_lifeState == 0 (EntityFate::Deleted).
    let mut alive_deleted = NpcSpec::new(43, CLS_SUMMON, TEAM_DIRE, (350.0, 0.0));
    alive_deleted.hp = 100;
    alive_deleted.max_hp = 250;
    alive_deleted.unit_name_idx = Some(skel_name);
    demo.npcs.push(alive_deleted);

    let skel_h = Handle::new(42, 1).raw();
    let mut life = ModSpec::new(skel_h, 0, skel_mod_cls);
    // Base tick is 3000 (100.0s); modifier expires at 100.033s (1 tick left).
    life.creation_time = 90.033;
    life.duration = 10.0;
    demo.modifiers.push(life);

    // Tick 2: Both same-named lane creeps die simultaneously (EntityFate::Dead without
    // disambiguated combat log), the timed-life skeleton expires (EntityFate::Dead with expired
    // TIMED_LIFE), and entity 43 is deleted while alive (EntityFate::Deleted).
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![
            DeltaEnt::Update(40, vec![(&[5], Val::I32(1)), (&[6], Val::I32(0))]),
            DeltaEnt::Update(41, vec![(&[5], Val::I32(1)), (&[6], Val::I32(0))]),
            DeltaEnt::Update(42, vec![(&[5], Val::I32(1)), (&[6], Val::I32(0))]),
            DeltaEnt::Delete(43),
        ],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let died_indices: Vec<u32> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::Died {
                unit,
                pose: Some(_),
                ..
            } => Some(unit.index()),
            _ => None,
        })
        .collect();
    assert!(
        died_indices.contains(&40) && died_indices.contains(&41),
        "both simultaneously killed same-kind lane creeps must emit Died with pose, got {died_indices:?}"
    );
    assert!(
        !died_indices.contains(&42),
        "naturally expired TIMED_LIFE summon must not emit Died even when m_lifeState transitions to 1, got {died_indices:?}"
    );
    assert!(
        !died_indices.contains(&43),
        "entity deleted while alive (EntityFate::Deleted) must not emit Died, got {died_indices:?}"
    );
}

#[test]
fn wukongs_command_soldier_reappearing_after_hidden_tick_does_not_emit_discontinuity() {
    let mut demo = SyntheticDemo::new(HERO_MONKEY_KING, HERO_ANTIMAGE);
    let mk_cls = demo.rad_hero.class_id;
    let soldier_idx = 40u32;
    let mut soldier = HeroSpec::new(soldier_idx, mk_cls, TEAM_RADIANT, 0);
    soldier.pos = (-2000.0, -2000.0);
    demo.extra_heroes.push(soldier);

    let soldier_h = Handle::new(soldier_idx, 1).raw();
    let mod_soldier = demo.add_modifier_name("modifier_monkey_king_fur_army_soldier");
    let mut m_soldier = ModSpec::new(soldier_h, 0, mod_soldier);
    m_soldier.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    m_soldier.creation_time = 99.0;
    m_soldier.duration = -1.0;
    demo.modifiers.push(m_soldier);

    // Tick 2: Source 2 stashes the soldier (hidden/out-of-game).
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![DeltaEnt::Update(
            soldier_idx,
            vec![
                (&[3], Val::U32(S2_EF_NODRAW)),
                (
                    &[4],
                    Val::U64(S2_OUT_OF_GAME | S2_INVULNERABLE | S2_UNTARGETABLE),
                ),
            ],
        )],
        msgs: Vec::new(),
    });
    // Tick 3: Soldier is reused 6000u away.
    let (cx, cy, vx, vy) = s2_pos(4000.0, 2000.0);
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 4,
        ops: vec![DeltaEnt::Update(
            soldier_idx,
            vec![
                (&[0, 0], Val::U32(cx)),
                (&[0, 1], Val::U32(cy)),
                (&[0, 2], Val::F32(vx)),
                (&[0, 3], Val::F32(vy)),
                (&[3], Val::U32(0)),
                (&[4], Val::U64(0)),
            ],
        )],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let soldier_jump = decoded.events.iter().flat_map(|(_, evs)| evs.iter()).find(|ev| {
        matches!(ev, EventKind::PositionDiscontinuity { entity, .. } if entity.index() == soldier_idx)
    });
    assert!(
        soldier_jump.is_none(),
        "reused Wukong's Command soldier must not emit PositionDiscontinuity after hidden tick, got {soldier_jump:?}"
    );
}

/// DC-336: In `dotaoss_world::bury_entity`, killing Arc Warden's Tempest Double emits
/// `EventKind::Died` attributing the Double entity, killer, and kill bounty. In live Source 2
/// replays, killing a Tempest Double emits `DOTA_COMBATLOG_MODIFIER_REMOVE` of
/// `modifier_arc_warden_tempest_double_debuff` at `health == 0` plus `DOTA_COMBATLOG_GOLD`
/// (`gold_reason == 12`) without a `DOTA_COMBATLOG_DEATH` entry. `events::award_kill_gold`
/// detects this pattern only to avoid inflating another hero death's gold, never emitting
/// `EventKind::Died` for the killed Tempest Double.
#[test]
fn killed_tempest_double_emits_died_event_with_killer_and_bounty() {
    let mut demo = SyntheticDemo::new(HERO_ARC_WARDEN, HERO_LINA);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let aw_cls = demo.rad_hero.class_id;

    // Spawn Arc Warden's living Tempest Double on tick 1.
    let double_idx = 40u32;
    let mut double = HeroSpec::new(double_idx, aw_cls, TEAM_RADIANT, 0);
    double.pos = (-500.0, 0.0);
    let double_h = Handle::new(double_idx, 1).raw();
    demo.extra_heroes.push(double);

    let td_mod = demo.add_modifier_name("modifier_arc_warden_tempest_double");
    let mut m_td = ModSpec::new(double_h, 0, td_mod);
    m_td.caster_handle = Some(rad_h);
    m_td.creation_time = 95.0;
    m_td.duration = 20.0;
    demo.modifiers.push(m_td);

    let aw_cl = add_cl_name(&mut demo, "npc_dota_hero_arc_warden");
    let lina_cl = add_cl_name(&mut demo, "npc_dota_hero_lina");
    let debuff_cl = add_cl_name(&mut demo, "modifier_arc_warden_tempest_double_debuff");

    // Tick 2: Dire Lina kills the Tempest Double -> Source 2 emits MODIFIER_REMOVE at health 0
    // + GOLD(reason=12, value=220) without a DEATH entry, and the Double entity dies (life_state=2).
    let ts = (demo.base_server_tick + 2) as f32 / 30.0;
    let mod_remove = pb_msg(&[
        pb_varint(1, 3), // DOTA_COMBATLOG_MODIFIER_REMOVE
        pb_varint(2, u64::from(aw_cl)),
        pb_varint(4, u64::from(aw_cl)),
        pb_varint(6, u64::from(debuff_cl)),
        pb_i32(14, 0), // health = 0 (killed, not expired)
        pb_f32(15, ts),
        pb_f32(24, ts),
    ]);
    let bounty_gold = encode_combat_log_gold(lina_cl, 220, 12, ts);
    let bulk = encode_combat_log_bulk(&[mod_remove, bounty_gold]);

    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 2,
        ops: vec![DeltaEnt::Update(
            double_idx,
            vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
        )],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(decoded.snapshots.len() >= 2, "sanity: need 2 snapshots");
    let rad_primary_id = find_hero(&decoded.snapshots[0], Team::Radiant).id;
    let lina_id = find_hero(&decoded.snapshots[0], Team::Dire).id;
    let double_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ARC_WARDEN) && u.id != rad_primary_id)
        .expect("sanity: living Tempest Double must appear on tick 1")
        .id;
    assert!(
        decoded.snapshots[1].unit(double_id).is_none(),
        "sanity: killed Tempest Double must be absent on tick 2"
    );

    let died = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == double_id));
    assert!(
        matches!(
            died,
            Some(EventKind::Died {
                killer: Some(k),
                ..
            }) if *k == lina_id
        ),
        "killed Arc Warden Tempest Double (MODIFIER_REMOVE health=0 + GOLD(12)=220) must emit EventKind::Died attributing double={double_id:?} and killer={lina_id:?}, got {died:?}"
    );
}

/// DC-337: In live Source 2 replays, `modifier_pudge_flesh_heap_block` and `modifier_rune_regen`
/// carry `stack_count == None` (0). In `dotaoss_world`, `ModifierKind::MeatShield::stacks()`
/// projects the per-hit damage block (`8/14/20/26` by rank) and `ModifierKind::RuneRegeneration::stacks()`
/// projects the active regen percentage (`REGENERATION_PCT == 6`). The converter leaves both
/// `EffectView::stacks == None`.
#[test]
fn pudge_meat_shield_and_regeneration_rune_effects_project_stacks() {
    let mut demo = SyntheticDemo::new(HERO_PUDGE, HERO_ANTIMAGE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let fh_ab = demo.give_rad_ability(30, "pudge_flesh_heap", 4);

    let block_cls = demo.add_modifier_name("modifier_pudge_flesh_heap_block");
    let mut m_block = ModSpec::new(rad_h, 0, block_cls);
    m_block.caster_handle = Some(rad_h);
    m_block.ability_handle = Some(fh_ab);
    m_block.ability_level = 4;
    m_block.creation_time = 98.0;
    m_block.duration = 7.0;
    demo.modifiers.push(m_block);

    let regen_cls = demo.add_modifier_name("modifier_rune_regen");
    let mut m_regen = ModSpec::new(rad_h, 1, regen_cls);
    m_regen.caster_handle = Some(rad_h);
    m_regen.creation_time = 98.0;
    m_regen.duration = 30.0;
    demo.modifiers.push(m_regen);

    let decoded = convert_and_validate(demo.build());
    let pudge = find_hero(&decoded.snapshots[0], Team::Radiant);
    let meat_shield = pudge
        .effects
        .iter()
        .find(|e| e.id == EffectId::MEAT_SHIELD)
        .expect("sanity: MEAT_SHIELD effect must project on Pudge");
    let rune_regen = pudge
        .effects
        .iter()
        .find(|e| e.id == EffectId::RUNE_REGENERATION)
        .expect("sanity: RUNE_REGENERATION effect must project on Pudge");

    let expected_block = dotaoss_core::rules::MEAT_SHIELD_BLOCK[3] as u32;
    let expected_regen = dotaoss_core::REGENERATION_PCT as u32;
    assert_eq!(
        (meat_shield.stacks, rune_regen.stacks),
        (Some(expected_block), Some(expected_regen)),
        "Meat Shield level 4 and Regeneration Rune must project stacks (Some({expected_block}), Some({expected_regen})), got ({:?}, {:?})",
        meat_shield.stacks,
        rune_regen.stacks
    );
}

#[test]
fn pudge_meat_shield_stacks_scale_with_flesh_heap_talent() {
    let run = |with_talent: bool| -> Option<u32> {
        let mut demo = SyntheticDemo::new(HERO_PUDGE, HERO_ANTIMAGE);
        demo.rad_hero.level = 25;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let fh_ab = demo.give_rad_ability(30, "pudge_flesh_heap", 4);
        if with_talent {
            demo.give_rad_ability(31, "special_bonus_unique_pudge_1", 1);
        }

        let block_cls = demo.add_modifier_name("modifier_pudge_flesh_heap_block");
        let mut m_block = ModSpec::new(rad_h, 0, block_cls);
        m_block.caster_handle = Some(rad_h);
        m_block.ability_handle = Some(fh_ab);
        m_block.ability_level = 4;
        m_block.creation_time = 98.0;
        m_block.duration = 7.0;
        demo.modifiers.push(m_block);

        let decoded = convert_and_validate(demo.build());
        let pudge = find_hero(&decoded.snapshots[0], Team::Radiant);
        pudge
            .effects
            .iter()
            .find(|e| e.id == EffectId::MEAT_SHIELD)
            .expect("sanity: MEAT_SHIELD effect must project on Pudge")
            .stacks
    };

    assert_eq!(
        run(false),
        Some(26),
        "rank 4 Meat Shield without talent must project 26"
    );
    assert_eq!(
        run(true),
        Some(39),
        "rank 4 Meat Shield with special_bonus_unique_pudge_1 (1.5x) must project 39"
    );
}

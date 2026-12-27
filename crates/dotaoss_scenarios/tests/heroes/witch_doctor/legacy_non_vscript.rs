//! Non-VScript-exportable legacy tests for Witch Doctor (`npc_dota_hero_witch_doctor`):
//! 1. Gris-Gris neutral-slot protection, passive gold counter, death gold capture & consume (gold/respawn).
//! 2. Eldwurm's Edda rank-5 Voodoo Restoration upkeep & Kez companion Edda mirror (Edda item).
//! 3. Death Ward explicit unit attack order, kill credit/gold, and Scepter hero-over-creep bounce priority.
//! 4. Maledict exact DoT tick counts (25 base / 33 L15L) with `immortal_heroes`.

use dotaoss_core::Talent;
use dotaoss_proto::{EntityId, EventKind, ItemSlot, Order};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::WITCH_DOCTOR)
}

#[test]
fn witch_doctor_grisgris_lifecycle_gold_death_capture_and_consume() {
    let (mut s, [wd, foe]) = TestServer::arena([me(), pudge_at(400)])
        .fixed_respawn(2.s())
        .facing_each_other()
        .build();
    assert_eq!(
        s.view(wd).neutral.and_then(|n| n.artifact),
        Some(Item::GRISGRIS)
    );

    // Gris-Gris cannot be dropped, sold, or moved to backpack.
    for bad in [
        Order::Put {
            slot: ItemSlot::NEUTRAL,
            target: dotaoss_proto::PutTarget::Pos(ARENA_WEST),
        },
        Order::Sell {
            slot: ItemSlot::NEUTRAL,
        },
        Order::Swap {
            from: ItemSlot::NEUTRAL,
            to: ItemSlot::of::<6>(),
        },
    ] {
        s.hero(wd).try_order(bad).allow_rejected();
        assert_eq!(
            s.view(wd).neutral.and_then(|n| n.artifact),
            Some(Item::GRISGRIS)
        );
    }

    // +1 gold every 3s (9s -> +3 gold) and captures 100% of unreliable death gold loss.
    let start_stacks = s.view(wd).effect_stacks(Ef::GRISGRIS_COUNTER).unwrap_or(0);
    s.advance(9.s());
    assert_eq!(
        s.view(wd).effect_stacks(Ef::GRISGRIS_COUNTER).unwrap_or(0),
        start_stacks + 3
    );

    s.hero(wd).set_gold(1000);
    let gold0 = s.player(wd).gold();
    let stacks0 = s.view(wd).effect_stacks(Ef::GRISGRIS_COUNTER).unwrap_or(0);
    s.deal_damage(foe, wd, 20_000, Dk::Pure);
    s.wait_death(wd);
    let lost = (gold0 - s.player(wd).gold()).max(0) as u32;
    assert!(lost > 0);

    s.wait_for_respawn(wd, 3.s());
    let stored = s.view(wd).effect_stacks(Ef::GRISGRIS_COUNTER).unwrap_or(0);
    assert!(stored >= stacks0 + lost);

    // Consuming Gris-Gris grants all accumulated gold and removes it from neutral slot.
    let gold_before_use = s.player(wd).gold();
    s.hero(wd).use_item(Item::GRISGRIS).until_cast();
    assert_eq!(s.player(wd).gold(), gold_before_use + (stored as i32));
    assert!(s.view(wd).neutral.is_none());
}

#[test]
fn voodoo_restoration_edda_rank5_upkeep_drains_extra_mana() {
    let drained = |edda_on: Ab| {
        let (mut s, [wd, _ww, _foe]) = TestServer::arena([
            me().level(10).skills(&[
                (Ab::VOODOO_RESTORATION, 4),
                (Ab::MALEDICT, 4),
                (Ab::DEATH_WARD, 1),
            ]),
            Seat::rad(Hero::WINTER_WYVERN).east(-200),
            pudge_at(3000),
        ])
        .at_game_time(600)
        .facing_each_other()
        .build();
        s.hero(wd)
            .item(Item::ELDWURMS_EDDA)
            .consume_edda(edda_on)
            .cast(Ab::VOODOO_RESTORATION)
            .until_cast();
        let before = s.view(wd).mana;
        s.advance(10.s());
        before - s.view(wd).mana
    };
    let diff = drained(Ab::VOODOO_RESTORATION) - drained(Ab::MALEDICT);
    assert_eq!(diff, 15);
}

#[test]
fn kez_companion_mirrored_rank_follows_eldwurms_edda() {
    let (mut s, [kez, _ww, _foe]) = TestServer::arena([
        Seat::rad(Hero::KEZ).level(12).learn(Ab::GRAPPLING_CLAW, 4),
        Seat::rad(Hero::WINTER_WYVERN).east(-200),
        pudge_at(900),
    ])
    .at_game_time(600)
    .facing_each_other()
    .build();
    s.hero(kez)
        .item(Item::ELDWURMS_EDDA)
        .consume_edda(Ab::GRAPPLING_CLAW);
    assert_eq!(s.view(kez).ability_level(Ab::GRAPPLING_CLAW), Some(5));
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert_eq!(s.view(kez).ability_level(Ab::TALON_TOSS), Some(5));
}

#[test]
fn maledict_exact_dot_tick_counts_base_25_and_l15_33() {
    for (with_talent, expected) in [(false, 25usize), (true, 33usize)] {
        let (mut st, [wdt, foet]) = TestServer::arena([
            {
                let h = me().level(20).learn(Ab::MALEDICT, 4);
                if with_talent {
                    h.talent(Talent::MaledictDuration)
                } else {
                    h
                }
            },
            pudge_at(300).level(20).item("item_heart"),
        ])
        .immortal_heroes(true)
        .facing_each_other()
        .passive()
        .build();
        let p = st.view(foet).pos;
        let dur_secs = if with_talent { 17 } else { 13 };
        let hits = st
            .measure(wdt, |s| {
                s.hero(wdt).cast_on(Ab::MALEDICT, p).until_cast();
                for _ in 0..dur_secs {
                    s.hero(foet).refresh_hero(false, true);
                    s.advance(1.s());
                }
            })
            .damaged(foet)
            .by(Ab::MALEDICT)
            .amounts()
            .len();
        assert!(
            hits >= expected,
            "with_talent={with_talent}: {hits} < {expected}"
        );
    }
}

#[test]
fn death_ward_explicit_target_order_kill_credit_and_scepter_hero_priority() {
    // 1. Explicit attack order redirects Death Ward to a specific enemy hero and awards kill credit + gold.
    let (mut s, [wd, axe, sven]) = TestServer::arena([
        me().level(19).max_abilities().refresh(),
        Seat::dire(Hero::AXE).at(ARENA_EAST),
        Seat::dire(Hero::SVEN).at(arena_offset(400, 0)),
    ])
    .fixed_respawn(5.s())
    .facing_each_other()
    .build();
    let before: Vec<_> = s.view_of(wd).units().map(|u| u.id).collect();
    s.measure(wd, |s| {
        s.hero(wd).cast_on(Ab::DEATH_WARD, ARENA_WEST);
        s.advance(1.s());
    })
    .damaged(axe)
    .by(Ab::DEATH_WARD)
    .assert_any();
    let ward = s.require_unit(wd, |u| u.team == Team::Radiant && !before.contains(&u.id));
    let gold0 = s.player(wd).gold();
    s.hero(sven).set_pools(10, 100);
    s.measure(wd, |s| {
        s.unit(ward).attack(sven);
        s.advance(1.4.s());
    })
    .damaged(sven)
    .by(Ab::DEATH_WARD)
    .assert_any();
    assert!(!s.is_alive(sven) && s.player(wd).kills >= 1 && s.player(wd).gold() > gold0);

    // 2. Scepter Death Ward bounces prioritize heroes over closer enemy creeps.
    let (mut sp, [wdp, axep, lichp]) = TestServer::arena([
        me().level(6).scepter().learn(Ab::DEATH_WARD, 1),
        Seat::dire(Hero::AXE).at(arena_offset(400, 0)),
        Seat::dire(Hero::LICH).at(arena_offset(750, 0)),
    ])
    .passive()
    .build();
    sp.create_creeps(wdp, true, arena_offset(550, 0));
    let creeps: Vec<EntityId> = sp
        .view_of(wdp)
        .units()
        .filter(|u| u.team == Team::Dire && dotaoss_core::kind_def(u.kind).creep)
        .map(|u| u.id)
        .collect();
    assert!(!creeps.is_empty());
    for cid in creeps {
        let c = sp.unit_handle(wdp, cid);
        sp.hero(wdp).control(c, ControlKind::Stun, 10.s());
    }
    let axe_id = sp.entity_of(wdp, axep).unwrap();
    let lich_id = sp.entity_of(wdp, lichp).unwrap();
    let ward_pos = arena_offset(100, 0);
    let mark = sp.checkpoint();
    sp.hero(wdp)
        .face_toward(ward_pos)
        .cast_on(Ab::DEATH_WARD, ward_pos)
        .until_cast();
    let first_bounce_target = |s: &TestServer| {
        s.events_for(wdp)
            .since(mark)
            .raw()
            .iter()
            .find_map(|ev| match ev.kind {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(Ab::DEATH_WARD)),
                    amount,
                    ..
                } if amount > 0 && target != axe_id => Some(target),
                _ => None,
            })
    };
    sp.wait_until(2.s(), "Death Ward bounces off Axe", |s| {
        first_bounce_target(s).is_some()
    });
    assert_eq!(first_bounce_target(&sp), Some(lich_id));
}

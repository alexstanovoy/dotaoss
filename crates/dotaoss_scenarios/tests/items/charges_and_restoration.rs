//! Item charge & restoration mechanics: Urn of Shadows, Spirit Vessel, Holy Locket,
//! Phylactery, Caduceus, Bloodslinger, Essence Distiller, and Consecrated Wraps.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Order,
    ReplayRecord, RulePreset, ServerMsg, StatusFlags, Target, Team, Vec2, WorldView,
};
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::{ARENA_EAST, DurationExt, Seat, TestServer, arena_east, item, offset};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

fn dead_bag_charges(s: &TestServer, seat: dotaoss_testkit::SeatHandle, id: ItemId) -> u8 {
    s.player(seat)
        .kit()
        .expect("dead hero kit")
        .items
        .iter()
        .flatten()
        .find(|v| v.id == id)
        .and_then(|v| v.charges)
        .unwrap_or(0)
}

#[test]
fn urn_and_vessel_charge_all_allied_urns_and_nearest_vessel() {
    // Patch 7.40+: ALL allied Urns AND the nearest Spirit Vessel gain +2 charges on kill from 0.
    let (mut s, [r1, r2, r3, d]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::URN_OF_SHADOWS),
        Seat::rad(HeroId::AXE)
            .east(250)
            .item(ItemId::URN_OF_SHADOWS),
        Seat::rad(HeroId::PUDGE)
            .east(500)
            .item(ItemId::SPIRIT_VESSEL),
        Seat::dire(HeroId::SHADOW_FIEND).east(900),
    ])
    .fixed_respawn(0.5.s())
    .build();

    s.hero(r1).destroy(d);
    s.wait_death(d);
    assert_eq!(s.view(r1).item_charges(ItemId::URN_OF_SHADOWS), 2);
    assert_eq!(s.view(r2).item_charges(ItemId::URN_OF_SHADOWS), 2);
    assert_eq!(s.view(r3).item_charges(ItemId::SPIRIT_VESSEL), 2);
}

#[test]
fn spirit_vessel_empty_beats_closer_charged_and_excludes_holders_urn() {
    let (mut s, [close, far, victim]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::SPIRIT_VESSEL),
        Seat::rad(HeroId::PUDGE)
            .east(2500)
            .items([ItemId::URN_OF_SHADOWS, ItemId::SPIRIT_VESSEL]),
        Seat::dire(HeroId::SHADOW_FIEND).east(100),
    ])
    .fixed_respawn(0.5.s())
    .build();

    // Charge `close`'s Vessel first while `far` is out of range, then bring `far` into 900u and kill again.
    s.hero(close).destroy(victim);
    s.wait_death(victim);
    assert_eq!(s.view(close).item_charges(ItemId::SPIRIT_VESSEL), 2);
    s.hero(victim).respawn();
    s.wait_respawn(victim);
    s.hero(victim).at(arena_east(100));
    s.hero(far).at(arena_east(900));
    s.hero(close).destroy(victim);
    s.wait_death(victim);
    assert_eq!(
        s.view(close).item_charges(ItemId::SPIRIT_VESSEL),
        2,
        "closer charged Vessel skipped"
    );
    assert_eq!(
        s.view(far).item_charges(ItemId::SPIRIT_VESSEL),
        2,
        "empty Vessel wins before distance"
    );
    assert_eq!(
        s.view(far).item_charges(ItemId::URN_OF_SHADOWS),
        0,
        "holder's Urn excluded when Vessel won"
    );
}

#[test]
fn spirit_vessel_gains_two_charges_on_bearers_own_death() {
    let (mut s, [bearer, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items([ItemId::URN_OF_SHADOWS, ItemId::SPIRIT_VESSEL]),
        Seat::dire(HeroId::LION).east(200),
    ])
    .build();
    s.hero(foe).destroy(bearer);
    s.wait_death(bearer);
    assert_eq!(dead_bag_charges(&s, bearer, ItemId::SPIRIT_VESSEL), 2);
}

#[test]
fn urn_of_shadows_gains_one_charge_when_owner_dies_with_zero_charges() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::URN_OF_SHADOWS),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .passive()
    .build();
    assert_eq!(s.view(axe).item_charges(ItemId::URN_OF_SHADOWS), 0);
    s.hero(sven).destroy(axe);
    s.wait_death(axe);
    assert_eq!(dead_bag_charges(&s, axe, ItemId::URN_OF_SHADOWS), 1);
}

#[test]
fn urn_heal_broken_by_damage_and_dot_eight_ticks_ignores_linkens() {
    let (mut s, [hero, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::URN_OF_SHADOWS),
        Seat::rad(HeroId::PUDGE).east(250),
        Seat::dire(HeroId::PUDGE).east(500).level(15),
    ])
    .fixed_respawn(0.5.s())
    .build();

    s.hero(hero).destroy(foe);
    s.wait_death(foe);
    s.hero(foe).respawn();
    s.wait_respawn(foe);
    s.hero(foe).at(arena_east(500));
    assert_eq!(s.view(hero).item_charges(ItemId::URN_OF_SHADOWS), 2);

    // Ally heal (~30 HP/s), broken by enemy player damage.
    s.hero(ally).set_pools(30, 100);
    let a_hp0 = s.view(ally).hp;
    s.hero(hero)
        .use_item_on(ItemId::URN_OF_SHADOWS, ally)
        .until_cast();
    s.expect_effect(ally, EffectId::URN_HEAL);
    s.advance(1.s());
    assert!(s.view(ally).hp - a_hp0 >= 28, "Urn ally heal ~30 HP/s");
    s.hero(foe)
        .item(ItemId::DAGON)
        .use_item_on(ItemId::DAGON, ally)
        .until_cast();
    s.expect_no_effect(ally, EffectId::URN_HEAL);

    // Enemy DoT fires all 8 ticks over 8s and leaves enemy Linken's Sphere ready.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(hero).refresh_hero(true, true);
    let ticks = s
        .measure(hero, |s| {
            s.hero(hero)
                .use_item_on(ItemId::URN_OF_SHADOWS, foe)
                .until_cast();
            s.expect_effect(foe, EffectId::URN_DAMAGE);
            assert!(
                s.view(foe).item_ready(ItemId::LINKENS_SPHERE),
                "Soul Release leaves Linken's ready"
            );
            s.advance(8.3.s());
        })
        .damaged(foe)
        .by_item(ItemId::URN_OF_SHADOWS)
        .count();
    assert_eq!(ticks, 8, "Urn fires all 8 DoT ticks over 8.0s");
}

#[test]
fn spirit_vessel_status_resist_restoration_cut_and_percent_hp_drain() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::SPIRIT_VESSEL),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(20)
            .item("item_mekansm"),
    ])
    .fixed_respawn(0.5.s())
    .build();

    s.hero(hero).destroy(foe);
    s.wait_death(foe);
    s.hero(foe).respawn();
    s.wait_respawn(foe);
    s.hero(foe).at(arena_east(350));
    s.set_status_resist(foe, 5_000, 30.s());

    let m_sv = s.checkpoint();
    s.hero(hero)
        .use_item_on(ItemId::SPIRIT_VESSEL, foe)
        .until_cast();
    let rem = s
        .view(foe)
        .effect_remaining(EffectId::SPIRIT_VESSEL_DAMAGE)
        .unwrap();
    assert!(
        (7.9.s()..=8.05.s()).contains(&rem),
        "50% SR does not shorten fixed 8s Vessel DoT (got {rem:?})"
    );

    // -70% restoration cuts Mekansm 250 -> 75.
    s.hero(foe).set_pools(50, 100);
    let v_heal = s
        .measure(foe, |s| {
            s.hero(foe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(foe)
        .total();
    assert_eq!(v_heal, 75, "Spirit Vessel cuts restoration by 70%");

    s.advance(1.1.s());
    let first_tick = s
        .events_for(hero)
        .since(m_sv)
        .damaged(foe)
        .by_item(ItemId::SPIRIT_VESSEL)
        .total();
    assert!(
        first_tick > 35,
        "Spirit Vessel 1s tick includes 4% current HP drain ({first_tick})"
    );
}

#[test]
fn spirit_vessel_inherits_urn_charges_on_upgrade() {
    let (mut s, [hero, foe]) = TestServer::fountain_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero)
        .at(home)
        .set_gold(20_000)
        .buy(ItemId::URN_OF_SHADOWS);
    s.hero(foe).at(offset(home, 300, 0));
    s.hero(hero).destroy(foe);
    s.wait_death(foe);
    assert_eq!(s.view(hero).item_charges(ItemId::URN_OF_SHADOWS), 2);
    s.hero(hero).buy(ItemId::SPIRIT_VESSEL);
    assert_eq!(s.view(hero).item_charges(ItemId::SPIRIT_VESSEL), 2);
}

#[test]
fn holy_locket_amplifies_heals_recharges_and_accepts_illusions_but_not_cycloned_allies() {
    let (mut s, [l_hero, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(10)
            .learn(AbilityId::PURIFICATION, 1) // 90 heal base
            .items(["item_holy_locket", "item_cyclone"]),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .items([ItemId::MANTA, ItemId::CYCLONE]),
        Seat::dire(HeroId::OBSIDIAN_DESTROYER)
            .east(450)
            .level(6)
            .learn(AbilityId::ASTRAL_IMPRISONMENT, 1),
    ])
    .build();

    // Passive +10% outgoing heal amp on Purification (90 -> 99).
    s.hero(ally).set_pools(30, 100);
    let pur_amt = s
        .measure(ally, |s| {
            s.hero(l_hero)
                .cast_on(AbilityId::PURIFICATION, ally)
                .until_cast();
        })
        .heals()
        .on(ally)
        .total();
    assert!(pur_amt >= 99, "Locket +10% outgoing heal amp: {pur_amt}");

    // Periodic recharge (+1 charge every 10s).
    let chg0 = s.view(l_hero).item_charges("item_holy_locket");
    s.advance(10.2.s());
    assert_eq!(s.view(l_hero).item_charges("item_holy_locket"), chg0 + 1);

    // Dota 7.42a spends the entire recharged stack on an allied Manta illusion.
    let ill = s.spawn_manta_illusions(ally)[0];
    let l_slot = s.view(l_hero).item_slot("item_holy_locket");
    s.hero(l_hero).order(Order::Use {
        slot: l_slot,
        target: Target::Unit(ill.id()),
    });
    s.wait_effect(ill, EffectId::HOLY_LOCKET_BUFF);
    assert_eq!(s.view(l_hero).item_charges("item_holy_locket"), 0);
    assert!(s.view(l_hero).item_cooldown("item_holy_locket") > Duration::ZERO);

    // A ready Locket still refuses an invulnerable ally.
    s.wait_for_item_ready(l_hero, "item_holy_locket", 15.s());
    s.hero(ally)
        .set_pools(25, 60)
        .use_item_on(ItemId::CYCLONE, ally)
        .until_cast();
    s.expect_effect(ally, EffectId::CYCLONE);
    let charges0 = s.view(l_hero).item_charges("item_holy_locket");
    assert!(charges0 > 0);
    s.hero(l_hero)
        .try_use_item_on("item_holy_locket", ally)
        .allow_rejected();
    s.advance(300.ms());
    assert_eq!(s.view(l_hero).item_charges("item_holy_locket"), charges0);
    s.expect_no_effect(ally, EffectId::HOLY_LOCKET_BUFF);
    assert_eq!(
        s.view(l_hero).item_cooldown("item_holy_locket"),
        Duration::ZERO
    );
}

#[test]
fn phylactery_bonus_magic_slow_and_cd_on_unit_target_hex() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(10)
            .learn(AbilityId::HEX, 1)
            .item(ItemId::PHYLACTERY),
        Seat::dire(HeroId::PUDGE).east(350),
    ])
    .build();
    let hp0 = s.view(foe).hp;
    s.hero(lion).cast_on(AbilityId::HEX, foe).until_cast();
    assert!(hp0 - s.view(foe).hp >= 80);
    s.expect_effect(foe, EffectId::PHYLACTERY_SLOW);
    assert!(s.view(lion).item_cooldown(ItemId::PHYLACTERY) >= 7.5.s());
}

#[test]
fn bloodslinger_reusable_hp_cost_decaying_slow_and_dot() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_bloodslinger"),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .build();
    let (b_hp0, f_ms0, f_hp0, f_pos) = (
        s.view(sf).hp,
        s.view(foe).move_speed,
        s.view(foe).hp,
        s.view(foe).pos,
    );
    s.hero(sf)
        .use_item_on("item_bloodslinger", f_pos)
        .until_effect(foe, EffectId::BLOODSLINGER_DEBUFF);
    assert!(s.view(sf).has_item("item_bloodslinger"));
    assert!(s.view(sf).item_cooldown("item_bloodslinger") >= 28.5.s());
    // `AbilityHealthCost` 100; the 0.2 s cast point regenerates under one health.
    assert!((99..=100).contains(&(b_hp0 - s.view(sf).hp)));
    let ms_early = s.view(foe).move_speed;
    assert!(ms_early < f_ms0 - Fixed::from_int(55));
    s.advance(4.s());
    let ms_late = s.view(foe).move_speed;
    assert!(ms_late > ms_early && ms_late < f_ms0);
    assert!(f_hp0 - s.view(foe).hp >= 60);
}

#[test]
fn essence_distiller_ground_latch_true_sight_and_ally_heal() {
    let (mut s, [hero, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_essence_distiller"),
        Seat::rad(HeroId::PUDGE).east(250),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .fixed_respawn(0.5.s())
    .build();

    s.hero(hero).destroy(foe);
    s.wait_death(foe);
    s.hero(foe).respawn();
    s.wait_respawn(foe);
    s.hero(foe).at(arena_east(1200));

    let spot = arena_east(400);
    s.hero(hero)
        .use_item_on("item_essence_distiller", spot)
        .until_cast();
    s.hero(foe).at(offset(spot, 200, 0));
    s.wait_for_effect(foe, EffectId::ESSENCE_DISTILLER_DAMAGE, 1.s());

    // Enemy debuff provides True Sight over Shadow Blade invisibility.
    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(500.ms());
    s.expect_effect(foe, EffectId::SHADOW_BLADE_INVIS);
    assert!(s.can_see(hero, foe), "Essence Distiller grants True Sight");

    // Ally cast heals.
    s.hero(hero).refresh_hero(true, true);
    s.hero(ally).set_pools(40, 100);
    s.hero(hero)
        .use_item_on("item_essence_distiller", ally)
        .until_cast();
    s.expect_effect(ally, EffectId::ESSENCE_DISTILLER_HEAL);
}

#[test]
fn consecrated_wraps_barrier_absorbs_pure_and_recharges_with_ms_burst() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_consecrated_wraps"),
        Seat::dire(HeroId::TINKER)
            .east(300)
            .level(10)
            .learn(AbilityId::LASER, 3), // 225 Pure
    ])
    .build();

    s.wait_until(13.s(), "Consecrated Wraps reaches 3 charges", |s| {
        s.view(hero).item_charges("item_consecrated_wraps") == 3
    });
    s.advance(5.5.s());
    let ms0 = s.view(hero).move_speed;
    s.hero(foe).attack(hero).until_hit().hold();
    assert_eq!(s.view(hero).item_charges("item_consecrated_wraps"), 0);
    s.expect_effect(hero, EffectId::CONSECRATED_WRAPS_BARRIER);
    s.expect_no_effect(hero, EffectId::CONSECRATED_WRAPS_SPEED_BUFF);
    assert_eq!(s.view(hero).move_speed, ms0);

    // 225 Pure Laser soaked completely by 360 barrier.
    let hp0 = s.view(hero).hp;
    s.measure(hero, |s| {
        s.hero(foe)
            .cast_on(AbilityId::LASER, hero)
            .until_hit()
            .at(arena_east(1200))
            .hold();
    })
    .damaged(hero)
    .positive()
    .assert_none();
    assert!(s.view(hero).hp >= hp0);

    // 4s without player damage recharges +1 and grants +15% MS burst.
    s.advance(4.2.s());
    assert_eq!(s.view(hero).item_charges("item_consecrated_wraps"), 1);
    s.expect_effect(hero, EffectId::CONSECRATED_WRAPS_SPEED_BUFF);
    assert!(s.view(hero).move_speed > ms0 + Fixed::from_int(35));
}

#[test]
fn spirit_vessel_excludes_own_urn_in_either_slot_order() {
    let (urn, vessel) = (ItemId::URN_OF_SHADOWS, ItemId::SPIRIT_VESSEL);
    for items in [[urn, vessel], [vessel, urn]] {
        let (mut s, [lion, axe]) = TestServer::arena([
            Seat::rad(HeroId::LION).items(items),
            Seat::dire(HeroId::AXE).east(250),
        ])
        .build();
        assert_eq!(
            (
                s.view(lion).item_charges(urn),
                s.view(lion).item_charges(vessel)
            ),
            (0, 0)
        );
        s.hero(lion).destroy(axe);
        assert_eq!(
            (
                s.view(lion).item_charges(urn),
                s.view(lion).item_charges(vessel)
            ),
            (0, 2),
            "only Vessel charges in either slot order"
        );
    }
}

#[test]
fn bloodslinger_flight_is_visible_to_both_teams_and_recorded_for_replay() {
    let bs = item("item_bloodslinger");
    let inflictor = Inflictor::Item(bs);
    let (mut s, [chen, sven]) = TestServer::arena([
        Seat::rad(HeroId::CHEN).item(bs),
        Seat::dire(HeroId::SVEN).east(380),
    ])
    .with_replay_parity()
    .build();
    let target = s.view(sven).pos;
    let mark = s.checkpoint();
    s.hero(chen).use_item_on(bs, target);
    s.advance(0.27.s());
    s.events_for(chen)
        .since(mark)
        .item_uses()
        .item(bs)
        .assert_any();
    assert!(
        s.events_for(chen)
            .since(mark)
            .find(|e| matches!(e, EventKind::Landed { inflictor: of, .. } if *of == inflictor))
            .is_none()
    );
    let has_shot = |v: &WorldView| v.projectiles.iter().any(|p| p.inflictor == Some(inflictor));
    let live = [has_shot(&s.view_of(chen)), has_shot(&s.view_of(sven))];
    let shot_t = s.game_time();
    s.advance(0.85.s());
    assert!(
        s.events_for(sven)
            .since(mark)
            .find(|e| matches!(e, EventKind::Landed { inflictor: of, at, .. } if *of == inflictor && *at == target))
            .is_some()
    );
    let recorded = s
        .project_replay_views(Team::Radiant)
        .get(&shot_t)
        .is_some_and(has_shot);
    assert_eq!((live, recorded), ([true, true], true));
}

#[test]
fn bloodslinger_records_its_health_cost_as_self_hp_removal() {
    let bs = item("item_bloodslinger");
    let (mut s, [chen, sven]) = TestServer::arena([
        Seat::rad(HeroId::CHEN).item(bs),
        Seat::dire(HeroId::SVEN).east(380),
    ])
    .with_replay_parity()
    .build();
    let pos = s.view(sven).pos;
    let mark = s.checkpoint();
    s.hero(chen).use_item_on(bs, pos);
    s.advance(0.3.s());
    let is_cost = |e: &EventKind| {
        matches!(
            e,
            EventKind::Damaged {
                source: Some(src),
                target,
                amount: 100,
                kind: DamageKind::Pure,
                inflictor: Some(Inflictor::Item(used)),
                removal: true,
                ..
            } if src == target && *used == bs
        )
    };
    let live = s.events_for(chen).since(mark).find(is_cost).is_some();
    let recorded = s.replay_records().iter().any(|rec| {
        matches!(rec, ReplayRecord::Msg(ServerMsg::Spectate(full)) if full.events.iter().any(is_cost))
    });
    assert_eq!((live, recorded), (true, true));
}

#[test]
fn phylactery_and_caduceus_do_not_proc_when_blocked_by_linkens() {
    for (item_id, hero, level, ability) in [
        (
            ItemId::CADUCEUS,
            HeroId::LINA,
            15u8,
            AbilityId::LAGUNA_BLADE,
        ),
        (ItemId::PHYLACTERY, HeroId::LION, 7u8, AbilityId::MANA_DRAIN),
    ] {
        let (mut s, [caster, axe]) = TestServer::arena([
            Seat::rad(hero).level(level).max_abilities().item(item_id),
            Seat::dire(HeroId::AXE)
                .east(250)
                .level(level)
                .max_abilities()
                .item(ItemId::LINKENS_SPHERE),
        ])
        .passive()
        .build();

        let hp0 = s.view(axe).hp;
        s.measure(axe, |s| {
            s.hero(caster).cast_on(ability, axe).until_cast();
            s.wait_until(2.s(), "Linken's triggers on blocked spell", |s| {
                !s.view(axe).item_ready(ItemId::LINKENS_SPHERE)
            });
        })
        .damaged(axe)
        .by_item(item_id)
        .assert_none();
        assert!(s.view(caster).item_ready(item_id));
        assert_eq!(s.view(axe).hp, hp0);
    }
}

#[test]
fn urn_of_shadows_refuses_debuff_immune_enemy_without_spending_charge() {
    let (mut s, [lion, axe, cm]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .item(ItemId::URN_OF_SHADOWS),
        Seat::dire(HeroId::AXE)
            .at(offset(RIVER, 250, 0))
            .level(11)
            .max_abilities()
            .item("item_black_king_bar"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(offset(RIVER, 300, 100))
            .level(2),
    ])
    .preset(RulePreset::SoloMid)
    .seed(4)
    .build();

    s.hero(lion).destroy(cm);
    s.wait_death(cm);
    let charges_before = s.view(lion).item_charges(ItemId::URN_OF_SHADOWS);
    assert!(charges_before >= 1);

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);
    s.hero(lion)
        .try_use_item_on(ItemId::URN_OF_SHADOWS, axe)
        .allow_rejected();
    assert_eq!(
        s.view(lion).item_charges(ItemId::URN_OF_SHADOWS),
        charges_before
    );
}

#[test]
fn phylactery_does_not_proc_on_dual_point_unit_line_spells() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(15)
            .learn(AbilityId::EARTH_SPIKE, 4)
            .item(ItemId::PHYLACTERY)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(240).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(lion).cast_on(AbilityId::EARTH_SPIKE, axe);
    s.advance(0.7.s());

    // Unit-targeted Earth Spike does not trigger Phylactery: Axe stays at full 315 MS.
    s.observe(axe).move_speed.assert_eq(Fixed::from_int(315));
    s.observe(axe)
        .has_effect(EffectId::PHYLACTERY_SLOW)
        .assert_false();
}

/// Dota spends a Holy Locket charge on a living allied illusion.
#[test]
fn dotaoss_bug_holy_locket_can_spend_a_charge_on_an_allied_illusion() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [holder, ally]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_holy_locket").passive(),
        Seat::rad(HeroId::LINA)
            .east(130)
            .item("item_manta")
            .passive(),
    ])
    .build();
    s.hero(ally).use_item("item_manta").until_cast();
    s.advance(400.ms());
    let illusion = s.illusion(ally, 0);
    s.observe(holder)
        .item("item_holy_locket")
        .charges
        .assert_eq(1);
    s.hero(holder)
        .try_use_item_on("item_holy_locket", illusion)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(holder)
        .item("item_holy_locket")
        .charges
        .assert_eq(0);
}

/// Live 7029: Urn of Shadows and Essence Distiller damage debuffs ignore Status Resistance
/// (full 8.0s duration against Sange & Yasha, not shortened to 6.72s; `effect.rs:649,658`).
#[test]
fn urn_of_shadows_and_essence_distiller_ignore_status_resistance() {
    use dotaoss_testkit::arena_offset;

    let (mut s, [caster, foe, sac]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(10)
            .item("item_urn_of_shadows")
            .item("item_essence_distiller"),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA).at(arena_offset(300, 180)),
    ])
    .passive()
    .build();

    // Charge both items via enemy hero deaths.
    s.hero(sac).suicide();
    s.advance(200.ms());
    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_offset(300, 180)).suicide();
    s.advance(200.ms());

    // 1. Urn of Shadows (8.0s base; with 16% SR shortened would end at 6.72s).
    s.hero(caster)
        .use_item_on("item_urn_of_shadows", foe)
        .until_cast();
    s.advance(7.2.s());
    s.observe(foe)
        .has_effect(EffectId::URN_DAMAGE)
        .assert_true();

    // 2. Essence Distiller (8.0s base; with 16% SR shortened would end at 6.72s).
    s.hero(caster).refresh_hero(true, true);
    s.advance(1.2.s());
    s.hero(caster)
        .use_item_on("item_essence_distiller", foe)
        .until_cast();
    s.advance(7.2.s());
    s.observe(foe)
        .has_effect(EffectId::ESSENCE_DISTILLER_DAMAGE)
        .assert_true();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

fn charges_after_own_death(key: &str) -> u8 {
    let (mut s, [holder, foe]) = arena([
        Seat::rad(HeroId::LION).item(key),
        Seat::dire(HeroId::SVEN).east(200),
    ]);
    assert_eq!(s.view(holder).item_charges(key), 0, "control: empty");
    s.hero(foe).hit(holder, 100_000, DamageKind::Pure);
    s.wait_death(holder);
    s.advance(100.ms());
    s.hero(holder).respawn();
    s.advance(100.ms());
    s.view(holder).item_charges(key)
}

/// Live: an empty Vessel held one charge after its owner's death, by an enemy, a neutral, an ally
/// or himself, and a second one after the next. "Now always gains a charge when the owner dies".
#[test]
#[ignore = "pv3 RED: an empty Spirit Vessel gains two charges from its owner's death"]
fn empty_spirit_vessel_gains_one_charge_from_its_owners_death() {
    assert_eq!(charges_after_own_death("item_spirit_vessel"), 1);
}

/// Live: 0 to 1 by any killer, and none more while it holds one. "Gains one charge if the wearer
/// dies with an empty Essence Distiller".
#[test]
#[ignore = "pv3 RED: an empty Essence Distiller gains nothing from its owner's death"]
fn empty_essence_distiller_gains_a_charge_from_its_owners_death() {
    assert_eq!(charges_after_own_death("item_essence_distiller"), 1);
}

/// Live: a Vessel, a Distiller and an Urn of three heroes went from 0 to 2 at the same death. Each
/// tooltip keeps the charge to the closest item of its own kind.
#[test]
#[ignore = "pv3 RED: Spirit Vessel and Essence Distiller of two heroes contend for one charge"]
fn spirit_vessel_and_essence_distiller_of_two_allies_both_gain_charges() {
    let (mut s, [lion, lina, victim]) = arena([
        Seat::rad(HeroId::LION).item("item_spirit_vessel"),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .item("item_essence_distiller"),
        Seat::dire(HeroId::SVEN).east(400),
    ]);
    s.hero(lion).hit(victim, 100_000, DamageKind::Pure);
    s.wait_death(victim);
    s.advance(100.ms());
    let charges = [
        s.view(lion).item_charges("item_spirit_vessel"),
        s.view(lina).item_charges("item_essence_distiller"),
    ];
    assert_eq!(charges, [2, 2], "charges of the Vessel and the Distiller");
}

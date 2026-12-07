//! End-to-end causal tests for Bane.

use bota_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, TalentSlot, Team,
    UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, east, ms, offset, secs};

#[test]
fn bane_spawn_stats_and_ichor_of_nyctasha_innate() {
    let (mut s, [bane, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 500)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 420)),
        ])
        .build();

    let s1 = s.view(bane);
    assert_eq!(s1.attributes.strength, Fixed::from_int(23));
    assert_eq!(s1.attributes.agility, Fixed::from_int(23));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(23));
    assert_eq!(s1.move_speed, Fixed::from_int(305));
    s.hero(bane).hold();
    s.hero(foe).hold();
    s.hero(ally).hold();

    s.hero(bane)
        .level(7)
        .learn(Ab::ENFEEBLE, 4)
        .learn(Ab::BRAIN_SAP, 4);
    s.hero(bane).cast_on(Ab::ENFEEBLE, foe).until_cast();
    assert!(s.view(foe).has_effect(Ef::BANE_ENFEEBLE));
    assert_eq!(
        s.view(foe)
            .effect_stacks(Ef::BANE_ICHOR_DEBUFF)
            .unwrap_or(0),
        0
    );

    s.set_hp(foe, 1);
    s.hero(ally).attack(foe);
    s.wait_for_death(foe, secs(2.0));
    s.hero(foe).respawn();
    assert_eq!(s.view(foe).effect_stacks(Ef::BANE_ICHOR_DEBUFF), Some(1));
    assert_eq!(s.view(foe).status_resist, Fixed::ZERO);

    let creep = s.spawn_demo_lane_creep(
        bane,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 300),
    );
    s.hero(bane)
        .refresh_hero(true, true)
        .cast_on(Ab::ENFEEBLE, creep)
        .until_cast();
    assert!(s.unit_view(creep).has_effect(Ef::BANE_ENFEEBLE));
    assert_eq!(
        s.unit_view(creep)
            .effect_stacks(Ef::BANE_ICHOR_DEBUFF)
            .unwrap_or(0),
        0
    );
    assert!(s.is_alive(ally));
}

#[test]
fn enfeeble_damage_cast_range_reduction_dot_bkb_and_talents() {
    let (mut s, [bane, foe]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::PUDGE, 500);
    s.hero(bane).level(15).learn(Ab::ENFEEBLE, 4);
    s.hero(foe).level(7).learn(Ab::MEAT_HOOK, 4).hold();
    let dmg_before = s.view(foe).attack_damage;

    let mark = s.checkpoint();
    s.hero(bane).cast_on(Ab::ENFEEBLE, foe).until_cast();
    s.advance(secs(1.4));
    assert!(s.view(foe).has_effect(Ef::BANE_ENFEEBLE));
    assert!(
        (s.view(foe).attack_damage - dmg_before * 30 / 100).abs() <= 1,
        "Enfeeble reduces attack damage by 70%: before={dmg_before}, after={}",
        s.view(foe).attack_damage
    );
    let blows = s
        .events_for(bane)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::ENFEEBLE))
        .amounts();
    assert!(
        !blows.is_empty() && blows.iter().all(|&b| b == 30),
        "{blows:?}"
    );

    // Enfeeble -30% cast range (1300 -> 910) and L10L -50% (1300 -> 650) verified causally with Meat Hook.
    let hook_target = east(ARENA_WEST, 1600);
    s.hero(foe)
        .at(east(ARENA_WEST, 500))
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).cast_on(Ab::MEAT_HOOK, hook_target).until_cast();
    assert!(
        s.view(foe).pos.x > east(ARENA_WEST, 500).x,
        "Enfeebled Pudge (-30% -> 910u) must walk closer to hook 1100u away"
    );
    s.hero(bane)
        .talent(TalentSlot(0))
        .refresh_hero(true, true)
        .cast_on(Ab::ENFEEBLE, foe)
        .until_cast();
    s.advance(secs(1.6));
    s.hero(foe)
        .at(east(ARENA_WEST, 500))
        .refresh_hero(true, true)
        .hold();
    s.hero(foe)
        .cast_on(Ab::MEAT_HOOK, east(ARENA_WEST, 1300))
        .until_cast();
    assert!(
        s.view(foe).pos.x > east(ARENA_WEST, 500).x,
        "L10L Enfeebled Pudge (-50% -> 650u) must walk closer to hook 800u away"
    );

    // BKB suppresses Enfeeble damage & cast range reduction while active, then Enfeeble resumes after BKB ends.
    let (mut s2, [bane2, foe2]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::PUDGE, 500);
    s2.hero(bane2).level(7).learn(Ab::ENFEEBLE, 4).hold();
    s2.hero(foe2)
        .level(7)
        .learn(Ab::MEAT_HOOK, 4)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_completed()
        .hold();
    assert!(s2.view(foe2).is_debuff_immune());
    s2.advance(secs(5.5));
    let r_bkb = s2.view(foe2).ability(Ab::MEAT_HOOK).range.expect("range");
    let m_bkb = s2.checkpoint();
    s2.hero(bane2).cast_on(Ab::ENFEEBLE, foe2).until_cast();
    s2.advance(secs(1.2));
    assert!(s2.view(foe2).is_debuff_immune());
    assert!(s2.view(foe2).has_effect(Ef::BANE_ENFEEBLE));
    assert_eq!(s2.view(foe2).ability(Ab::MEAT_HOOK).range, Some(r_bkb));
    assert_eq!(
        s2.events_for(bane2)
            .since(m_bkb)
            .damaged(foe2)
            .by(Inflictor::Ability(Ab::ENFEEBLE))
            .total(),
        0
    );
    s2.wait_until(secs(3.5), "Enfeeble damages once BKB expires", |s| {
        !s.view(foe2).is_debuff_immune()
            && s.events_for(bane2)
                .since(m_bkb)
                .damaged(foe2)
                .by(Inflictor::Ability(Ab::ENFEEBLE))
                .total()
                > 0
    });
    // Enfeeble -30% cast range resumes after BKB expires (verified causally with Meat Hook at 1100u).
    let hook_start = s2.view(foe2).pos;
    s2.hero(foe2)
        .cast_on(Ab::MEAT_HOOK, east(hook_start, 1100))
        .until_cast();
    assert!(
        s2.view(foe2).pos.x > hook_start.x,
        "Enfeeble -30% cast range (910u) forces Pudge to walk closer to hook 1100u after BKB ends"
    );
}

#[test]
fn brain_sap_pure_damage_heal_bkb_pierce_shard_aoe_and_talents() {
    let (mut s, [bane, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 500)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 1500)),
        ])
        .build();
    s.hero(bane).level(25).learn(Ab::BRAIN_SAP, 4);
    s.set_hp(bane, 300);
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");

    let mark = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, foe).until_cast();
    assert_eq!(
        s.events_for(bane)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BRAIN_SAP))
            .amounts(),
        [300],
        "300 Pure damage through BKB"
    );
    assert_eq!(
        s.healed_on_by(bane, bane, Inflictor::Ability(Ab::BRAIN_SAP), mark),
        300
    );

    // L10R (+125 Brain Sap cast range -> 750) and L25R (+275 Brain Sap damage -> 575).
    s.hero(bane).talent(TalentSlot(1)).talent(TalentSlot(7));
    assert_eq!(s.view(bane).ability(Ab::BRAIN_SAP).range, Some(750));

    // Shard adds 550 AoE around primary target with 30% secondary heal.
    s.hero(bane).shard().refresh_hero(true, true);
    s.set_hp(bane, 200);
    s.hero(foe).set_pools(100, 100);
    let __v1 = s.view(foe).pos;
    s.hero(foe2).at(east(__v1, 200)).set_pools(100, 100);

    let mark2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, foe).until_cast();
    assert_eq!(
        s.events_for(bane)
            .since(mark2)
            .damaged(foe2)
            .by(Inflictor::Ability(Ab::BRAIN_SAP))
            .amounts(),
        [575]
    );
    let healed = s.healed_on_by(bane, bane, Inflictor::Ability(Ab::BRAIN_SAP), mark2);
    assert!(
        (healed - (575 + 172)).abs() <= 2,
        "Bane heals 575 + 30% of 575 (~747.5), got {healed}"
    );
}

#[test]
fn nightmare_invuln_sleep_end_caster_attack_and_transfer() {
    let (mut s, [bane, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 350)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, -300)),
        ])
        .build();
    s.hero(bane).level(7).learn(Ab::NIGHTMARE, 4);
    s.hero(ally).hold();

    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    assert_eq!(s.view(bane).ability_level(Ab::NIGHTMARE_END), Some(1));
    assert!(s.view(foe).has_effect(Ef::BANE_NIGHTMARE_INVULN));
    assert!(s.view(foe).has_effect(Ef::BANE_NIGHTMARE));

    s.wait_for_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN, secs(1.5));
    assert!(s.view(foe).has_effect(Ef::BANE_NIGHTMARE));

    // Bane attacks sleeping foe without waking or transferring Nightmare.
    let mark = s.checkpoint();
    s.hero(bane).attack(foe);
    s.wait_until(secs(2.0), "Bane damages sleeping foe", |s| {
        s.events_for(bane)
            .since(mark)
            .damaged(foe)
            .by_source_seat(bane)
            .total()
            > 0
    });
    assert!(s.view(foe).has_effect(Ef::BANE_NIGHTMARE));
    assert!(!s.view(bane).has_effect(Ef::BANE_NIGHTMARE));

    // Allied Sven attacks foe -> Nightmare transfers onto Sven.
    let __v1 = s.view(foe).pos;
    s.hero(ally).at(east(__v1, 100)).attack(foe);
    s.wait_for_effect(ally, Ef::BANE_NIGHTMARE, secs(2.0));
    assert!(!s.view(foe).has_effect(Ef::BANE_NIGHTMARE));

    // Nightmare End cancels active Nightmare immediately.
    s.hero(bane).cast(Ab::NIGHTMARE_END).until_cast();
    assert!(!s.view(ally).has_effect(Ef::BANE_NIGHTMARE));
}

#[test]
fn fiends_grip_channel_bkb_pierce_mana_drain_scepter_illusions_and_reset() {
    let (mut s, [bane, foe]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::PUDGE, 450);
    s.hero(bane).level(18).learn(Ab::FIENDS_GRIP, 3).scepter();
    s.hero(foe)
        .level(18)
        .learn(Ab::DISMEMBER, 3)
        .item("item_black_king_bar")
        .item(ItemId::HEART)
        .item("item_point_booster")
        .use_item("item_black_king_bar");
    s.hero(foe).set_pools(100, 50);
    let max_mana = s.view(foe).max_mana;
    let mana_before = s.view(foe).mana;

    let mark = s.checkpoint();
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, foe).until_cast();
    s.advance(secs(0.65));

    assert!(s.view(foe).has_effect(Ef::BANE_FIENDS_GRIP));
    let illusions = s.illusions_of(bane);
    assert_eq!(illusions.len(), 2, "Scepter spawns 2 gripping illusions");
    let blows = s
        .events_for(bane)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::FIENDS_GRIP))
        .amounts();
    assert_eq!(blows, [75, 75]);
    assert!(
        s.view(foe).mana < mana_before - max_mana * 3 / 100,
        "5% max mana drained per second"
    );

    // Bane moves away -> channel cancels on Bane, Scepter illusions keep gripping!
    s.hero(bane).move_to(east(ARENA_WEST, 300));
    s.advance(secs(0.8));
    assert!(s.view(foe).has_effect(Ef::BANE_FIENDS_GRIP));

    // Disabling one illusion destroys it immediately while the other keeps gripping.
    let (illu0, illu1) = (illusions[0], illusions[1]);
    let (mut s2, [b2, f2, stunner]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 450)),
            SeatSpec::dire(HeroId::VENGEFUL_SPIRIT).at(offset(ARENA_WEST, 200, 200)),
        ])
        .build();
    s2.hero(b2).level(18).learn(Ab::FIENDS_GRIP, 3).scepter();
    s2.hero(stunner).level(7).learn(Ab::MAGIC_MISSILE, 4);
    s2.hero(f2).item(ItemId::HEART);
    s2.hero(b2).cast_on(Ab::FIENDS_GRIP, f2).until_cast();
    s2.advance(ms(70));
    let i_list = s2.illusions_of(b2);
    assert_eq!(i_list.len(), 2);
    let ill0_pos = s2.unit_view(i_list[0]).pos;
    let b2_id_for_stunner = s2.view_of(stunner).seat_hero(b2).map(|u| u.id);
    let enemy_ill0 = s2
        .view_of(stunner)
        .units()
        .find(|u| {
            u.team == bota_proto::Team::Radiant
                && Some(u.id) != b2_id_for_stunner
                && bota_testkit::dist_units(u.pos, ill0_pos) <= 30
        })
        .expect("stunner sees gripping illusion")
        .id;
    s2.hero(stunner)
        .cast_on(Ab::MAGIC_MISSILE, enemy_ill0)
        .until_cast();
    s2.wait_until(secs(1.0), "stunned grip illusion dies", |s| {
        s.try_unit_view(i_list[0]).is_none()
    });
    assert!(s2.try_unit_view(i_list[1]).is_some());
    assert!(s2.view(f2).has_effect(Ef::BANE_FIENDS_GRIP));
    s2.hero(b2).reset_hero();
    assert!(s2.try_unit_view(i_list[1]).is_none());
    assert!(!s2.view(f2).has_effect(Ef::BANE_FIENDS_GRIP));

    // Reset hero on main scenario also cleans up illusions and grip; NIGHTMARE_END not learnable.
    let _ = (illu0, illu1);
    s.hero(bane).reset_hero();
    assert!(s.illusions_of(bane).is_empty());
    assert!(!s.view(foe).has_effect(Ef::BANE_FIENDS_GRIP));
    assert!(
        s.view(bane)
            .try_ability(Ab::NIGHTMARE_END)
            .is_none_or(|a| a.learnable == Some(false))
    );
}

#[test]
fn nightmare_reflects_in_reverse_and_lotus_dispels_sleep() {
    let mid = bota_proto::Vec2::from_ints(8192, 8192);
    let (mut s, [bane, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE).at(mid),
            SeatSpec::dire(HeroId::PUDGE).at(east(mid, 300)),
            SeatSpec::radiant(HeroId::SVEN).at(offset(mid, 0, 150)),
        ])
        .build();
    s.hero(bane).level(7).learn(Ab::NIGHTMARE, 4).hold();
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed()
        .hold();
    s.hero(ally).item(ItemId::LOTUS_ORB).hold();

    let (bane_start, foe_start) = (s.view(bane).pos, s.view(foe).pos);
    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.advance(secs(0.8));
    assert!(s.view(bane).has_effect(Ef::BANE_NIGHTMARE));
    assert!(s.view(bane).pos.x < bane_start.x);
    assert!(s.view(foe).pos.x > foe_start.x);

    s.wait_for_effect_end(bane, Ef::BANE_NIGHTMARE_INVULN, secs(1.5));
    s.hero(ally).use_item_on(ItemId::LOTUS_ORB, bane);
    s.wait_for_effect(bane, Ef::LOTUS_ORB_ACTIVE, secs(1.5));
    assert!(!s.view(bane).has_effect(Ef::BANE_NIGHTMARE));
    assert!(!s.view(bane).has_effect(Ef::BANE_NIGHTMARE_INVULN));
}

#[test]
fn nightmare_self_cast_and_alt_cast_honor_allied_immunity() {
    let (mut s, [bane, _foe]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::PUDGE, 350);
    s.hero(bane).level(7).learn(Ab::NIGHTMARE, 4);
    let start = s.view(bane).pos;

    s.hero(bane).toggle_auto(Ab::NIGHTMARE);
    s.hero(bane).cast_on(Ab::NIGHTMARE, bane).until_cast();
    s.advance(secs(0.3));
    assert!(s.view(bane).has_effect(Ef::BANE_NIGHTMARE));
    assert_eq!(s.view(bane).pos, start);

    s.hero(bane).cast(Ab::NIGHTMARE_END).until_cast();
    s.hero(bane)
        .refresh_hero(true, true)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.hero(bane)
        .try_cast_on(Ab::NIGHTMARE, bane)
        .expect_any_rejected();
    assert!(!s.view(bane).has_effect(Ef::BANE_NIGHTMARE));
}

#[test]
fn reflected_fiends_grip_pulses_and_releases_on_move() {
    let (mut s, [bane, foe]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::PUDGE, 350);
    s.hero(bane).level(18).learn(Ab::FIENDS_GRIP, 3);
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);

    let mark = s.checkpoint();
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, foe).until_cast();
    s.advance(secs(0.65));
    assert!(s.view(bane).has_effect(Ef::BANE_FIENDS_GRIP));
    assert!(!s.view(foe).has_effect(Ef::BANE_FIENDS_GRIP));
    assert!(s.view(foe).is_channeling());
    assert_eq!(
        s.events_for(bane)
            .since(mark)
            .damaged(bane)
            .by(Inflictor::Ability(Ab::FIENDS_GRIP))
            .amounts(),
        [75, 75]
    );

    let __v1 = s.view(foe).pos;
    s.hero(foe).move_to(east(__v1, 200));
    s.wait_for_effect_end(bane, Ef::BANE_FIENDS_GRIP, secs(0.5));
}

#[test]
fn nightmare_survives_caster_death_and_reincarnation_until_full_teardown() {
    for lifecycle in ["death", "aegis", "reset"] {
        let (mut s, [bane, foe]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::PUDGE, 350);
        s.hero(bane).level(7).learn(Ab::NIGHTMARE, 4);
        if lifecycle == "aegis" {
            s.hero(bane).item(ItemId::AEGIS);
        }
        s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
        assert!(s.view(foe).has_effect(Ef::BANE_NIGHTMARE));
        assert!(s.view(foe).has_effect(Ef::BANE_NIGHTMARE_INVULN));

        match lifecycle {
            "reset" => {
                s.hero(bane).reset_hero();
            }
            _ => {
                s.hero(bane).suicide();
                s.wait_until(secs(1.0), "Bane dies or reincarnates", |s| {
                    !s.is_alive(bane) || s.player(bane).is_reincarnating()
                });
                assert_eq!(s.player(bane).is_reincarnating(), lifecycle == "aegis");
            }
        }
        let alive_after = matches!(lifecycle, "death" | "aegis");
        assert_eq!(
            s.view(foe).has_effect(Ef::BANE_NIGHTMARE),
            alive_after,
            "{lifecycle}"
        );
        assert_eq!(
            s.view(foe).has_effect(Ef::BANE_NIGHTMARE_INVULN),
            alive_after,
            "{lifecycle}"
        );
    }
}

#[test]
fn brain_sap_reaches_roshan_without_awarding_terror() {
    let (mut s, [bane, _foe]) = TestServer::builder()
        .arena_defaults()
        .rule(|r| r.objectives = bota_proto::ObjectiveSet::of(bota_proto::ObjectiveKind::Roshan))
        .seats([
            SeatSpec::radiant(HeroId::BANE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 500)),
        ])
        .build();
    let (roshan, roshan_pos) = s.find_roshan_in_pit(bane);
    s.hero(bane)
        .level(7)
        .learn(Ab::BRAIN_SAP, 4)
        .at(east(roshan_pos, -300));

    let m_blk = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, roshan).until_cast();
    assert_eq!(
        s.events_for(bane)
            .since(m_blk)
            .damaged_unit(roshan.id())
            .by(Inflictor::Ability(Ab::BRAIN_SAP))
            .total(),
        0,
        "first Brain Sap blocked by Spell Block"
    );

    let mark = s.checkpoint();
    s.hero(bane)
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, roshan)
        .until_cast();
    assert_eq!(
        s.events_for(bane)
            .since(mark)
            .damaged_unit(roshan.id())
            .by(Inflictor::Ability(Ab::BRAIN_SAP))
            .amounts(),
        [300]
    );
    assert_eq!(
        s.unit_view(roshan)
            .effect_stacks(Ef::BANE_ICHOR_DEBUFF)
            .unwrap_or(0),
        0
    );
}

#[test]
fn linkens_absorbs_the_return_grip_without_ending_the_original_channel() {
    let (mut s, [bane, foe]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::PUDGE, 350);
    s.hero(bane)
        .level(18)
        .learn(Ab::FIENDS_GRIP, 3)
        .item(ItemId::LINKENS_SPHERE);
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);

    s.hero(bane).cast_on(Ab::FIENDS_GRIP, foe).until_cast();
    s.advance(secs(0.5));
    assert!(s.view(bane).is_channeling());
    assert!(s.view(foe).has_effect(Ef::BANE_FIENDS_GRIP));
    assert!(!s.view(bane).has_effect(Ef::BANE_FIENDS_GRIP));
    assert!(!s.view(bane).item_ready(ItemId::LINKENS_SPHERE));
}

#[test]
fn tower_attack_wakes_the_victim_without_transferring_nightmare() {
    let (mut s, [bane, foe]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::PUDGE, 350);
    let tower = s.tower(bane, Team::Radiant, 1, 1);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(bane)
        .level(7)
        .learn(Ab::NIGHTMARE, 4)
        .at(offset(tower_pos, -200, -350))
        .hold();
    s.hero(foe).at(offset(tower_pos, 0, -350)).hold();

    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_for_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN, secs(1.5));
    assert!(s.view(foe).has_effect(Ef::BANE_NIGHTMARE));

    let mark = s.checkpoint();
    s.wait_until(secs(3.0), "tower hits sleeping enemy", |s| {
        s.events_for(bane)
            .since(mark)
            .damaged(foe)
            .by_source(tower.id())
            .total()
            > 0
    });
    assert!(!s.view(foe).has_effect(Ef::BANE_NIGHTMARE));
    assert!(!s.unit_view(tower).has_effect(Ef::BANE_NIGHTMARE));
    assert_eq!(s.unit_view(tower).pos, tower_pos);
}

#[test]
fn terror_extends_grip_only_when_the_victim_lacks_debuff_immunity() {
    let grip_dur = |immune: bool, stacks: usize| {
        let (mut s, [bane, foe]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::PUDGE, 350);
        s.hero(bane)
            .level(18)
            .learn(Ab::ENFEEBLE, 4)
            .learn(Ab::FIENDS_GRIP, 3);
        for _ in 0..stacks {
            s.hero(bane)
                .refresh_hero(true, true)
                .cast_on(Ab::ENFEEBLE, foe)
                .until_cast();
            s.hero(foe).suicide();
            s.wait_for_death(foe, secs(1.0));
            s.hero(foe).respawn().at(east(ARENA_WEST, 350));
        }
        assert_eq!(
            s.view(foe)
                .effect_stacks(Ef::BANE_ICHOR_DEBUFF)
                .unwrap_or(0) as usize,
            stacks
        );
        if immune {
            s.hero(foe)
                .item("item_black_king_bar")
                .use_item("item_black_king_bar");
            assert!(s.view(foe).is_debuff_immune());
        }
        s.hero(bane)
            .refresh_hero(true, true)
            .cast_on(Ab::FIENDS_GRIP, foe)
            .until_cast();
        s.ticks_to_dur(
            s.view(foe)
                .effect(Ef::BANE_FIENDS_GRIP)
                .expect("Grip pierces immunity")
                .ticks_total
                .expect("timed"),
        )
    };
    assert!(grip_dur(false, 6) > grip_dur(false, 0));
    assert_eq!(grip_dur(true, 6), grip_dur(true, 0));
}

#[test]
fn bane_and_the_drafter_can_hit_the_drafted_nightmare_without_transferring_it() {
    let (mut s, [axe, foe, bane]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            bota_proto::DraftedKit::new(
                bota_proto::SlotId(0),
                vec![
                    Ab::NIGHTMARE,
                    Ab::BERSERKERS_CALL,
                    Ab::BATTLE_HUNGER,
                    Ab::CULLING_BLADE,
                ],
            ),
            bota_proto::DraftedKit::new(
                bota_proto::SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
            bota_proto::DraftedKit::new(
                bota_proto::SlotId(2),
                vec![Ab::ENFEEBLE, Ab::BRAIN_SAP, Ab::STORM_BOLT, Ab::FIENDS_GRIP],
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 300)),
            SeatSpec::radiant(HeroId::BANE).at(east(ARENA_WEST, 100)),
        ])
        .build();
    s.hero(axe).level(7).learn(Ab::NIGHTMARE, 4).hold();
    s.hero(foe).hold();
    s.hero(bane).hold();

    s.hero(axe).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_for_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN, secs(1.5));

    for attacker in [axe, bane] {
        let mark = s.checkpoint();
        s.hero(attacker).attack(foe);
        s.wait_until(secs(2.5), "attacker hits nightmared foe", |s| {
            s.events_for(axe)
                .since(mark)
                .damaged(foe)
                .by_source_seat(attacker)
                .total()
                > 0
        });
        s.hero(attacker).hold();
        assert!(s.view(foe).has_effect(Ef::BANE_NIGHTMARE));
        assert!(!s.view(attacker).has_effect(Ef::BANE_NIGHTMARE));
    }
}

#[test]
fn nightmare_transfer_uses_base_duration_despite_prior_victims_status_resistance() {
    let (mut s, [bane, ursa, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::URSA).at(east(ARENA_WEST, 350)),
            SeatSpec::radiant(HeroId::LINA).at(east(ARENA_WEST, 200)),
        ])
        .build();
    s.hero(bane).level(7).learn(Ab::NIGHTMARE, 1).hold();
    s.hero(ursa)
        .level(6)
        .learn(Ab::URSA_ENRAGE, 1)
        .cast(Ab::URSA_ENRAGE)
        .until_cast();
    s.hero(ally).hold();
    assert_eq!(s.view(ursa).status_resist, Fixed::from_ratio(1, 2));

    s.hero(bane).cast_on(Ab::NIGHTMARE, ursa).until_cast();
    let initial_dur = s.ticks_to_dur(
        s.view(ursa)
            .effect(Ef::BANE_NIGHTMARE)
            .expect("initial Nightmare")
            .ticks_total
            .expect("timed"),
    );
    assert!(
        (initial_dur.as_secs_f64() - 1.5).abs() < 0.1,
        "50% status resist halves rank-1 3.0s Nightmare to 1.5s, got {initial_dur:?}"
    );

    s.wait_for_effect_end(ursa, Ef::BANE_NIGHTMARE_INVULN, secs(1.2));
    s.hero(ally).attack(ursa);
    s.wait_for_effect(ally, Ef::BANE_NIGHTMARE, secs(1.0));
    let transferred_dur = s.ticks_to_dur(
        s.view(ally)
            .effect(Ef::BANE_NIGHTMARE)
            .expect("transferred Nightmare")
            .ticks_total
            .expect("timed"),
    );
    assert!(
        (transferred_dur.as_secs_f64() - 3.0).abs() < 0.1,
        "transferred Nightmare uses full rank-1 base duration 3.0s, got {transferred_dur:?}"
    );
}

#[test]
fn bane_enfeeble_application_damage_and_lethal_brain_sap_team_replay() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::DamageKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ServerMsg;
    use bota_proto::SlotId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_replay::project::TeamProjector;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Bane Enfeeble deals first 12 Pure damage on application.
    let (mut sb, [bane, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA)
                .learn(Ab::ENFEEBLE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(240)),
        ])
        .build();
    let m = sb.checkpoint();
    sb.hero(bane)
        .cast_on(Ab::ENFEEBLE, axe)
        .until_effect(axe, Ef::BANE_ENFEEBLE);
    assert_eq!(
        sb.events_for(bane)
            .since(m)
            .damaged(axe)
            .by(Inflictor::Ability(Ab::ENFEEBLE))
            .total(),
        12,
        "R1 Enfeeble deals 12 pure on application"
    );

    // 2. Lethal Brain Sap damage reported live and on death tick in victim's team replay.
    let (mut sl, [banel, axel]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA)
                .learn(Ab::BRAIN_SAP, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(240)),
        ])
        .build();
    sl.hero(axel).set_pools(1, 100);
    let axe_id = sl.view(axel).id;
    let ml = sl.checkpoint();
    sl.hero(banel).cast_on(Ab::BRAIN_SAP, axel).until_cast();
    sl.wait_until(secs(1.0), "Brain Sap kills Axe", |s| {
        s.player(axel).deaths == 1
    });
    let live: Vec<i32> = sl
        .events_for(axel)
        .since(ml)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                kind: DamageKind::Pure,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::BRAIN_SAP)),
                ..
            } if target == axe_id && amount > 0 => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(live.len(), 1);
    let mut projector = TeamProjector::new(Team::Dire);
    let mut replay_axe = None;
    let mut replay_dmg = Vec::new();
    for rec in sl.replay_records() {
        match projector.project_record(&rec) {
            Some(ServerMsg::Snapshot { view }) => {
                replay_axe = view.player(SlotId(1)).and_then(|p| p.unit).or(replay_axe);
            }
            Some(ServerMsg::Events { events, .. })
                if events.iter().any(
                    |e| matches!(e, EventKind::Died { unit, .. } if Some(*unit) == replay_axe),
                ) =>
            {
                for e in events {
                    if let EventKind::Damaged {
                        target,
                        kind: DamageKind::Pure,
                        amount,
                        inflictor: Some(Inflictor::Ability(Ab::BRAIN_SAP)),
                        ..
                    } = e
                        && Some(target) == replay_axe
                        && amount > 0
                    {
                        replay_dmg.push(amount);
                    }
                }
            }
            _ => {}
        }
    }
    assert_eq!(
        replay_dmg, live,
        "Dire team replay preserves lethal Brain Sap damage on death tick"
    );
}

#[test]
fn bane_fiends_grip_first_damage_occurs_on_cast_tick() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;

    let (mut s, [bane, lina]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::LINA, 250);
    s.hero(bane).level(18).max_abilities().refresh();
    let mark = s.checkpoint();
    s.hero(bane)
        .cast_on(AbilityId::FIENDS_GRIP, lina)
        .until_effect(lina, EffectId::BANE_FIENDS_GRIP);
    s.events_for(lina)
        .since(mark)
        .damaged(lina)
        .by(Inflictor::Ability(AbilityId::FIENDS_GRIP))
        .assert_any();
}

#[test]
fn bane_nightmare_keeps_affecting_target_after_caster_death() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;

    let (mut s, [bane, lina]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::LINA, 250);
    s.hero(bane)
        .learn(AbilityId::NIGHTMARE, 1)
        .cast_on(AbilityId::NIGHTMARE, lina)
        .until_effect(lina, EffectId::BANE_NIGHTMARE);
    s.hero(bane).suicide();
    assert!(!s.is_alive(bane));
    assert!(s.view(lina).has_effect(EffectId::BANE_NIGHTMARE));
}

#[test]
fn bane_nightmare_transfers_full_duration_to_attacking_hero() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::assert_duration_approx;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [bane, lina, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA_WEST)
                .learn(AbilityId::NIGHTMARE, 1),
            SeatSpec::radiant(HeroId::LINA).at(Vec2::from_ints(8560, 5150)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[bane, sven], secs(15.0));
    s.hero(lina).hold();

    s.hero(bane)
        .cast_on(AbilityId::NIGHTMARE, sven)
        .until_cast();
    s.wait_for_effect(sven, EffectId::BANE_NIGHTMARE, secs(1.0));
    s.advance(secs(1.1));

    s.hero(lina).attack(sven);
    s.wait_for_effect(lina, EffectId::BANE_NIGHTMARE, secs(1.5));
    assert!(!s.view(sven).has_effect(EffectId::BANE_NIGHTMARE));
    let total = s
        .view(lina)
        .effect_duration(EffectId::BANE_NIGHTMARE)
        .expect("transferred Nightmare duration");
    assert_duration_approx(
        total,
        secs(3.0),
        ms(50),
        "rank-1 Nightmare transfers with full 3.0s duration",
    );
}

/// S09-30: Reflected vector-targeted Bane Nightmare reverses the initial cast vector (North -> South).
#[test]
fn reflected_bane_nightmare_reverses_initial_cast_vector() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let bane_spot = Vec2::from_ints(8000, 8000);
    let axe_spot = Vec2::from_ints(8300, 8000);
    let (mut s, [bane, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(bane_spot)
                .level(7)
                .learn(AbilityId::NIGHTMARE, 4),
            SeatSpec::dire(HeroId::AXE)
                .at(axe_spot)
                .item("item_lotus_orb"),
        ])
        .build();
    s.hold_and_disarm_all(&[bane, axe], secs(15.0));

    s.hero(axe).use_item_on("item_lotus_orb", axe).until_cast();
    s.wait_for_effect(axe, EffectId(210), secs(1.0));

    let bane_start = s.view(bane).pos;
    let axe_pos = s.view(axe).pos;
    s.hero(bane)
        .cast_vector(AbilityId::NIGHTMARE, axe, axe_pos + Vec2::from_ints(0, 200))
        .until_cast();
    s.wait_for_effect(bane, EffectId::BANE_NIGHTMARE, secs(1.0));
    s.advance(secs(2.0));

    let delta = s.view(bane).pos - bane_start;
    assert!(
        delta.y < Fixed::from_int(-200) && delta.x.abs() < Fixed::from_int(10),
        "reflected North Nightmare must sleepwalk Bane strictly South (-Y), got delta={delta:?}"
    );
}

#[test]
fn bane_nightmare_disables_target_vision() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [bane, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA)
                .learn(Ab::NIGHTMARE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
        ])
        .build();
    assert!(s.view_of(axe).units().any(|u| u.hero == Some(HeroId::BANE)));
    s.hero(bane)
        .cast_on(Ab::NIGHTMARE, axe)
        .until_effect(axe, Ef::BANE_NIGHTMARE);
    s.hero(bane).move_to(arena_east(-200));
    s.advance(secs(1.9));
    assert!(s.view(axe).has_effect(Ef::BANE_NIGHTMARE));
    assert_eq!(s.view(axe).vision_radius, Some(Fixed::ZERO));
    assert!(
        s.view_of(axe).units().all(|u| u.hero != Some(HeroId::BANE)),
        "Nightmared hero cannot see Bane"
    );
}

#[test]
fn bane_scepter_fiends_grip_illusions_interrupted_by_silence() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [bane, axe, silencer]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA)
                .level(6)
                .learn(Ab::FIENDS_GRIP, 1)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
            SeatSpec::dire(HeroId::SILENCER)
                .at(arena_east(500))
                .level(6)
                .learn(Ab::GLOBAL_SILENCE, 1),
        ])
        .build();
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, axe)
        .until_effect(axe, Ef::BANE_FIENDS_GRIP);
    let grip_ills = s
        .view_of(bane)
        .units()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::BANE) && u.is_illusion)
        .count();
    assert_eq!(grip_ills, 2, "Scepter spawns 2 Fiend's Grip illusions");

    s.hero(bane).stop();
    s.advance(ms(200));
    assert!(
        s.view(axe).has_effect(Ef::BANE_FIENDS_GRIP),
        "Scepter illusions keep holding Fiend's Grip"
    );
    s.hero(silencer).cast(Ab::GLOBAL_SILENCE).until_cast();
    s.advance(ms(700));
    assert!(
        !s.view(axe).has_effect(Ef::BANE_FIENDS_GRIP),
        "Global Silence interrupts Scepter Fiend's Grip illusions"
    );
}

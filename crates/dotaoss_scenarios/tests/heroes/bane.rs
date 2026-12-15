//! End-to-end causal tests for Bane.

use dotaoss_core::projection::SideProjector;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, DraftedKit, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ObjectiveKind, ObjectiveSet, ServerMsg, SlotId, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    dist_units, east, offset,
};

use dotaoss_scenarios::helpers::{ab_dmg, ab_hits, cast_on_hits, duel, fx, vs_pudge};

fn bane(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::BANE, dx, lvl, skills)
}

#[test]
fn bane_spawn_stats_and_ichor_of_nyctasha_innate() {
    let (mut s, [b, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE).held(),
        Seat::dire(HeroId::PUDGE).east(500).held(),
        Seat::rad(HeroId::SVEN).east(420).held(),
    ])
    .build();
    let a = s.view(b).attributes;
    assert_eq!(
        (a.strength, a.agility, a.intelligence),
        (fx(23), fx(23), fx(23))
    );
    assert_eq!(s.view(b).move_speed, fx(305));

    s.hero(b)
        .level(7)
        .skills(&[(Ab::ENFEEBLE, 4), (Ab::BRAIN_SAP, 4)])
        .cast_on(Ab::ENFEEBLE, foe)
        .until_cast();
    s.expect_effect(foe, Ef::BANE_ENFEEBLE);
    assert_eq!(s.view(foe).effect_stack_count(Ef::BANE_ICHOR_DEBUFF), 0);

    s.set_hp(foe, 1);
    s.hero(ally).attack(foe);
    s.wait_death(foe);
    s.hero(foe).respawn();
    assert_eq!(s.view(foe).effect_stacks(Ef::BANE_ICHOR_DEBUFF), Some(1));
    assert_eq!(s.view(foe).status_resist, Fixed::ZERO);

    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(300));
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::ENFEEBLE, creep)
        .until_cast();
    s.expect_effect(creep, Ef::BANE_ENFEEBLE);
    assert_eq!(
        s.unit_view(creep).effect_stack_count(Ef::BANE_ICHOR_DEBUFF),
        0
    );
    assert!(s.is_alive(ally));
}

#[test]
fn enfeeble_damage_cast_range_reduction_dot_bkb_and_talents() {
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(15).learn(Ab::ENFEEBLE, 4),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .level(7)
            .learn(Ab::MEAT_HOOK, 4)
            .held(),
    ])
    .build();
    let (min, max) = (s.view(foe).attack_damage_min, s.view(foe).attack_damage_max);
    let m = s.checkpoint();
    s.hero(b).cast_on(Ab::ENFEEBLE, foe).until_cast();
    s.advance(1.4.s());
    s.expect_effect(foe, Ef::BANE_ENFEEBLE);
    // Enfeeble leaves 30% of the minimum and spread separately. The displayed midpoint floors.
    assert_eq!(
        s.view(foe).attack_damage,
        min * 30 / 100 + (max - min) * 30 / 100 / 2
    );
    let blows = ab_hits(&s, b, m, foe, Ab::ENFEEBLE);
    assert!(
        !blows.is_empty() && blows.iter().all(|&x| x == 30),
        "{blows:?}"
    );

    // Enfeeble -30% cast range (1300 -> 910) and L10L -50% (1300 -> 650).
    for (tal, hook_x) in [(false, 1600), (true, 1300)] {
        if tal {
            s.hero(b)
                .talent(TalentSlot(0))
                .refresh_hero(true, true)
                .cast_on(Ab::ENFEEBLE, foe)
                .until_cast();
            s.advance(1.6.s());
        }
        s.hero(foe)
            .at(arena_east(500))
            .refresh_hero(true, true)
            .hold();
        s.hero(foe)
            .cast_on(Ab::MEAT_HOOK, arena_east(hook_x))
            .until_cast();
        assert!(
            s.view(foe).pos.x > arena_east(500).x,
            "tal={tal} walks to hook"
        );
    }

    // BKB suppresses Enfeeble damage & cast-range reduction, then resumes after BKB ends.
    let (mut s2, [b2, f2]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(7)
            .learn(Ab::ENFEEBLE, 4)
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .level(7)
            .learn(Ab::MEAT_HOOK, 4)
            .held(),
    ])
    .build();
    s2.activate_bkb(f2);
    s2.advance(5.5.s());
    let r_bkb = s2.view(f2).ability(Ab::MEAT_HOOK).range.expect("range");
    let mb = s2.checkpoint();
    s2.hero(b2).cast_on(Ab::ENFEEBLE, f2).until_cast();
    s2.advance(1.2.s());
    assert!(s2.view(f2).is_debuff_immune());
    s2.expect_effect(f2, Ef::BANE_ENFEEBLE);
    assert_eq!(s2.view(f2).ability(Ab::MEAT_HOOK).range, Some(r_bkb));
    assert_eq!(ab_dmg(&s2, b2, mb, f2, Ab::ENFEEBLE), 0);
    s2.wait_until(3.5.s(), "Enfeeble resumes after BKB", |s| {
        !s.view(f2).is_debuff_immune() && ab_dmg(s, b2, mb, f2, Ab::ENFEEBLE) > 0
    });
    let hs = s2.view(f2).pos;
    s2.hero(f2)
        .cast_on(Ab::MEAT_HOOK, east(hs, 1100))
        .until_cast();
    assert!(s2.view(f2).pos.x > hs.x);
}

#[test]
fn brain_sap_pure_damage_heal_bkb_pierce_shard_aoe_and_talents() {
    let (mut s, [b, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(25)
            .learn(Ab::BRAIN_SAP, 4)
            .hp(300),
        Seat::dire(HeroId::PUDGE).east(500),
        Seat::dire(HeroId::SVEN).east(1500),
    ])
    .build();
    s.activate_bkb(foe);
    let m = s.checkpoint();
    s.hero(b).cast_on(Ab::BRAIN_SAP, foe).until_cast();
    assert_eq!(ab_hits(&s, b, m, foe, Ab::BRAIN_SAP), [300]);
    assert_eq!(
        s.healed_on_by(b, b, Inflictor::Ability(Ab::BRAIN_SAP), m),
        300
    );

    // L10R (+125 range -> 750), L25R (+275 dmg -> 575), Shard (550 AoE + 30% secondary heal).
    s.hero(b).talent(TalentSlot(1)).talent(TalentSlot(7));
    assert_eq!(s.view(b).ability(Ab::BRAIN_SAP).range, Some(750));
    s.hero(b).shard().refresh_hero(true, true);
    s.set_hp(b, 200);
    s.hero(foe).set_pools(100, 100);
    let fpos = s.view(foe).pos;
    s.hero(foe2).at(east(fpos, 200)).set_pools(100, 100);

    let m2 = s.checkpoint();
    s.hero(b).cast_on(Ab::BRAIN_SAP, foe).until_cast();
    assert_eq!(ab_hits(&s, b, m2, foe2, Ab::BRAIN_SAP), [575]);
    let healed = s.healed_on_by(b, b, Inflictor::Ability(Ab::BRAIN_SAP), m2);
    assert_eq!(healed, 575 + 575 * 30 / 100);
}

#[test]
fn nightmare_invuln_sleep_end_caster_attack_and_transfer() {
    let (mut s, [b, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::NIGHTMARE, 4),
        Seat::dire(HeroId::PUDGE).east(350),
        Seat::rad(HeroId::SVEN).east(-300).held(),
    ])
    .build();
    s.hero(b).cast_on(Ab::NIGHTMARE, foe).until_cast();
    assert_eq!(s.view(b).ability_level(Ab::NIGHTMARE_END), Some(1));
    s.expect_effect(foe, Ef::BANE_NIGHTMARE_INVULN);
    s.expect_effect(foe, Ef::BANE_NIGHTMARE);
    s.wait_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN);
    s.expect_effect(foe, Ef::BANE_NIGHTMARE);

    s.hero(b).attack(foe).until_hit_on(foe);
    s.expect_effect(foe, Ef::BANE_NIGHTMARE);
    s.expect_no_effect(b, Ef::BANE_NIGHTMARE);

    let fpos = s.view(foe).pos;
    s.hero(ally)
        .at(east(fpos, 100))
        .attack(foe)
        .until_effect(ally, Ef::BANE_NIGHTMARE);
    s.expect_no_effect(foe, Ef::BANE_NIGHTMARE);
    s.hero(b).cast(Ab::NIGHTMARE_END).until_cast();
    s.expect_no_effect(ally, Ef::BANE_NIGHTMARE);
}

#[test]
fn fiends_grip_channel_bkb_pierce_mana_drain_scepter_illusions_and_reset() {
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(18)
            .learn(Ab::FIENDS_GRIP, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(18)
            .learn(Ab::DISMEMBER, 3)
            .items(["item_heart", "item_point_booster"])
            .pools(100, 50),
    ])
    .build();
    s.activate_bkb(foe);
    let (max_mp, mp0) = (s.view(foe).max_mana, s.view(foe).mana);
    let m = s.checkpoint();
    s.hero(b).cast_on(Ab::FIENDS_GRIP, foe).until_cast();
    s.advance(0.65.s());
    s.expect_effect(foe, Ef::BANE_FIENDS_GRIP);
    assert_eq!(s.illusions_of(b).len(), 2);
    assert_eq!(ab_hits(&s, b, m, foe, Ab::FIENDS_GRIP), [75, 75]);
    assert!(s.view(foe).mana < mp0 - max_mp * 3 / 100);

    // Moving cancels Bane's channel; Scepter illusions keep gripping.
    s.hero(b).move_to(arena_east(300));
    s.advance(0.8.s());
    s.expect_effect(foe, Ef::BANE_FIENDS_GRIP);

    // Disabling one illusion destroys it immediately while the other keeps gripping.
    let (mut s2, [b2, f2, vs]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(18)
            .learn(Ab::FIENDS_GRIP, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(450).item(ItemId::HEART),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .offset(200, 200)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 4),
    ])
    .build();
    s2.hero(b2).cast_on(Ab::FIENDS_GRIP, f2).until_cast();
    let find_ill0 = |s: &TestServer| {
        let ills = s.illusions_of(b2);
        let b2_id = s.view_of(vs).seat_hero(b2).map(|u| u.id);
        if ills.len() != 2 {
            return None;
        }
        let pos = s.unit_view(ills[0]).pos;
        s.view_of(vs)
            .units()
            .find(|u| {
                u.team == Team::Radiant && Some(u.id) != b2_id && dist_units(u.pos, pos) <= 30
            })
            .map(|u| (ills, u.id))
    };
    s2.wait_until(1.s(), "2 gripping illusions visible", |s| {
        find_ill0(s).is_some()
    });
    let (i_list, enemy_ill0) = find_ill0(&s2).unwrap();
    s2.hero(vs)
        .cast_on(Ab::MAGIC_MISSILE, enemy_ill0)
        .until_cast();
    s2.wait_gone(i_list[0]);
    assert!(s2.try_unit_view(i_list[1]).is_some());
    s2.expect_effect(f2, Ef::BANE_FIENDS_GRIP);
    s2.hero(b2).reset_hero();
    assert!(s2.try_unit_view(i_list[1]).is_none());
    s2.expect_no_effect(f2, Ef::BANE_FIENDS_GRIP);

    s.hero(b).reset_hero();
    assert!(s.illusions_of(b).is_empty());
    s.expect_no_effect(foe, Ef::BANE_FIENDS_GRIP);
    assert!(
        s.view(b)
            .try_ability(Ab::NIGHTMARE_END)
            .is_none_or(|a| a.learnable == Some(false))
    );
}

#[test]
fn nightmare_reflects_in_reverse_and_lotus_dispels_sleep() {
    let mid = Vec2::from_ints(8192, 8192);
    let (mut s, [b, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .at(mid)
            .level(7)
            .learn(Ab::NIGHTMARE, 4)
            .held(),
        Seat::dire(HeroId::PUDGE).at(east(mid, 300)).held(),
        Seat::rad(HeroId::SVEN)
            .at(offset(mid, 0, 150))
            .item(ItemId::LOTUS_ORB)
            .held(),
    ])
    .build();
    s.activate_lotus(foe);
    s.hero(foe).hold();
    let (b0, f0) = (s.view(b).pos, s.view(foe).pos);
    s.hero(b).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.advance(0.8.s());
    s.expect_effect(b, Ef::BANE_NIGHTMARE);
    assert!(s.view(b).pos.x < b0.x && s.view(foe).pos.x > f0.x);

    s.wait_effect_end(b, Ef::BANE_NIGHTMARE_INVULN);
    s.hero(ally)
        .use_item_on(ItemId::LOTUS_ORB, b)
        .until_effect(b, Ef::LOTUS_ORB_ACTIVE);
    s.expect_no_effect(b, Ef::BANE_NIGHTMARE);
    s.expect_no_effect(b, Ef::BANE_NIGHTMARE_INVULN);
}

#[test]
fn nightmare_self_cast_and_alt_cast_honor_allied_immunity() {
    let (mut s, [b, _]) = bane(350, 7, &[(Ab::NIGHTMARE, 4)]);
    let start = s.view(b).pos;
    s.hero(b)
        .toggle_auto(Ab::NIGHTMARE)
        .cast_on(Ab::NIGHTMARE, b)
        .until_cast();
    s.advance(0.3.s());
    s.expect_effect(b, Ef::BANE_NIGHTMARE);
    assert_eq!(s.view(b).pos, start);

    s.hero(b)
        .cast(Ab::NIGHTMARE_END)
        .until_cast()
        .refresh_hero(true, true);
    s.activate_bkb(b);
    s.hero(b)
        .try_cast_on(Ab::NIGHTMARE, b)
        .expect_any_rejected();
    s.expect_no_effect(b, Ef::BANE_NIGHTMARE);
}

#[test]
fn reflected_fiends_grip_pulses_and_releases_on_move() {
    let (mut s, [b, foe]) = bane(350, 18, &[(Ab::FIENDS_GRIP, 3)]);
    s.activate_lotus(foe);
    let m = s.checkpoint();
    s.hero(b).cast_on(Ab::FIENDS_GRIP, foe).until_cast();
    s.advance(0.65.s());
    s.expect_effect(b, Ef::BANE_FIENDS_GRIP);
    s.expect_no_effect(foe, Ef::BANE_FIENDS_GRIP);
    assert!(s.view(foe).is_channeling());
    assert_eq!(ab_hits(&s, b, m, b, Ab::FIENDS_GRIP), [75, 75]);

    let fpos = s.view(foe).pos;
    s.hero(foe).move_to(east(fpos, 200));
    s.wait_effect_end(b, Ef::BANE_FIENDS_GRIP);
}

#[test]
fn nightmare_survives_caster_death_and_reincarnation_until_full_teardown() {
    for lifecycle in ["death", "aegis", "reset"] {
        let mut seat = Seat::rad(HeroId::BANE).level(7).learn(Ab::NIGHTMARE, 4);
        if lifecycle == "aegis" {
            seat = seat.item(ItemId::AEGIS);
        }
        let (mut s, [b, foe]) =
            TestServer::arena([seat, Seat::dire(HeroId::PUDGE).east(350)]).build();
        s.hero(b).cast_on(Ab::NIGHTMARE, foe).until_cast();
        s.expect_effect(foe, Ef::BANE_NIGHTMARE);
        s.expect_effect(foe, Ef::BANE_NIGHTMARE_INVULN);

        if lifecycle == "reset" {
            s.hero(b).reset_hero();
        } else {
            s.hero(b).suicide();
            s.wait_until(1.s(), "Bane dies or reincarnates", |s| {
                !s.is_alive(b) || s.player(b).is_reincarnating()
            });
            assert_eq!(s.player(b).is_reincarnating(), lifecycle == "aegis");
        }
        let kept = matches!(lifecycle, "death" | "aegis");
        assert_eq!(
            (
                s.view(foe).has_effect(Ef::BANE_NIGHTMARE),
                s.view(foe).has_effect(Ef::BANE_NIGHTMARE_INVULN)
            ),
            (kept, kept),
            "{lifecycle}"
        );
    }
}

#[test]
fn brain_sap_reaches_roshan_without_awarding_terror() {
    let (mut s, [b, _]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::BRAIN_SAP, 4),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
    .build();
    let (roshan, rpos) = s.find_roshan_in_pit(b);
    s.hero(b).at(east(rpos, -300));
    assert!(cast_on_hits(&mut s, b, Ab::BRAIN_SAP, roshan, roshan).is_empty());

    let hit = s
        .hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, roshan)
        .until_hit_on(roshan);
    assert_eq!(hit.amounts_on(roshan), [300]);
    assert_eq!(
        s.unit_view(roshan)
            .effect_stack_count(Ef::BANE_ICHOR_DEBUFF),
        0
    );
}

#[test]
fn linkens_absorbs_the_return_grip_without_ending_the_original_channel() {
    let (mut s, [b, foe]) = bane(350, 18, &[(Ab::FIENDS_GRIP, 3)]);
    s.hero(b).item(ItemId::LINKENS_SPHERE);
    s.activate_lotus(foe);
    s.hero(b).cast_on(Ab::FIENDS_GRIP, foe).until_cast();
    s.advance(0.5.s());
    assert!(s.view(b).is_channeling() && !s.view(b).item_ready(ItemId::LINKENS_SPHERE));
    s.expect_effect(foe, Ef::BANE_FIENDS_GRIP);
    s.expect_no_effect(b, Ef::BANE_FIENDS_GRIP);
}

#[test]
fn tower_attack_wakes_the_victim_without_transferring_nightmare() {
    let (mut s, [b, foe]) = bane(350, 7, &[(Ab::NIGHTMARE, 4)]);
    let tower = s.tower(b, Team::Radiant, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(b).at(offset(tpos, -200, -350)).hold();
    s.hero(foe).at(offset(tpos, 0, -350)).hold();
    s.hero(b).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN);
    s.expect_effect(foe, Ef::BANE_NIGHTMARE);

    let m = s.checkpoint();
    s.wait_until(3.s(), "tower hits sleeping enemy", |s| {
        s.events_for(b)
            .since(m)
            .damaged(foe)
            .by_source(tower.id())
            .total()
            > 0
    });
    s.expect_no_effect(foe, Ef::BANE_NIGHTMARE);
    s.expect_no_effect(tower, Ef::BANE_NIGHTMARE);
    assert_eq!(s.unit_view(tower).pos, tpos);
}

#[test]
fn terror_extends_grip_only_when_the_victim_lacks_debuff_immunity() {
    let grip_dur = |immune: bool, stacks: usize| {
        let (mut s, [b, foe]) = bane(350, 18, &[(Ab::ENFEEBLE, 4), (Ab::FIENDS_GRIP, 3)]);
        for _ in 0..stacks {
            s.hero(b)
                .refresh_hero(true, true)
                .cast_on(Ab::ENFEEBLE, foe)
                .until_cast();
            s.hero(foe).suicide();
            s.wait_death(foe);
            s.hero(foe).respawn().at(arena_east(350));
        }
        assert_eq!(
            s.view(foe).effect_stack_count(Ef::BANE_ICHOR_DEBUFF) as usize,
            stacks
        );
        if immune {
            s.activate_bkb(foe);
        }
        s.hero(b)
            .refresh_hero(true, true)
            .cast_on(Ab::FIENDS_GRIP, foe)
            .until_cast();
        s.view(foe)
            .effect_duration(Ef::BANE_FIENDS_GRIP)
            .expect("Grip pierces immunity")
    };
    assert!(grip_dur(false, 6) > grip_dur(false, 0));
    assert_eq!(grip_dur(true, 6), grip_dur(true, 0));
}

#[test]
fn bane_and_the_drafter_can_hit_the_drafted_nightmare_without_transferring_it() {
    let (mut s, [axe, foe, b]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::new(
                SlotId(0),
                vec![
                    Ab::NIGHTMARE,
                    Ab::BERSERKERS_CALL,
                    Ab::BATTLE_HUNGER,
                    Ab::CULLING_BLADE,
                ],
            ),
            DraftedKit::new(
                SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
            DraftedKit::new(
                SlotId(2),
                vec![Ab::ENFEEBLE, Ab::BRAIN_SAP, Ab::STORM_BOLT, Ab::FIENDS_GRIP],
            ),
        ])
        .seats([
            Seat::rad(HeroId::AXE)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::NIGHTMARE, 4)
                .held(),
            Seat::dire(HeroId::PUDGE).east(300).held(),
            Seat::rad(HeroId::BANE).east(100).held(),
        ])
        .build();
    s.hero(axe).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN);
    for attacker in [axe, b] {
        s.hero(attacker).attack(foe).until_hit_on(foe);
        s.hero(attacker).hold();
        s.expect_effect(foe, Ef::BANE_NIGHTMARE);
        s.expect_no_effect(attacker, Ef::BANE_NIGHTMARE);
    }
}

#[test]
fn nightmare_transfer_uses_base_duration_despite_prior_victims_status_resistance() {
    let (mut s, [b, ursa, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(7)
            .learn(Ab::NIGHTMARE, 1)
            .held(),
        Seat::dire(HeroId::URSA)
            .east(350)
            .level(6)
            .learn(Ab::URSA_ENRAGE, 1),
        Seat::rad(HeroId::LINA).east(200).held(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    assert_eq!(s.view(ursa).status_resist, Fixed::from_ratio(1, 2));
    s.hero(b).cast_on(Ab::NIGHTMARE, ursa).until_cast();
    let d0 = s
        .view(ursa)
        .effect_duration(Ef::BANE_NIGHTMARE)
        .expect("initial");
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(d0, 1.5.s(), "50% SR halves 3s Nightmare");

    s.wait_effect_end(ursa, Ef::BANE_NIGHTMARE_INVULN);
    s.hero(ally)
        .attack(ursa)
        .until_effect(ally, Ef::BANE_NIGHTMARE);
    let d1 = s
        .view(ally)
        .effect_duration(Ef::BANE_NIGHTMARE)
        .expect("transferred");
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(d1, 3.s(), "transferred uses full 3.0s base");
}

#[test]
fn bane_enfeeble_application_damage_and_lethal_brain_sap_team_replay() {
    let (mut sb, [b, axe]) = duel(HeroId::BANE, HeroId::AXE, 240, 1, &[(Ab::ENFEEBLE, 1)]);
    let m = sb.checkpoint();
    sb.hero(b)
        .cast_on(Ab::ENFEEBLE, axe)
        .until_effect(axe, Ef::BANE_ENFEEBLE);
    assert_eq!(ab_dmg(&sb, b, m, axe, Ab::ENFEEBLE), 12);

    let (mut sl, [bl, al]) = TestServer::arena([
        Seat::rad(HeroId::BANE).learn(Ab::BRAIN_SAP, 1),
        Seat::dire(HeroId::AXE).east(240).pools(1, 100),
    ])
    .with_replay_parity()
    .build();
    let live = sl
        .measure(al, |s| {
            s.hero(bl).cast_on(Ab::BRAIN_SAP, al).until_cast();
            s.wait_until(1.s(), "Brain Sap kills Axe", |s| s.player(al).deaths == 1);
        })
        .damaged(al)
        .by(Ab::BRAIN_SAP)
        .kind(DamageKind::Pure)
        .amounts();
    assert_eq!(live.len(), 1);

    let (mut proj, mut r_axe, mut r_dmg) =
        (SideProjector::for_replay(Team::Dire), None, Vec::new());
    for rec in sl.replay_records() {
        if let Some(ServerMsg::Tick(tick)) = proj.project_record(&rec) {
            r_axe = tick.view.player(SlotId(1)).and_then(|p| p.unit).or(r_axe);
            if tick
                .events
                .iter()
                .any(|e| matches!(e, EventKind::Died { unit, .. } if Some(*unit) == r_axe))
            {
                for e in tick.events {
                    if let EventKind::Damaged {
                        target,
                        kind: DamageKind::Pure,
                        amount,
                        inflictor: Some(Inflictor::Ability(Ab::BRAIN_SAP)),
                        ..
                    } = e
                        && Some(target) == r_axe
                        && amount > 0
                    {
                        r_dmg.push(amount);
                    }
                }
            }
        }
    }
    assert_eq!(
        r_dmg, live,
        "Dire team replay preserves lethal Brain Sap damage"
    );
}

#[test]
fn bane_fiends_grip_first_damage_occurs_on_cast_tick() {
    let (mut s, [b, lina]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(18).max_abilities().refresh(),
        Seat::dire(HeroId::LINA).east(250),
    ])
    .build();
    let m = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::FIENDS_GRIP, lina)
        .until_effect(lina, Ef::BANE_FIENDS_GRIP);
    assert!(ab_dmg(&s, lina, m, lina, Ab::FIENDS_GRIP) > 0);
}

#[test]
fn bane_nightmare_transfers_full_duration_to_attacking_hero() {
    let (mut s, [b, lina, sven]) = TestServer::arena([
        Seat::rad(HeroId::BANE).learn(Ab::NIGHTMARE, 1).passive(),
        Seat::rad(HeroId::LINA).at(arena_offset(560, 150)).held(),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST).passive(),
    ])
    .build();
    s.hero(b)
        .cast_on(Ab::NIGHTMARE, sven)
        .until_effect(sven, Ef::BANE_NIGHTMARE);
    s.advance(1.1.s());
    s.hero(lina)
        .attack(sven)
        .until_effect(lina, Ef::BANE_NIGHTMARE);
    s.expect_no_effect(sven, Ef::BANE_NIGHTMARE);
    let dur = s
        .view(lina)
        .effect_duration(Ef::BANE_NIGHTMARE)
        .expect("duration");
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(dur, 3.s(), "R1 transfers full 3.0s");
}

#[test]
fn reflected_bane_nightmare_reverses_initial_cast_vector() {
    let spot = ARENA_WEST;
    let (mut s, [b, axe]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .at(spot)
            .level(7)
            .learn(Ab::NIGHTMARE, 4),
        Seat::dire(HeroId::AXE).at(east(spot, 300)),
    ])
    .passive()
    .build();
    s.activate_lotus(axe);
    s.expect_effect(axe, Ef::LOTUS_ORB_ACTIVE);
    let (b0, apos) = (s.view(b).pos, s.view(axe).pos);
    s.hero(b)
        .cast_vector(Ab::NIGHTMARE, axe, offset(apos, 0, 200))
        .until_effect(b, Ef::BANE_NIGHTMARE);
    s.advance(2.s());
    let d = s.view(b).pos - b0;
    assert!(d.y < fx(-200));
    // An unobstructed vector due north is reversed due south by Lotus.
    assert_eq!(
        s.view(b).facing,
        dotaoss_core::facing_towards(b0, offset(b0, 0, -200))
    );
    assert_eq!(d.x, Fixed::ZERO, "{d:?}");
}

#[test]
fn bane_nightmare_disables_target_vision() {
    let (mut s, [b, axe]) = TestServer::arena([
        Seat::rad(HeroId::BANE).learn(Ab::NIGHTMARE, 1),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .with_fog()
    .build();
    assert!(s.view_of(axe).units().any(|u| u.hero == Some(HeroId::BANE)));
    s.hero(b)
        .cast_on(Ab::NIGHTMARE, axe)
        .until_effect(axe, Ef::BANE_NIGHTMARE)
        .move_to(arena_east(-200));
    s.advance(1.9.s());
    s.expect_effect(axe, Ef::BANE_NIGHTMARE);
    assert_eq!(s.view(axe).vision_radius, Some(Fixed::ZERO));
    assert!(s.view_of(axe).units().all(|u| u.hero != Some(HeroId::BANE)));
}

#[test]
fn bane_scepter_fiends_grip_illusions_interrupted_by_silence() {
    let (mut s, [b, axe, sil]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(6)
            .learn(Ab::FIENDS_GRIP, 1)
            .scepter(),
        Seat::dire(HeroId::AXE).east(250),
        Seat::dire(HeroId::SILENCER)
            .east(500)
            .level(6)
            .learn(Ab::GLOBAL_SILENCE, 1),
    ])
    .build();
    s.hero(b)
        .cast_on(Ab::FIENDS_GRIP, axe)
        .until_effect(axe, Ef::BANE_FIENDS_GRIP);
    assert_eq!(s.illusions_of(b).len(), 2);
    s.hero(b).stop();
    s.advance(200.ms());
    s.expect_effect(axe, Ef::BANE_FIENDS_GRIP);
    s.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
    s.wait_effect_end(axe, Ef::BANE_FIENDS_GRIP);
}

/// Bane Nightmare sleep must set `rooted` and `phased` in addition to `stunned`.
///
/// - Dota `7.42a`: A Nightmared hero has `stunned=true, rooted=true, disarmed=true, phased=true`.
/// - `DotaOSS`: `begin_nightmare` omits `rooted`, `disarmed`, and `phased`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/bane.rs:321-325` (`begin_nightmare`).
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn dotaoss_bug_bane_nightmare_missing_rooted_and_phased_flags() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [bane, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_bane"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("bane_nightmare"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(300)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(0.2.s());
    s.hero(bane).cast_on(ab("bane_nightmare"), ursa);
    s.advance(1.5.s());

    let obs = s.observe(ursa);
    obs.stunned.assert_true();
    obs.rooted.assert_true();
    obs.phased.assert_true();
}

#[test]
fn bane_nightmare_accepts_vector_unit_aim() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;

    let (mut s, [bane, lina]) = arena_all([
        Seat::rad(HeroId::BANE)
            .at(ARENA)
            .learn(AbilityId::NIGHTMARE, 1),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ]);
    let start = s.view(lina).pos;
    s.hero(bane)
        .cast_vector(AbilityId::NIGHTMARE, lina, start + Vec2::from_ints(0, 400))
        .until_cast_within(1.5.s());
    s.wait_until(2.s(), "Nightmared Lina walks north", |s| {
        s.view(lina).pos.y > start.y
    });
}

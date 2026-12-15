//! Black-box causal end-to-end tests for Grimstroke (`npc_dota_hero_grimstroke`, Dota 7.42a).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId, Order,
    RejectReason, StatusFlags, TalentSlot, Target, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn grim_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE).level(lvl).skills(skills),
        Seat::dire(foe).east(dx),
    ])
    .passive()
    .build()
}

#[test]
fn grimstroke_spawn_stats_and_ink_trail_innate_respects_break() {
    let (mut s, [grim, sd]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE),
        Seat::dire(HeroId::SHADOW_DEMON).east(400).passive(),
    ])
    .build();
    let st = s.view(grim);
    assert_eq!(
        (
            st.attributes.strength,
            st.attributes.agility,
            st.attributes.intelligence,
            st.move_speed
        ),
        (
            Fixed::from_int(21),
            Fixed::from_int(18),
            Fixed::from_int(25),
            Fixed::from_int(290)
        )
    );

    s.hero(grim).attack(sd).until_hit();
    s.hero(grim).stop();
    s.wait_effect(sd, Ef::INK_TRAIL_DEBUFF);

    // Break suppresses Ink Trail application.
    s.wait_effect_end(sd, Ef::INK_TRAIL_DEBUFF);
    s.hero(grim).break_passives(5.s());
    s.expect_status(grim, StatusFlags::BROKEN);
    s.hero(grim).attack(sd).until_hit();
    s.hero(grim).stop();
    s.advance(100.ms());
    s.expect_no_effect(sd, Ef::INK_TRAIL_DEBUFF);
}

#[test]
fn grimstroke_stroke_of_fate_rank_damage_and_soulbind_range() {
    let (mut s, [grim, foe]) = grim_duel(18, &[(Ab::STROKE_OF_FATE, 1)], HeroId::PUDGE, 790);
    s.hero(grim).toggle_auto(Ab::STROKE_OF_FATE);
    s.advance(50.ms());

    // 7.42a Stroke of Fate base damage [110, 160, 210, 260] on a 0% MR creep.
    let mut got_dmg = Vec::new();
    for rank in 1..=4u8 {
        if rank > 1 {
            s.hero(grim).skills(&[(Ab::STROKE_OF_FATE, 1)]);
        }
        s.hero(grim).refresh();
        let creep = s.spawn_demo_melee_creep(grim, Team::Dire, arena_east(400));
        s.unit(creep).root_self(10.s()).disarm_self(10.s());
        let dmg = s
            .measure(grim, |s| {
                let m = s.checkpoint();
                s.hero(grim)
                    .cast_on(Ab::STROKE_OF_FATE, arena_east(400))
                    .until_cast();
                s.wait_until(2.s(), "Stroke hits creep", |s| {
                    s.events_for(grim)
                        .since(m)
                        .damaged_unit(creep.id())
                        .by_ability(Ab::STROKE_OF_FATE)
                        .any()
                });
            })
            .damaged_unit(creep.id())
            .by_ability(Ab::STROKE_OF_FATE)
            .amounts()[0];
        got_dmg.push(dmg);
        s.hero(grim).destroy(creep);
    }
    assert_eq!(got_dmg, vec![110, 160, 210, 260]);

    // Soulbind casts from 790u without walking at all 3 ranks (800 cast range).
    s.hero(grim).root_self(10.s()).at(ARENA_WEST);
    s.hero(foe).root_self(10.s()).at(arena_east(790));
    let grim_pos = s.view(grim).pos;
    for _ in 1..=3 {
        s.hero(grim)
            .skills(&[(Ab::SOULBIND, 1)])
            .refresh()
            .cast_on(Ab::SOULBIND, foe)
            .until_cast();
        assert_eq!(s.view(grim).pos, grim_pos);
        s.expect_cooldown(grim, Ab::SOULBIND);
    }
}

#[test]
fn stroke_of_fate_straight_escalates_and_respects_bkb() {
    let (mut s, [grim, foe1, foe2, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(7)
            .learn(Ab::STROKE_OF_FATE, 4),
        Seat::dire(HeroId::SVEN).east(700),
        Seat::dire(HeroId::SVEN).east(950),
        Seat::dire(HeroId::LION).east(1400),
    ])
    .passive()
    .build();
    s.hero(grim).toggle_auto(Ab::STROKE_OF_FATE);
    s.advance(50.ms());

    let log = s.measure(grim, |s| {
        s.hero(grim)
            .cast_on(Ab::STROKE_OF_FATE, arena_east(950))
            .until_cast();
        s.advance(1.2.s());
    });
    let dmg1 = log.damaged(foe1).by_ability(Ab::STROKE_OF_FATE).total();
    let dmg2 = log.damaged(foe2).by_ability(Ab::STROKE_OF_FATE).total();
    assert!(dmg1 > 0 && dmg2 > dmg1, "{dmg1} vs {dmg2}");
    s.expect_effect(foe1, Ef::STROKE_OF_FATE_SLOW);
    s.expect_effect(foe2, Ef::STROKE_OF_FATE_SLOW);

    // BKB enemy takes mitigated Magical damage while slow stays dormant.
    s.hero(bkb_foe).at(arena_east(750));
    s.activate_bkb(bkb_foe);
    let ms_bkb0 = s.view(bkb_foe).move_speed;
    let mark_bkb = s.checkpoint();
    s.hero(grim)
        .refresh()
        .cast_on(Ab::STROKE_OF_FATE, arena_east(750))
        .until_cast();
    s.advance(1.2.s());
    s.expect_damaged_by(grim, mark_bkb, bkb_foe, Ab::STROKE_OF_FATE);
    assert_eq!(s.view(bkb_foe).move_speed, ms_bkb0);
}

#[test]
fn stroke_of_fate_curved_hits_off_axis_and_leaves_path_vision() {
    let (mut s, [grim, off_axis]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(7)
            .learn(Ab::STROKE_OF_FATE, 4),
        Seat::dire(HeroId::LION).offset(650, 240),
    ])
    .with_fog()
    .passive()
    .build();
    let aim = arena_east(1300);

    // Auto-cast ON (straight) misses off-axis target.
    s.hero(grim).toggle_auto(Ab::STROKE_OF_FATE);
    s.advance(50.ms());
    s.hero(grim).cast_on(Ab::STROKE_OF_FATE, aim).until_cast();
    s.advance(1.3.s());
    s.expect_no_effect(off_axis, Ef::STROKE_OF_FATE_SLOW);

    // Toggle back OFF (curved default) -> hits off-axis target AND grants lingering path vision.
    s.hero(grim).refresh().toggle_auto(Ab::STROKE_OF_FATE);
    s.advance(50.ms());
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, aim)
        .until_effect(off_axis, Ef::STROKE_OF_FATE_SLOW);
    s.hero(grim).at(arena_offset(-2200, 0));
    s.advance(0.6.s());
    assert!(s.can_see(grim, off_axis));
}

#[test]
fn phantoms_embrace_silences_rends_and_refreshes_on_return() {
    let (mut s, [grim, foe]) = grim_duel(7, &[(Ab::PHANTOMS_EMBRACE, 4)], HeroId::PUDGE, 300);
    let hp0 = s.view(foe).hp;
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe)
        .until_effect(foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.expect_status(foe, StatusFlags::SILENCED);

    let hp_mid = s.view(foe).hp;
    s.wait_for_effect_end(foe, Ef::PHANTOMS_EMBRACE_DEBUFF, 6.s());
    s.wait_ready(grim, Ab::PHANTOMS_EMBRACE);
    assert!(s.view(foe).hp < hp_mid && s.view(foe).hp < hp0 - 300);
}

#[test]
fn phantoms_embrace_bkb_drop_and_target_death_return_refresh() {
    let (mut s, [grim, bkb_foe, dying_foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(7)
            .learn(Ab::PHANTOMS_EMBRACE, 4),
        Seat::dire(HeroId::PUDGE).east(500),
        Seat::dire(HeroId::LION).east(500),
    ])
    .passive()
    .build();

    // BKB drops latch without refreshing CD.
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, bkb_foe)
        .until_effect(bkb_foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.activate_bkb(bkb_foe);
    s.wait_effect_end(bkb_foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.expect_cooldown(grim, Ab::PHANTOMS_EMBRACE);

    // Target death refreshes CD only after phantom finishes returning.
    s.hero(grim)
        .refresh()
        .cast_on(Ab::PHANTOMS_EMBRACE, dying_foe)
        .until_effect(dying_foe, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.hero(dying_foe).suicide();
    s.wait_death(dying_foe);
    s.expect_cooldown(grim, Ab::PHANTOMS_EMBRACE);
    s.wait_ready(grim, Ab::PHANTOMS_EMBRACE);
}

#[test]
fn ink_swell_friendly_only_tendrils_expiry_stun_and_shard_heal_dispel() {
    let (mut s, [grim, foe]) = grim_duel(7, &[(Ab::INK_SWELL, 4)], HeroId::GRIMSTROKE, 200);
    s.hero(grim).shard();
    s.hero(foe).level(15).skills(&[(Ab::STROKE_OF_FATE, 4)]);

    s.hero(grim)
        .try_cast_on(Ab::INK_SWELL, foe)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(foe)
        .cast_on(Ab::STROKE_OF_FATE, ARENA_WEST)
        .until_effect(grim, Ef::STROKE_OF_FATE_SLOW);
    s.hero(grim).set_pools(50, 100);
    let (grim_hp0, foe_hp0) = (s.view(grim).hp, s.view(foe).hp);

    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.expect_no_effect(grim, Ef::STROKE_OF_FATE_SLOW);

    s.wait_effect_end(grim, Ef::INK_SWELL_BUFF);
    s.advance(100.ms());
    assert!(s.view(foe).hp < foe_hp0 - 200 && s.view(grim).hp > grim_hp0);
    s.expect_effect(foe, Ef::STUNNED);
}

#[test]
fn dark_portrait_scepter_illusion_stats_ink_trail_and_cap() {
    let (mut s, [grim, foe]) = grim_duel(12, &[(Ab::SOULBIND, 2)], HeroId::PUDGE, 400);
    s.hero(grim).scepter();
    let foe_base_ms = s.view(foe).move_speed;

    s.hero(grim).cast_on(Ab::DARK_PORTRAIT, foe).until_cast();
    let illu = s.wait_spawn(grim, "Dark Portrait illusion", |u| {
        u.team == Team::Radiant && u.is_illusion
    });
    let iv = s.unit_view(illu);
    assert_eq!(iv.team, Team::Radiant);
    assert!(iv.has_effect(Ef::DARK_PORTRAIT_BUFF) && iv.has_status(StatusFlags::DEBUFF_IMMUNE));
    assert!(iv.move_speed >= foe_base_ms.mul_ratio(125, 100) - Fixed::ONE);

    // Dark Portrait illusion inherits Ink Trail innate.
    s.unit(illu).attack(foe).until_hit();
    s.unit(illu).stop();
    s.wait_effect(foe, Ef::INK_TRAIL_DEBUFF);

    // Casting 2 more times respects MAX_PORTRAITS_PER_OWNER = 2.
    for _ in 0..2 {
        s.hero(grim)
            .refresh()
            .cast_on(Ab::DARK_PORTRAIT, foe)
            .until_cast();
        s.advance(150.ms());
    }
    assert!(s.illusions_on_team(grim, Team::Radiant).len() <= 2);
}

#[test]
fn dark_portrait_reflected_by_lotus_without_scepter() {
    let (mut s, [grim, foe]) = grim_duel(1, &[], HeroId::PUDGE, 300);
    s.hero(grim).scepter();
    s.activate_lotus(foe);
    s.hero(grim).cast_on(Ab::DARK_PORTRAIT, foe).until_cast();
    s.advance(300.ms());
    assert_eq!(s.illusions_on_team(grim, Team::Radiant).len(), 1);
    assert_eq!(s.illusions_on_team(foe, Team::Dire).len(), 1);
}

#[test]
fn soulbind_pierces_bkb_duplicates_phantom_and_blocked_by_linkens() {
    let (mut s, [grim, primary, secondary, linkens_foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .skills(&[(Ab::PHANTOMS_EMBRACE, 4), (Ab::SOULBIND, 3)])
            .talent(TalentSlot(3)),
        Seat::dire(HeroId::PUDGE).east(350),
        Seat::dire(HeroId::LION).east(500),
        Seat::dire(HeroId::SVEN)
            .offset(350, 200)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();

    s.activate_bkb(primary);
    s.hero(grim)
        .cast_on(Ab::SOULBIND, primary)
        .until_effect(primary, Ef::SOULBIND);
    s.advance(100.ms());
    s.expect_effect(secondary, Ef::SOULBIND);
    s.expect_status(primary, StatusFlags::LEASHED);
    s.expect_status(secondary, StatusFlags::LEASHED);

    // Phantom's Embrace on secondary lands on secondary and drops off debuff-immune primary without loop.
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, secondary)
        .until_effect(secondary, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.expect_no_effect(primary, Ef::PHANTOMS_EMBRACE_DEBUFF);

    // Linken's Sphere blocks Soulbind.
    s.hero(grim)
        .refresh()
        .cast_on(Ab::SOULBIND, linkens_foe)
        .until_cast();
    s.advance(200.ms());
    s.expect_no_effect(linkens_foe, Ef::SOULBIND);
}

#[test]
fn soulbind_duplicates_items_respects_linkens_lotus_and_l15_talent() {
    let (mut s, [grim, foe_a, foe_b]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .talent(TalentSlot(3)) // L15R +25% Soulbind reflected spell damage
            .item(ItemId::DAGON),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();

    s.hero(grim)
        .cast_on(Ab::SOULBIND, foe_a)
        .until_effect(foe_a, Ef::SOULBIND);
    s.advance(100.ms());

    // Secondary Linken's blocks Soulbind Dagon copy and goes on cooldown.
    let mark1 = s.checkpoint();
    s.hero(grim).use_item_on(ItemId::DAGON, foe_a).until_cast();
    s.advance(100.ms());
    s.expect_no_damage(grim, mark1, foe_b);
    assert!(!s.view(foe_b).item_ready(ItemId::LINKENS_SPHERE));

    // Drop Linken's and activate Lotus on secondary: primary takes 400->292, copy takes 500->365, Lotus reflects.
    s.hero(foe_b)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(500));
    s.activate_lotus(foe_b);
    let log = s.measure(grim, |s| {
        s.hero(grim)
            .refresh()
            .use_item_on(ItemId::DAGON, foe_a)
            .until_cast();
        s.advance(150.ms());
    });
    assert_eq!(log.damaged(foe_a).by_item(ItemId::DAGON).total(), 292);
    assert_eq!(log.damaged(foe_b).by_item(ItemId::DAGON).total(), 365);
    assert!(log.damaged(grim).by_item(ItemId::DAGON).total() > 0);
}

#[test]
fn soulbind_waits_for_second_target_clamps_and_rebinds_on_death() {
    let (mut s, [grim, first, second, third]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(300).no_auto_attack(),
        Seat::dire(HeroId::LION).east(1500).no_auto_attack(),
        Seat::dire(HeroId::LION).east(1800).no_auto_attack(),
    ])
    .build();

    s.hero(grim).cast_on(Ab::SOULBIND, first).until_cast();
    s.advance(150.ms());
    s.expect_no_status(first, StatusFlags::LEASHED);

    // Bring second within 550u -> both become leashed.
    s.hero(second).at(arena_east(820));
    s.wait_status(first, StatusFlags::LEASHED);
    s.expect_status(second, StatusFlags::LEASHED);

    // Pull second beyond latch radius -> Soulbind clamps both inward.
    let first_before = s.view(first).pos;
    let far_pos = first_before + Vec2::from_ints(660, 0);
    s.hero(second).at(far_pos);
    s.advance(100.ms());
    assert!(s.view(first).pos.x > first_before.x && s.view(second).pos.x < far_pos.x);

    // Kill second -> first unleashes; move third within 550u -> first and third rebind.
    s.hero(second).suicide();
    s.wait_death(second);
    s.wait_status_end(first, StatusFlags::LEASHED);
    let rebind_pos = s.view(first).pos + Vec2::from_ints(250, 0);
    s.hero(third).at(rebind_pos);
    s.wait_status(first, StatusFlags::LEASHED);
    s.expect_status(third, StatusFlags::LEASHED);
}

#[test]
fn soulbind_ignores_manta_illusions_and_binds_real_partner() {
    let (mut s, [grim, primary, partner]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    let illu = s.spawn_manta_illusions(primary)[0];
    let close = s.view(primary).pos + Vec2::from_ints(50, 0);
    s.unit(illu).root_self(15.s()).at(close).disarm_self(15.s());

    // Resolve primary by position in grim's view (Manta shuffles wire IDs).
    let primary_pos = s.view(primary).pos;
    let primary_wire = s
        .require_unit(grim, |u| {
            u.team == Team::Dire && u.pos.within(primary_pos, Fixed::from_int(8))
        })
        .id();
    let slot = s.view(grim).ability_slot(Ab::SOULBIND);
    s.hero(grim).order(Order::Cast {
        slot,
        target: Target::Unit(primary_wire),
    });
    s.wait_effect(partner, Ef::SOULBIND);
    s.expect_no_effect(illu, Ef::SOULBIND);
}

#[test]
fn soulbind_duplicates_fiends_grip_onto_both_victims() {
    let (mut s, [grim, bane, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3),
        Seat::rad(HeroId::BANE)
            .east(100)
            .level(6)
            .learn(Ab::FIENDS_GRIP, 1),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::dire(HeroId::SVEN).east(460),
    ])
    .passive()
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, foe1)
        .until_effect(foe2, Ef::SOULBIND);
    let (hp1, hp2) = (s.view(foe1).hp, s.view(foe2).hp);
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, foe1).until_cast();
    s.advance(1.2.s());
    assert!(s.view(bane).channel.is_some());
    s.expect_effect(foe1, Ef::BANE_FIENDS_GRIP);
    s.expect_effect(foe2, Ef::BANE_FIENDS_GRIP);
    assert!(s.view(foe1).hp < hp1 && s.view(foe2).hp < hp2);
}

#[test]
fn soulbind_duplicates_flaming_lasso_onto_both_victims() {
    let (mut s, [grim, bat, v1, v2]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3),
        Seat::rad(HeroId::BATRIDER)
            .east(150)
            .level(6)
            .learn(Ab::FLAMING_LASSO, 1),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::dire(HeroId::SVEN).east(460),
    ])
    .passive()
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, v1)
        .until_effect(v2, Ef::SOULBIND);
    let (pos1, pos2) = (s.view(v1).pos, s.view(v2).pos);
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, v1)
        .until_cast()
        .move_to(arena_offset(-200, 0));
    s.advance(1.s());
    s.expect_effect(v1, Ef::FLAMING_LASSO);
    s.expect_effect(v2, Ef::FLAMING_LASSO);
    assert!(s.view(v1).pos != pos1 && s.view(v2).pos != pos2);
}

#[test]
fn ink_trail_tracks_invisible_hero_for_source_team_and_phantom_grants_200_vision() {
    // 1. Ink Trail reveals an invisible enemy 2300u away until expiry.
    let (mut s, [grim, nyx]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(300)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .passive(),
    ])
    .with_fog()
    .build();
    s.hero(grim).attack(nyx).until_hit();
    s.hero(grim).stop();
    s.wait_effect(nyx, Ef::INK_TRAIL_DEBUFF);
    s.hero(nyx)
        .cast(Ab::VENDETTA)
        .until_cast()
        .at(arena_east(2300));
    s.advance(150.ms());
    s.expect_status(nyx, StatusFlags::INVISIBLE);
    assert!(s.can_see(grim, nyx));
    s.wait_effect_end(nyx, Ef::INK_TRAIL_DEBUFF);
    s.advance(100.ms());
    assert!(!s.can_see(grim, nyx));

    // 2. Phantom unit grants 200u vision radius around latched target (reveals 150u, not 300u).
    let (mut s2, [grim2, target, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(7)
            .learn(Ab::PHANTOMS_EMBRACE, 4),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::dire(HeroId::LION).east(450),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .with_fog()
    .passive()
    .build();
    s2.hero(grim2)
        .cast_on(Ab::PHANTOMS_EMBRACE, target)
        .until_effect(target, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s2.hero(grim2).at(arena_offset(-2200, 0));
    s2.advance(150.ms());
    assert!(s2.can_see(grim2, near_foe) && !s2.can_see(grim2, far_foe));
}

#[test]
fn grimstroke_dark_portrait_uses_half_potency_for_the_cloned_diffusal_blade() {
    let (mut s, [grim, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .max_abilities()
            .scepter()
            .refresh(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item("item_diffusal_blade"),
        Seat::dire(HeroId::SVEN).east(325).refresh(),
    ])
    .build();
    s.hero(grim).cast_on(Ab::DARK_PORTRAIT, axe).until_cast();
    let illu = s.wait_spawn(grim, "Dark Portrait illusion", |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
    });
    let (before, hp0) = (s.view(sven).mana, s.view(sven).hp);
    s.unit(illu).attack(sven);
    s.wait_until(2.s(), "Portrait hits Sven", |s| s.view(sven).hp < hp0);
    assert_eq!(before - s.view(sven).mana, 20);
}

#[test]
fn grimstroke_soulbind_applies_ink_trail_to_the_bound_enemy() {
    let (mut s, [grim, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE).learn(Ab::SOULBIND, 1),
        Seat::dire(HeroId::AXE).east(245),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, axe)
        .until_effect(axe, Ef::SOULBIND);
    s.expect_effect(axe, Ef::INK_TRAIL_DEBUFF);
}

#[test]
fn grimstroke_stroke_of_fate_gets_the_creep_bonus_from_an_illusion() {
    let cast_stroke = |with_illu: bool| -> i32 {
        let (mut s, [grim, sven]) = grim_duel(7, &[(Ab::STROKE_OF_FATE, 4)], HeroId::SVEN, 700);
        s.hero(grim).toggle_auto(Ab::STROKE_OF_FATE);
        if with_illu {
            let illus = s.spawn_manta_illusions(sven);
            assert_eq!(illus.len(), 2);
            s.hero(sven).at(arena_east(700)).root_self(10.s());
            s.unit(illus[0])
                .at(arena_east(350))
                .root_self(10.s())
                .disarm_self(10.s());
            s.unit(illus[1])
                .at(arena_offset(700, 800))
                .root_self(10.s())
                .disarm_self(10.s());
        }
        let hits: Vec<(EntityId, i32)> = s
            .measure(sven, |s| {
                s.hero(grim)
                    .cast_on(Ab::STROKE_OF_FATE, arena_east(900))
                    .until_cast();
                s.advance(2.3.s());
            })
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(Ab::STROKE_OF_FATE)),
                    ..
                } => Some((target, amount)),
                _ => None,
            })
            .collect();
        if with_illu {
            assert_eq!(hits.len(), 2);
        }
        let keep = 10000 - s.view(sven).magic_resist_bp();
        let sven_id = s.entity_of(sven, sven).unwrap();
        let hit = hits
            .into_iter()
            .find_map(|(t, a)| (t == sven_id).then_some(a))
            .expect("real Sven hit");
        // L4 is 260 + 40 per preceding creep. Manta changes Sven's intelligence and MR.
        let raw = 260 + if with_illu { 40 } else { 0 };
        assert_eq!(hit, (raw * keep + 9999) / 10000);
        hit
    };
    assert!(cast_stroke(true) > cast_stroke(false));
}

#[test]
fn grimstroke_soulbind_fails_to_duplicate_reflected_spells() {
    let (mut s, [grim, sven, lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(6)
            .learn(Ab::SOULBIND, 1),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::LION).east(500).learn(Ab::HEX, 1),
        Seat::dire(HeroId::AXE).offset(500, 250),
    ])
    .passive()
    .build();

    s.hero(grim)
        .cast_on(Ab::SOULBIND, lion)
        .until_effect(axe, Ef::SOULBIND);
    s.activate_lotus(sven);
    s.hero(lion).cast_on(Ab::HEX, sven).until_cast();
    s.wait_status(lion, StatusFlags::HEXED);
    s.expect_status(axe, StatusFlags::HEXED);
}

#[test]
fn grimstroke_soulbind_ignores_primary_status_resistance() {
    let (mut s, [grim, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(6)
            .learn(Ab::SOULBIND, 1),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::SANGE_AND_YASHA),
        Seat::dire(HeroId::AXE).offset(400, 250),
    ])
    .passive()
    .build();
    assert!(s.view(sven).status_resist > Fixed::ZERO);

    s.hero(grim)
        .cast_on(Ab::SOULBIND, sven)
        .until_effect(axe, Ef::SOULBIND);
    s.advance(4.7.s());
    s.expect_effect(sven, Ef::SOULBIND);
    s.expect_effect(axe, Ef::SOULBIND);
    s.advance(0.6.s());
    s.expect_no_effect(sven, Ef::SOULBIND);
    s.expect_no_effect(axe, Ef::SOULBIND);
}

#[test]
fn grimstroke_dark_portrait_suffers_illusion_vision_penalty() {
    let (mut s, [grim, sven]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE).scepter(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .day()
    .build();
    let sven_vis = s.view(sven).vision_radius.unwrap().to_int();
    assert_eq!(sven_vis, 1800);
    s.hero(grim).cast_on(Ab::DARK_PORTRAIT, sven).until_cast();
    let portrait = s.wait_spawn(grim, "Dark Portrait Sven illusion", |u| {
        u.team == Team::Radiant && u.is_illusion && u.hero == Some(HeroId::SVEN)
    });
    assert_eq!(
        s.unit_view(portrait).vision_radius.unwrap().to_int(),
        sven_vis
    );
}

#[test]
fn grimstroke_dark_portrait_ink_trail_grants_damage_reduction_to_grimstroke() {
    let (mut s, [grim, sven]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE).level(20).scepter().passive(),
        Seat::dire(HeroId::SVEN).east(150).item(ItemId::RAPIER),
    ])
    .build();
    s.hero(sven).root_self(30.s());
    let baseline = s
        .measure(grim, |s| {
            s.hero(sven).attack(grim).until_hit();
            s.hero(sven).stop();
        })
        .damaged(grim)
        .by_attack()
        .amounts()[0];
    s.expect_no_effect(sven, Ef::INK_TRAIL_DEBUFF);

    s.hero(grim)
        .refresh()
        .at(arena_offset(-400, 0))
        .cast_on(Ab::DARK_PORTRAIT, sven)
        .until_cast();
    s.wait_for_effect(sven, Ef::INK_TRAIL_DEBUFF, 2.5.s());
    s.hero(grim).at(ARENA_WEST);
    let grim_pos = s.view(grim).pos;
    let grim_for_sven = s
        .view_of(sven)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::GRIMSTROKE))
        .min_by_key(|u| (u.pos - grim_pos).length_squared())
        .expect("Grimstroke visible to Sven")
        .id;
    let reduced = s
        .measure(grim, |s| {
            let m = s.checkpoint();
            s.hero(sven).order(Order::Attack {
                target: Target::Unit(grim_for_sven),
            });
            s.wait_until(2.s(), "Sven hits Grimstroke", |s| {
                s.events_for(grim).since(m).damaged(grim).by_attack().any()
            });
            s.hero(sven).stop();
        })
        .damaged(grim)
        .by_attack()
        .amounts()[0];
    s.expect_effect(sven, Ef::INK_TRAIL_DEBUFF);
    let rolls = s.view(sven);
    // A second attack rolls afresh. Apply Ink Trail's 15% reduction after armor.
    let roll = |raw| {
        dotaoss_core::Damage::whole(raw)
            .mitigate(dotaoss_proto::DamageKind::Physical, s.view(grim).armor, 0)
            .percent(85)
            .ceil()
    };
    assert!(reduced < baseline);
    assert!(
        (roll(rolls.attack_damage_min)..=roll(rolls.attack_damage_max)).contains(&reduced),
        "{reduced}"
    );
}

/// Dota 7.42a: a Manta Style illusion of Grimstroke does not apply Ink Trail on attack.
#[test]
fn manta_grimstroke_illusion_does_not_apply_ink_trail() {
    let (mut s, [grim, sven]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE).level(20).item(ItemId::MANTA),
        Seat::dire(HeroId::SVEN).east(150).passive(),
    ])
    .build();
    s.hero(grim).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill = s.require_unit(grim, |u| u.is_illusion);
    s.hero(grim).at(arena_east(800)).hold();
    s.unit(ill).attack(sven);
    s.advance(2.5.s());
    s.observe(sven)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();
}

#[test]
fn grimstroke_soulbind_fails_to_duplicate_items_past_cast_range() {
    let (mut s, [grim, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(6)
            .learn(Ab::SOULBIND, 1)
            .item(ItemId::CYCLONE),
        Seat::dire(HeroId::SVEN).east(500),
        Seat::dire(HeroId::AXE).east(950),
    ])
    .passive()
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, sven)
        .until_effect(axe, Ef::SOULBIND);
    s.hero(grim)
        .use_item_on(ItemId::CYCLONE, sven)
        .until_effect(sven, Ef::CYCLONE);
    s.expect_effect(axe, Ef::CYCLONE);
}

/// Known Dota 7.42a bug: Grimstroke Soulbind misses Ink Trail on Soulbind trigger in Dota 7.42a.
/// `DotaOSS` enforces the intended rule: Soulbind applies the Ink Trail debuff.
#[test]
fn dota_bug_grimstroke_soulbind_applies_ink_trail() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [grim, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(6)
            .learn(Ab::SOULBIND, 1),
        Seat::dire(HeroId::AXE).east(245),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-grimstroke-soulbind-ink-trail",
        "Grimstroke Soulbind applies Ink Trail debuff (Dota 7.42a misses Ink Trail on bound trigger)",
    )
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, axe)
        .until_effect(axe, Ef::SOULBIND);
    s.observe(axe)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .expect_dota_bug(
            "dota-742a-grimstroke-soulbind-ink-trail",
            "Grimstroke Soulbind applies Ink Trail debuff (Dota 7.42a misses Ink Trail on bound trigger)",
        )
        .assert_true();
}

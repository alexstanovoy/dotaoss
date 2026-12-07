//! End-to-end causal tests for Chaos Knight.

use bota_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, StatusFlags,
    TalentSlot, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, dist_units, east, ms, offset, secs};

#[test]
fn chaos_knight_base_stats_and_armageddon_innate() {
    // Dry flat Radiant mid lane ground (avoiding safe-lane Wandering Waters current).
    let dry = bota_proto::Vec2::from_ints(7000, 7000);
    let (mut s, [ck, foe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::PUDGE, 300);
    s.hero(ck)
        .at(dry)
        .control(ck, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe).at(east(dry, 1200)).hold();

    let v = s.view(ck);
    assert_eq!(v.attributes.strength, Fixed::from_int(24));
    assert_eq!(v.attributes.agility, Fixed::from_int(18));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(v.move_speed, Fixed::from_int(325));
    assert_eq!(v.attack_range, Fixed::from_int(150));

    // Passive Armageddon builds MS while moving and drains back to 325 when stationary.
    s.hero(ck).move_to(offset(dry, 400, 400));
    s.advance(secs(1.0));
    assert!(s.view(ck).move_speed > Fixed::from_int(325));
    s.hero(ck).hold();
    s.wait_until(secs(3.0), "Armageddon MS drains back to 325", |s| {
        s.view(ck).move_speed == Fixed::from_int(325)
    });

    // After Phantasm, Armageddon enters 1s stationary windup; Move/Stop launches charge early and hits enemy.
    s.hero(foe).at(east(ARENA_WEST, 300)).hold();
    s.hero(ck)
        .at(ARENA_WEST)
        .level(6)
        .learn(Ab::PHANTASM, 1)
        .cast(Ab::PHANTASM)
        .until_cast();
    s.wait_until(secs(1.0), "Phantasm completes", |s| {
        !s.illusions_of(ck).is_empty()
    });

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(ck).cast_on(Ab::ARMAGEDDON, foe_pos).until_cast();
    assert!(s.view(ck).has_effect(Ef::ARMAGEDDON_WINDUP));
    let cast_at = s.view(ck).pos;
    s.advance(secs(0.8));
    assert_eq!(s.view(ck).pos, cast_at);
    assert_eq!(
        s.events_for(ck)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::ARMAGEDDON))
            .total(),
        0
    );

    s.hero(ck).stop();
    assert!(s.view(ck).has_effect(Ef::ARMAGEDDON_CHARGE));
    s.wait_until(secs(1.5), "Armageddon charge strikes enemy", |s| {
        s.events_for(ck).since(mark).damaged(foe).total() > 0
    });
    s.hero(ck).cast(Ab::ARMAGEDDON_END).until_cast();
    assert!(!s.view(ck).has_effect(Ef::ARMAGEDDON_CHARGE));
}

#[test]
fn chaos_knight_chaos_bolt_inverse_scaling_bkb_linkens_shard_and_talents() {
    let (mut s, [ck, foe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::PUDGE, 350);
    s.hero(ck)
        .level(15)
        .learn(Ab::CHAOS_BOLT, 4)
        .learn(Ab::PHANTASM, 2)
        .hold();
    s.hero(foe).item(ItemId::HEART).hold();

    // Base Chaos Bolt deals Magical damage + Stun.
    let m1 = s.checkpoint();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, foe).until_cast();
    s.wait_for_status(foe, StatusFlags::STUNNED, secs(1.5));
    assert!(
        s.events_for(ck)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CHAOS_BOLT))
            .total()
            > 0
    );

    // 7.42 BKB: Magical damage still lands, stun suppressed.
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(5.0));
    s.hero(ck).refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    let m2 = s.checkpoint();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, foe).until_cast();
    s.wait_until(secs(1.5), "Chaos Bolt hits BKB'd target", |s| {
        s.events_for(ck)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CHAOS_BOLT))
            .total()
            > 0
    });
    assert!(!s.view(foe).is_stunned());

    // Linken's Sphere blocks Chaos Bolt on impact.
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(ck).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, foe).until_cast();
    s.advance(secs(0.8));
    assert_eq!(
        s.events_for(ck)
            .since(m3)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CHAOS_BOLT))
            .total(),
        0
    );
    assert!(!s.view(foe).is_stunned());

    // Shard spawns 1 Phantasm illusion on Chaos Bolt impact; L15 talent cuts CD by 3s (10s -> 7s).
    s.hero(ck).shard().refresh_hero(true, true);
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, foe).until_cast();
    let cd_before = s.ticks_to_dur(s.view(ck).ability(Ab::CHAOS_BOLT).cooldown_left);
    s.wait_until(secs(1.5), "Shard Chaos Bolt spawns illusion", |s| {
        s.illusions_of(ck).len() == 1
    });
    s.hero(ck).talent(TalentSlot(3)).refresh_hero(true, true);
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, foe).until_cast();
    let cd_after = s.ticks_to_dur(s.view(ck).ability(Ab::CHAOS_BOLT).cooldown_left);
    assert!(
        ((cd_before.as_secs_f64() - cd_after.as_secs_f64()) - 3.0).abs() < 0.25,
        "L15 cuts Chaos Bolt CD by 3s: before={cd_before:?}, after={cd_after:?}"
    );
}

#[test]
fn chaos_knight_reality_rift_pull_illusions_armor_and_bkb_talent() {
    let (mut s, [ck, foe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::PUDGE, 550);
    s.hero(ck)
        .level(20)
        .learn(Ab::CHAOS_BOLT, 4)
        .learn(Ab::REALITY_RIFT, 4)
        .learn(Ab::CHAOS_STRIKE, 4)
        .learn(Ab::PHANTASM, 3)
        .hold();
    s.hero(foe).item(ItemId::HEART).hold();

    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.wait_until(secs(1.0), "3 Phantasm illusions spawn", |s| {
        s.illusions_of(ck).len() == 3
    });

    let (foe_pos0, armor0) = (s.view(foe).pos, s.view(foe).armor);
    s.hero(ck).cast_on(Ab::REALITY_RIFT, foe).until_cast();
    let foe_pos1 = s.view(foe).pos;
    assert!(foe_pos1.x < foe_pos0.x);
    assert!(s.view(foe).has_effect(Ef::REALITY_RIFT_DEBUFF));
    assert_eq!(s.view(foe).armor, armor0 - Fixed::from_int(7));
    for ill in s.illusions_of(ck) {
        assert!(dist_units(s.unit_view(ill).pos, foe_pos1) <= 180);
    }

    // Without L20 talent, Reality Rift refused on BKB'd enemy; with L20 (slot 4), pierces BKB!
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    s.wait_for_effect_end(foe, Ef::REALITY_RIFT_DEBUFF, secs(1.0));
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.hero(ck).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(ck).cast_on(Ab::REALITY_RIFT, foe);
    s.advance(secs(0.35));
    s.events_for(ck)
        .since(m_bkb)
        .casts()
        .by_seat(ck)
        .ability(Ab::REALITY_RIFT)
        .assert_none();

    let armor_bkb = s.view(foe).armor;
    s.hero(ck)
        .talent(TalentSlot(4))
        .cast_on(Ab::REALITY_RIFT, foe)
        .until_cast();
    assert!(s.view(foe).is_debuff_immune());
    assert!(s.view(foe).has_effect(Ef::REALITY_RIFT_DEBUFF));
    assert_eq!(s.view(foe).armor, armor_bkb - Fixed::from_int(7));
}

#[test]
fn chaos_knight_chaos_strike_crit_lifesteal_and_break() {
    let (mut s, [ck, foe, _breaker]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHAOS_KNIGHT).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 120)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 900)),
        ])
        .build();
    s.hero(ck)
        .level(15)
        .learn(Ab::CHAOS_STRIKE, 4)
        .item("item_moon_shard")
        .item("item_hyperstone")
        .hold();
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .control(foe, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();

    s.set_hp(ck, 200);
    let m1 = s.checkpoint();
    s.hero(ck).attack(foe);
    s.wait_until(secs(6.0), "Chaos Strike crit heals CK", |s| {
        s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), m1) > 0
    });
    s.hero(ck).hold();

    // Under Break, Chaos Strike does NOT lifesteal (restore HP first so Silver Edge doesn't kill CK).
    s.hero(ck).set_pools(100, 100);
    s.apply_silver_edge_break(ck);
    s.set_hp(ck, 200);
    let m2 = s.checkpoint();
    s.hero(ck).attack(foe);
    s.advance(secs(3.0));
    assert_eq!(
        s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), m2),
        0
    );
}

#[test]
fn chaos_knight_phantasm_cap_scepter_and_reset_teardown() {
    let (mut s, [ck, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHAOS_KNIGHT).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 300)),
            SeatSpec::radiant(HeroId::SVEN).at(offset(ARENA_WEST, 1000, 1000)),
        ])
        .build();
    s.hero(ck).level(25).learn(Ab::PHANTASM, 3).scepter().hold();
    s.hero(ally).hold();

    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.wait_until(
        secs(1.0),
        "Scepter Phantasm spawns CK + Sven illusions",
        |s| s.illusions_of(ck).len() >= 4,
    );
    assert!(
        s.illusions_of(ck)
            .iter()
            .any(|&ill| s.unit_view(ill).hero == Some(HeroId::SVEN)),
        "Scepter Phantasm spawns an illusion of allied Sven"
    );

    for _ in 0..5 {
        s.hero(ck)
            .refresh_hero(true, true)
            .cast(Ab::PHANTASM)
            .until_cast();
        s.advance(secs(0.7));
    }
    assert!(
        s.illusions_of(ck).len() <= 12,
        "hard cap MAX_PHANTASM_ILLUSIONS"
    );

    s.hero(ck).reset_hero();
    assert!(s.illusions_of(ck).is_empty());
}

#[test]
fn chaos_knight_p0_p1_order_cast_strong_illusions_and_bkb_linkens() {
    let (mut s, [ck, lion]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::LION, 350);
    s.hero(ck)
        .level(18)
        .learn(Ab::CHAOS_BOLT, 4)
        .learn(Ab::REALITY_RIFT, 4)
        .learn(Ab::CHAOS_STRIKE, 4)
        .learn(Ab::PHANTASM, 3)
        .hold();
    s.hero(lion).level(7).learn(Ab::HEX, 4).hold();

    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.wait_until(secs(1.0), "Phantasm finishes", |s| {
        s.illusions_of(ck).len() == 3
    });

    // Armageddon and Armageddon End castable over wire.
    let __v1 = s.view(lion).pos;
    s.hero(ck).cast_on(Ab::ARMAGEDDON, __v1).until_cast();
    assert!(s.view(ck).has_effect(Ef::ARMAGEDDON_WINDUP));
    s.wait_for_effect(ck, Ef::ARMAGEDDON_CHARGE, secs(1.5));
    s.hero(ck).cast(Ab::ARMAGEDDON_END).until_cast();
    assert!(!s.view(ck).has_effect(Ef::ARMAGEDDON_CHARGE));
    assert!(!s.view(ck).is_phased());

    // Phantasm spawns Strong Illusions that survive enemy Lion Hex!
    let ill0 = s.illusions_of(ck)[0];
    let __v1 = s.view(lion).pos;
    s.unit(ill0).at(east(__v1, -200)).hold();
    s.hero(lion).cast_on(Ab::HEX, ill0).until_cast();
    assert!(
        s.try_unit_view(ill0).is_some(),
        "Strong Illusion survives Hex"
    );

    // Reality Rift vs BKB + Linken's (no L20) rejected without spending mana or popping Linken's!
    s.hero(lion)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    let mp0 = s.view(ck).mana;
    let m_rr = s.checkpoint();
    s.hero(ck).cast_on(Ab::REALITY_RIFT, lion);
    s.advance(secs(0.35));
    s.events_for(ck)
        .since(m_rr)
        .casts()
        .by_seat(ck)
        .ability(Ab::REALITY_RIFT)
        .assert_none();
    assert_eq!(s.view(ck).mana, mp0);
    assert!(s.view(lion).item_ready(ItemId::LINKENS_SPHERE));
}

#[test]
fn armageddon_is_refreshed_and_spent_once_per_phantasm() {
    let (mut s, [ck, foe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::PUDGE, 350);
    s.hero(ck).level(6).learn(Ab::PHANTASM, 1).hold();
    s.hero(foe).hold();
    let fpos = s.view(foe).pos;

    s.hero(ck)
        .try_cast_on(Ab::ARMAGEDDON, fpos)
        .expect_any_rejected();
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.wait_until(secs(1.0), "Phantasm completes", |s| {
        !s.illusions_of(ck).is_empty()
    });

    s.hero(ck).cast_on(Ab::ARMAGEDDON, fpos).until_cast();
    s.wait_for_effect(ck, Ef::ARMAGEDDON_CHARGE, secs(1.5));
    s.hero(ck).cast(Ab::ARMAGEDDON_END).until_cast();
    s.hero(ck)
        .try_cast_on(Ab::ARMAGEDDON, fpos)
        .expect_any_rejected();

    // Casting Phantasm again refreshes Armageddon!
    s.hero(ck)
        .refresh_hero(true, true)
        .cast(Ab::PHANTASM)
        .until_cast();
    s.wait_until(secs(1.0), "2nd Phantasm completes", |s| {
        s.try_view(ck).is_some()
    });
    assert!(s.view(ck).ability_ready(Ab::ARMAGEDDON));
    s.hero(ck).cast_on(Ab::ARMAGEDDON, fpos).until_cast();
    assert!(s.view(ck).has_effect(Ef::ARMAGEDDON_WINDUP));
}

#[test]
fn chaos_strike_applies_creep_lifesteal_penalty() {
    let ratio_for = |vs_creep: bool| {
        let (mut s, [ck, foe]) =
            TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::PUDGE, 130);
        s.hero(ck)
            .level(15)
            .learn(Ab::CHAOS_STRIKE, 4)
            .item("item_moon_shard")
            .item("item_hyperstone")
            .hold();
        s.hero(foe).item(ItemId::HEART).item(ItemId::HEART).hold();
        s.set_hp(ck, 200);
        let mark = s.checkpoint();
        if vs_creep {
            let creep = s.spawn_demo_lane_creep(
                ck,
                Team::Dire,
                UnitKind::CreepMelee,
                CreepTier::Normal,
                east(ARENA_WEST, 120),
            );
            s.unit(creep).hold();
            s.hero(ck).attack(creep);
            s.wait_until(secs(6.0), "Chaos Strike heals on creep", |s| {
                s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), mark) > 0
            });
            let healed = s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), mark);
            let max_dmg = *s
                .events_for(ck)
                .since(mark)
                .damaged_unit(creep.id())
                .by_source_seat(ck)
                .by_attack()
                .amounts()
                .iter()
                .max()
                .unwrap();
            (healed as f64) / (max_dmg as f64)
        } else {
            s.hero(ck).attack(foe);
            s.wait_until(secs(6.0), "Chaos Strike heals on hero", |s| {
                s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), mark) > 0
            });
            let healed = s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), mark);
            let max_dmg = *s
                .events_for(ck)
                .since(mark)
                .damaged(foe)
                .by_source_seat(ck)
                .by_attack()
                .amounts()
                .iter()
                .max()
                .unwrap();
            (healed as f64) / (max_dmg as f64)
        }
    };
    let hero_r = ratio_for(false);
    let creep_r = ratio_for(true);
    assert!(
        creep_r < hero_r * 0.75 && creep_r > hero_r * 0.45,
        "7.42a 40% creep lifesteal penalty (60% efficacy): hero={hero_r:.2}, creep={creep_r:.2}"
    );
}

#[test]
fn phantasm_images_keep_full_item_potency_and_shard_bolt_images_a_quarter() {
    let (mut s, [ck, foe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::PUDGE, 400);
    s.hero(ck)
        .level(18)
        .learn(Ab::CHAOS_BOLT, 4)
        .learn(Ab::PHANTASM, 3)
        .shard()
        .item(ItemId::DIFFUSAL_BLADE)
        .hold();
    s.hero(foe)
        .level(18)
        .item("item_point_booster")
        .item(ItemId::HEART)
        .hold();

    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.wait_until(secs(1.0), "Phantasm spawns", |s| {
        !s.illusions_of(ck).is_empty()
    });
    let phantasms = s.illusions_of(ck);
    for &p in &phantasms {
        s.unit(p).hold();
    }

    // Measure mana burned by 1 Phantasm illusion hit (100% item potency -> 40 mana!).
    s.hero(foe).set_pools(100, 100);
    let mp0 = s.view(foe).mana;
    let m1 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.unit(phantasms[0]).at(east(__v1, -110)).attack(foe);
    s.wait_until(secs(2.0), "Phantasm hits foe with Diffusal", |s| {
        s.events_for(ck)
            .since(m1)
            .damaged(foe)
            .by_source(phantasms[0].id())
            .by_attack()
            .total()
            > 0
    });
    s.unit(phantasms[0]).hold();
    let phantasm_burn = mp0 - s.view(foe).mana;
    for &p in &phantasms {
        s.unit(p).at(east(ARENA_WEST, -2000)).hold();
    }
    s.hero(ck)
        .control(ck, bota_proto::ControlKind::Disarm, secs(30.0));
    s.hero(foe)
        .control(foe, bota_proto::ControlKind::Disarm, secs(30.0));

    // Shard Chaos Bolt illusion has 25% item potency -> burns ~10 mana (quarter of Phantasm)!
    let p_ids: Vec<_> = phantasms.iter().map(|h| h.id()).collect();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, foe).until_cast();
    s.wait_until(secs(1.5), "Shard Bolt illusion spawns", |s| {
        s.illusions_of(ck).iter().any(|h| !p_ids.contains(&h.id()))
    });
    let bolt_ill = s
        .illusions_of(ck)
        .into_iter()
        .find(|h| !p_ids.contains(&h.id()))
        .unwrap();
    s.unit(bolt_ill).hold();
    s.hero(foe).set_pools(100, 100);
    let mp1 = s.view(foe).mana;
    let m2 = s.checkpoint();
    s.unit(bolt_ill).attack(foe);
    s.wait_until(secs(2.0), "Shard Bolt illusion hits foe", |s| {
        s.events_for(ck)
            .since(m2)
            .damaged(foe)
            .by_source(bolt_ill.id())
            .by_attack()
            .total()
            > 0
    });
    s.unit(bolt_ill).hold();
    let bolt_burn = mp1 - s.view(foe).mana;
    assert!(
        phantasm_burn >= 35 && bolt_burn <= 14 && phantasm_burn >= bolt_burn * 3,
        "Phantasm 100% potency ({phantasm_burn}) vs Shard Bolt 25% potency ({bolt_burn})"
    );
}

#[test]
fn armageddon_speed_builds_only_by_walking_and_an_attack_loses_it() {
    let dry = bota_proto::Vec2::from_ints(7000, 7000);
    let (mut s, [ck, foe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::PUDGE, 1500);
    s.hero(ck).at(dry).hold();
    s.hero(foe)
        .at(offset(dry, 1500, 1500))
        .control(foe, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    let base = s.view(ck).move_speed;
    assert!(!s.view(ck).has_effect(Ef::ARMAGEDDON_SPEED));

    // Walking on dry mid-lane ground builds Armageddon passive MS (+5 after 1s).
    s.hero(ck).move_to(offset(dry, 700, 700));
    s.advance(secs(1.05));
    assert!(s.view(ck).has_effect(Ef::ARMAGEDDON_SPEED));
    assert!(s.view(ck).move_speed >= base + Fixed::from_int(5));

    // Chaos Knight's own attack loses Armageddon speed immediately!
    let __v1 = s.view(ck).pos;
    s.hero(foe).at(east(__v1, 110)).hold();
    let m = s.checkpoint();
    s.hero(ck).attack(foe);
    s.wait_until(secs(2.0), "CK attack lands", |s| {
        s.events_for(ck)
            .since(m)
            .damaged(foe)
            .by_source_seat(ck)
            .by_attack()
            .total()
            > 0
    });
    s.hero(ck).hold();
    assert_eq!(s.view(ck).move_speed, base, "attack loses Armageddon speed");

    // Being teleported/moved without walking does NOT build Armageddon speed.
    s.hero(foe).at(offset(dry, 2500, 2500)).hold();
    for i in 1..=10 {
        s.hero(ck).at(offset(dry, i * 20, i * 20)).hold();
        s.advance(ms(100));
    }
    assert_eq!(s.view(ck).move_speed, base, "being moved is not walking");
}

#[test]
fn armageddon_end_stays_off_bar_until_armageddon_runs_and_cancels_on_cast() {
    let (mut s, [ck, foe]) = TestServer::arena_duel_at(HeroId::CHAOS_KNIGHT, HeroId::PUDGE, 350);
    s.hero(ck).level(6).learn(Ab::PHANTASM, 1).hold();
    s.hero(foe).hold();

    assert!(s.view(ck).try_ability(Ab::ARMAGEDDON_END).is_none());
    assert!(s.view(ck).ability(Ab::ARMAGEDDON).visible);

    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.wait_until(secs(1.0), "Phantasm completes", |s| {
        !s.illusions_of(ck).is_empty()
    });

    let __v1 = s.view(foe).pos;
    s.hero(ck).cast_on(Ab::ARMAGEDDON, __v1).until_cast();
    assert!(s.view(ck).has_effect(Ef::ARMAGEDDON_WINDUP));
    assert!(s.view(ck).try_ability(Ab::ARMAGEDDON_END).is_none());
    assert!(s.view(ck).ability(Ab::ARMAGEDDON).visible);

    s.wait_for_effect(ck, Ef::ARMAGEDDON_CHARGE, secs(1.5));
    assert!(s.view(ck).ability(Ab::ARMAGEDDON_END).visible);
    assert!(!s.view(ck).ability(Ab::ARMAGEDDON).visible);

    s.hero(ck).cast(Ab::ARMAGEDDON_END).until_cast();
    assert!(!s.view(ck).has_effect(Ef::ARMAGEDDON_CHARGE));
    assert!(s.view(ck).try_ability(Ab::ARMAGEDDON_END).is_none());
    assert!(s.view(ck).ability(Ab::ARMAGEDDON).visible);
}

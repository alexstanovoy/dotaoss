//! End-to-end causal tests for Chaos Knight.

use bota_core::Damage;
use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, Inflictor, ItemId, SlotId,
    StatusFlags, TalentSlot, Team, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TeamView, TestServer,
    UnitHandle, arena_east, arena_offset, assert_duration_approx, dist_units, east, offset,
};

use crate::support::{ab_dmg, duel, fx, land_attack, pduel, vs_pudge, wait_ab_hits};

fn ck(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::CHAOS_KNIGHT, dx, lvl, skills)
}

fn cast_phantasm(s: &mut TestServer, ck: SeatHandle) -> Vec<UnitHandle> {
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.wait_until(1.s(), "Phantasm spawns", |s| !s.illusions_of(ck).is_empty());
    s.illusions_of(ck)
}

#[test]
fn chaos_knight_base_stats_and_armageddon_innate() {
    // Dry flat Radiant mid lane ground (avoiding safe-lane Wandering Waters current).
    let dry = Vec2::from_ints(7000, 7000);
    let (mut s, [ck, foe]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT).at(dry).passive(),
        Seat::dire(HeroId::PUDGE).at(east(dry, 1200)).held(),
    ])
    .build();

    let v = s.view(ck);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence
        ),
        (fx(24), fx(18), fx(18))
    );
    assert_eq!((v.move_speed, v.attack_range), (fx(325), fx(150)));

    // Passive Armageddon builds MS while moving and drains back to 325 when stationary.
    s.hero(ck).move_to(offset(dry, 400, 400));
    s.advance(1.s());
    assert!(s.view(ck).move_speed > fx(325));
    s.hero(ck).hold();
    s.wait_until(3.s(), "Armageddon MS drains to 325", |s| {
        s.view(ck).move_speed == fx(325)
    });

    // After Phantasm, Armageddon enters 1s stationary windup; Stop launches charge early and hits enemy.
    s.hero(foe).at(arena_east(300)).hold();
    s.hero(ck).at(ARENA_WEST).level(6).learn(Ab::PHANTASM, 1);
    cast_phantasm(&mut s, ck);

    let (m, fpos) = (s.checkpoint(), s.view(foe).pos);
    s.hero(ck).cast_on(Ab::ARMAGEDDON, fpos).until_cast();
    s.expect_effect(ck, Ef::ARMAGEDDON_WINDUP);
    let cast_at = s.view(ck).pos;
    s.advance(0.8.s());
    assert_eq!(s.view(ck).pos, cast_at);
    assert_eq!(ab_dmg(&s, ck, m, foe, Ab::ARMAGEDDON), 0);

    s.hero(ck).stop();
    s.expect_effect(ck, Ef::ARMAGEDDON_CHARGE);
    s.wait_until(1.5.s(), "Armageddon hits", |s| {
        s.events_for(ck).since(m).damaged(foe).any()
    });
    s.hero(ck).cast(Ab::ARMAGEDDON_END).until_cast();
    s.expect_no_effect(ck, Ef::ARMAGEDDON_CHARGE);
}

#[test]
fn chaos_knight_chaos_bolt_inverse_scaling_bkb_linkens_shard_and_talents() {
    let (mut s, [ck, foe]) = ck(350, 15, &[(Ab::CHAOS_BOLT, 4), (Ab::PHANTASM, 2)]);
    s.hero(foe).item(ItemId::HEART);

    // Base Chaos Bolt deals Magical damage + Stun.
    let m1 = s.checkpoint();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, foe).until_cast();
    s.wait_status(foe, StatusFlags::STUNNED);
    assert!(ab_dmg(&s, ck, m1, foe, Ab::CHAOS_BOLT) > 0);

    // 7.42 BKB: Magical damage still lands, stun suppressed.
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(ck).refresh_hero(true, true);
    s.activate_bkb(foe);
    s.hero(foe).hold();
    let m2 = s.checkpoint();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, foe).until_cast();
    assert!(!wait_ab_hits(&mut s, ck, m2, foe, Ab::CHAOS_BOLT, 1.5.s()).is_empty());
    assert!(!s.view(foe).is_stunned());

    // Linken's Sphere blocks Chaos Bolt on impact.
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let m3 = s.checkpoint();
    s.hero(ck)
        .refresh_hero(true, true)
        .cast_on(Ab::CHAOS_BOLT, foe)
        .until_cast();
    s.advance(0.8.s());
    assert_eq!(ab_dmg(&s, ck, m3, foe, Ab::CHAOS_BOLT), 0);
    assert!(!s.view(foe).is_stunned());

    // Shard spawns 1 Phantasm illusion on impact; L15 cuts CD by 3s (10s -> 7s).
    s.hero(ck)
        .shard()
        .refresh_hero(true, true)
        .cast_on(Ab::CHAOS_BOLT, foe)
        .until_cast();
    let cd0 = s.view(ck).ability_cooldown_remaining(Ab::CHAOS_BOLT);
    s.wait_until(1.5.s(), "Shard spawns illusion", |s| {
        s.illusions_of(ck).len() == 1
    });
    s.hero(ck)
        .talent(TalentSlot(3))
        .refresh_hero(true, true)
        .cast_on(Ab::CHAOS_BOLT, foe)
        .until_cast();
    let cd1 = s.view(ck).ability_cooldown_remaining(Ab::CHAOS_BOLT);
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(cd0.saturating_sub(cd1), 3.s(), 0.ms(), "L15 -3s CD");
}

#[test]
fn chaos_knight_reality_rift_pull_illusions_armor_and_bkb_talent() {
    let skills = [
        (Ab::CHAOS_BOLT, 4),
        (Ab::REALITY_RIFT, 4),
        (Ab::CHAOS_STRIKE, 4),
        (Ab::PHANTASM, 3),
    ];
    let (mut s, [ck, foe]) = ck(550, 20, &skills);
    s.hero(foe).item(ItemId::HEART);
    assert_eq!(cast_phantasm(&mut s, ck).len(), 3);

    let (pos0, armor0) = (s.view(foe).pos, s.view(foe).armor);
    s.hero(ck).cast_on(Ab::REALITY_RIFT, foe).until_cast();
    let pos1 = s.view(foe).pos;
    assert!(pos1.x < pos0.x && s.view(foe).armor == armor0 - fx(7));
    s.expect_effect(foe, Ef::REALITY_RIFT_DEBUFF);
    assert!(
        s.illusions_of(ck)
            .iter()
            .all(|&i| dist_units(s.unit_view(i).pos, pos1) <= 180)
    );

    // Dota 7.42a build 6997: without L20, Reality Rift completes on a debuff-immune enemy
    // without pulling or applying its armor debuff; with L20 (slot 4), it pierces BKB.
    s.activate_bkb(foe);
    s.wait_effect_end(foe, Ef::REALITY_RIFT_DEBUFF);
    let pos_bkb = s.view(foe).pos;
    let armor_bkb = s.view(foe).armor;
    s.hero(ck)
        .refresh_hero(true, true)
        .cast_on(Ab::REALITY_RIFT, foe)
        .until_cast();
    assert_eq!(s.view(foe).pos, pos_bkb);
    assert_eq!(s.view(foe).armor, armor_bkb);
    s.expect_no_effect(foe, Ef::REALITY_RIFT_DEBUFF);

    s.hero(ck)
        .refresh_hero(true, true)
        .talent(TalentSlot(4))
        .cast_on(Ab::REALITY_RIFT, foe)
        .until_cast();
    assert!(s.view(foe).is_debuff_immune() && s.view(foe).armor == armor_bkb - fx(7));
    s.expect_effect(foe, Ef::REALITY_RIFT_DEBUFF);
}

#[test]
fn chaos_knight_chaos_strike_crit_lifesteal_and_break() {
    let (mut s, [ck, foe, _]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(15)
            .learn(Ab::CHAOS_STRIKE, 4)
            .items(["item_moon_shard", "item_hyperstone"])
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .items([ItemId::HEART; 3])
            .passive(),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .build();

    s.set_hp(ck, 200);
    let m1 = s.checkpoint();
    s.hero(ck).attack(foe);
    s.wait_until(6.s(), "Chaos Strike heals", |s| {
        s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), m1) > 0
    });
    s.hero(ck).hold();

    // Under Break, Chaos Strike does NOT lifesteal.
    s.hero(ck).set_pools(100, 100);
    s.apply_silver_edge_break(ck);
    s.set_hp(ck, 200);
    let m2 = s.checkpoint();
    s.hero(ck).attack(foe);
    s.advance(3.s());
    assert_eq!(
        s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), m2),
        0
    );
}

#[test]
fn chaos_knight_phantasm_cap_scepter_and_reset_teardown() {
    let (mut s, [ck, _, _]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(25)
            .learn(Ab::PHANTASM, 3)
            .scepter()
            .held(),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::rad(HeroId::SVEN).at(arena_offset(1000, 1000)).held(),
    ])
    .build();

    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.wait_until(1.s(), "Scepter Phantasm spawns >=4", |s| {
        s.illusions_of(ck).len() >= 4
    });
    assert!(
        s.illusions_of(ck)
            .iter()
            .any(|&i| s.unit_view(i).hero == Some(HeroId::SVEN))
    );

    for _ in 0..5 {
        s.hero(ck)
            .refresh_hero(true, true)
            .cast(Ab::PHANTASM)
            .until_cast();
        s.advance(0.7.s());
    }
    assert!(s.illusions_of(ck).len() <= 12);
    s.hero(ck).reset_hero();
    assert!(s.illusions_of(ck).is_empty());
}

#[test]
fn chaos_knight_p0_p1_order_cast_strong_illusions_and_bkb_linkens() {
    let skills = [
        (Ab::CHAOS_BOLT, 4),
        (Ab::REALITY_RIFT, 4),
        (Ab::CHAOS_STRIKE, 4),
        (Ab::PHANTASM, 3),
    ];
    let (mut s, [ck, lion]) = duel(HeroId::CHAOS_KNIGHT, HeroId::LION, 350, 18, &skills);
    s.hero(lion).level(7).learn(Ab::HEX, 4);
    let ills = cast_phantasm(&mut s, ck);
    assert_eq!(ills.len(), 3);

    // Armageddon & End castable over wire.
    let lpos = s.view(lion).pos;
    s.hero(ck).cast_on(Ab::ARMAGEDDON, lpos).until_cast();
    s.expect_effect(ck, Ef::ARMAGEDDON_WINDUP);
    s.wait_effect(ck, Ef::ARMAGEDDON_CHARGE);
    s.hero(ck).cast(Ab::ARMAGEDDON_END).until_cast();
    s.expect_no_effect(ck, Ef::ARMAGEDDON_CHARGE);
    assert!(!s.view(ck).is_phased());

    // Strong Illusions survive enemy Lion Hex.
    let lpos2 = s.view(lion).pos;
    s.unit(ills[0]).at(east(lpos2, -200)).hold();
    s.hero(lion).cast_on(Ab::HEX, ills[0]).until_cast();
    assert!(s.try_unit_view(ills[0]).is_some());

    // Dota 7.42a build 6997: Reality Rift casts against a debuff-immune enemy (spending mana
    // and popping Linken's Sphere) without pulling or applying the armor debuff.
    s.hero(lion).item(ItemId::LINKENS_SPHERE);
    s.activate_bkb(lion);
    let mp0 = s.view(ck).mana;
    s.hero(ck).cast_on(Ab::REALITY_RIFT, lion).until_cast();
    assert!(s.view(ck).mana < mp0);
    assert!(!s.view(lion).item_ready(ItemId::LINKENS_SPHERE));
    s.expect_no_effect(lion, Ef::REALITY_RIFT_DEBUFF);
}

#[test]
fn armageddon_is_refreshed_and_spent_once_per_phantasm() {
    let (mut s, [ck, foe]) = ck(350, 6, &[(Ab::PHANTASM, 1)]);
    let fpos = s.view(foe).pos;

    s.hero(ck)
        .try_cast_on(Ab::ARMAGEDDON, fpos)
        .expect_any_rejected();
    cast_phantasm(&mut s, ck);
    s.hero(ck).cast_on(Ab::ARMAGEDDON, fpos).until_cast();
    s.wait_effect(ck, Ef::ARMAGEDDON_CHARGE);
    s.hero(ck).cast(Ab::ARMAGEDDON_END).until_cast();
    s.hero(ck)
        .try_cast_on(Ab::ARMAGEDDON, fpos)
        .expect_any_rejected();

    // Casting Phantasm again refreshes Armageddon (wait for the split stun to end before casting).
    s.hero(ck)
        .refresh_hero(true, true)
        .cast(Ab::PHANTASM)
        .until_cast();
    s.wait_effect_end(ck, Ef::PHANTASM_INVULN);
    assert!(s.view(ck).ability_ready(Ab::ARMAGEDDON));
    s.hero(ck).cast_on(Ab::ARMAGEDDON, fpos).until_cast();
    s.expect_effect(ck, Ef::ARMAGEDDON_WINDUP);
}

#[test]
fn chaos_strike_applies_creep_lifesteal_penalty() {
    let ratio_for = |vs_creep: bool| -> (i32, i32) {
        let (mut s, [ck, foe]) = ck(130, 15, &[(Ab::CHAOS_STRIKE, 4)]);
        s.hero(ck).item("item_moon_shard").item("item_hyperstone");
        s.hero(foe).items(&[ItemId::HEART; 2]);
        s.set_hp(ck, 200);
        let m = s.checkpoint();
        let max_dmg = if vs_creep {
            let creep = s.spawn_demo_melee_creep(ck, Team::Dire, arena_east(120));
            s.unit(creep).hold();
            s.hero(ck).attack(creep);
            s.wait_until(6.s(), "heals on creep", |s| {
                s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), m) > 0
            });
            *s.events_for(ck)
                .since(m)
                .damaged_unit(creep.id())
                .by_source_seat(ck)
                .by_attack()
                .amounts()
                .iter()
                .max()
                .unwrap()
        } else {
            s.hero(ck).attack(foe);
            s.wait_until(6.s(), "heals on hero", |s| {
                s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), m) > 0
            });
            *s.events_for(ck)
                .since(m)
                .damaged(foe)
                .by_source_seat(ck)
                .by_attack()
                .amounts()
                .iter()
                .max()
                .unwrap()
        };
        (
            s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), m),
            max_dmg,
        )
    };
    let ((h_heal, h_dmg), (c_heal, c_dmg)) = (ratio_for(false), ratio_for(true));
    // 7.42a 40% creep lifesteal penalty (60% efficacy): 0.45 * hero_r < creep_r < 0.75 * hero_r.
    let (lhs, rhs) = (
        i64::from(c_heal) * i64::from(h_dmg) * 100,
        i64::from(h_heal) * i64::from(c_dmg),
    );
    assert!(
        lhs > rhs * 45 && lhs < rhs * 75,
        "hero={h_heal}/{h_dmg}, creep={c_heal}/{c_dmg}"
    );
}

#[test]
fn phantasm_images_keep_full_item_potency_and_shard_bolt_images_a_quarter() {
    let (mut s, [ck, foe]) = ck(400, 18, &[(Ab::CHAOS_BOLT, 4), (Ab::PHANTASM, 3)]);
    s.hero(ck).shard().item(ItemId::DIFFUSAL_BLADE);
    s.hero(foe)
        .level(18)
        .item("item_point_booster")
        .item(ItemId::HEART);

    let phantasms = cast_phantasm(&mut s, ck);
    for &p in &phantasms {
        s.unit(p).hold();
    }

    // Measure mana burned by 1 Phantasm hit (100% item potency -> 40 mana).
    s.hero(foe).set_pools(100, 100);
    let (mp0, fpos) = (s.view(foe).mana, s.view(foe).pos);
    s.unit(phantasms[0])
        .at(east(fpos, -110))
        .attack(foe)
        .until_hit_on(foe);
    s.unit(phantasms[0]).hold();
    let phantasm_burn = mp0 - s.view(foe).mana;
    for &p in &phantasms {
        s.unit(p).at(arena_east(-2000)).hold();
    }
    s.hero(ck).control(ck, ControlKind::Disarm, 30.s());
    s.hero(foe).control(foe, ControlKind::Disarm, 30.s());

    // Shard Chaos Bolt illusion has 25% item potency -> burns ~10 mana.
    let p_ids: Vec<_> = phantasms.iter().map(|u| u.id()).collect();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, foe).until_cast();
    s.wait_until(1.5.s(), "Shard Bolt illusion spawns", |s| {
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
    s.unit(bolt_ill).attack(foe).until_hit_on(foe);
    s.unit(bolt_ill).hold();
    let bolt_burn = mp1 - s.view(foe).mana;
    assert_eq!((phantasm_burn, bolt_burn), (40, 10));
}

#[test]
fn armageddon_speed_builds_only_by_walking_and_an_attack_loses_it() {
    let dry = Vec2::from_ints(7000, 7000);
    let (mut s, [ck, foe]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT).at(dry).held(),
        Seat::dire(HeroId::PUDGE)
            .at(offset(dry, 1500, 1500))
            .passive(),
    ])
    .build();
    let base = s.view(ck).move_speed;
    s.expect_no_effect(ck, Ef::ARMAGEDDON_SPEED);

    // Walking builds Armageddon passive MS (+5 after 1s); attacking loses it immediately.
    s.hero(ck).move_to(offset(dry, 700, 700));
    s.advance(1.05.s());
    s.expect_effect(ck, Ef::ARMAGEDDON_SPEED);
    assert!(s.view(ck).move_speed >= base + fx(5));

    let ck_pos = s.view(ck).pos;
    s.hero(foe).at(east(ck_pos, 110)).hold();
    land_attack(&mut s, ck, foe);
    assert_eq!(s.view(ck).move_speed, base);

    // Being teleported/moved without walking does NOT build Armageddon speed.
    s.hero(foe).at(offset(dry, 2500, 2500)).hold();
    for i in 1..=10 {
        s.hero(ck).at(offset(dry, i * 20, i * 20)).hold();
        s.advance(100.ms());
    }
    assert_eq!(s.view(ck).move_speed, base);
}

#[test]
fn armageddon_end_stays_off_bar_until_armageddon_runs_and_cancels_on_cast() {
    let (mut s, [ck, foe]) = ck(350, 6, &[(Ab::PHANTASM, 1)]);
    assert!(
        s.view(ck).try_ability(Ab::ARMAGEDDON_END).is_none()
            && s.view(ck).ability(Ab::ARMAGEDDON).visible
    );
    cast_phantasm(&mut s, ck);

    let fpos = s.view(foe).pos;
    s.hero(ck).cast_on(Ab::ARMAGEDDON, fpos).until_cast();
    s.expect_effect(ck, Ef::ARMAGEDDON_WINDUP);
    assert!(
        s.view(ck).try_ability(Ab::ARMAGEDDON_END).is_none()
            && s.view(ck).ability(Ab::ARMAGEDDON).visible
    );

    s.wait_effect(ck, Ef::ARMAGEDDON_CHARGE);
    assert!(
        s.view(ck).ability(Ab::ARMAGEDDON_END).visible
            && !s.view(ck).ability(Ab::ARMAGEDDON).visible
    );

    s.hero(ck).cast(Ab::ARMAGEDDON_END).until_cast();
    s.expect_no_effect(ck, Ef::ARMAGEDDON_CHARGE);
    assert!(
        s.view(ck).try_ability(Ab::ARMAGEDDON_END).is_none()
            && s.view(ck).ability(Ab::ARMAGEDDON).visible
    );
}

#[test]
fn chaos_knight_reality_rift_turns_the_enemy_to_face_chaos_knight() {
    let (mut s, [ck, sven]) = pduel(
        HeroId::CHAOS_KNIGHT,
        HeroId::SVEN,
        380,
        6,
        &[(Ab::REALITY_RIFT, 1)],
    );
    let east_aim = east(s.view(sven).pos, 600);
    s.hero(sven).move_direction(east_aim);
    s.wait_until(2.s(), "Sven turns east", |s| {
        s.view(sven).facing.brads.wrapping_add(512) <= 1024
    });
    s.hero(sven).stop();
    assert!(
        s.view(sven).pos.x > s.view(ck).pos.x
            && s.view(sven).facing.brads.wrapping_add(512) <= 1024
    );

    s.hero(ck).cast_on(Ab::REALITY_RIFT, sven).until_cast();
    s.advance(0.7.s());
    assert_eq!(
        s.view(sven)
            .facing
            .brads
            .wrapping_sub(s.view(ck).facing.brads),
        32768
    );
}

fn scepter_phantasm_same_hero_seats() -> [SeatSpec; 4] {
    [
        SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
        SeatSpec::dire(HeroId::CHAOS_KNIGHT)
            .at(ARENA_EAST)
            .learn(Ab::PHANTASM, 1)
            .scepter(),
        SeatSpec::dire(HeroId::AXE).at(offset(ARENA_EAST, 0, 200)),
        SeatSpec::dire(HeroId::AXE).at(offset(ARENA_EAST, 0, 450)),
    ]
}

#[test]
fn phantasm_of_each_same_hero_ally_keeps_its_own_owner_in_team_replay() {
    let (mut s, [lina, ck, _, _]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats(scepter_phantasm_same_hero_seats())
        .build();
    s.hero(ck).cast(Ab::PHANTASM);
    s.wait_until(1.s(), "both Axe illusions exist", |srv| {
        srv.view_of(ck)
            .units()
            .filter(|u| {
                u.hero == Some(HeroId::AXE) && u.effects.iter().any(|e| e.id == Ef::ILLUSION)
            })
            .count()
            == 2
    });
    let counts = |v: TeamView<'_>| {
        [SlotId(2), SlotId(3)].map(|slot| {
            v.units()
                .filter(|u| {
                    u.team == Team::Dire && u.hero == Some(HeroId::AXE) && u.owner == Some(slot)
                })
                .count()
        })
    };
    assert_eq!(counts(s.view_of(lina)), [2, 2]);
    s.assert_replay_view_matches_at_current(Team::Radiant, counts);
}

#[test]
fn phantasms_of_two_same_hero_allies_read_the_same_live_and_in_both_team_replays_on_every_tick() {
    let (mut s, [_, ck, _, _]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats(scepter_phantasm_same_hero_seats())
        .build();
    let m = s.checkpoint();
    s.hero(ck).cast(Ab::PHANTASM);
    s.advance(1.1.s());
    assert_eq!(
        s.view_of(ck)
            .units()
            .filter(
                |u| u.hero == Some(HeroId::AXE) && u.effects.iter().any(|e| e.id == Ef::ILLUSION)
            )
            .count(),
        2
    );
    s.assert_all_replay_parity_since(m);
}

#[test]
fn chaos_knight_shard_chaos_bolt_illusion_deals_full_damage() {
    let (mut s, [ck, axe]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(11)
            .skills(&[(Ab::CHAOS_BOLT, 1), (Ab::PHANTASM, 1)])
            .shard()
            .items([ItemId::HEART; 2]),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .build();
    s.advance(40.ms());
    let (ck_min, ck_max, armor) = (
        s.view(ck).attack_damage_min,
        s.view(ck).attack_damage_max,
        s.view(axe).armor,
    );
    let exp_min = Damage::whole(ck_min)
        .mitigate(DamageKind::Physical, armor, 0)
        .floor();
    let exp_max = Damage::whole(ck_max)
        .mitigate(DamageKind::Physical, armor, 0)
        .floor()
        + 1;

    let m = s.checkpoint();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, axe);
    s.wait_until(1.5.s(), "Shard illusion spawns", |s| {
        !s.illusions_of(ck).is_empty()
    });
    let ill = s.illusions_of(ck)[0];
    s.hero(ck).stop();
    s.wait_until(3.s(), "Shard illusion hits Axe", |s| {
        s.events_for(ck)
            .since(m)
            .damaged(axe)
            .by_source(ill.id())
            .by_attack()
            .any()
    });
    let dealt = s
        .events_for(ck)
        .since(m)
        .damaged(axe)
        .by_source(ill.id())
        .by_attack()
        .amounts()[0];
    assert!(
        (exp_min - 1..=exp_max + 1).contains(&dealt),
        "dealt={dealt}, [{exp_min}..={exp_max}]"
    );
}

#[test]
fn chaos_knight_chaos_strike_lifesteal_applies_creep_penalty_and_ignores_heal_amp() {
    let (mut s, [ck, _]) = duel(
        HeroId::CHAOS_KNIGHT,
        HeroId::AXE,
        3000,
        10,
        &[(Ab::CHAOS_STRIKE, 4)],
    );
    s.hero(ck).item("item_holy_locket").set_pools(40, 100);
    let creep = s.spawn_demo_melee_creep(ck, Team::Dire, arena_east(120));
    let m = s.checkpoint();
    s.hero(ck).attack(creep);
    s.wait_until(10.s(), "Chaos Strike crit on creep", |s| {
        s.events_for(ck)
            .since(m)
            .damaged_unit(creep.id())
            .by_source_seat(ck)
            .critical()
            .any()
    });
    s.hero(ck).hold();
    let dmg = s
        .events_for(ck)
        .since(m)
        .damaged_unit(creep.id())
        .by_source_seat(ck)
        .critical()
        .amounts()[0];
    let healed = s.healed_on_by(ck, ck, Inflictor::Ability(Ab::CHAOS_STRIKE), m);
    // Chaos Strike restores 60% at 60% creep effectiveness, in whole HP.
    assert_eq!(healed, dmg * 36 / 100);
}

#[test]
fn chaos_knight_scepter_phantasm_passive_triggers_on_manta_style() {
    let (mut s, [ck, _]) = duel(
        HeroId::CHAOS_KNIGHT,
        HeroId::AXE,
        3000,
        18,
        &[(Ab::PHANTASM, 3)],
    );
    s.hero(ck).scepter().item(ItemId::MANTA);
    let mut extra = 0usize;
    for _ in 0..16 {
        s.hero(ck).refresh().use_item(ItemId::MANTA);
        s.advance(210.ms());
        let count = s.illusions_of(ck).len();
        assert!(count >= 2);
        extra += count - 2;
    }
    assert!(extra > 0);
}

#[test]
fn chaos_knight_armageddon_teleports_nearby_illusions_and_destroys_trees() {
    let (mut s, [ck, _]) = duel(
        HeroId::CHAOS_KNIGHT,
        HeroId::AXE,
        3000,
        7,
        &[(Ab::PHANTASM, 1)],
    );
    cast_phantasm(&mut s, ck);
    s.hero(ck).move_to(arena_east(-300)).until_arrived();
    s.plant_tree(ck, east(s.view(ck).pos, 120));
    assert!(!s.view_of(ck).planted_trees.is_empty());

    s.hero(ck)
        .cast_on(Ab::ARMAGEDDON, arena_east(300))
        .until_effect(ck, Ef::ARMAGEDDON_CHARGE);
    let launch = s.view(ck).pos;
    let max_d = s
        .illusions_of(ck)
        .into_iter()
        .map(|u| dist_units(s.unit_view(u).pos, launch))
        .max()
        .unwrap_or(0);
    s.advance(1.5.s());
    let dx = (s.view(ck).pos.x - launch.x).to_int();
    assert!(max_d <= 220 && s.view_of(ck).planted_trees.is_empty() && dx >= 500);
}

#[test]
fn chaos_bolt_cast_does_not_perturb_unrelated_attack_damage_rolls() {
    let attack_seq = |cast_bolt: bool| -> Vec<i32> {
        let (mut s, [ck, axe, sven, viper]) = TestServer::builder()
            .arena_defaults()
            .seed(42)
            .seats([
                SeatSpec::radiant(HeroId::CHAOS_KNIGHT)
                    .at(Vec2::from_ints(3000, 3000))
                    .learn(Ab::CHAOS_BOLT, 1),
                SeatSpec::radiant(HeroId::AXE)
                    .at(ARENA_WEST)
                    .item("item_hyperstone")
                    .item("item_hyperstone"),
                SeatSpec::dire(HeroId::SVEN).at(arena_east(120)),
                SeatSpec::dire(HeroId::VIPER).at(Vec2::from_ints(3350, 3000)),
            ])
            .build();
        s.disarm_all(&[ck, viper], 10.s());
        if cast_bolt {
            s.hero(ck).cast_on(Ab::CHAOS_BOLT, viper);
        }
        s.advance(0.7.s());
        let m = s.checkpoint();
        s.hero(axe).attack(sven);
        s.wait_until(5.s(), "5 Axe hits", |s| {
            s.events_for(axe)
                .since(m)
                .damaged(sven)
                .by_source_seat(axe)
                .by_attack()
                .count()
                >= 5
        });
        s.events_for(axe)
            .since(m)
            .damaged(sven)
            .by_source_seat(axe)
            .by_attack()
            .amounts()
            .into_iter()
            .take(5)
            .collect()
    };
    assert_eq!(attack_seq(true), attack_seq(false));
}

//! End-to-end causal tests for Bristleback.

use bota_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Team,
    UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, Seat, SeatHandle, TestServer, arena_east, arena_offset, east, ms, offset, secs,
};

use super::support::{ab_dmg, cast_hits, cast_on_hits, duel, fx, vs_pudge, wait_ab_hits};

fn bb(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::BRISTLEBACK, dx, lvl, skills)
}

#[test]
fn viscous_nasal_goo_stacks_armor_slow_linkens_and_cast_range_talent() {
    let (mut s, [b, foe]) = bb(350, 15, &[(Ab::VISCOUS_NASAL_GOO, 4)]);
    let arm0 = s.view(foe).armor.to_int();
    s.hero(b)
        .cast_on(Ab::VISCOUS_NASAL_GOO, foe)
        .until_effect(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO);
    assert_eq!(
        (
            arm0 - s.view(foe).armor.to_int(),
            s.view(foe).move_speed.to_int()
        ),
        (8, 212)
    );

    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::VISCOUS_NASAL_GOO, foe)
        .until_cast();
    s.wait_until(secs(1.5), "2nd Nasal Goo", |s| {
        arm0 - s.view(foe).armor.to_int() == 12
    });

    // L15R (+250 cast range: 650 -> 900) verified causally from 800u.
    s.hero(b).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(foe).at(arena_east(800)).hold();
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    assert!(s.view(b).pos.x > ARENA_WEST.x);
    s.hero(b)
        .at(ARENA_WEST)
        .talent(TalentSlot(3))
        .refresh_hero(true, true)
        .hold()
        .cast_on(Ab::VISCOUS_NASAL_GOO, foe)
        .until_cast();
    assert_eq!(s.view(b).pos, ARENA_WEST);
    s.hero(foe).at(arena_east(350)).hold();
    s.advance(secs(1.0));

    // Linken's Sphere blocks Nasal Goo.
    s.activate_lotus(foe);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.wait_effect_end(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO);
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::VISCOUS_NASAL_GOO, foe)
        .until_cast();
    s.advance(secs(0.8));
    s.expect_no_effect(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO);
}

#[test]
fn quill_spray_stacks_physical_pierces_bkb_and_caps_at_max() {
    let (mut s, [b, foe, dire_sven]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(20)
            .learn(Ab::QUILL_SPRAY, 4)
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(25)
            .items([ItemId::HEART; 2])
            .held(),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(250, 120))
            .level(7)
            .learn(Ab::WARCRY, 4)
            .held(),
    ])
    .build();
    s.activate_bkb(foe);
    s.hero(foe).hold();

    let d1: i32 = cast_hits(&mut s, b, Ab::QUILL_SPRAY, foe).iter().sum();
    s.hero(b).refresh_hero(true, true);
    let d2: i32 = cast_hits(&mut s, b, Ab::QUILL_SPRAY, foe).iter().sum();
    assert!(d1 > 0 && d2 > d1);

    // 25 rapid casts cap at 20 modifiers without evicting Warcry.
    s.wtf(true);
    s.hero(dire_sven).cast(Ab::WARCRY).until_cast();
    s.expect_effect(foe, Ef::WARCRY);
    for _ in 0..25 {
        s.hero(foe).set_pools(100, 100);
        s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    }
    assert!(
        s.view(foe)
            .effects
            .iter()
            .filter(|e| e.id == Ef::BRISTLEBACK_QUILL_SPRAY)
            .count()
            <= 20
    );
    s.expect_effect(foe, Ef::WARCRY);
}

#[test]
fn bristleback_passive_rear_side_reduction_and_auto_quill_release() {
    let mid = Vec2::from_ints(8192, 8192);
    let (mut s, [b, bane]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .at(mid)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .passive(),
        Seat::dire(HeroId::BANE)
            .at(east(mid, 250))
            .level(10)
            .learn(Ab::BRAIN_SAP, 3)
            .held(),
    ])
    .build();

    // Front hit -> full 230 Pure.
    s.hero(b).move_to(east(mid, 100));
    s.advance(ms(250));
    s.hero(b).hold().at(mid);
    assert_eq!(cast_on_hits(&mut s, bane, Ab::BRAIN_SAP, b, b), [230]);

    // Rear hit (walking west) -> 40% reduction (138), 2nd rear hit crosses 200 -> auto Quill Spray.
    s.hero(bane)
        .at(east(mid, 1200))
        .refresh_hero(true, true)
        .hold();
    s.hero(b).move_to(east(mid, -600));
    s.advance(ms(500));
    let bp = s.view(b).pos;
    assert!(bp.x < mid.x);
    s.hero(bane).at(east(bp, 250)).hold();
    assert_eq!(cast_on_hits(&mut s, bane, Ab::BRAIN_SAP, b, b), [138]);

    let bp2 = s.view(b).pos;
    s.hero(bane)
        .at(east(bp2, 250))
        .refresh_hero(true, true)
        .hold();
    let mq = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    assert!(ab_dmg(&s, b, mq, bane, Ab::QUILL_SPRAY) > 0);

    // Enemy Dire Mid T1 rear hit reduced ~40% vs front hit.
    let tu = s
        .view_of(b)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Tower
                && u.max_hp == 1800
                && (u.pos.x - u.pos.y).abs() < fx(1500)
        })
        .unwrap();
    let (tower, tpos) = (s.unit_handle(b, tu.id), tu.pos);
    s.hero(b)
        .set_pools(100, 100)
        .at(offset(tpos, -260, -260))
        .control(b, ControlKind::Disarm, secs(30.0));
    s.hero(b).move_to(offset(tpos, -200, -200));
    s.advance(ms(250));
    s.hero(b).hold();
    let tower_hit = |s: &mut TestServer| {
        let m = s.checkpoint();
        s.wait_until(secs(3.0), "tower hits BB", |s| {
            s.events_for(b)
                .since(m)
                .damaged(b)
                .by_source(tower.id())
                .any()
        });
        s.events_for(b)
            .since(m)
            .damaged(b)
            .by_source(tower.id())
            .amounts()[0]
    };
    let tf = tower_hit(&mut s);
    s.hero(b).move_to(offset(tpos, -900, -900));
    s.advance(ms(450));
    let tr = tower_hit(&mut s);
    assert!(tr * 10 <= tf * 7, "front={tf}, rear={tr}");

    // Break disables rear reduction (back to 230).
    s.hero(b).at(mid).set_pools(100, 100);
    s.hero(b).move_to(east(mid, -300));
    s.advance(ms(500));
    s.hero(b).hold();
    let bbp = s.view(b).pos;
    s.apply_silver_edge_break(b);
    s.hero(bane).at(east(bbp, 250)).refresh_hero(true, true);
    assert_eq!(cast_on_hits(&mut s, bane, Ab::BRAIN_SAP, b, b), [230]);
}

#[test]
fn bristleback_scepter_barrage_and_shard_hairball() {
    let skills = [
        (Ab::VISCOUS_NASAL_GOO, 4),
        (Ab::QUILL_SPRAY, 4),
        (Ab::BRISTLEBACK, 4),
        (Ab::WARPATH, 3),
    ];
    let (mut s, [b, foe]) = bb(300, 18, &skills);
    s.hero(foe).level(20);
    let fpos = s.view(foe).pos;
    s.hero(b)
        .try_cast_on(Ab::BRISTLEBACK, fpos)
        .expect_any_rejected();

    let m1 = s.checkpoint();
    s.hero(b)
        .scepter()
        .cast_on(Ab::BRISTLEBACK, fpos)
        .until_cast();
    s.expect_effect(b, Ef::BRISTLEBACK_ACTIVE);
    wait_ab_hits(&mut s, b, m1, foe, Ab::QUILL_SPRAY, secs(3.0));

    // Shard Hairball applies Nasal Goo + Quill Spray.
    s.hero(b)
        .reset_hero()
        .at(ARENA_WEST)
        .level(18)
        .skills(&[(Ab::VISCOUS_NASAL_GOO, 4), (Ab::QUILL_SPRAY, 4)])
        .shard()
        .hold();
    s.hero(foe).set_pools(100, 100);
    s.activate_lotus(foe);
    s.hero(foe).hold();
    s.wait_effect_end(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO);
    let (m2, fpos2) = (s.checkpoint(), s.view(foe).pos);
    s.hero(b)
        .cast_on(Ab::HAIRBALL, fpos2)
        .until_effect(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO);
    assert!(ab_dmg(&s, b, m2, foe, Ab::QUILL_SPRAY) > 0);
}

#[test]
fn warpath_stacks_on_casts_and_prickly_amps_rear_damage_and_debuffs() {
    let (mut s, [b, foe]) = bb(
        250,
        25,
        &[
            (Ab::VISCOUS_NASAL_GOO, 4),
            (Ab::QUILL_SPRAY, 4),
            (Ab::WARPATH, 3),
        ],
    );
    s.hero(b).talent(TalentSlot(6));
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(250));
    s.unit(creep).hold();

    s.hero(b).move_to(arena_east(40));
    s.advance(ms(150));
    s.hero(b).hold().at(ARENA_WEST);
    let (dmg0, mf) = (s.view(b).attack_damage, s.checkpoint());
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.expect_effect(b, Ef::BRISTLEBACK_WARPATH);
    assert_eq!(s.view(b).attack_damage - dmg0, 38);
    let (fh, fc) = (
        ab_dmg(&s, b, mf, foe, Ab::QUILL_SPRAY),
        ab_dmg(&s, b, mf, creep, Ab::QUILL_SPRAY),
    );

    // Facing away: Prickly amps rear hero damage & debuff >14s, NOT creep damage.
    let mid = Vec2::from_ints(8192, 8192);
    let (mut s2, [b2, f2]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .at(mid)
            .level(25)
            .learn(Ab::QUILL_SPRAY, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).at(east(mid, 1200)).held(),
    ])
    .build();
    let c2 = s2.spawn_demo_melee_creep(b2, Team::Dire, east(mid, 1200));
    s2.unit(c2).hold();
    s2.hero(b2).move_to(east(mid, -600));
    s2.advance(ms(500));
    let bp = s2.view(b2).pos;
    assert!(bp.x < mid.x);
    s2.hero(f2).at(east(bp, 250)).hold();
    s2.unit(c2).at(east(bp, 250)).hold();
    let mr = s2.checkpoint();
    s2.hero(b2).cast(Ab::QUILL_SPRAY).until_cast();
    assert!(ab_dmg(&s2, b2, mr, f2, Ab::QUILL_SPRAY) > fh);
    assert_eq!(ab_dmg(&s2, b2, mr, c2, Ab::QUILL_SPRAY), fc);
    assert!(
        s2.view(f2)
            .effect_duration(Ef::BRISTLEBACK_QUILL_SPRAY)
            .unwrap()
            > secs(14.0)
    );
    s2.hero(b2).reset_hero();
}

#[test]
fn rank_two_warpath_keeps_its_half_percent_move_speed_per_stack() {
    let (mut s, [b, _]) = bb(1200, 12, &[(Ab::QUILL_SPRAY, 1), (Ab::WARPATH, 2)]);
    s.wtf(true);
    let ms0 = s.view(b).move_speed;
    s.hero(b)
        .cast(Ab::QUILL_SPRAY)
        .until_cast()
        .cast(Ab::QUILL_SPRAY)
        .until_cast();
    assert_eq!(s.view(b).move_speed, ms0 * fx(105) / fx(100));
}

#[test]
fn bristleback_existing_warpath_stack_damage_survives_break() {
    let (mut s, [b, viper]) = duel(
        HeroId::BRISTLEBACK,
        HeroId::VIPER,
        250,
        6,
        &[(Ab::WARPATH, 1), (Ab::QUILL_SPRAY, 1)],
    );
    s.hero(viper).level(6).learn(Ab::VIPER_STRIKE, 1);
    let dmg0 = s.view(b).attack_damage;
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.wait_until(secs(1.0), "Warpath +12", |s| {
        s.view(b).attack_damage == dmg0 + 12
    });
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, b).until_cast();
    s.wait_status(b, StatusFlags::BROKEN);
    assert_eq!(s.view(b).attack_damage, dmg0 + 12);
}

#[test]
fn bristleback_quill_spray_autocast_fires_automatically() {
    let (mut s, [b, axe]) = duel(
        HeroId::BRISTLEBACK,
        HeroId::AXE,
        250,
        1,
        &[(Ab::QUILL_SPRAY, 1)],
    );
    s.hero(b).toggle_auto(Ab::QUILL_SPRAY);
    s.wait_effect(axe, Ef::BRISTLEBACK_QUILL_SPRAY);
    assert!(s.view(b).ability_cooldown_remaining(Ab::QUILL_SPRAY) > secs(0.0));
}

#[test]
fn bristleback_excess_rear_damage_releases_multiple_quills_and_warpath_stacks() {
    let p0 = Vec2::from_ints(8192, 8192);
    let (mut s, [b, sven]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .at(p0)
            .level(18)
            .skills(&[(Ab::BRISTLEBACK, 4), (Ab::QUILL_SPRAY, 4), (Ab::WARPATH, 3)])
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(east(p0, 500))
            .level(18)
            .items([ItemId::RAPIER; 5])
            .held(),
    ])
    .build();
    s.hero(b).move_to(east(p0, -300));
    s.advance(ms(600));
    s.hero(b).hold();
    let bp = s.view(b).pos;
    assert!(bp.x < p0.x);
    s.hero(sven).at(east(bp, 110)).stun(b, secs(1.2));
    let hit = s.hero(sven).attack(b).until_hit_on(b).amounts_on(b)[0];
    s.hero(sven).stop();
    s.advance(secs(0.85));
    assert!(hit >= 550, "hit={hit}");
    let exp = (hit / 200) as u32;
    assert_eq!(
        (
            s.view(sven).effect_stack_count(Ef::BRISTLEBACK_QUILL_SPRAY),
            s.view(b).effect_stack_count(Ef::BRISTLEBACK_WARPATH)
        ),
        (exp, exp)
    );
}

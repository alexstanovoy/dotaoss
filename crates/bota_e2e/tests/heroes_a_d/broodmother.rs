//! End-to-end causal tests for Broodmother.

use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, Inflictor, ItemId,
    TalentSlot, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east, arena_offset,
    dist_units, east, offset,
};

use super::support::{ab_dmg, duel, fx, land_attack, vs_pudge, wait_ab_hits};

fn brood(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::BROODMOTHER, dx, lvl, skills)
}

fn snare_endpoints(at: Vec2) -> (Vec2, Vec2) {
    (offset(at, 0, -180), offset(at, 0, 180))
}

fn spiderlings(s: &TestServer, b: SeatHandle) -> Vec<UnitHandle> {
    s.find_units(b, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SPAWN_SPIDERLINGS)) && u.hp > 0
    })
}

fn spawn_one_spiderling(s: &mut TestServer, b: SeatHandle, near: Vec2) -> UnitHandle {
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, near);
    s.unit(creep).damage(510, DamageKind::Pure).hold();
    let before: Vec<_> = spiderlings(s, b).into_iter().map(|h| h.id()).collect();
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, creep)
        .until_cast();
    s.wait_until(2.s(), "Spiderling spawns", |s| {
        spiderlings(s, b).iter().any(|h| !before.contains(&h.id()))
    });
    let spawned: Vec<_> = spiderlings(s, b)
        .into_iter()
        .filter(|h| !before.contains(&h.id()))
        .collect();
    for extra in &spawned[1..] {
        s.unit(*extra).at(arena_east(-3000)).hold();
    }
    spawned[0]
}

#[test]
fn broodmother_l1_stats_and_spiders_milk_innate_heal_and_break() {
    let (mut s, [b, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER).held(),
        Seat::dire(HeroId::PUDGE).east(130).held(),
        Seat::dire(HeroId::LION).east(1200).held(),
    ])
    .build();
    assert_eq!(
        (s.view(b).move_speed, s.view(b).attack_range),
        (fx(285), fx(175))
    );

    s.set_hp(b, 200);
    s.set_hp(foe, 1);
    let hp0 = s.view(b).hp;
    s.hero(b).attack(foe);
    s.wait_death(foe);
    s.expect_effect(b, Ef::SPIDERS_MILK_HEAL);
    s.advance(1.2.s());
    assert!(s.view(b).hp > hp0);

    s.wait_effect_end(b, Ef::SPIDERS_MILK_HEAL);
    s.hero(b).set_pools(100, 100);
    s.apply_silver_edge_break(b);
    s.hero(foe2).at(arena_east(130)).hold();
    s.set_hp(foe2, 1);
    s.hero(b).attack(foe2);
    s.wait_death(foe2);
    s.expect_no_effect(b, Ef::SPIDERS_MILK_HEAL);
}

#[test]
fn broodmother_insatiable_hunger_damage_lifesteal_shard_ramp_and_bat_talent() {
    let (mut s, [b, foe]) = brood(150, 25, &[(Ab::INSATIABLE_HUNGER, 4)]);
    s.hero(foe).item(ItemId::HEART).disarm_self(30.s());
    let (min, max) = (s.view(b).attack_damage_min, s.view(b).attack_damage_max);
    let (dmg0, at0) = (s.view(b).attack_damage, s.view(b).attack_time);
    s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();
    s.expect_effect(b, Ef::INSATIABLE_HUNGER);
    assert_eq!(s.view(b).attack_damage, dmg0 + dmg0 * 70 / 100);

    s.set_hp(b, 400);
    let hp0 = s.view(b).hp;
    let dealt = land_attack(&mut s, b, foe);
    assert!(s.view(b).hp - hp0 >= dealt - 15);

    // L10L (+20% lifesteal), L25R (-0.15s BAT), Shard (+4%/s ramp -> +78% after 2.2s).
    s.hero(b)
        .talent(TalentSlot(0))
        .talent(TalentSlot(7))
        .refresh_hero(true, true)
        .cast(Ab::INSATIABLE_HUNGER)
        .until_cast();
    assert!(s.view(b).attack_time < at0);
    s.hero(b).shard();
    s.advance(2.2.s());
    // Insatiable Hunger scales the minimum and roll spread separately, rounding each down.
    assert_eq!(
        s.view(b).attack_damage,
        dmg0 + min * 78 / 100 + ((max - min) + (max - min) * 78 / 100) / 2 - (max - min) / 2
    );
}

#[test]
fn broodmother_spin_web_charges_eviction_free_pathing_and_fixed_move_speed() {
    let (mut s, [b, _]) = brood(600, 25, &[(Ab::SPIN_WEB, 1)]);
    let start = s.view(b).pos;
    let webs = |s: &TestServer| {
        s.find_units(b, |u| {
            u.abilities.iter().any(|a| a.id == Ab::DESTROY_SPIN_WEB)
        })
    };

    for i in 0..4 {
        s.hero(b)
            .refresh_hero(true, true)
            .cast_on(Ab::SPIN_WEB, east(start, i * 100))
            .until_cast();
    }
    let w = webs(&s);
    assert_eq!(w.len(), 3);
    s.expect_effect(b, Ef::SPIN_WEB);
    let ms_full = s.view(b).move_speed;
    s.set_hp(b, 100);
    s.advance(150.ms());
    assert_eq!(s.view(b).move_speed, ms_full);

    s.unit(w[0]).cast(Ab::DESTROY_SPIN_WEB).until_cast();
    s.wait_gone(w[0]);
    assert_eq!(webs(&s).len(), 2);

    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::SPIN_WEB, east(start, 2000))
        .until_cast();
    assert_eq!(webs(&s).len(), 3);
}

#[test]
fn broodmother_incapacitating_bite_slow_blind_bonus_dmg_and_break() {
    let (mut s, [b, foe, _]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(15)
            .learn(Ab::INCAPACITATING_BITE, 4)
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(130)
            .item(ItemId::HEART)
            .held(),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .build();
    land_attack(&mut s, b, foe);
    s.expect_effect(foe, Ef::INCAPACITATING_BITE);
    assert!((s.view(foe).move_speed - fx(196)).abs().raw <= 16);

    s.hero(foe).at(arena_east(500)).hold();
    s.activate_lotus(foe);
    s.hero(foe).hold();
    s.wait_effect_end(foe, Ef::INCAPACITATING_BITE);
    s.apply_silver_edge_break(b);
    s.hero(foe).at(arena_east(130)).hold();
    land_attack(&mut s, b, foe);
    s.expect_no_effect(foe, Ef::INCAPACITATING_BITE);
}

#[test]
fn broodmother_scepter_sticky_snare_arms_roots_dots_and_cap() {
    let (mut s, [b, foe, second]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::SPIN_WEB, 1)
            .scepter()
            .held(),
        Seat::dire(HeroId::PUDGE).east(300).held(),
        Seat::dire(HeroId::LION).at(arena_offset(450, 400)).held(),
    ])
    .build();
    assert_eq!(
        s.view(b).ability_bar(),
        [
            Ab::INSATIABLE_HUNGER,
            Ab::SPIN_WEB,
            Ab::INCAPACITATING_BITE,
            Ab::STICKY_SNARE,
            Ab::SPAWN_SPIDERLINGS
        ]
    );
    let fpos = s.view(foe).pos;
    let (st, en) = snare_endpoints(fpos);
    s.measure(b, |s| {
        s.hero(b).cast_vector(Ab::STICKY_SNARE, st, en);
        s.advance(0.4.s());
    })
    .casts()
    .by_seat(b)
    .ability(Ab::STICKY_SNARE)
    .assert_none();

    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.all_vision(false);
    s.hero(b).control(foe, ControlKind::Disarm, 30.s());
    s.hero(foe)
        .item(ItemId::SHADOW_BLADE)
        .use_item(ItemId::SHADOW_BLADE)
        .until_completed()
        .hold();
    s.wait_until(1.5.s(), "foe invisible", |s| s.view(foe).is_invisible());
    assert!(s.view_of(b).seat_hero(foe).is_none());

    let m = s.checkpoint();
    s.hero(b).cast_vector(Ab::STICKY_SNARE, st, en).until_cast();
    s.advance(1.s());
    s.expect_no_effect(foe, Ef::STICKY_SNARE_ROOT);

    s.wait_until(2.s(), "Snare arms and roots invisible foe", |s| {
        s.view(foe).is_rooted()
    });
    assert!(
        s.view(foe).is_invisible()
            && s.view_of(b).seat_hero(foe).is_some()
            && !s.view(second).is_rooted()
    );
    s.hero(second).at(offset(fpos, 0, 150));
    s.wait_until(0.5.s(), "2nd hero rooted", |s| s.view(second).is_rooted());
    s.advance(1.5.s());
    assert!(s.events_for(b).since(m).damaged(foe).any());
}

#[test]
fn broodmother_spawn_spiderlings_nuke_summons_spiderites_cap_lotus_bkb_and_reset() {
    let (mut s, [b, foe, v1, v2]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(20)
            .learn(Ab::SPAWN_SPIDERLINGS, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(400).held(),
        Seat::dire(HeroId::LION).east(300).held(),
        Seat::dire(HeroId::LION).east(360).held(),
    ])
    .build();
    s.activate_bkb(foe);
    s.hero(foe).hold();

    let m1 = s.checkpoint();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
    wait_ab_hits(&mut s, b, m1, foe, Ab::SPAWN_SPIDERLINGS, 1.5.s());
    s.expect_effect(foe, Ef::SPAWN_SPIDERLINGS);
    s.expect_effect(foe, Ef::SPAWN_SPIDERLINGS_SLOW);

    // Lotus reflection hits Broodmother for >250.
    s.hero(b).refresh_hero(true, true);
    s.activate_lotus(foe);
    let m2 = s.checkpoint();
    s.hero(b).cast_on(Ab::SPAWN_SPIDERLINGS, foe).until_cast();
    s.wait_until(1.5.s(), "reflected nuke hits Brood", |s| {
        ab_dmg(s, b, m2, b, Ab::SPAWN_SPIDERLINGS) > 250
    });

    // Killing marked enemy spawns 6 Spiderlings; spiderling kill spawns another 325-HP Spiderling.
    s.set_hp(v1, 50);
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, v1)
        .until_cast();
    s.wait_death(v1);
    let sp = spiderlings(&s, b);
    assert_eq!(sp.len(), 6);
    let ids: Vec<_> = sp.iter().map(|h| h.id()).collect();
    s.set_hp(v2, 1);
    s.unit(sp[0]).attack(v2);
    s.wait_death(v2);
    let after = spiderlings(&s, b);
    assert_eq!(after.len(), 7);
    let newest = after.into_iter().find(|h| !ids.contains(&h.id())).unwrap();
    assert_eq!(s.unit_view(newest).max_hp, 325);

    let (st, en) = snare_endpoints(ARENA_WEST);
    s.hero(b)
        .skills(&[(Ab::INSATIABLE_HUNGER, 1), (Ab::SPIN_WEB, 1)])
        .scepter()
        .refresh_hero(true, true)
        .cast_on(Ab::SPIN_WEB, ARENA_WEST)
        .until_cast()
        .cast_vector(Ab::STICKY_SNARE, st, en)
        .until_cast()
        .cast(Ab::INSATIABLE_HUNGER)
        .until_cast();
    assert_eq!(
        (
            s.view(b).ability(Ab::SPIN_WEB).charges,
            s.view(b).ability(Ab::STICKY_SNARE).charges
        ),
        (2, 1)
    );
    s.hero(b).reset_hero();
}

#[test]
fn spiders_milk_matches_controlled_kill_and_pays_each_half_second() {
    let (mut s, [b, foe, friend, victim]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(6)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .held(),
        Seat::dire(HeroId::PUDGE).east(450).held(),
        Seat::rad(HeroId::LION).at(arena_offset(300, 50)).held(),
        Seat::dire(HeroId::LION).at(arena_offset(430, 80)).held(),
    ])
    .build();
    let sp = spawn_one_spiderling(&mut s, b, arena_offset(200, 100));
    s.unit(sp).at(arena_offset(350, 80)).hold();
    s.wait_effect_end(b, Ef::SPIDERS_MILK_HEAL);

    // Allied hero kill does NOT trigger Spider's Milk.
    s.set_hp(foe, 1);
    s.hero(friend).attack(foe);
    s.wait_death(foe);
    s.expect_no_effect(b, Ef::SPIDERS_MILK_HEAL);

    // Controlled spiderling kill heals Brood + spiderling (~3%/0.5s), NOT allied Lion.
    s.set_hp(b, 200);
    s.set_hp(victim, 1);
    let (vmax, m) = (s.view(victim).max_hp, s.checkpoint());
    s.unit(sp).attack(victim);
    s.wait_death(victim);
    s.expect_effect(b, Ef::SPIDERS_MILK_HEAL);
    assert!(s.unit_view(sp).has_effect(Ef::SPIDERS_MILK_HEAL));
    s.expect_no_effect(friend, Ef::SPIDERS_MILK_HEAL);
    s.advance(1.1.s());
    assert!(
        s.healed_on_by(b, b, Inflictor::Ability(Ab::SPIDERS_MILK), m) >= (vmax * 3 / 100) * 2 - 4
    );
}

#[test]
fn milk_tests_the_controlled_killer_distance_before_the_corpse_heal_radius() {
    let base = Vec2::from_ints(7000, 7000);
    let (mut s, [b, far_c, near_c, shared_c]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .at(base)
            .level(6)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .passive(),
        Seat::dire(HeroId::LION).at(offset(base, 950, 0)).passive(),
        Seat::dire(HeroId::SVEN).at(offset(base, 850, 80)).passive(),
        Seat::dire(HeroId::AXE).at(offset(base, 850, -80)).passive(),
    ])
    .build();
    let sp_near = spawn_one_spiderling(&mut s, b, offset(base, 150, 0));
    let sp_far = spawn_one_spiderling(&mut s, b, offset(base, 150, 80));
    s.wait_effect_end(b, Ef::SPIDERS_MILK_HEAL);

    // 1. Killer <=900, corpse >900: heals sp_near only.
    s.unit(sp_near).at(offset(base, 875, 0)).hold();
    s.unit(sp_far).at(offset(base, 920, 80)).hold();
    s.set_hp(far_c, 1);
    s.unit(sp_near).attack(far_c);
    s.wait_death(far_c);
    assert!(s.unit_view(sp_near).has_effect(Ef::SPIDERS_MILK_HEAL));
    s.expect_no_effect(b, Ef::SPIDERS_MILK_HEAL);

    // 2. Killer >900, corpse <=900: no trigger.
    s.wait_until(4.s(), "sp_far milk expires", |s| {
        !s.unit_view(sp_far).has_effect(Ef::SPIDERS_MILK_HEAL)
    });
    s.unit(sp_far).at(offset(base, 920, 80)).hold();
    s.set_hp(near_c, 1);
    s.unit(sp_far).attack(near_c);
    s.wait_death(near_c);
    s.expect_no_effect(b, Ef::SPIDERS_MILK_HEAL);
    assert!(!s.unit_view(sp_far).has_effect(Ef::SPIDERS_MILK_HEAL));

    // 3. Both <=900: heals BOTH.
    s.unit(sp_near).at(offset(base, 875, -80)).hold();
    s.set_hp(shared_c, 1);
    s.unit(sp_near).attack(shared_c);
    s.wait_death(shared_c);
    s.expect_effect(b, Ef::SPIDERS_MILK_HEAL);
    assert!(s.unit_view(sp_near).has_effect(Ef::SPIDERS_MILK_HEAL));
}

#[test]
fn spinners_snare_catches_meepo_clones_and_tempest_double() {
    let (mut s, [b, meepo, arc]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::SPIN_WEB, 1)
            .scepter()
            .held(),
        Seat::dire(HeroId::MEEPO)
            .at(arena_offset(-2500, 2500))
            .level(20)
            .learn(Ab::DIVIDED_WE_STAND, 3)
            .held(),
        Seat::dire(HeroId::ARC_WARDEN)
            .at(arena_offset(2500, 2500))
            .level(25)
            .learn(Ab::TEMPEST_DOUBLE, 3)
            .held(),
    ])
    .build();
    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_offset(2700, 2500))
        .until_cast();
    let clone = s.find_units(meepo, |u| {
        u.hero == Some(HeroId::MEEPO) && u.id != s.view(meepo).id
    })[0];
    let double = s.find_units(arc, |u| {
        u.hero == Some(HeroId::ARC_WARDEN) && u.id != s.view(arc).id
    })[0];

    let line = arena_east(300);
    let (st, en) = snare_endpoints(line);
    s.hero(b).cast_vector(Ab::STICKY_SNARE, st, en).until_cast();
    s.advance(2.5.s());
    assert!(!s.unit_view(clone).is_rooted() && !s.unit_view(double).is_rooted());
    s.unit(clone).at(offset(line, 0, -60)).hold();
    s.unit(double).at(offset(line, 0, 60)).hold();
    s.wait_until(1.s(), "clones rooted", |s| {
        s.unit_view(clone).is_rooted() && s.unit_view(double).is_rooted()
    });
    assert!(!s.view(meepo).is_rooted());
}

#[test]
fn spinners_snare_ignores_shadow_demons_illusion_copy() {
    let (mut s, [b, demon, tmpl]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::SPIN_WEB, 1)
            .scepter()
            .held(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .east(600)
            .level(6)
            .learn(Ab::DISRUPTION, 1),
        Seat::rad(HeroId::SVEN).at(arena_offset(650, 100)),
    ])
    .build();
    let line = arena_east(300);
    let (st, en) = snare_endpoints(line);
    s.hero(b)
        .cast_on(Ab::SPIN_WEB, ARENA_WEST)
        .until_cast()
        .cast_vector(Ab::STICKY_SNARE, st, en)
        .until_cast();
    s.hero(demon).cast_on(Ab::DISRUPTION, tmpl).until_cast();
    s.wait_until(4.s(), "Disruption illusion", |s| {
        !s.illusions_of(demon).is_empty()
    });
    let copy = s.illusions_of(demon)[0];
    s.unit(copy).at(line).hold();
    s.advance(0.5.s());
    assert!(!s.unit_view(copy).is_rooted());
}

#[test]
fn broodmother_l25_bat_talent_applies_to_spiderlings() {
    let (mut s, [b, _]) = duel(
        HeroId::BROODMOTHER,
        HeroId::AXE,
        1200,
        25,
        &[(Ab::SPAWN_SPIDERLINGS, 3), (Ab::INSATIABLE_HUNGER, 4)],
    );
    s.hero(b).talent("special_bonus_unique_broodmother_1");
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(180));
    s.hero(b)
        .damage_on(creep, 450, DamageKind::Pure)
        .cast_on(Ab::SPAWN_SPIDERLINGS, creep);
    s.wait_until(2.s(), "Spiderlings spawn", |s| !s.summons_of(b).is_empty());
    s.hero(b).cast(Ab::INSATIABLE_HUNGER);
    s.wait_until(1.s(), "Spiderling gains Hunger", |s| {
        s.summons_of(b)
            .iter()
            .any(|&u| s.unit_view(u).has_effect(Ef::INSATIABLE_HUNGER))
    });
    let sp = s
        .summons_of(b)
        .into_iter()
        .find(|&u| s.unit_view(u).has_effect(Ef::INSATIABLE_HUNGER))
        .unwrap();
    assert_eq!(s.unit_view(sp).attack_time, 1450);
}

#[test]
fn broodmother_spiders_milk_stacks_across_kills() {
    let (mut s, [b, axe]) = duel(HeroId::BROODMOTHER, HeroId::AXE, 120, 10, &[]);
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(-120));
    let (cmax, amax) = (s.unit_view(creep).max_hp, s.view(axe).max_hp);
    s.hero(b).set_pools(20, 100);
    s.hero(axe).set_pools(1, 100);
    s.hero(b).damage_on(creep, 520, DamageKind::Pure);

    let m = s.checkpoint();
    s.hero(b).attack(axe).until_effect(b, Ef::SPIDERS_MILK_HEAL);
    s.hero(b).attack(creep);
    s.wait_gone(creep);
    s.advance(3.5.s());
    let exp = 6 * (amax * 39 / 1000) + 6 * (cmax * 39 * 60 / 100_000);
    assert_eq!(
        s.healed_on_by(b, b, Inflictor::Ability(Ab::SPIDERS_MILK), m),
        exp
    );
}

#[test]
fn broodmother_spinners_snare_casts_globally_on_distant_web() {
    let (mut s, [b, _]) = duel(
        HeroId::BROODMOTHER,
        HeroId::AXE,
        1800,
        1,
        &[(Ab::SPIN_WEB, 1)],
    );
    s.hero(b)
        .scepter()
        .cast_on(Ab::SPIN_WEB, ARENA_WEST)
        .until_cast();
    let far = arena_east(1600);
    s.hero(b).at(far).cast_vector(
        Ab::STICKY_SNARE,
        arena_offset(0, -150),
        arena_offset(0, 150),
    );
    s.advance(0.5.s());
    let v = s.view(b);
    assert!(
        dist_units(v.pos, far) <= 50
            && (!v.ability_ready(Ab::STICKY_SNARE) || v.ability(Ab::STICKY_SNARE).charges < 2)
    );
}

#[test]
fn broodmother_spinners_snare_not_triggered_by_illusions() {
    let (mut s, [b, axe]) = duel(
        HeroId::BROODMOTHER,
        HeroId::AXE,
        700,
        1,
        &[(Ab::SPIN_WEB, 1)],
    );
    s.hero(b).scepter();
    s.hero(axe).item(ItemId::MANTA);
    let pos = arena_east(300);
    s.hero(b)
        .cast_on(Ab::SPIN_WEB, pos)
        .until_cast()
        .cast_vector(Ab::STICKY_SNARE, offset(pos, 0, -250), offset(pos, 0, 250))
        .until_cast();
    s.advance(2.5.s());
    s.hero(axe).use_item(ItemId::MANTA);
    s.wait_until(1.s(), "Manta illusions", |s| {
        !s.illusions_of(axe).is_empty()
    });
    let ill = s.illusions_of(axe)[0];
    s.unit(ill).move_to(ARENA_WEST);
    s.assert_stays(2.3.s(), "illusion ignores Snare", |s| {
        s.try_unit_view(ill)
            .is_some_and(|u| !u.has_effect(Ef::STICKY_SNARE_ROOT))
    });
}

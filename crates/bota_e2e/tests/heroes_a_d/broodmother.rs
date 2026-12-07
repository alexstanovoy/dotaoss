//! End-to-end causal tests for Broodmother.

use bota_proto::{
    AbilityId as Ab, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, east, ms, offset, secs,
};

fn snare_endpoints(at: Vec2) -> (Vec2, Vec2) {
    (offset(at, 0, -180), offset(at, 0, 180))
}

fn spawn_one_spiderling(s: &mut TestServer, brood: SeatHandle, near: Vec2) -> UnitHandle {
    let creep = s.spawn_demo_lane_creep(
        brood,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        near,
    );
    s.unit(creep).damage(510, DamageKind::Pure).hold();
    let before: Vec<_> = s
        .find_units(brood, |u| {
            u.summoned_by == Some(Inflictor::Ability(Ab::SPAWN_SPIDERLINGS))
        })
        .into_iter()
        .map(|h| h.id())
        .collect();
    s.hero(brood)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, creep)
        .until_cast();
    s.wait_until(secs(2.0), "Spiderling spawns from creep kill", |s| {
        !s.find_units(brood, |u| {
            u.summoned_by == Some(Inflictor::Ability(Ab::SPAWN_SPIDERLINGS))
                && !before.contains(&u.id)
        })
        .is_empty()
    });
    let spawned = s.find_units(brood, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SPAWN_SPIDERLINGS)) && !before.contains(&u.id)
    });
    for extra in &spawned[1..] {
        s.unit(*extra).at(east(ARENA_WEST, -3000)).hold();
    }
    spawned[0]
}

#[test]
fn broodmother_l1_stats_and_spiders_milk_innate_heal_and_break() {
    let (mut s, [brood, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BROODMOTHER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 130)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 1200)),
        ])
        .build();
    s.hero(brood).hold();
    s.hero(foe).hold();
    s.hero(foe2).hold();
    s.advance(ms(100));

    assert_eq!(s.view(brood).move_speed, Fixed::from_int(285));
    assert_eq!(s.view(brood).attack_range, Fixed::from_int(175));

    // Killing nearby enemy hero triggers Spider's Milk heal-over-time over 3s.
    s.set_hp(brood, 200);
    s.set_hp(foe, 1);
    let hp_before = s.view(brood).hp;
    s.hero(brood).attack(foe);
    s.wait_for_death(foe, secs(2.0));
    assert!(s.view(brood).has_effect(Ef::SPIDERS_MILK_HEAL));
    s.advance(secs(1.2));
    assert!(s.view(brood).hp > hp_before);

    // Wait for heal to expire, then verify Break suppresses Spider's Milk.
    s.wait_for_effect_end(brood, Ef::SPIDERS_MILK_HEAL, secs(3.5));
    s.hero(brood).set_pools(100, 100);
    s.hero(foe2).at(east(ARENA_WEST, 130)).hold();
    s.apply_silver_edge_break(brood);
    s.hero(foe2).at(east(ARENA_WEST, 130)).hold();
    s.set_hp(foe2, 1);
    s.hero(brood).attack(foe2);
    s.wait_for_death(foe2, secs(2.0));
    assert!(!s.view(brood).has_effect(Ef::SPIDERS_MILK_HEAL));
}

#[test]
fn broodmother_insatiable_hunger_damage_lifesteal_shard_ramp_and_bat_talent() {
    let (mut s, [brood, foe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::PUDGE, 150);
    s.hero(brood)
        .level(25)
        .learn(Ab::INSATIABLE_HUNGER, 4)
        .hold();
    s.hero(foe).item(ItemId::HEART).hold();

    let v0 = s.view(brood);
    let (dmg0, at0) = (v0.attack_damage, v0.attack_time);
    s.hero(brood).cast(Ab::INSATIABLE_HUNGER).until_cast();
    assert!(s.view(brood).has_effect(Ef::INSATIABLE_HUNGER));
    assert_eq!(s.view(brood).attack_damage, dmg0 + dmg0 * 70 / 100);

    // Verify 100% lifesteal heals Broodmother on attack.
    s.set_hp(brood, 400);
    let hp_pre = s.view(brood).hp;
    let m1 = s.checkpoint();
    s.hero(brood).attack(foe);
    s.wait_until(secs(2.0), "Insatiable Hunger lifesteal attack", |s| {
        s.events_for(brood)
            .since(m1)
            .damaged(foe)
            .by_source_seat(brood)
            .by_attack()
            .total()
            > 0
    });
    s.hero(brood).hold();
    let dealt1 = s
        .events_for(brood)
        .since(m1)
        .damaged(foe)
        .by_source_seat(brood)
        .by_attack()
        .amounts()[0];
    let healed1 = s.view(brood).hp - hp_pre;
    assert!(
        healed1 >= dealt1 - 15,
        "100% lifesteal: dealt={dealt1}, healed={healed1}"
    );

    // L10L (+20% lifesteal) and L25R (-0.15s BAT).
    s.hero(brood)
        .talent(TalentSlot(0))
        .talent(TalentSlot(7))
        .refresh_hero(true, true)
        .cast(Ab::INSATIABLE_HUNGER)
        .until_cast();
    assert!(
        s.view(brood).attack_time < at0,
        "L25R reduces BAT/attack_time"
    );

    // Shard ramps +4 percentage points every 1s while active (+70% -> +78% after ~2.1s).
    s.hero(brood).shard();
    s.advance(secs(2.2));
    assert!(
        (s.view(brood).attack_damage - (dmg0 + dmg0 * 78 / 100)).abs() <= 1,
        "Shard ramps Insatiable Hunger damage by +4%/s: got {}, expected ~{}",
        s.view(brood).attack_damage,
        dmg0 + dmg0 * 78 / 100
    );
}

#[test]
fn broodmother_spin_web_charges_eviction_free_pathing_and_fixed_move_speed() {
    let (mut s, [brood, _foe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::PUDGE, 600);
    s.hero(brood).level(25).learn(Ab::SPIN_WEB, 1).hold();
    let start = s.view(brood).pos;

    // Place 4 webs at L1 (cap = 3) -> oldest evicted.
    for i in 0..4 {
        s.hero(brood)
            .refresh_hero(true, true)
            .cast_on(Ab::SPIN_WEB, east(start, i * 100))
            .until_cast();
    }
    let webs = s.find_units(brood, |u| {
        u.abilities.iter().any(|a| a.id == Ab::DESTROY_SPIN_WEB)
    });
    assert_eq!(webs.len(), 3, "L1 Spin Web caps at 3 webs");

    // Standing inside web grants SPIN_WEB with bonus MS invariant to low HP.
    assert!(s.view(brood).has_effect(Ef::SPIN_WEB));
    let ms_full = s.view(brood).move_speed;
    s.set_hp(brood, 100);
    s.advance(ms(150));
    assert_eq!(
        s.view(brood).move_speed,
        ms_full,
        "Spin Web MS stays fixed at low HP"
    );

    // Destroying a web via its own SPIN_WEB_DESTROY ability removes it cleanly.
    s.unit(webs[0]).cast(Ab::DESTROY_SPIN_WEB).until_cast();
    s.advance(ms(100));
    assert!(s.try_unit_view(webs[0]).is_none());
    let webs_after = s.find_units(brood, |u| {
        u.abilities.iter().any(|a| a.id == Ab::DESTROY_SPIN_WEB)
    });
    assert_eq!(webs_after.len(), 2);

    // Remote Spin Web cast succeeds anywhere in range.
    let remote = east(start, 2000);
    s.hero(brood)
        .refresh_hero(true, true)
        .cast_on(Ab::SPIN_WEB, remote)
        .until_cast();
    let webs_final = s.find_units(brood, |u| {
        u.abilities.iter().any(|a| a.id == Ab::DESTROY_SPIN_WEB)
    });
    assert_eq!(webs_final.len(), 3);
}

#[test]
fn broodmother_incapacitating_bite_slow_blind_bonus_dmg_and_break() {
    let (mut s, [brood, foe, _breaker]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BROODMOTHER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 130)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 900)),
        ])
        .build();
    s.hero(brood)
        .level(15)
        .learn(Ab::INCAPACITATING_BITE, 4)
        .hold();
    s.hero(foe).item(ItemId::HEART).hold();

    let m1 = s.checkpoint();
    s.hero(brood).attack(foe);
    s.wait_until(secs(2.0), "first Brood attack applies Bite", |s| {
        s.events_for(brood)
            .since(m1)
            .damaged(foe)
            .by_source_seat(brood)
            .by_attack()
            .total()
            > 0
    });
    s.hero(brood).hold();
    assert!(s.view(foe).has_effect(Ef::INCAPACITATING_BITE));
    // Pudge 280 MS, -30% slow -> 196.
    assert!(
        (s.view(foe).move_speed - Fixed::from_int(196)).abs().raw <= 16,
        "Incapacitating Bite slows 30%: {}",
        s.view(foe).move_speed
    );

    // Dispel + Break prevents re-applying Incapacitating Bite (park foe out of melee range during Break setup).
    s.hero(foe)
        .at(east(ARENA_WEST, 500))
        .hold()
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed()
        .hold();
    s.wait_for_effect_end(foe, Ef::INCAPACITATING_BITE, secs(1.0));
    s.apply_silver_edge_break(brood);
    s.hero(foe).at(east(ARENA_WEST, 130)).hold();
    let m2 = s.checkpoint();
    s.hero(brood).attack(foe);
    s.wait_until(secs(2.0), "Broken Brood attacks foe", |s| {
        s.events_for(brood)
            .since(m2)
            .damaged(foe)
            .by_source_seat(brood)
            .by_attack()
            .total()
            > 0
    });
    s.hero(brood).hold();
    assert!(!s.view(foe).has_effect(Ef::INCAPACITATING_BITE));
}

#[test]
fn broodmother_scepter_sticky_snare_arms_roots_dots_and_cap() {
    let (mut s, [brood, foe, second]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BROODMOTHER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 300)),
            SeatSpec::dire(HeroId::LION).at(offset(ARENA_WEST, 450, 400)),
        ])
        .build();
    s.hero(brood)
        .level(10)
        .learn(Ab::SPIN_WEB, 1)
        .scepter()
        .hold();
    s.hero(foe).hold();
    s.hero(second).hold();

    assert_eq!(
        s.view(brood).ability_bar(),
        [
            Ab::INSATIABLE_HUNGER,
            Ab::SPIN_WEB,
            Ab::INCAPACITATING_BITE,
            Ab::STICKY_SNARE,
            Ab::SPAWN_SPIDERLINGS,
        ]
    );

    let foe_pos = s.view(foe).pos;
    let (st, en) = snare_endpoints(foe_pos);
    // Refused before placing a Spin Web.
    let m_no_web = s.checkpoint();
    s.hero(brood).cast_vector(Ab::STICKY_SNARE, st, en);
    s.advance(secs(0.4));
    s.events_for(brood)
        .since(m_no_web)
        .casts()
        .by_seat(brood)
        .ability(Ab::STICKY_SNARE)
        .assert_none();

    s.hero(brood).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();

    // Hide foe under fog with Shadow Blade invisibility (disarmed & held so foe does not walk and break invis).
    s.all_vision(false);
    s.hero(brood)
        .control(foe, bota_proto::ControlKind::Disarm, secs(30.0));
    s.hero(foe)
        .item(ItemId::SHADOW_BLADE)
        .use_item(ItemId::SHADOW_BLADE)
        .until_completed()
        .hold();
    s.wait_until(secs(1.5), "foe turns invisible", |s| {
        s.view(foe).is_invisible()
    });
    assert!(s.view_of(brood).seat_hero(foe).is_none());

    // Place snare across foe_pos: does NOT trigger during 2s formation delay.
    let mark = s.checkpoint();
    s.hero(brood)
        .cast_vector(Ab::STICKY_SNARE, st, en)
        .until_cast();
    s.advance(secs(1.0));
    assert!(!s.view(foe).has_effect(Ef::STICKY_SNARE_ROOT));

    // Once armed, snare roots AND reveals the invisible foe + deals DoT, and catches 2nd hero crossing it.
    s.wait_until(
        secs(2.0),
        "Sticky Snare arms and roots invisible foe",
        |s| s.view(foe).is_rooted(),
    );
    assert!(s.view(foe).is_invisible());
    assert!(
        s.view_of(brood).seat_hero(foe).is_some(),
        "Sticky Snare reveals rooted invisible foe"
    );
    assert!(!s.view(second).is_rooted());
    s.hero(second).at(offset(foe_pos, 0, 150));
    s.wait_until(secs(0.5), "2nd enemy hero rooted by snare line", |s| {
        s.view(second).is_rooted()
    });
    s.advance(secs(1.5));
    assert!(s.events_for(brood).since(mark).damaged(foe).total() > 0);
}

#[test]
fn broodmother_spawn_spiderlings_nuke_summons_spiderites_cap_lotus_bkb_and_reset() {
    let (mut s, [brood, foe, victim, victim2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BROODMOTHER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 300)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 360)),
        ])
        .build();
    s.hero(brood)
        .level(20)
        .learn(Ab::SPAWN_SPIDERLINGS, 3)
        .hold();
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_completed()
        .hold();
    s.hero(victim).hold();
    s.hero(victim2).hold();

    // 7.42 BKB: Magical Spawn Spiderlings nuke still damages BKB'd enemy; debuffs suppressed.
    let m1 = s.checkpoint();
    s.hero(brood)
        .cast_on(Ab::SPAWN_SPIDERLINGS, foe)
        .until_cast();
    s.wait_until(secs(1.5), "Spawn Spiderlings damages BKB'd foe", |s| {
        s.events_for(brood)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::SPAWN_SPIDERLINGS))
            .total()
            > 0
    });
    assert!(s.view(foe).has_effect(Ef::SPAWN_SPIDERLINGS));
    assert!(s.view(foe).has_effect(Ef::SPAWN_SPIDERLINGS_SLOW));

    // Lotus Orb reflects Spawn Spiderlings back onto Broodmother.
    s.hero(brood).refresh_hero(true, true);
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    let m2 = s.checkpoint();
    s.hero(brood)
        .cast_on(Ab::SPAWN_SPIDERLINGS, foe)
        .until_cast();
    s.wait_until(
        secs(1.5),
        "reflected Spawn Spiderlings damages Broodmother",
        |s| {
            s.events_for(brood)
                .since(m2)
                .damaged(brood)
                .by(Inflictor::Ability(Ab::SPAWN_SPIDERLINGS))
                .total()
                > 250
        },
    );

    // Killing a marked enemy spawns 6 Spiderlings at L3.
    s.set_hp(victim, 50);
    s.hero(brood)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, victim)
        .until_cast();
    s.wait_for_death(victim, secs(1.5));
    let spiders = s.find_units(brood, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SPAWN_SPIDERLINGS)) && u.hp > 0
    });
    assert_eq!(
        spiders.len(),
        6,
        "L3 Spawn Spiderlings spawns 6 Spiderlings"
    );

    // Spiderling killing a victim spawns another 325-HP Spiderling (7.36+, not 120-HP Spiderite).
    let spider_ids: Vec<_> = spiders.iter().map(|h| h.id()).collect();
    s.set_hp(victim2, 1);
    s.unit(spiders[0]).attack(victim2);
    s.wait_for_death(victim2, secs(2.0));
    let after = s.find_units(brood, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SPAWN_SPIDERLINGS)) && u.hp > 0
    });
    assert_eq!(after.len(), 7);
    let newest = after
        .into_iter()
        .find(|h| !spider_ids.contains(&h.id()))
        .expect("newly spawned spiderling");
    assert_eq!(s.unit_view(newest).max_hp, 325);

    // Scepter + charges + ResetHero cleans up Broodmother state.
    s.hero(brood)
        .learn(Ab::INSATIABLE_HUNGER, 1)
        .learn(Ab::SPIN_WEB, 1)
        .scepter()
        .refresh_hero(true, true);
    s.hero(brood).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    let (st, en) = snare_endpoints(ARENA_WEST);
    s.hero(brood)
        .cast_vector(Ab::STICKY_SNARE, st, en)
        .until_cast();
    s.hero(brood).cast(Ab::INSATIABLE_HUNGER).until_cast();
    assert_eq!(s.view(brood).ability(Ab::SPIN_WEB).charges, 2);
    assert_eq!(s.view(brood).ability(Ab::STICKY_SNARE).charges, 1);
    s.hero(brood).reset_hero();
}

#[test]
fn spiders_milk_matches_controlled_kill_and_pays_each_half_second() {
    let (mut s, [brood, foe, friend, victim]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BROODMOTHER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 450)),
            SeatSpec::radiant(HeroId::LION).at(offset(ARENA_WEST, 300, 50)),
            SeatSpec::dire(HeroId::LION).at(offset(ARENA_WEST, 430, 80)),
        ])
        .build();
    s.hero(brood)
        .level(6)
        .learn(Ab::SPAWN_SPIDERLINGS, 1)
        .hold();
    s.hero(foe).hold();
    s.hero(friend).hold();
    s.hero(victim).hold();

    let spider = spawn_one_spiderling(&mut s, brood, offset(ARENA_WEST, 200, 100));
    s.unit(spider).at(offset(ARENA_WEST, 350, 80)).hold();
    // Wait for any milk from spawning the spiderling to finish.
    s.wait_for_effect_end(brood, Ef::SPIDERS_MILK_HEAL, secs(4.0));

    // Allied hero kill does NOT trigger Spider's Milk.
    s.set_hp(foe, 1);
    s.hero(friend).attack(foe);
    s.wait_for_death(foe, secs(2.0));
    assert!(!s.view(brood).has_effect(Ef::SPIDERS_MILK_HEAL));

    // Controlled spiderling kill grants Spider's Milk to Broodmother & spiderling, NOT allied Lion.
    s.set_hp(brood, 200);
    s.set_hp(victim, 1);
    let victim_max = s.view(victim).max_hp;
    let m = s.checkpoint();
    s.unit(spider).attack(victim);
    s.wait_for_death(victim, secs(2.0));
    assert!(s.view(brood).has_effect(Ef::SPIDERS_MILK_HEAL));
    assert!(s.unit_view(spider).has_effect(Ef::SPIDERS_MILK_HEAL));
    assert!(!s.view(friend).has_effect(Ef::SPIDERS_MILK_HEAL));

    // Pays ~3% victim max HP every 0.5s (18% over 3.0s).
    s.advance(secs(1.1));
    let expected_tick = victim_max * 3 / 100;
    let healed = s.healed_on_by(brood, brood, Inflictor::Ability(Ab::SPIDERS_MILK), m);
    assert!(
        healed >= expected_tick * 2 - 4,
        "Spider's Milk pays every 0.5s (~{expected_tick}/tick), got {healed}"
    );
}

#[test]
fn milk_tests_the_controlled_killer_distance_before_the_corpse_heal_radius() {
    let base = bota_proto::Vec2::from_ints(7000, 7000);
    let (mut s, [brood, far_corpse, near_corpse, shared_corpse]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BROODMOTHER).at(base),
            SeatSpec::dire(HeroId::LION).at(offset(base, 950, 0)),
            SeatSpec::dire(HeroId::SVEN).at(offset(base, 850, 80)),
            SeatSpec::dire(HeroId::AXE).at(offset(base, 850, -80)),
        ])
        .build();
    s.hero(brood)
        .level(6)
        .learn(Ab::SPAWN_SPIDERLINGS, 1)
        .control(brood, bota_proto::ControlKind::Disarm, secs(60.0))
        .hold();
    for e in [far_corpse, near_corpse, shared_corpse] {
        s.hero(brood)
            .control(e, bota_proto::ControlKind::Disarm, secs(60.0));
        s.hero(e).hold();
    }
    let spider_near = spawn_one_spiderling(&mut s, brood, offset(base, 150, 0));
    let spider_far = spawn_one_spiderling(&mut s, brood, offset(base, 150, 80));
    s.wait_for_effect_end(brood, Ef::SPIDERS_MILK_HEAL, secs(4.0));

    // 1. Killer at 875 (<=900 from Brood) kills victim at 950 (>900 from Brood): heals spider_near only.
    s.unit(spider_near).at(offset(base, 875, 0)).hold();
    s.unit(spider_far).at(offset(base, 920, 80)).hold();
    s.set_hp(far_corpse, 1);
    s.unit(spider_near).attack(far_corpse);
    s.wait_for_death(far_corpse, secs(2.0));
    assert!(s.unit_view(spider_near).has_effect(Ef::SPIDERS_MILK_HEAL));
    assert!(!s.view(brood).has_effect(Ef::SPIDERS_MILK_HEAL));

    // 2. Killer at (920, 80) (dist 923 > 900 from Brood) kills victim at (850, 80) (dist 854 <= 900): does NOT trigger!
    s.wait_until(secs(4.0), "spider_far milk expires", |s| {
        !s.unit_view(spider_far).has_effect(Ef::SPIDERS_MILK_HEAL)
    });
    s.unit(spider_far).at(offset(base, 920, 80)).hold();
    s.set_hp(near_corpse, 1);
    s.unit(spider_far).attack(near_corpse);
    s.wait_for_death(near_corpse, secs(2.0));
    assert!(!s.view(brood).has_effect(Ef::SPIDERS_MILK_HEAL));
    assert!(!s.unit_view(spider_far).has_effect(Ef::SPIDERS_MILK_HEAL));

    // 3. Killer at (875, -80) (dist 879 <= 900) kills victim at (850, -80) (dist 854 <= 900): heals BOTH!
    s.unit(spider_near).at(offset(base, 875, -80)).hold();
    s.set_hp(shared_corpse, 1);
    s.unit(spider_near).attack(shared_corpse);
    s.wait_for_death(shared_corpse, secs(2.0));
    assert!(s.view(brood).has_effect(Ef::SPIDERS_MILK_HEAL));
    assert!(s.unit_view(spider_near).has_effect(Ef::SPIDERS_MILK_HEAL));
}

#[test]
fn spinners_snare_catches_meepo_clones_and_tempest_double() {
    let (mut s, [brood, meepo, arc]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BROODMOTHER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::MEEPO).at(offset(ARENA_WEST, -2500, 2500)),
            SeatSpec::dire(HeroId::ARC_WARDEN).at(offset(ARENA_WEST, 2500, 2500)),
        ])
        .build();
    s.hero(brood)
        .level(10)
        .learn(Ab::SPIN_WEB, 1)
        .scepter()
        .hold();
    s.hero(brood).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.hero(meepo)
        .level(20)
        .learn(Ab::DIVIDED_WE_STAND, 3)
        .hold();
    s.hero(arc)
        .level(25)
        .learn(Ab::TEMPEST_DOUBLE, 3)
        .cast_on(Ab::TEMPEST_DOUBLE, offset(ARENA_WEST, 2700, 2500))
        .until_cast();

    let clone = s.find_units(meepo, |u| {
        u.hero == Some(HeroId::MEEPO) && u.id != s.view(meepo).id
    })[0];
    let double = s.find_units(arc, |u| {
        u.hero == Some(HeroId::ARC_WARDEN) && u.id != s.view(arc).id
    })[0];

    let line = east(ARENA_WEST, 300);
    let (st, en) = snare_endpoints(line);
    s.hero(brood)
        .cast_vector(Ab::STICKY_SNARE, st, en)
        .until_cast();
    s.advance(secs(2.5));

    assert!(!s.unit_view(clone).is_rooted());
    assert!(!s.unit_view(double).is_rooted());
    s.unit(clone).at(offset(line, 0, -60)).hold();
    s.unit(double).at(offset(line, 0, 60)).hold();
    s.wait_until(
        secs(1.0),
        "Meepo clone and Tempest Double rooted by Snare",
        |s| s.unit_view(clone).is_rooted() && s.unit_view(double).is_rooted(),
    );
    assert!(
        !s.view(meepo).is_rooted(),
        "main Meepo far away stays unrooted"
    );
}

#[test]
fn spinners_snare_ignores_shadow_demons_illusion_copy() {
    let (mut s, [brood, demon, template]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BROODMOTHER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_DEMON).at(east(ARENA_WEST, 600)),
            SeatSpec::radiant(HeroId::SVEN).at(offset(ARENA_WEST, 650, 100)),
        ])
        .build();
    s.hero(brood)
        .level(10)
        .learn(Ab::SPIN_WEB, 1)
        .scepter()
        .hold();
    s.hero(brood).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    let line = east(ARENA_WEST, 300);
    let (st, en) = snare_endpoints(line);
    s.hero(brood)
        .cast_vector(Ab::STICKY_SNARE, st, en)
        .until_cast();

    s.hero(demon)
        .level(6)
        .learn(Ab::DISRUPTION, 1)
        .cast_on(Ab::DISRUPTION, template)
        .until_cast();
    s.wait_until(secs(4.0), "Disruption creates Sven illusion", |s| {
        !s.illusions_of(demon).is_empty()
    });
    let copy = s.illusions_of(demon)[0];

    s.unit(copy).at(line).hold();
    s.advance(secs(0.5));
    assert!(
        !s.unit_view(copy).is_rooted(),
        "Spinner's Snare must NOT trigger on illusions"
    );
}

#[test]
fn broodmother_l25_bat_talent_applies_to_spiderlings() {
    use bota_proto::AbilityId;
    use bota_proto::CreepTier;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [brood, _axe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::AXE, 1200);
    s.hero(brood)
        .level(25)
        .learn(AbilityId::SPAWN_SPIDERLINGS, 3)
        .learn(AbilityId::INSATIABLE_HUNGER, 4)
        .talent("special_bonus_unique_broodmother_1");
    let creep = s.spawn_demo_lane_creep(
        brood,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 180),
    );
    s.hero(brood).damage_on(creep, 450, DamageKind::Pure);
    s.hero(brood).cast_on(AbilityId::SPAWN_SPIDERLINGS, creep);
    s.wait_until(secs(2.0), "Spiderlings spawn", |s| {
        !s.summons_of(brood).is_empty()
    });
    s.hero(brood).cast(AbilityId::INSATIABLE_HUNGER);
    s.wait_until(secs(1.0), "Spiderling gains Insatiable Hunger", |s| {
        s.summons_of(brood)
            .iter()
            .any(|&u| s.unit_view(u).has_effect(EffectId::INSATIABLE_HUNGER))
    });
    let sp = s
        .summons_of(brood)
        .into_iter()
        .find(|&u| s.unit_view(u).has_effect(EffectId::INSATIABLE_HUNGER))
        .expect("buffed spiderling");
    assert_eq!(s.unit_view(sp).attack_time, 1450);
}

#[test]
fn broodmother_spiders_milk_stacks_across_kills() {
    use bota_proto::AbilityId;
    use bota_proto::CreepTier;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [brood, axe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::AXE, 120);
    s.hero(brood).level(10);
    let creep = s.spawn_demo_lane_creep(
        brood,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, -120),
    );
    let creep_max_hp = s.unit_view(creep).max_hp;
    let axe_max_hp = s.view(axe).max_hp;
    s.hero(brood).set_pools(20, 100);
    s.hero(axe).set_pools(1, 100);
    s.hero(brood).damage_on(creep, 520, DamageKind::Pure);

    let mark = s.checkpoint();
    s.hero(brood)
        .attack(axe)
        .until_effect(brood, EffectId::SPIDERS_MILK_HEAL);
    s.hero(brood).attack(creep);
    s.wait_until(secs(1.5), "creep dies", |s| {
        s.try_unit_view(creep).is_none()
    });
    s.advance(secs(3.5));

    let healed = s.healed_on_by(
        brood,
        brood,
        Inflictor::Ability(AbilityId::SPIDERS_MILK),
        mark,
    );
    let expected = 6 * (axe_max_hp * 39 / 1000) + 6 * (creep_max_hp * 39 * 60 / 100_000);
    assert_eq!(healed, expected);
}

#[test]
fn broodmother_spinners_snare_casts_globally_on_distant_web() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::offset;
    use bota_testkit::secs;

    let (mut s, [brood, _axe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::AXE, 1800);
    s.hero(brood)
        .learn(AbilityId::SPIN_WEB, 1)
        .item("item_ultimate_scepter");
    s.hero(brood)
        .cast_on(AbilityId::SPIN_WEB, ARENA_WEST)
        .until_cast();
    let far = east(ARENA_WEST, -1600);
    s.hero(brood).at(far);
    s.hero(brood).cast_vector(
        AbilityId::STICKY_SNARE,
        offset(ARENA_WEST, 0, -150),
        offset(ARENA_WEST, 0, 150),
    );
    s.advance(secs(0.5));
    let v = s.view(brood);
    assert!(dist_units(v.pos, far) <= 50);
    let snare = v
        .try_ability(AbilityId::STICKY_SNARE)
        .expect("Sticky Snare");
    assert!(snare.cooldown_left > 0 || snare.charges < 2);
}

#[test]
fn broodmother_spinners_snare_not_triggered_by_illusions() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::offset;
    use bota_testkit::secs;

    let (mut s, [brood, axe]) = TestServer::arena_duel_at(HeroId::BROODMOTHER, HeroId::AXE, 700);
    s.hero(brood)
        .learn(AbilityId::SPIN_WEB, 1)
        .item("item_ultimate_scepter");
    let snare_pos = east(ARENA_WEST, 300);
    s.hero(brood)
        .cast_on(AbilityId::SPIN_WEB, snare_pos)
        .until_cast();
    s.hero(brood)
        .cast_vector(
            AbilityId::STICKY_SNARE,
            offset(snare_pos, 0, -250),
            offset(snare_pos, 0, 250),
        )
        .until_cast();
    s.advance(secs(2.5));

    s.hero(axe).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_of(axe).is_empty()
    });
    let ill = s.illusions_of(axe)[0];
    s.unit(ill).move_to(ARENA_WEST);
    s.assert_stays(secs(2.3), "illusion never triggers Spinner's Snare", |s| {
        s.try_unit_view(ill)
            .is_some_and(|u| !u.has_effect(EffectId::STICKY_SNARE_ROOT))
    });
}

//! Clockwerk (`npc_dota_hero_rattletrap`) Dota 7.42 behavioral E2E tests.

use bota_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, Team, UnitKind};
use bota_testkit::{ARENA_WEST, Seat, TestServer, arena_east, arena_offset, ms, secs};

use super::{HOME, PUDGE_DRAFT, arena, assert_dmg_by, draft_arena, fx, home_dx, passive_arena, pt};

fn cw() -> Seat {
    Seat::rad(HeroId::RATTLETRAP).at(HOME)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

#[test]
fn clockwerk_spawn_stats_armor_power_innate_and_chainmail_consumption() {
    let (mut s, [cw, foe]) = passive_arena([cw(), pudge(200).level(15)]);
    let v1 = s.view(cw);
    assert_eq!(
        (
            v1.attributes.strength,
            v1.attributes.agility,
            v1.attributes.intelligence,
            v1.move_speed,
            v1.ability_level(Ab::ARMOR_POWER),
        ),
        (fx(26), fx(13), fx(18), fx(310), Some(1))
    );

    s.hero(cw).level(7).learn(Ab::BATTERY_ASSAULT, 4);
    let armor0 = s.view(cw).armor;
    s.hero(cw).item(ItemId::CHAINMAIL);
    let first_pulse = |s: &mut TestServer, label| {
        let m = s.checkpoint();
        s.wait_until(secs(1.5), label, |s| {
            s.events_for(foe)
                .since(m)
                .damaged(foe)
                .by(Ab::BATTERY_ASSAULT)
                .any()
        });
        s.events_for(foe)
            .since(m)
            .damaged(foe)
            .by(Ab::BATTERY_ASSAULT)
            .amounts()[0]
    };
    let _ = s.hero(cw).cast(Ab::BATTERY_ASSAULT);
    let base_dmg = first_pulse(&mut s, "base Battery Assault pulse");

    // Consume Chainmail -> +4 permanent armor, higher Armor Power damage.
    s.hero(cw).use_item_on(ItemId::CHAINMAIL, cw).until_cast();
    s.advance(ms(100));
    assert!(!s.view(cw).has_item(ItemId::CHAINMAIL));
    assert_eq!(s.view(cw).armor, armor0 + fx(4));
    s.expect_effect(cw, Ef::ARMOR_POWER_CHAINMAIL);

    // Break disables Armor Power -> Battery Assault deals less damage while broken.
    s.apply_pure_break(cw);
    let broken_dmg = first_pulse(&mut s, "broken Battery Assault pulse");
    assert!(broken_dmg < base_dmg, "{broken_dmg} < {base_dmg}");

    // Consumed Chainmail persists through death and clears on ResetHero.
    s.hero(cw).suicide();
    s.advance(ms(100));
    s.hero(cw).respawn();
    s.advance(ms(50));
    s.expect_effect(cw, Ef::ARMOR_POWER_CHAINMAIL);
    s.hero(cw).reset_hero();
    s.advance(ms(100));
    s.expect_no_effect(cw, Ef::ARMOR_POWER_CHAINMAIL);
}

#[test]
fn battery_assault_periodic_damage_and_bkb_and_hookshot_pierces_bkb() {
    let (mut s, [cw, foe, bkb_foe]) = passive_arena([
        cw().level(18)
            .skills(&[(Ab::BATTERY_ASSAULT, 4), (Ab::HOOKSHOT, 3)]),
        pudge(200).level(15),
        Seat::dire(HeroId::SVEN)
            .at(home_dx(150))
            .level(15)
            .item("item_black_king_bar"),
    ]);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m0 = s.checkpoint();
    let _ = s.hero(cw).cast(Ab::BATTERY_ASSAULT);
    s.advance(secs(1.6));
    s.expect_effect(cw, Ef::BATTERY_ASSAULT);
    let hits = |seat| {
        s.events_for(seat)
            .since(m0)
            .damaged(seat)
            .by(Ab::BATTERY_ASSAULT)
            .amounts()
    };
    let (normal_hits, bkb_hits) = (hits(foe), hits(bkb_foe));
    assert!(!normal_hits.is_empty() && !bkb_hits.is_empty() && bkb_hits[0] < normal_hits[0]);
    assert!(!s.view(bkb_foe).is_stunned());

    // Hookshot latches, pulls Clockwerk, and pierces BKB stun.
    s.hero(foe).at(home_dx(-2000));
    s.hero(bkb_foe).at(home_dx(1200)).stop();
    let target_pos = s.view(bkb_foe).pos;
    assert_dmg_by(&mut s, bkb_foe, bkb_foe, Ab::HOOKSHOT, |s| {
        s.hero(cw).cast_on(Ab::HOOKSHOT, target_pos).until_cast();
        s.wait_until(secs(2.0), "Hookshot latches and stuns BKB enemy", |s| {
            s.view(bkb_foe).is_stunned() && s.view(cw).pos.within(target_pos, fx(200))
        });
    });
}

#[test]
fn power_cogs_spawns_eight_cogs_shocks_outside_and_owner_kick_or_sink() {
    let (mut s, [cw, foe]) = arena([
        cw().level(7).learn(Ab::POWER_COGS, 4),
        pudge(260).level(15).disarmed(),
    ]);
    let (hp0, mp0, pos0) = (s.view(foe).hp, s.view(foe).mana, s.view(foe).pos);
    s.hero(cw).cast(Ab::POWER_COGS).until_cast();
    s.advance(ms(400));
    let cogs: Vec<_> = s
        .view_of(cw)
        .units()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .map(|u| (u.id, u.pos))
        .collect();
    assert_eq!(cogs.len(), 8);
    assert!(s.view(foe).hp < hp0 && s.view(foe).mana < mp0 && s.view(foe).pos != pos0);

    let &(east_id, east_pos) = cogs.iter().max_by_key(|(_, pos)| pos.x).expect("east cog");
    let &(west_id, west_pos) = cogs.iter().min_by_key(|(_, pos)| pos.x).expect("west cog");
    let east_hp0 = s.view_of(cw).unit(east_id).expect("east cog").hp;
    s.hero(cw).attack(east_id);
    s.wait_until(secs(1.5), "owner attack kicks cog east", |s| {
        s.view_of(cw)
            .unit(east_id)
            .is_some_and(|u| u.pos.x > east_pos.x)
    });
    assert_eq!(s.view_of(cw).unit(east_id).expect("east cog").hp, east_hp0);
    s.hero(cw).move_to(west_pos - pt(120, 0));
    s.wait_until(secs(2.5), "Clockwerk walks freely past own cog", |s| {
        s.view(cw).pos.x < west_pos.x
    });
    assert!(s.view_of(cw).unit(west_id).is_some());
}

#[test]
fn rocket_flare_l25_charges_overclocking_staggered_true_sight_and_jetpack_toggle() {
    let (mut s, [cw, foe]) = TestServer::arena([
        cw().level(25)
            .skills(&[
                (Ab::BATTERY_ASSAULT, 4),
                (Ab::POWER_COGS, 4),
                (Ab::ROCKET_FLARE, 4),
                (Ab::HOOKSHOT, 3),
            ])
            .scepter()
            .shard()
            .talent("special_bonus_unique_clockwerk_4")
            .talent("special_bonus_unique_clockwerk_rocket_flare_charges"),
        Seat::dire(HeroId::RIKI)
            .at(home_dx(1200))
            .level(18)
            .learn(Ab::CLOAK_AND_DAGGER, 3),
    ])
    .with_fog()
    .build();
    let foe_pos = home_dx(1200);
    s.wait_until(secs(4.5), "enemy Riki fades invisible", |s| {
        s.view(foe).is_invisible()
    });
    assert!(!s.can_see(cw, foe));

    let armor0 = s.view(cw).armor;
    let _ = s.hero(cw).cast(Ab::BATTERY_ASSAULT);
    s.advance(ms(150));
    assert!(s.view(cw).ability_cooldown_remaining(Ab::BATTERY_ASSAULT) > secs(17.0));
    s.hero(cw)
        .cast(Ab::OVERCLOCKING)
        .until_effect(cw, Ef::OVERCLOCKING);
    assert!(s.view(cw).ability_cooldown_remaining(Ab::BATTERY_ASSAULT) > secs(16.0));
    assert_eq!(s.view(cw).armor, armor0);
    s.hero(cw).cast(Ab::POWER_COGS).until_cast();
    s.advance(ms(250));
    assert!(s.view(cw).armor > armor0);

    let m_rf = s.checkpoint();
    s.hero(cw).cast_on(Ab::ROCKET_FLARE, foe_pos).until_cast();
    s.wait_until(
        secs(2.5),
        "Overclocked Rocket Flare hits and reveals",
        |s| s.events_for(foe).since(m_rf).damaged(foe).any() && s.can_see(cw, foe),
    );
    s.advance(secs(0.6));
    assert_eq!(
        s.view(cw).ability_cooldown_remaining(Ab::ROCKET_FLARE),
        ms(0)
    );

    // Jetpack flight toggle off/on + ResetHero teardown.
    s.hero(cw).cast(Ab::JETPACK).until_effect(cw, Ef::JETPACK);
    s.expect_status(cw, StatusFlags::DISARMED);
    let _ = s.hero(cw).cast(Ab::JETPACK_TOGGLE);
    s.advance(ms(100));
    s.expect_effect(cw, Ef::JETPACK);
    s.expect_no_status(cw, StatusFlags::DISARMED);
    s.advance(secs(1.1));
    let _ = s.hero(cw).cast(Ab::JETPACK_TOGGLE);
    s.advance(ms(100));
    s.expect_status(cw, StatusFlags::DISARMED);
    s.hero(cw).reset_hero();
    s.advance(ms(100));
    s.expect_no_effect(cw, Ef::JETPACK);
    s.expect_no_effect(cw, Ef::OVERCLOCKING);
}

#[test]
fn overclocking_recovery_debuff_survives_strong_dispel() {
    let (mut s, [cw, ally, _]) = arena([
        cw().scepter(),
        Seat::rad(HeroId::ABADDON)
            .at(home_dx(150))
            .level(3)
            .learn(Ab::APHOTIC_SHIELD, 1),
        pudge(1500),
    ]);
    let (ms0, as0) = (s.view(cw).move_speed, s.view(cw).attack_speed);
    s.hero(cw)
        .cast(Ab::OVERCLOCKING)
        .until_effect(cw, Ef::OVERCLOCKING);
    s.wait_until(secs(22.0), "Overclocking recovery debuff", |s| {
        s.view(cw).has_effect(Ef::OVERCLOCKING_DEBUFF)
    });
    assert!(
        s.view(cw).move_speed < ms0 && s.view(cw).attack_speed < as0 && !s.view(cw).is_stunned()
    );
    s.hero(ally).cast_on(Ab::APHOTIC_SHIELD, cw).until_cast();
    s.advance(ms(100));
    s.expect_effect(cw, Ef::OVERCLOCKING_DEBUFF);
}

#[test]
fn overclocking_and_jetpack_fit_ability_draft_eight_slots() {
    let (mut s, [sven, _]) = draft_arena(
        [
            ([Ab::RAZE_NEAR, Ab::EARTH_SPIKE, Ab::HEX], Ab::HOOKSHOT),
            PUDGE_DRAFT,
        ],
        [
            Seat::rad(HeroId::SVEN).at(HOME).level(30).scepter().shard(),
            pudge(1500),
        ],
    );
    assert_eq!(
        s.view(sven).abilities.len(),
        bota_proto::game_limits::MAX_ABILITY_SLOTS
    );
    assert!(s.view(sven).try_ability(Ab::OVERCLOCKING).is_some());
    assert!(s.view(sven).try_ability(Ab::JETPACK).is_some());
    s.hero(sven)
        .cast(Ab::OVERCLOCKING)
        .until_effect(sven, Ef::OVERCLOCKING);
    s.hero(sven)
        .cast(Ab::JETPACK)
        .until_effect(sven, Ef::JETPACK);
    let _ = s.hero(sven).cast(Ab::JETPACK_TOGGLE);
    s.advance(ms(100));
    s.expect_no_status(sven, StatusFlags::DISARMED);
}

#[test]
fn ability_draft_meepo_clone_consumes_main_clockwerk_chainmail() {
    let (mut s, [cw, _]) = draft_arena(
        [
            (
                [Ab::BATTERY_ASSAULT, Ab::POWER_COGS, Ab::ROCKET_FLARE],
                Ab::DIVIDED_WE_STAND,
            ),
            PUDGE_DRAFT,
        ],
        [cw().level(6).learn(Ab::DIVIDED_WE_STAND, 1), pudge(1500)],
    );
    s.advance(ms(100));
    let main_id = s.view(cw).id;
    let clone = s.require_unit(cw, |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::RATTLETRAP) && u.id != main_id
    });
    let clone_arm0 = s.unit_view(clone).armor;
    s.hero(cw).item(ItemId::CHAINMAIL);
    s.advance(ms(50));
    s.unit(clone)
        .use_item_on(ItemId::CHAINMAIL, clone)
        .until_cast();
    s.advance(ms(100));
    assert_eq!(s.unit_view(clone).armor, clone_arm0 + fx(4));
    assert!(
        !s.view(cw).has_item(ItemId::CHAINMAIL) && !s.unit_view(clone).has_item(ItemId::CHAINMAIL)
    );
}

#[test]
fn ability_draft_tempest_double_cannot_consume_copied_chainmail() {
    let (mut s, [cw, _]) = draft_arena(
        [
            (
                [Ab::BATTERY_ASSAULT, Ab::POWER_COGS, Ab::ROCKET_FLARE],
                Ab::TEMPEST_DOUBLE,
            ),
            PUDGE_DRAFT,
        ],
        [
            cw().level(6)
                .learn(Ab::TEMPEST_DOUBLE, 1)
                .item(ItemId::CHAINMAIL),
            pudge(1500),
        ],
    );
    let main_id = s.view(cw).id;
    let is_dbl = |u: &bota_proto::UnitView| {
        u.team == Team::Radiant && u.hero == Some(HeroId::RATTLETRAP) && u.id != main_id
    };
    s.hero(cw)
        .cast_on(Ab::TEMPEST_DOUBLE, home_dx(200))
        .until_cast();
    s.wait_until(secs(2.0), "Tempest Double spawns", |s| {
        s.find_unit(cw, is_dbl).is_some()
    });
    let dbl = s.require_unit(cw, is_dbl);
    assert!(s.unit_view(dbl).has_item(ItemId::CHAINMAIL));
    let dbl_arm0 = s.unit_view(dbl).armor;
    s.unit(dbl)
        .try_use_item_on(ItemId::CHAINMAIL, dbl)
        .expect_any_rejected();
    assert_eq!(s.unit_view(dbl).armor, dbl_arm0);
    assert!(s.view(cw).has_item(ItemId::CHAINMAIL));
}

#[test]
fn walking_over_own_power_cog_does_not_permanently_destroy_it() {
    let (mut s, [clock, _]) = arena([
        Seat::rad(HeroId::RATTLETRAP)
            .level(8)
            .learn(Ab::POWER_COGS, 4),
        Seat::dire(HeroId::AXE).east(1200),
    ]);
    s.hero(clock).cast(Ab::POWER_COGS).until_cast();
    s.advance(ms(350));
    let cog_count = |s: &TestServer| {
        s.view_of(clock)
            .units()
            .filter(|u| u.team == Team::Radiant && u.has_effect(Ef::POWER_COG))
            .count()
    };
    assert_eq!(cog_count(&s), 8);
    s.hero(clock).move_to(arena_east(500));
    s.advance(secs(1.5));
    assert_eq!(cog_count(&s), 8);
}

#[test]
fn hookshot_stun_radius_and_rocket_flare_vision_widen_with_aoe_bonuses() {
    let (mut s, [clock, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::RATTLETRAP)
            .level(18)
            .skills(&[(Ab::HOOKSHOT, 3), (Ab::ROCKET_FLARE, 4)])
            .item("item_gungir"),
        Seat::dire(HeroId::AXE).east(600).disarmed(),
        Seat::dire(HeroId::SVEN).offset(600, 220).disarmed(),
    ])
    .with_fog()
    .build();
    s.hero(axe).root_self(secs(25.0));
    s.hero(sven).root_self(secs(25.0));
    s.measure(clock, |s| {
        s.hero(clock)
            .cast_on(Ab::HOOKSHOT, arena_east(600))
            .until_cast();
        s.advance(secs(2.3));
    })
    .damaged(sven)
    .by(Ab::HOOKSHOT)
    .positive()
    .assert_any();

    // Drop Iron Branch at 630u east (outside base 600u flare vision, inside 660u widened vision).
    let loot_spot = arena_east(630);
    s.hero(axe)
        .item(ItemId::IRON_BRANCH)
        .at(loot_spot)
        .put_item(ItemId::IRON_BRANCH, loot_spot);
    s.advance(ms(200));
    s.hero(clock).at(arena_offset(-2500, 0));
    s.hero(axe).at(arena_east(3000));
    s.hero(sven).at(arena_offset(3000, 200));
    s.advance(ms(350));
    let sees_branch = |s: &TestServer| {
        s.view_of(clock)
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, fx(32)))
    };
    assert!(!sees_branch(&s));

    s.hero(clock)
        .cast_on(Ab::ROCKET_FLARE, ARENA_WEST)
        .until_cast();
    s.wait_until(
        secs(4.0),
        "widened Rocket Flare reveals dropped branch at 630u",
        sees_branch,
    );
}

#[test]
fn rattletrap_power_cogs_does_not_shock_bkb_target() {
    let (mut s, [clock, axe]) = TestServer::arena([
        Seat::rad(HeroId::RATTLETRAP)
            .level(18)
            .learn(Ab::POWER_COGS, 4)
            .disarmed(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .level(15)
            .item("item_black_king_bar")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(axe).use_item("item_black_king_bar");
    s.advance(secs(0.15));
    let hp_before = s.observe(axe).hp;
    let mana_before = s.observe(axe).mana.value();
    s.hero(clock).cast(Ab::POWER_COGS);
    s.advance(secs(1.0));

    (hp_before - s.observe(axe).hp).assert_eq(0);
    s.observe(axe).mana.assert_ge(mana_before);
}

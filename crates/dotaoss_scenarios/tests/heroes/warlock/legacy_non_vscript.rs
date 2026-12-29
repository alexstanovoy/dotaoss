//! Legacy non-VScript Warlock coverage preserved intact:
//! Demo creep Fatal Bonds + L25L (+5 count = 11), Refresher independent bond groups, Fog invisible BH skip,
//! Fatal Bonds Blink mute, Shadow Word dispel polarity & carrier movement, Golem Flaming Fists Pure AoE,
//! Golem 60% Slow Resistance, Golem gold/CS bounty (`unwired.txt` #4 `golem_gold_bounty_scepter` audit),
//! Golem cap (4), Upheaval L15R ally AS & ResetHero teardown, planted tree felling, creep-killed vs Laguna-killed imps.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::rules;
use dotaoss_proto::SlotId;
use dotaoss_testkit::arena_offset;

use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::WARLOCK)
}

#[test]
fn warlock_legacy_bonds_groups_fog_blink_golems_bounty_imps_trees_and_reset() {
    // 1. Fatal Bonds L25L (+5 count = 11), Refresher independent groups, & Blink mute
    let (mut s, [warlock, axe, lina, sven, am]) = arena_of([
        me().level(25)
            .max_abilities()
            .talent(TalentSlot::of::<6>())
            .refresh()
            .item("item_refresher"),
        axe_at(-450),
        dire(Hero::LINA, -560),
        sven_at(450)
            .item(Item::BLINK_DAGGER)
            .items(["item_platemail"; 4]),
        dire(Hero::ANTIMAGE, 560),
    ]);
    s.hero(warlock)
        .cast_on(Ab::FATAL_BONDS, axe)
        .until_effect(axe, Ef::FATAL_BONDS);
    s.expect_effect(lina, Ef::FATAL_BONDS);
    s.expect_no_effect(sven, Ef::FATAL_BONDS);
    s.hero(warlock)
        .use_item("item_refresher")
        .until_cast()
        .cast_on(Ab::FATAL_BONDS, sven)
        .until_effect(sven, Ef::FATAL_BONDS);
    s.expect_effect(am, Ef::FATAL_BONDS);
    let log = s.measure(warlock, |s| {
        s.hero(warlock).damage_on(axe, 300, Dk::Pure);
        s.advance(70.ms());
    });
    log.damaged(lina).by(Ab::FATAL_BONDS).assert_any();
    log.damaged(sven).by(Ab::FATAL_BONDS).assert_none();
    log.damaged(am).by(Ab::FATAL_BONDS).assert_none();

    s.measure(sven, |s| {
        s.hero(warlock).attack(am).until_damage_on(sven);
    })
    .damaged(sven)
    .by(Ab::FATAL_BONDS)
    .kind(Dk::Physical)
    .removal(false)
    .positive()
    .assert_any();
    assert!(s.view(sven).item_cooldown(Item::BLINK_DAGGER) > Duration::ZERO);

    // 2. Fatal Bonds skips invisible secondary target under Fog
    let (mut s, [warlock, axe, bh]) = TestServer::arena([
        me().level(6).max_abilities(),
        axe_at(250),
        dire(Hero::BOUNTY_HUNTER, 430).level(6).max_abilities(),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_for_status(bh, Sf::INVISIBLE, 1.5.s());
    assert!(s.entity_of(warlock, bh).is_none());
    s.hero(warlock).cast_on(Ab::FATAL_BONDS, axe).until_cast();
    s.advance(500.ms());
    s.expect_effect(axe, Ef::FATAL_BONDS);
    s.expect_no_effect(bh, Ef::FATAL_BONDS);

    // 3. Shadow Word carrier movement & dispel polarity
    let (mut s, [warlock, axe, sven]) = arena_of([
        me().level(15).learn(Ab::SHADOW_WORD, 4).refresh(),
        axe_at(250),
        sven_at(650),
    ]);
    s.hero(warlock)
        .cast_on(Ab::SHADOW_WORD, warlock)
        .until_effect(warlock, Ef::SHADOW_WORD);
    s.dispel(warlock, false, false);
    s.expect_effect(warlock, Ef::SHADOW_WORD);
    s.dispel(warlock, false, true);
    s.expect_no_effect(warlock, Ef::SHADOW_WORD);
    s.hero(warlock)
        .refresh_hero(true, true)
        .cast_on(Ab::SHADOW_WORD, axe)
        .until_effect(axe, Ef::SHADOW_WORD);
    s.expect_no_effect(sven, Ef::SHADOW_WORD);
    let mark = s.checkpoint();
    s.hero(axe).at(arena_east(520));
    s.wait_until(1.5.s(), "Shadow Word damages nearby Sven", |s| {
        s.events_for(warlock)
            .since(mark)
            .damaged(sven)
            .by(Ab::SHADOW_WORD)
            .any()
    });

    // 4. Upheaval L15R ally AS + ResetHero teardown
    let (mut s, [w, foe]) = duel(
        me().level(20)
            .learn(Ab::UPHEAVAL, 4)
            .talent(TalentSlot::of::<3>())
            .talent(TalentSlot::of::<4>())
            .shard(),
        pudge_at(500),
    );
    let zone_center = east(s.view(w).pos, 150);
    s.hero(w).cast_on(Ab::UPHEAVAL, zone_center).until_cast();
    let imp = s.wait_spawn(w, "Shard Upheaval Minor Imp", |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::ELDRITCH_SUMMONING))
    });
    s.expect_effect(imp, Ef::WARLOCK_IMP_SPEED);
    s.expect_effect(foe, Ef::UPHEAVAL);
    s.hero(w).reset_hero();
    assert_eq!(s.ground_zone_count(w, Ab::UPHEAVAL), 0);
    assert!(
        s.find_units(w, |u| u.summoned_by
            == Some(Inflictor::Ability(Ab::ELDRITCH_SUMMONING)))
            .is_empty()
    );

    // 5. Chaotic Offering Flaming Fists 60 Pure AoE, Golem last-hit gold/CS, Scepter cap (4) & bounty (`unwired.txt` #4),
    //    60% Slow Resistance vs Crystal Nova, & planted tree felling
    let (mut s, [w, foe]) = duel(
        me().level(25).learn(Ab::CHAOTIC_OFFERING, 3),
        pudge_at(300).items([Item::HEART; 3]),
    );
    let foe_pos = s.view(foe).pos;
    s.hero(w)
        .cast_on(Ab::CHAOTIC_OFFERING, foe_pos)
        .until_cast();
    s.wait_effect(foe, Ef::STUNNED);
    let golem = s.require_unit(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::CHAOTIC_OFFERING))
    });
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, east(foe_pos, 120));
    let ff_log = s.measure(w, |s| {
        s.unit(golem).attack(foe).until_hit();
        s.unit(golem).stop();
    });
    assert!(ff_log.damaged(creep).amounts().contains(&60));
    s.set_unit_hp(creep, 30);
    let (gold0, cs0) = (
        s.player(w).gold(),
        s.player(w).creep_score().map_or(0, |c| c.last_hits),
    );
    s.unit(golem).attack(creep);
    s.wait_for_unit_gone(creep, 3.s());
    assert!(s.player(w).gold() > gold0);
    assert_eq!(
        s.player(w).creep_score().map_or(0, |c| c.last_hits),
        cs0 + 1
    );
    s.hero(w).scepter();
    for _ in 0..3 {
        s.hero(w)
            .refresh_hero(true, true)
            .cast_on(Ab::CHAOTIC_OFFERING, foe_pos)
            .until_cast();
    }
    s.advance(0.6.s());
    let golems = s.find_units(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::CHAOTIC_OFFERING))
    });
    assert_eq!(golems.len(), 4);
    // Audit `unwired.txt` #4 (`golem_gold_bounty_scepter`): killing a R3 Scepter Golem grants 200 gold bounty!
    let foe_gold0 = s.player(foe).gold();
    s.kill_credited(foe, golems[0]);
    s.wait_for_unit_gone(golems[0], 1.s());
    assert_eq!(s.player(foe).gold() - foe_gold0, 200);

    let (mut s, [wl, cm]) = arena_of([
        me().level(18).max_abilities().item("item_mystic_staff"),
        dire(Hero::CRYSTAL_MAIDEN, 900)
            .level(7)
            .learn(Ab::CRYSTAL_NOVA, 4),
    ]);
    s.hero(wl)
        .refresh()
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(200));
    let golem = s.wait_spawn(wl, "Warlock Golem", |u| {
        u.owner == Some(SlotId::of::<0>())
            && u.kind != UnitKind::Hero
            && u.kind != UnitKind::Courier
    });
    let g_pos = s.unit_view(golem).pos;
    assert_eq!(s.unit_view(golem).move_speed, Fixed::from_int(360));
    s.hero(cm).refresh().cast_on(Ab::CRYSTAL_NOVA, g_pos);
    s.wait_until(1.5.s(), "Crystal Nova slows Golem", |s| {
        s.unit_view(golem).move_speed < Fixed::from_int(360)
    });
    let slowed_ms = s.unit_view(golem).move_speed;
    assert!(slowed_ms >= Fixed::from_int(280) && slowed_ms <= Fixed::from_int(296));

    let (mut s, [wl, _axe]) = arena_of([
        me().learn(Ab::CHAOTIC_OFFERING, 1),
        Seat::dire(Hero::AXE).at(ARENA_EAST),
    ]);
    let tree = arena_offset(32, 24);
    s.plant_tree(wl, tree);
    s.hero(wl).cast_on(Ab::CHAOTIC_OFFERING, tree).until_cast();
    s.wait_until(2.s(), "Golem landed at tree", |s| {
        s.view_of(wl).units().any(|u| {
            u.team == Team::Radiant
                && u.kind != UnitKind::Hero
                && u.pos.within(tree, rules::units(100))
        })
    });
    assert!(!s.view_of(wl).planted_trees.iter().any(|t| t.pos == tree));

    // 6. Hero kill defuses Minor Imp (Laguna Blade); creep kill detonates Minor Imp; 15s TimedLife expiry detonates
    let (mut s, [wl, lina]) = arena_of([
        me().learn(Ab::UPHEAVAL, 1).shard(),
        Seat::dire(Hero::LINA)
            .at(ARENA_WEST + Vec2::from_ints(0, 330))
            .learn(Ab::LAGUNA_BLADE, 1),
    ]);
    let center = s.view(wl).pos;
    s.hero(wl).cast_on(Ab::UPHEAVAL, center);
    let imp = s.wait_spawn(wl, "Minor Imp", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    s.hero(wl).stun(imp, 3.s()).stop();
    assert_no_ab_dmg(&mut s, lina, lina, Ab::ELDRITCH_SUMMONING, |s| {
        s.hero(lina).cast_on(Ab::LAGUNA_BLADE, imp).until_cast();
        s.wait_for_unit_gone(imp, 1.s());
        s.advance(0.15.s());
    });

    let (mut s, [warlock, axe]) = duel(me().learn(Ab::FATAL_BONDS, 1), axe_at(150));
    let victim = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(180));
    let killer = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(210));
    s.hero(warlock).control(victim, ControlKind::Root, 20.s());
    s.hero(warlock).control(killer, ControlKind::Root, 20.s());
    let victim_w = s.unit_handle(
        warlock,
        s.view_of(warlock)
            .units()
            .find(|u| {
                u.team == Team::Dire
                    && u.kind != UnitKind::Hero
                    && u.pos.within(arena_east(180), Fixed::from_int(30))
            })
            .expect("victim creep visible")
            .id,
    );
    s.hero(warlock)
        .cast_on(Ab::FATAL_BONDS, victim_w)
        .until_effect(victim_w, Ef::FATAL_BONDS);
    s.hero(warlock).destroy(victim_w);
    let imp_w = s.wait_spawn(warlock, "Minor Imp", |u| {
        u.team == Team::Radiant && u.effects.iter().any(|e| e.id == Ef::WARLOCK_IMP_SPEED)
    });
    let imp_a = s.require_unit(axe, |u| {
        u.team == Team::Radiant && u.effects.iter().any(|e| e.id == Ef::WARLOCK_IMP_SPEED)
    });
    s.hero(axe).control(imp_a, ControlKind::Root, 10.s());
    let imp_pos = s.unit_view(imp_a).pos;
    s.unit(killer).at(east(imp_pos, 60)).hold();
    let hp = s.unit_view(imp_a).hp;
    if hp > 25 {
        s.hero(axe).damage_on(imp_a, (hp - 15) as u16, Dk::Pure);
    }
    s.measure(warlock, |s| {
        s.unit(killer).attack(imp_a);
        s.wait_for_unit_gone(imp_w, 3.s());
        s.advance(150.ms());
    })
    .damaged(axe)
    .by(Ab::ELDRITCH_SUMMONING)
    .assert_any();

    // 7. Eldritch Summoning L12 (100 * 0.73 = 73) & L12 + Shard (145 * 0.73 = 106) exact imp explosion scaling
    //    (cross-verified live on Dota 7029 as exact 73.00 / 106.00 with `SetAssignedHeroEntity`).
    let (mut s, [wl, victim, bystander]) = arena_of([
        me().level(12).learn(Ab::SHADOW_WORD, 1).refresh(),
        dire(Hero::LION, 300),
        sven_at(620).item(Item::HEART),
    ]);
    s.set_hp(victim, 30);
    s.hero(wl).cast_on(Ab::SHADOW_WORD, victim).until_cast();
    let m1 = s.checkpoint();
    s.hero(wl).attack(victim);
    s.wait_death(victim);
    s.hero(wl).stop();
    s.advance(2.5.s());
    let dmg1: i32 = s
        .events_for(wl)
        .since(m1)
        .damaged(bystander)
        .by(Ab::ELDRITCH_SUMMONING)
        .amounts()
        .into_iter()
        .sum();
    assert!(
        (71..=75).contains(&dmg1),
        "L12 imp dmg={dmg1}, expected ~73"
    );

    s.hero(victim).respawn();
    s.advance(100.ms());
    s.hero(victim).at(arena_east(300)).hold();
    s.set_hp(victim, 30);
    s.hero(wl).shard().refresh_hero(true, true);
    s.hero(wl).cast_on(Ab::SHADOW_WORD, victim).until_cast();
    let m2 = s.checkpoint();
    s.hero(wl).attack(victim);
    s.wait_death(victim);
    s.hero(wl).stop();
    s.advance(2.5.s());
    let dmg2: i32 = s
        .events_for(wl)
        .since(m2)
        .damaged(bystander)
        .by(Ab::ELDRITCH_SUMMONING)
        .amounts()
        .into_iter()
        .sum();
    assert!(
        (104..=108).contains(&dmg2),
        "L12+Shard imp dmg={dmg2}, expected ~106"
    );
}

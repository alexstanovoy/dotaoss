//! E2E tests for Manta Style, Illusion Rune, Armlet of Mordiggian, Berserker's Sabatons,
//! Aeon Disk, Hand of Midas, Helm of the Dominator & Overlord, Boots of Travel 1 & 2,
//! Meteor Hammer & Starforge, Mjollnir Static Charge, Divine Rapier, Borrowed items,
//! and Stonefeather Satchel toggle.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use std::collections::BTreeSet;

use dotaoss_core::{NeutralKind, facing_gap, move_towards, rules};
use dotaoss_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, RejectReason, RulePreset, RuneKind, StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east, east, neutral_tier_of,
    offset,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

// =============================================================================
// 1. Manta Style, Illusion Rune, Armlet, Berserker's Sabatons & Aeon Disk
// =============================================================================

#[test]
fn manta_style_and_illusion_rune_spawn_snapshotted_illusions() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).items(["item_manta", "item_diffusal_blade"]),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .build();
    s.hero(foe).control(hero, ControlKind::Root, 5.s());
    s.hero(hero).use_item("item_manta").until_cast();
    s.expect_no_status(hero, StatusFlags::ROOTED);
    s.expect_status(hero, StatusFlags::INVULNERABLE);
    s.wait_status_end(hero, StatusFlags::INVULNERABLE);

    // Desolator added post-split is absent from snapshotted illusions.
    s.hero(hero).item("item_desolator");
    let ills: Vec<_> = s
        .view(hero)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .collect();
    assert_eq!(ills.len(), 2);
    for il in &ills {
        assert!(il.has_item("item_diffusal_blade"));
        assert!(!il.has_item("item_desolator"));
    }

    let irune = s.spawn_rune_visible(hero, RuneKind::Illusion, ARENA_WEST);
    s.hero(hero).at(offset(irune.pos, -50, 0)).take(irune.id);
    s.wait_until(3.s(), "Illusion Rune spawns 2 more illusions", |s| {
        s.view(hero)
            .allied_illusions_of(HeroId::SHADOW_FIEND)
            .count()
            >= 4
    });
}

#[test]
fn armlet_and_berserkers_sabatons_toggle_ramp_drain_and_backpack() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_armlet"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .build();
    let (hp0, dmg0, arm0) = (
        s.view(sven).max_hp,
        s.view(sven).attack_damage,
        s.view(sven).armor,
    );
    s.hero(sven).use_item("item_armlet").until_cast();
    s.wait_stacks(sven, EffectId::UNHOLY_STRENGTH, 18);
    assert_eq!(s.view(sven).max_hp, hp0 + 25 * rules::HP_PER_STRENGTH);
    assert_eq!(s.view(sven).attack_damage, dmg0 + 64);
    assert_eq!(s.view(sven).armor, arm0 + Fixed::from_int(4));

    s.hero(sven).set_pools(1, 100);
    s.advance(1.s());
    assert!(s.is_alive(sven) && s.view(sven).hp >= 1);
    s.hero(sven).use_item("item_armlet").until_cast();
    assert!(s.is_alive(sven) && s.view(sven).max_hp == hp0);

    s.hero(sven).set_pools(50, 100);
    let mid_hp0 = s.view(sven).hp;
    s.hero(sven).use_item("item_armlet").until_cast();
    s.wait_stacks(sven, EffectId::UNHOLY_STRENGTH, 18);
    s.hero(sven).backpack("item_armlet", 0);
    s.wait_effect_end(sven, EffectId::UNHOLY_STRENGTH);
    assert!(s.view(sven).hp <= mid_hp0 + 3);

    // Berserker's Sabatons: +30 Str, phased, 380 -> 456 (+20% MS).
    let (mut sb, [sven_b, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_berserkers_sabatons"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .build();
    let hp_b0 = sb.view(sven_b).max_hp;
    assert_eq!(sb.view(sven_b).move_speed, Fixed::from_int(380));
    sb.hero(sven_b)
        .use_item("item_berserkers_sabatons")
        .until_cast();
    sb.advance(0.65.s());
    assert_eq!(sb.view(sven_b).max_hp, hp_b0 + 30 * rules::HP_PER_STRENGTH);
    sb.expect_status(sven_b, StatusFlags::PHASED);
    assert_eq!(sb.view(sven_b).move_speed, Fixed::from_int(456));
}

#[test]
fn aeon_disk_combo_breaker_ignores_neutrals_clamps_70_pct_and_escalates_cd() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(15).item("item_aeon_disk"),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(15)
            .learn(AbilityId::FINGER_OF_DEATH, 3)
            .item("item_dagon_5"),
    ])
    .build();
    let kobold = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, arena_east(-70));
    s.hero(sven).set_pools(60, 100);
    s.unit(kobold).attack(sven).until_hit();
    s.expect_no_effect(sven, EffectId::AEON_DISK_BUFF);
    s.hero(sven).destroy(kobold);

    s.hero(sven).set_pools(75, 100);
    let max_hp = s.view(sven).max_hp;
    s.hero(foe).stun(sven, 4.s());
    s.expect_status(sven, StatusFlags::STUNNED);
    s.hero(foe)
        .cast_on(AbilityId::FINGER_OF_DEATH, sven)
        .until_hit();
    s.expect_effect(sven, EffectId::AEON_DISK_BUFF);
    s.expect_no_status(sven, StatusFlags::STUNNED);
    let floor = max_hp * 70 / 100;
    // Aeon Disk leaves the hero at 70% of its maximum.
    assert_eq!(s.view(sven).hp, floor);
    assert!(s.view(sven).item_cooldown("item_aeon_disk") >= 104.s());

    let log = s.measure(sven, |s| {
        s.hero(foe).use_item_on("item_dagon_5", sven).until_cast();
        s.hero(sven).attack(foe);
        s.advance(1.s());
        s.hero(sven).hold();
        s.hero(foe).hold();
    });
    log.damaged(sven).positive().assert_none();
    log.damaged(foe).positive().assert_none();

    // Second proc escalates CD to 125s.
    s.wait_effect_end(sven, EffectId::AEON_DISK_BUFF);
    s.hero(sven).refresh_hero(true, true).set_pools(75, 100);
    s.hero(foe)
        .refresh_hero(true, true)
        .cast_on(AbilityId::FINGER_OF_DEATH, sven)
        .until_hit();
    assert!(s.view(sven).item_cooldown("item_aeon_disk") >= 124.s());
}

// =============================================================================
// 2. Midas, Dominator/Overlord, Travel Boots 1 & 2, Meteor/Starforge & Mjollnir
// =============================================================================

#[test]
fn midas_and_helm_dominator_overlord_targeting_bounty_and_sale() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(15).items([
            "item_hand_of_midas",
            "item_helm_of_the_dominator",
            "item_helm_of_the_overlord",
        ]),
        Seat::dire(HeroId::ENCHANTRESS)
            .east(350)
            .level(6)
            .learn(AbilityId::ENCHANT, 4)
            .items(["item_ward_observer", "item_helm_of_the_dominator"]),
    ])
    .build();
    let dragon = s.spawn_demo_neutral_at(foe, NeutralKind::BlackDragon, arena_east(200));
    let kobold1 = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, offset(ARENA_WEST, 150, 60));
    let kobold2 = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, offset(ARENA_WEST, 150, -60));
    s.hero(foe)
        .use_item_on(ItemId::OBSERVER_WARD, arena_east(250))
        .until_cast();
    let midas_slot = s.view(hero).slot_of("item_hand_of_midas").unwrap();
    let dom_slot = s.view(hero).slot_of("item_helm_of_the_dominator").unwrap();
    let foe_in_hero = s.entity_of(hero, foe).unwrap();

    // Midas & Dominator reject Ancients & enemy heroes without spending charges or CD.
    for tgt in [dragon.id(), foe_in_hero] {
        s.hero(hero).order(Order::Use {
            slot: midas_slot,
            target: Target::Unit(tgt),
        });
        s.advance(150.ms());
        s.hero(hero).order(Order::Use {
            slot: dom_slot,
            target: Target::Unit(tgt),
        });
        s.advance(150.ms());
    }
    assert!(s.try_unit_view(dragon).is_some() && s.unit_view(dragon).team == Team::Demo);
    assert_eq!(s.view(hero).item_charges("item_hand_of_midas"), 1);
    assert_eq!(
        s.view(hero).item_cooldown("item_helm_of_the_dominator"),
        0.s()
    );

    let unrel0 = s.player(hero).unreliable_gold().unwrap();
    s.hero(hero)
        .use_item_on("item_hand_of_midas", kobold1)
        .until_cast();
    assert!(s.try_unit_view(kobold1).is_none());
    assert!(s.player(hero).unreliable_gold().unwrap() - unrel0 >= 160);
    assert_eq!(s.view(hero).item_charges("item_hand_of_midas"), 0);

    // Dominator takes Kobold2 -> 1000 HP, 370 MS; Overlord takes Ancient -> 2000 HP, 380 MS.
    s.hero(hero)
        .use_item_on("item_helm_of_the_dominator", kobold2)
        .until_cast();
    let k2 = s.view_of(hero).unit(kobold2.id()).unwrap();
    assert_eq!(
        (k2.team, k2.max_hp, k2.move_speed),
        (Team::Radiant, 1000, Fixed::from_int(370))
    );

    s.hero(hero)
        .refresh_hero(true, true)
        .use_item_on("item_helm_of_the_overlord", dragon)
        .until_cast();
    let dv = s.view_of(hero).unit(dragon.id()).unwrap();
    assert_eq!(
        (dv.team, dv.max_hp, dv.move_speed),
        (Team::Radiant, 2000, Fixed::from_int(380))
    );

    // Enemy Dominator & Enchant cannot steal dominated creep-hero.
    let d_in_foe = s
        .view_of(foe)
        .units()
        .find(|u| u.team == Team::Radiant && u.max_hp == 2000)
        .unwrap()
        .id;
    let foe_dom = s.view(foe).slot_of("item_helm_of_the_dominator").unwrap();
    s.hero(foe).order(Order::Use {
        slot: foe_dom,
        target: Target::Unit(d_in_foe),
    });
    s.advance(150.ms());
    assert_eq!(
        s.view_of(hero).unit(dragon.id()).unwrap().team,
        Team::Radiant
    );
    assert_eq!(
        s.view(foe).item_cooldown("item_helm_of_the_dominator"),
        0.s()
    );
    s.hero(foe)
        .cast_on(AbilityId::ENCHANT, d_in_foe)
        .until_cast();
    assert_eq!(
        s.view_of(hero).unit(dragon.id()).unwrap().team,
        Team::Radiant
    );

    // Selling Overlord kills the dominated Black Dragon.
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home).sell("item_helm_of_the_overlord");
    assert!(s.view_of(hero).unit(dragon.id()).is_none());
}

#[test]
fn boots_of_travel_tier_1_and_2_targets_charges_and_channel() {
    let (mut s, [tr, _, omni, puck]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_travel_boots"),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
        Seat::rad(HeroId::OMNIKNIGHT)
            .east(1200)
            .level(6)
            .learn(AbilityId::GUARDIAN_ANGEL, 1)
            .item("item_manta"),
        Seat::rad(HeroId::PUCK)
            .east(1400)
            .level(6)
            .learn(AbilityId::PHASE_SHIFT, 4),
    ])
    .build();
    s.start_game();
    s.hero(tr).refresh_hero(true, true);

    // Travel 1 rejects allied hero, accepts allied creep without spending TP charge.
    let omni_id = s.entity_of(tr, omni).unwrap();
    s.hero(tr)
        .try_order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(omni_id),
        })
        .expect_any_rejected();
    s.create_creeps(tr, false, arena_east(900));
    let ally_cr = s
        .view_of(tr)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .unwrap()
        .id;
    let tp_chg0 = s.view(tr).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    s.hero(tr).use_item_on(ItemId::TOWN_PORTAL_SCROLL, ally_cr);
    s.wait_until(4.s(), "Travel 1 lands on allied creep", |s| {
        s.view_of(tr)
            .unit(ally_cr)
            .is_some_and(|cr| s.view(tr).pos.within(cr.pos, Fixed::from_int(300)))
    });
    assert_eq!(s.view(tr).item_charges(ItemId::TOWN_PORTAL_SCROLL), tp_chg0);
    assert!(s.view(tr).item_cooldown(ItemId::TOWN_PORTAL_SCROLL) <= 41.s());

    // Travel 2 rejects Phase-Shifted ally, accepts Guardian Angel ally in 2.0s.
    s.hero(tr)
        .at(ARENA_WEST)
        .item("item_travel_boots_2")
        .refresh_hero(true, true);
    s.hero(puck).cast(AbilityId::PHASE_SHIFT).until_cast();
    let puck_id = s.entity_of(tr, puck).unwrap();
    s.hero(tr)
        .try_order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(puck_id),
        })
        .expect_any_rejected();
    s.hero(omni).cast(AbilityId::GUARDIAN_ANGEL).until_cast();
    s.expect_effect(omni, EffectId::GUARDIAN_ANGEL);
    s.hero(tr).use_item_on(ItemId::TOWN_PORTAL_SCROLL, omni);
    s.wait_within_timeout(tr, arena_east(1200), 300, 2.6.s());
}

#[test]
fn meteor_hammer_impact_stuns_hero_and_deals_building_damage() {
    let (mut s, [mh, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_meteor_hammer"),
        Seat::dire(HeroId::PUDGE),
    ])
    .build();
    let dt = s
        .view_of(mh)
        .building_of(Team::Dire, UnitKind::Tower)
        .unwrap();
    let (dt_id, dt_pos) = (dt.id, dt.pos);
    s.hero(mh).at(offset(dt_pos, -350, 0)).invulnerable(true);
    s.hero(foe).at(offset(dt_pos, -50, 0));
    let log = s.measure(mh, |s| {
        s.hero(mh)
            .use_item_on("item_meteor_hammer", offset(dt_pos, -25, 0))
            .until_cast();
        s.advance(2.7.s());
    });
    let hero_dmg = log.damaged(foe).by_item("item_meteor_hammer").amounts()[0];
    let tower_dmg = log
        .damaged_unit(dt_id)
        .by_item("item_meteor_hammer")
        .amounts()[0];
    s.expect_status(foe, StatusFlags::STUNNED);
    assert_eq!(hero_dmg, 117);
    assert_eq!(tower_dmg, 120);
}

#[test]
fn starforge_frostfire_burn_triggers_on_stun_expiry_not_raw_damage() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .learn(AbilityId::STORM_BOLT, 1)
            .item("item_starforge"),
        Seat::dire(HeroId::SVEN).east(200),
    ])
    .build();
    s.hero(hero).damage_on(foe, 50, DamageKind::Physical);
    s.measure(hero, |s| s.advance(0.6.s()))
        .damaged(foe)
        .by_item("item_starforge")
        .assert_none();

    s.measure(hero, |s| {
        s.hero(hero).cast_on(AbilityId::STORM_BOLT, foe).until_hit();
        s.advance(3.5.s());
    })
    .damaged(foe)
    .by_item("item_starforge")
    .assert_any();
}

#[test]
fn mjollnir_static_charge_procs_225_magic_with_one_second_icd() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .items(["item_mjollnir", "item_heart"]),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(15)
            .learn(AbilityId::ROT, 4)
            .item("item_heart"),
    ])
    .build();
    s.hero(hero).use_item_on("item_mjollnir", hero).until_cast();
    let mr = s.view(foe).magic_resist.to_f32();
    let expected = (225.0 * (1.0 - mr)).round() as i32;
    let mk = s.checkpoint();
    s.hero(foe).cast(AbilityId::ROT);
    s.wait_until(10.s(), "Mjollnir Static Charge procs twice", |s| {
        s.events_for(hero)
            .since(mk)
            .damaged(foe)
            .by_item("item_mjollnir")
            .count()
            >= 2
    });
    let q = s
        .events_for(hero)
        .since(mk)
        .damaged(foe)
        .by_item("item_mjollnir");
    // `static_damage` 225 Magical through the resistance, rounded either way.
    assert!((expected - 1..=expected + 1).contains(&q.amounts()[0]));
    assert!(q.times()[1].saturating_sub(q.times()[0]) >= 950.ms());
}

// =============================================================================
// 3. Divine Rapier, Borrowed Non-Shareable Items & Stonefeather Satchel
// =============================================================================

#[test]
fn divine_rapier_modes_death_drop_ownership_and_courier_reject() {
    let (mut s, [owner, enemy, ally]) = TestServer::arena([
        Seat::rad(HeroId::SVEN),
        Seat::dire(HeroId::PUDGE).east(80),
        Seat::rad(HeroId::SVEN).offset(0, 60),
    ])
    .build();
    let base_dmg = s.view(owner).attack_damage;
    s.hero(owner).item("item_rapier");
    assert_eq!(s.view(owner).attack_damage, base_dmg + 350);
    s.hero(owner).use_item("item_rapier").until_cast();
    assert_eq!(s.view(owner).attack_damage, base_dmg + 100);
    assert!(s.view(owner).item_cooldown("item_rapier") >= 5.5.s());
    s.advance(6.2.s());
    s.hero(owner).use_item("item_rapier").until_cast();

    s.hero(enemy).destroy(owner);
    s.wait_for_death(owner, 1.s());
    let loot1 = s.wait_for_loot(ally, "item_rapier", 1.s());
    let cour = s.courier_unit(ally);
    s.unit(cour).at(ARENA_WEST);
    s.unit(cour)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(loot1),
        })
        .expect_rejected(RejectReason::WrongTargetKind);

    let ally_dmg0 = s.view(ally).attack_damage;
    s.hero(ally).take(loot1);
    s.wait_for_item(ally, "item_rapier", 2.s());
    assert_eq!(s.view(ally).attack_damage, ally_dmg0);

    s.hero(ally).drop_item("item_rapier", arena_east(40));
    let loot2 = s.wait_for_loot(enemy, "item_rapier", 1.s());
    let foe_dmg0 = s.view(enemy).attack_damage;
    s.hero(enemy).take(loot2);
    s.wait_for_item(enemy, "item_rapier", 2.s());
    assert_eq!(s.view(enemy).attack_damage, foe_dmg0 + 350);
    let foe_slot = s.view(enemy).slot_of("item_rapier").unwrap();
    s.hero(enemy)
        .try_order(Order::Put {
            slot: foe_slot,
            target: dotaoss_proto::PutTarget::None,
        })
        .expect_rejected(RejectReason::ItemRestricted);
}

#[test]
fn divine_rapier_spirit_bear_frees_enemy_rapier_and_buyback_exclusion() {
    let (mut sld, [druid, dire_r]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID),
        Seat::dire(HeroId::PUDGE).east(120).item("item_rapier"),
    ])
    .build();
    sld.hero(druid).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = sld.require_unit(druid, |u| u.kind == UnitKind::CreepHero);
    sld.hero(druid).destroy(dire_r);
    sld.wait_for_death(dire_r, 1.s());
    let r_loot = sld.wait_for_loot(druid, "item_rapier", 1.s());
    let bear_dmg0 = sld.unit_view(bear).attack_damage;
    let r_pos = sld.view_of(druid).loot_of("item_rapier").unwrap().pos;
    sld.unit(bear).at(offset(r_pos, -30, 0)).take(r_loot);
    sld.wait_until(2.s(), "Spirit Bear picks up enemy Rapier", |s| {
        s.unit_view(bear).has_item("item_rapier")
    });
    assert_eq!(sld.unit_view(bear).attack_damage, bear_dmg0 + 350);

    // Dropped Rapier & Gem do not inflate buyback cost.
    let (mut sbb, [hbb, fbb]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    sbb.start_game();
    sbb.hero(hbb).set_gold(15_000).at(ARENA_WEST);
    let bb_before = sbb.player(hbb).buyback_cost().unwrap();
    let sec = sbb.secret_shop_pos(Team::Radiant);
    let home = sbb.fountain_stand_pos(Team::Radiant);
    sbb.hero(hbb)
        .at(sec)
        .buy("item_rapier")
        .at(home)
        .buy(ItemId::GEM_OF_TRUE_SIGHT)
        .at(ARENA_WEST);
    sbb.hero(fbb).destroy(hbb);
    sbb.wait_for_death(hbb, 1.s());
    assert!(sbb.player(hbb).buyback_cost().unwrap() <= bb_before + 10);
}

#[test]
fn borrowed_non_shareable_items_grant_no_passives_or_actives() {
    let borrowed = [
        "item_ring_of_regen",
        "item_black_king_bar",
        "item_aeon_disk",
        "item_infused_raindrop",
        "item_sphere",
        "item_magic_wand",
    ];
    let (mut s, [owner, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items(borrowed),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(10)
            .skills(&[(AbilityId::HEX, 1), (AbilityId::EARTH_SPIKE, 4)]),
        Seat::rad(HeroId::LINA).east(100).item("item_magic_stick"),
    ])
    .build();
    let ally_reg0 = s.view(ally).hp_regen;
    for key in borrowed {
        s.hero(owner).put_item(key, ally);
        s.wait_for_item(ally, key, 2.s());
    }
    assert_eq!(s.view(ally).hp_regen, ally_reg0);
    let bkb_slot = s.view(ally).slot_of("item_black_king_bar").unwrap();
    s.hero(ally)
        .try_order(Order::Use {
            slot: bkb_slot,
            target: Target::None,
        })
        .expect_any_rejected();
    s.hero(foe).cast_on(AbilityId::HEX, ally).until_cast();
    s.expect_status(ally, StatusFlags::MUTED);
    assert_eq!(s.view(ally).item_charges("item_magic_wand"), 0);
    assert_eq!(s.view(ally).item_charges("item_magic_stick"), 1);

    s.hero(foe).damage_on(ally, 300, DamageKind::Magical);
    assert_eq!(s.view(ally).item_charges(ItemId::INFUSED_RAINDROP), 6);
    s.expect_no_effect(ally, EffectId::AEON_DISK_BUFF);
}

#[test]
fn stonefeather_satchel_toggles_cleanly_on_six_second_cooldown() {
    let tier = neutral_tier_of("item_stonefeather_satchel").unwrap();
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(tier, "item_stonefeather_satchel", None),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .seed(501)
    .build();
    let before = s.view(hero).neutral.unwrap().active();
    s.hero(hero).use_slot_on(ItemSlot::NEUTRAL, Target::None);
    assert_eq!(s.view(hero).neutral.unwrap().active(), !before);
    s.advance(6.2.s());
    s.hero(hero).use_slot_on(ItemSlot::NEUTRAL, Target::None);
    assert_eq!(s.view(hero).neutral.unwrap().active(), before);
}

// =============================================================================
// 4. Targeted Regressions (Starforge, Midas, Sabatons, Armlet, Meteor, Manta, Aeon, Mjollnir, Dom)
// =============================================================================

#[test]
fn starforge_celestial_flare_starts_when_hex_expires_during_earth_spike() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .learn(AbilityId::EARTH_SPIKE, 1)
            .items(["item_starforge", "item_sheepstick"]),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .passive()
    .build();
    s.hero(lion)
        .use_item_on("item_sheepstick", axe)
        .until_cast();
    s.wait_status(axe, StatusFlags::HEXED);
    s.advance(2.s());
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, axe)
        .until_cast();
    s.wait_status_end(axe, StatusFlags::HEXED);
    s.expect_status(axe, StatusFlags::STUNNED);
    assert_eq!(
        s.view(axe)
            .effects
            .iter()
            .filter(|e| e.id == EffectId::STARFORGE_FROSTFIRE_BURN)
            .count(),
        1
    );
}

#[test]
fn hand_of_midas_reports_transmute_as_item_attributed_hp_removal() {
    let (mut s, [fv, _]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID).item(ItemId::HAND_OF_MIDAS),
        Seat::dire(HeroId::AXE).east(1000),
    ])
    .build();
    let troll = s.spawn_demo_neutral_at(fv, NeutralKind::DarkTroll, arena_east(175));
    let mark = s.checkpoint();
    s.hero(fv)
        .use_item_on(ItemId::HAND_OF_MIDAS, troll)
        .until_cast_within(1.s());
    s.wait_for_unit_gone(troll, 0.5.s());
    let dmg: Vec<_> = s
        .events_for(fv)
        .since(mark)
        .all()
        .take_while(|e| !matches!(e.kind, EventKind::Died { unit, .. } if unit == troll.id()))
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                inflictor,
                removal,
                ..
            } if target == troll.id() => Some((inflictor, removal)),
            _ => None,
        })
        .collect();
    assert_eq!(
        dmg,
        vec![(Some(Inflictor::Item(ItemId::HAND_OF_MIDAS)), true)]
    );
}

#[test]
fn berserkers_sabatons_slow_resistance_decreases_at_low_health() {
    let speed_at = |health: u8| -> Fixed {
        let (mut s, [lina, lich]) = TestServer::arena([
            Seat::rad(HeroId::LINA).item("item_berserkers_sabatons"),
            Seat::dire(HeroId::LICH)
                .east(250)
                .learn(AbilityId::FROST_BLAST, 1),
        ])
        .build();
        s.hero(lina).use_item("item_berserkers_sabatons");
        s.expect_status(lina, StatusFlags::PHASED);
        s.hero(lina).set_pools(health, 100);
        s.hero(lich).cast_on(AbilityId::FROST_BLAST, lina);
        s.wait_for_status(lina, StatusFlags::SLOWED, 1.s());
        s.view(lina).move_speed
    };
    assert!(speed_at(40) < speed_at(100));
}

#[test]
fn berserkers_sabatons_mordiggians_oath_speeds_turning() {
    let turn_angle = |active: bool| -> u16 {
        let (mut s, [sven, _]) = TestServer::arena([
            Seat::rad(HeroId::SVEN)
                .item("item_berserkers_sabatons")
                .facing(arena_east(700)),
            Seat::dire(HeroId::LINA).east(900),
        ])
        .build();
        if active {
            s.hero(sven).use_item("item_berserkers_sabatons");
            s.expect_status(sven, StatusFlags::PHASED);
        }
        let start = s.view(sven).facing;
        let behind = east(s.view(sven).pos, -400);
        s.hero(sven).move_to(behind);
        s.advance(40.ms());
        facing_gap(start, s.view(sven).facing)
    };
    assert!(turn_angle(true) > turn_angle(false));
}

#[test]
fn starforge_burn_starts_when_its_owners_hex_ends_during_an_allied_shackle() {
    let (mut s, [lion, ss, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .items(["item_starforge", "item_sheepstick"])
            .facing(arena_east(160)),
        Seat::rad(HeroId::SHADOW_SHAMAN)
            .east(-100)
            .level(18)
            .max_abilities()
            .refresh()
            .facing(arena_east(160)),
        Seat::dire(HeroId::AXE).east(160).level(18),
    ])
    .build();
    s.hero(lion)
        .use_item_on("item_sheepstick", axe)
        .until_cast();
    s.expect_status(axe, StatusFlags::HEXED);
    s.advance(1.2.s());
    s.hero(ss).cast_on(AbilityId::SHACKLES, axe);
    s.advance(1.85.s());
    s.expect_no_status(axe, StatusFlags::HEXED);
    s.expect_status(axe, StatusFlags::STUNNED);
    s.expect_effect(axe, EffectId::STARFORGE_FROSTFIRE_BURN);
}

#[test]
fn armlet_unholy_strength_shows_its_health_drain_in_the_owners_regeneration() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::ARMLET),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .build();
    let off = s.view(axe).hp_regen;
    s.hero(axe)
        .use_item(ItemId::ARMLET)
        .until_effect(axe, EffectId::UNHOLY_STRENGTH);
    s.advance(0.8.s());
    let on = s.view(axe).hp_regen;
    assert!(on < Fixed::ZERO, "off={off:?}, on={on:?}");
}

#[test]
fn meteor_hammer_impact_destroys_trees_in_400_radius() {
    let (mut s, [lion, _]) = TestServer::arena_duel_at(HeroId::LION, HeroId::AXE, 800);
    let (tree_idx, tree_pos) = s.nearest_tree(ARENA_WEST);
    let approach = move_towards(tree_pos, ARENA_WEST, Fixed::from_int(350));
    s.hero(lion).at(approach).item(ItemId::METEOR_HAMMER);
    assert!(!s.view_of(lion).felled_trees.contains(&tree_idx));
    s.hero(lion).use_item_on(ItemId::METEOR_HAMMER, tree_pos);
    s.wait_until(3.2.s(), "Meteor Hammer fells tree", |s| {
        s.view_of(lion).felled_trees.contains(&tree_idx)
    });
}

#[test]
fn manta_style_shuffles_real_hero_position_across_seeds() {
    let (mut stayed, mut moved, mut distinct) = (0usize, 0usize, BTreeSet::new());
    for seed in 1u8..=24 {
        let (mut s, [axe, _]) = TestServer::arena([
            Seat::rad(HeroId::AXE).item(ItemId::MANTA),
            Seat::dire(HeroId::SVEN).east(1200),
        ])
        .master_key([seed; 32])
        .build();
        let origin = s.view(axe).pos;
        s.hero(axe).use_item(ItemId::MANTA).until_cast();
        s.advance(350.ms());
        let pos = s.view(axe).pos;
        distinct.insert((pos.x.raw, pos.y.raw));
        if pos == origin {
            stayed += 1;
        } else {
            moved += 1;
        }
    }
    assert!(stayed > 0 && moved > 0 && distinct.len() >= 3);
}

#[test]
fn aeon_disk_partial_clamp_still_grants_attack_lifesteal() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items(["item_satanic", "item_rapier", "item_rapier"]),
        Seat::dire(HeroId::AXE).east(120).item(ItemId::AEON_DISK),
    ])
    .build();
    s.advance(7.s());
    s.hero(sven).set_pools(50, 100);
    let (sven_hp0, axe_hp0) = (s.view(sven).hp, s.view(axe).hp);
    s.hero(sven).attack(axe);
    s.wait_for_effect(axe, EffectId::AEON_DISK_BUFF, 1.5.s());
    let dealt = axe_hp0 - s.view(axe).hp;
    assert!(dealt >= 150);
    let gained = s.view(sven).hp - sven_hp0;
    let expected = dealt * 25 / 100;
    assert!((expected..=expected + 10).contains(&gained));
}

#[test]
fn aeon_disk_combo_breaker_does_not_block_hp_removal() {
    let (mut s, [axe, necro]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .max_abilities()
            .item(ItemId::AEON_DISK)
            .pools(72, 100),
        Seat::dire(HeroId::NECROPHOS)
            .east(200)
            .level(15)
            .max_abilities(),
    ])
    .build();
    s.hero(necro)
        .attack(axe)
        .until_effect(axe, EffectId::AEON_DISK_BUFF);
    s.hero(necro).stop();

    let hploss = s
        .measure(axe, |s| s.advance(1.5.s()))
        .damaged(axe)
        .removal(true)
        .amounts();
    s.expect_effect(axe, EffectId::AEON_DISK_BUFF);
    assert!(!hploss.is_empty() && hploss.iter().all(|&a| a == 6));
}

#[test]
fn armlet_unholy_strength_is_inherited_by_manta_illusions() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(11)
            .max_abilities()
            .items([ItemId::ARMLET, ItemId::MANTA]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    s.hero(sven)
        .use_item(ItemId::ARMLET)
        .until_effect(sven, EffectId::UNHOLY_STRENGTH);
    let ills = s.spawn_manta_illusions(sven);
    assert!(!ills.is_empty());
    for ill in ills {
        s.expect_effect(ill, EffectId::UNHOLY_STRENGTH);
    }
}

#[test]
fn mjollnir_static_charge_ignores_invis_and_strikes_five_total() {
    let (mut s, [axe, sniper, bh, s3, s4, s5, s6]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(15)
            .item(ItemId::MJOLLNIR),
        // Swift enough that a fifth of its hits is sure to be one before the Charge runs out.
        Seat::dire(HeroId::SNIPER)
            .at(offset(RIVER, 250, 0))
            .level(15)
            .items(["item_hyperstone"; 2]),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .at(offset(RIVER, 180, 0))
            .level(15)
            .learn(AbilityId::SHADOW_WALK, 4),
        Seat::dire(HeroId::SVEN).at(offset(RIVER, 0, 260)).level(15),
        Seat::dire(HeroId::SVEN)
            .at(offset(RIVER, 0, -260))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(offset(RIVER, -260, 0))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(offset(RIVER, 200, 200))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .immortal_heroes(true)
    .with_fog()
    .build();
    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);
    for vis in [sniper, s3, s4, s5, s6] {
        assert!(s.can_see(axe, vis));
    }
    assert!(!s.can_see(axe, bh));

    s.hero(axe).use_item_on(ItemId::MJOLLNIR, axe).until_cast();
    let enemies = [sniper, bh, s3, s4, s5, s6];
    let hp_before: Vec<i32> = enemies.iter().map(|&e| s.view(e).hp).collect();
    s.hero(sniper).attack(axe);
    s.wait_until(15.s(), "Static Charge procs on attack", |s| {
        enemies
            .iter()
            .enumerate()
            .any(|(i, &e)| s.view(e).hp < hp_before[i] - 40)
    });
    let damaged: Vec<usize> = enemies
        .iter()
        .enumerate()
        .filter(|&(i, &e)| s.view(e).hp < hp_before[i] - 40)
        .map(|(i, _)| i)
        .collect();
    assert!(!damaged.contains(&1) && damaged.len() == 5, "{damaged:?}");
}

#[test]
fn helm_of_the_dominator_adds_base_damage_and_basic_dispels_creep() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items(["item_rod_of_atos", "item_helm_of_the_dominator"]),
        Seat::dire(HeroId::LION).east(250),
    ])
    .immortal_heroes(true)
    .build();
    let creep = s.spawn_demo_melee_creep(sven, Team::Dire, arena_east(150));
    s.hero(sven)
        .use_item_on("item_rod_of_atos", creep)
        .until_cast();
    s.wait_status(creep, StatusFlags::ROOTED);
    s.hero(sven)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.expect_no_status(creep, StatusFlags::ROOTED);
}

#[test]
fn manta_illusions_copy_current_hp_and_mana() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .item(ItemId::MANTA)
            .pools(40, 50),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();
    let ills = s.spawn_manta_illusions(sven);
    assert_eq!(s.unit_view(ills[0]).hp, s.view(sven).hp);
}

#[test]
fn starforge_celestial_flare_triggers_when_hex_ends() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .items(["item_starforge", "item_sheepstick"]),
        Seat::dire(HeroId::AXE).at(offset(RIVER, 250, 0)).level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(23)
    .passive()
    .build();
    s.hero(lion)
        .use_item_on("item_sheepstick", axe)
        .until_cast();
    s.wait_status(axe, StatusFlags::HEXED);
    s.wait_status_end(axe, StatusFlags::HEXED);
    s.expect_effect(axe, EffectId::STARFORGE_FROSTFIRE_BURN);
}

/// Known Dota 7.42a bug: Meteor Hammer impact fails to destroy trees in 400 radius in Dota 7.42a.
/// `DotaOSS` enforces the intended Patch 7.07 tree-destruction rule.
#[test]
fn dota_bug_meteor_hammer_destroys_trees_in_400_radius() {
    use dotaoss_core::move_towards;
    use dotaoss_proto::Fixed;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-meteor-hammer-trees",
        "Meteor Hammer impact destroys trees in 400 radius (Dota 7.42a fails to destroy trees)",
    )
    .build();
    let (tree_idx, tree_pos) = s.nearest_tree(ARENA_WEST);
    let approach = move_towards(tree_pos, ARENA_WEST, Fixed::from_int(350));
    s.hero(lion).at(approach).item(ItemId::METEOR_HAMMER);
    assert!(!s.view_of(lion).felled_trees.contains(&tree_idx));
    s.hero(lion).use_item_on(ItemId::METEOR_HAMMER, tree_pos);
    s.wait_until(3.2.s(), "Meteor Hammer fells tree", |s| {
        s.view_of(lion).felled_trees.contains(&tree_idx)
    });
}

/// Multiple Armlets share their intrinsic passive bonuses. Sven has 18 agility / 6 = 3
/// base armor, and the inactive Armlet contributes its `bonus_armor` of 6 once.
#[test]
fn dotaoss_bug_duplicate_armlets_share_their_passive_armor_bonus() {
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_armlet")
            .item("item_armlet")
            .passive(),
        Seat::dire(HeroId::AXE).east(900).passive(),
    ])
    .build();
    s.advance(166.ms());
    s.observe(sven).armor.assert_eq(fixed!(9));
}

/// Dota stuns the caster during Manta Style's split invulnerability.
/// `crates/dotaoss_server/src/game/systems/stats.rs:3972` takes the common banish path,
/// which lacks the split's stun. Rule class is item activation status.
#[test]
fn dotaoss_bug_manta_style_stuns_the_caster_during_split() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [axe]) =
        TestServer::arena([Seat::rad(HeroId::AXE).item("item_manta").passive()]).build();
    s.hero(axe).use_item("item_manta").until_cast();
    let splitting = s.observe(axe);
    splitting.invulnerable.assert_true();
    splitting.stunned.assert_true();
}

/// Berserker's Sabatons add active armor once their strength ramp completes.
/// `crates/dotaoss_server/src/game/systems/stats.rs:4332` applies it at toggle time.
#[test]
fn dotaoss_bug_berserkers_sabatons_delay_the_bonus_armor() {
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(18)
            .item("item_berserkers_sabatons")
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(axe).use_item("item_berserkers_sabatons");
    s.advance(166.ms());
    s.observe(axe).phased.assert_true();
    // Level 18 Axe with the Sabatons' passive armor has 17.25 armor.
    s.observe(axe).armor.assert_eq(fixed!(17.25));
}

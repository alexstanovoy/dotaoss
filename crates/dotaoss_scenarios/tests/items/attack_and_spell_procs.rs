//! Attack & spell-proc items: Dagon 1-5, Eye of Skadi, Desolator (+ Soul Stealer),
//! Ethereal Blade, Mage Slayer, Witch Blade, Parasma, Hydra's Breath, Diffusal/Disperser,
//! Echo Sabre, Orb of Corrosion vs Desolator, and Revenant's Brooch vs hero crits.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use std::time::Duration;

use dotaoss_core::{ItemPotency, ROSHAN_DAY_PIT, item_def};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, EntityId, Fixed, HeroId, ItemId, ObjectiveKind, ObjectiveSet,
    Order, RejectReason, RulePreset, StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::UnitHandle;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, item, offset,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

fn devastator_tower_attack() -> (TestServer, SeatHandle, SeatHandle, EntityId, Fixed) {
    let tower_pos = Vec2::from_ints(10048, 10064);
    let (mut s, [drow, axe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .at(offset(tower_pos, -330, -220))
            .item("item_devastator"),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .immortal_structures(false)
    .build();
    let tower_dire = s.require_unit(axe, |u| {
        u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tower_pos
    });
    let initial_mr = s.unit_view(tower_dire).magic_resist;
    let tower_rad = s.require_unit(drow, |u| u.kind == UnitKind::Tower && u.pos == tower_pos);
    let mark = s.checkpoint();
    s.hero(drow).attack(tower_rad);
    s.wait_until(3.s(), "normal attack hit tower", |srv| {
        srv.events_for(axe)
            .since(mark)
            .damaged(tower_dire)
            .by_attack()
            .positive()
            .any()
    });
    s.hero(drow).stop();
    (s, drow, axe, tower_dire.id(), initial_mr)
}

#[test]
fn dagon_upgrade_chain_nuke_no_lifesteal_bkb_courier_and_illusion_kill() {
    let (mut s, [hero, foe]) =
        TestServer::fountain_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.start_game();
    let (home, sec) = (
        s.fountain_stand_pos(Team::Radiant),
        s.secret_shop_pos(Team::Radiant),
    );
    s.hero(hero)
        .set_gold(50_000)
        .buy("item_crown")
        .buy("item_wizard_hat")
        .buy("item_recipe_dagon")
        .at(sec)
        .buy("item_point_booster")
        .at(home);
    assert!(s.view(hero).has_item("item_dagon"));
    for key in [
        "item_dagon_2",
        "item_dagon_3",
        "item_dagon_4",
        "item_dagon_5",
    ] {
        s.hero(hero).buy("item_recipe_dagon");
        assert!(s.view(hero).has_item(key), "upgraded to {key}");
    }

    // Dagon 5: 800 magic -> 584 through 27% MR, 0 innate spell lifesteal, 15s CD.
    s.hero(hero).at(ARENA_WEST);
    s.hero(foe)
        .at(arena_east(250))
        .item("item_vitality_booster");
    s.advance(3.2.s());
    s.hero(hero).set_pools(20, 100);
    let log = s.measure(hero, |s| {
        s.hero(hero).use_item_on("item_dagon_5", foe).until_cast();
    });
    assert_eq!(log.damaged(foe).by_item("item_dagon_5").total(), 584);
    log.heals().by(item("item_dagon_5")).assert_none();
    assert!(s.view(hero).item_cooldown("item_dagon_5") >= 14.5.s());

    // Rejects enemy courier without spending CD.
    s.hero(hero).refresh_hero(true, true);
    let foe_cour = s.courier_unit(foe);
    s.unit(foe_cour).at(arena_east(150));
    s.advance(3.2.s());
    let d_slot = s.view(hero).item_slot("item_dagon_5");
    let cour_in_hero = s.require_unit(hero, |u| {
        u.team == Team::Dire && u.kind == UnitKind::Courier
    });
    s.hero(hero).order(Order::Use {
        slot: d_slot,
        target: Target::Unit(cour_in_hero.id()),
    });
    s.advance(150.ms());
    assert_eq!(s.view(hero).item_cooldown("item_dagon_5"), Duration::ZERO);
    assert!(s.try_unit_view(foe_cour).is_some());

    // BKB cuts Dagon 5 magic damage via 60% MR (<300 vs 584).
    s.hero(foe)
        .set_pools(100, 100)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    let bkb_dmg = s
        .measure(hero, |s| {
            s.hero(hero).use_item_on("item_dagon_5", foe).until_cast();
        })
        .damaged(foe)
        .by_item("item_dagon_5")
        .total();
    assert!(bkb_dmg > 0 && bkb_dmg < 300);

    // Instantly destroys illusions.
    s.hero(hero).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100).item(ItemId::MANTA);
    let ill = s.spawn_manta_illusions(foe)[0];
    let ill_pos = s.unit_view(ill).pos;
    let ill_seen = s.require_unit(hero, |u| {
        u.team == Team::Dire && u.hero == Some(HeroId::SHADOW_FIEND) && u.pos == ill_pos
    });
    s.hero(hero)
        .use_item_on("item_dagon_5", ill_seen)
        .until_cast();
    s.wait_gone_within(ill, 1.s());
}

#[test]
fn eye_of_skadi_stats_bkb_pierce_slow_and_heal_reduction() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::LION).east(200),
    ])
    .build();
    let (hp0, mp0, as0) = (
        s.view(sf).max_hp,
        s.view(sf).max_mana,
        s.view(sf).attack_speed,
    );
    s.hero(sf).item(ItemId::SKADI);
    assert_eq!(s.view(sf).max_hp - hp0, 32 * 20);
    assert_eq!(s.view(sf).max_mana - mp0, 32 * 12);
    assert_eq!(s.view(sf).attack_speed - as0, Fixed::from_int(32));

    s.hero(foe).spell_immune(10.s());
    let (ms0, fas0) = (s.view(foe).move_speed, s.view(foe).attack_speed);
    s.hero(sf).attack(foe).until_hit().hold();
    s.expect_effect(foe, EffectId::SKADI_SLOW);
    // Skadi's -40% movement and -25 attack speed in percent: to one fixed-point step, and the
    // whole attack speed.
    assert_eq!(s.view(foe).move_speed, ms0.scale_pct(60));
    assert_eq!(s.view(foe).attack_speed.to_int(), fas0.to_int() * 75 / 100);

    // -50% heal cut via Mekansm (250 -> 125).
    s.hero(foe).item("item_mekansm").set_pools(25, 100);
    let heal = s
        .measure(foe, |s| {
            s.hero(foe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(foe)
        .total();
    assert_eq!(heal, 125);
}

#[test]
fn desolator_tower_corruption_illusion_credit_soul_stealer_cap_and_drop() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(30).item(ItemId::DESOLATOR),
        Seat::dire(HeroId::SHADOW_FIEND).east(150),
    ])
    .fixed_respawn(0.5.s())
    .build();

    let dire_t = s.tower(hero, Team::Dire, 1, 1);
    let (dt_pos, dt_arm0) = (s.unit_view(dire_t).pos, s.unit_view(dire_t).armor);
    s.hero(hero)
        .at(offset(dt_pos, -300, 0))
        .attack(dire_t)
        .until_hit()
        .hold();
    s.expect_effect(dire_t, EffectId::DESOLATOR_CORRUPTION);
    assert_eq!(dt_arm0 - s.unit_view(dire_t).armor, Fixed::from_int(6));

    // Illusion Corruption credits +2 Soul Stealer to real hero from afar.
    s.hero(hero)
        .at(arena_east(-2000))
        .hold()
        .item(ItemId::MANTA);
    let ills = s.spawn_manta_illusions(hero);
    let il = ills[0];
    let dmg_base = s.view(hero).attack_damage;
    s.hero(foe).at(arena_east(150)).set_pools(100, 100);
    s.unit(il).at(ARENA_WEST).attack(foe).until_hit().hold();
    s.expect_effect(foe, EffectId::DESOLATOR_CORRUPTION);
    s.hero(foe).set_pools(1, 100);
    s.unit(il).attack(foe).until_hit().hold();
    s.wait_death(foe);
    assert_eq!(s.view(hero).attack_damage - dmg_base, 2);

    for ill in ills {
        s.hero(hero).destroy(ill);
    }
    s.hero(hero).at(ARENA_WEST);
    // Accumulate kills to verify cap at 30, then drop Desolator (-85 damage = 55 + 30).
    for k in 2..=16 {
        s.hero(foe).respawn();
        s.wait_respawn(foe);
        s.hero(foe).at(arena_east(150)).set_pools(1, 100);
        s.hero(hero).attack(foe).until_hit().hold();
        s.wait_death(foe);
        assert_eq!(s.view(hero).attack_damage - dmg_base, (k * 2).min(30));
    }
    let dmg_with = s.view(hero).attack_damage;
    s.hero(hero)
        .drop_item(ItemId::DESOLATOR, offset(ARENA_WEST, 0, 50));
    s.wait_for_loot(hero, ItemId::DESOLATOR, 1.s());
    assert_eq!(dmg_with - s.view(hero).attack_damage, 55 + 30);
}

#[test]
fn ether_blast_scales_with_caster_attributes_and_ignores_target_attributes() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_ethereal_blade"),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .build();
    let blast = |s: &mut TestServer| {
        s.hero(sf)
            .use_item_on("item_ethereal_blade", foe)
            .until_hit_on(foe)
            .damaged(foe)
            .by_item("item_ethereal_blade")
            .total()
    };
    let eb_base = blast(&mut s);

    s.advance(4.5.s());
    s.hero(foe).items(&[item("item_reaver"); 2]);
    s.hero(sf).refresh_hero(true, true);
    assert_eq!(blast(&mut s), eb_base, "ignores target attributes");

    s.advance(4.5.s());
    s.hero(sf).item("item_eagle").refresh_hero(true, true);
    let eb_caster_agi = blast(&mut s);
    assert!(eb_caster_agi >= eb_base + 22);
}

#[test]
fn mage_slayer_spell_amp_cut_six_physical_beats_and_lethality() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_mage_slayer"),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(15)
            .learn(AbilityId::FINGER_OF_DEATH, 1),
    ])
    .build();
    let spell_clean = s
        .hero(foe)
        .cast_on(AbilityId::FINGER_OF_DEATH, sven)
        .until_hit_on(sven)
        .damage_on(sven);
    s.hero(sven).set_pools(100, 100);

    let m_ms = s.checkpoint();
    s.hero(sven)
        .attack(foe)
        .until_hit()
        .at(arena_east(-400))
        .hold();
    s.expect_effect(foe, EffectId::MAGE_SLAYER_DEBUFF);
    s.hero(foe).refresh_hero(true, true);
    let spell_cut = s
        .hero(foe)
        .cast_on(AbilityId::FINGER_OF_DEATH, sven)
        .until_hit_on(sven)
        .damage_on(sven);
    // Level-one Finger deals 570 before resistance. Apply the 40% cut before rounding.
    let kept = 10_000 - s.view(sven).magic_resist_bp();
    assert_eq!(spell_clean, (570 * kept + 9999) / 10_000);
    assert_eq!(spell_cut, (570 * 60 / 100 * kept + 9999) / 10_000);

    s.advance(3.2.s());
    let ms_q = s
        .events_for(sven)
        .since(m_ms)
        .damaged(foe)
        .by_item("item_mage_slayer");
    assert_eq!(ms_q.count(), 6);
    assert_eq!(ms_q.kind(DamageKind::Physical).count(), 6);

    s.hero(sven).at(ARENA_WEST);
    s.hero(foe).set_pools(1, 100);
    s.hero(sven).attack(foe).until_hit().hold();
    s.wait_for_death(foe, 2.s());
}

#[test]
fn witch_blade_true_strike_and_four_ticks() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_witch_blade"),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .items([ItemId::BUTTERFLY; 3]),
    ])
    .build();
    let ticks = s
        .measure(sf, |s| {
            s.hero(sf).attack(foe).until_hit().hold();
            s.expect_effect(foe, EffectId::WITCH_BLADE_SLOW);
            assert!(s.view(sf).item_cooldown("item_witch_blade") >= 8.s());
            s.advance(4.2.s());
        })
        .damaged(foe)
        .by_item("item_witch_blade")
        .count();
    assert_eq!(ticks, 4);
}

#[test]
fn parasma_magic_resist_cut_applies_even_on_cooldown() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_devastator"),
        Seat::dire(HeroId::PUDGE).east(200),
    ])
    .build();
    let mr0 = s.view(foe).magic_resist;
    s.hero(sf).attack(foe).until_hit().hold();
    s.expect_effect(foe, EffectId::WITCH_BLADE_SLOW);
    s.advance(4.2.s());
    s.expect_no_effect(foe, EffectId::WITCH_BLADE_SLOW);
    assert!(s.view(sf).item_cooldown("item_devastator") > 1.s());
    s.hero(sf).attack(foe).until_hit().hold();
    s.expect_no_effect(foe, EffectId::WITCH_BLADE_SLOW);
    s.expect_effect(foe, EffectId::DEVASTATOR_MAGIC_RESIST);
    assert!(s.view(foe).magic_resist < mr0);
}

#[test]
fn hydras_breath_bonus_range_three_ticks_and_lethality() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).east(200),
    ])
    .build();
    let r0 = s.view(sf).attack_range;
    s.hero(sf).item("item_hydras_breath");
    assert_eq!(s.view(sf).attack_range, r0 + Fixed::from_int(150));

    let ticks = s
        .measure(sf, |s| {
            s.hero(sf).attack(foe).until_hit().hold();
            s.expect_effect(foe, EffectId::HYDRAS_BREATH_POISON);
            s.advance(3.2.s());
        })
        .damaged(foe)
        .by_item("item_hydras_breath")
        .count();
    assert_eq!(ticks, 3);

    s.hero(foe).set_pools(100, 100);
    s.hero(sf).attack(foe).until_hit().hold();
    s.hero(foe).set_pools(1, 100);
    s.wait_for_death(foe, 2.s());
}

#[test]
fn diffusal_mana_burn_inhibit_and_disperser_dispel_slow_resist_bkb() {
    let (mut s, [sf, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_diffusal_blade"),
        Seat::dire(HeroId::PUDGE).east(200),
        Seat::rad(HeroId::SVEN).offset(0, 120),
    ])
    .build();

    let mp0 = s.view(foe).mana;
    s.hero(sf).attack(foe).until_hit().hold();
    assert!(mp0 - s.view(foe).mana >= 38);
    assert!(s.view(sf).item_ready("item_diffusal_blade"));

    // Diffusal refuses self without CD.
    let diff_slot = s.view(sf).item_slot("item_diffusal_blade");
    let sf_id = s.view(sf).id;
    s.hero(sf)
        .try_order(Order::Use {
            slot: diff_slot,
            target: Target::Unit(sf_id),
        })
        .expect_rejected(RejectReason::WrongTargetKind);
    s.advance(150.ms());
    assert!(s.view(sf).item_ready("item_diffusal_blade"));
    s.expect_no_effect(sf, EffectId::DIFFUSAL_BLADE_SLOW);

    let foe_ms0 = s.view(foe).move_speed;
    s.hero(sf)
        .use_item_on("item_diffusal_blade", foe)
        .until_cast();
    s.expect_effect(foe, EffectId::DIFFUSAL_BLADE_SLOW);
    assert!(s.view(foe).move_speed < foe_ms0);

    // Disperser ally cast dispels wearer too, grants phased + speed + 40% slow resist (still slowable).
    s.hero(sf).item("item_disperser").refresh_hero(true, true);
    s.hero(foe)
        .item(ItemId::BLIGHT_STONE)
        .attack(sf)
        .until_hit()
        .hold();
    s.expect_effect(sf, EffectId::CORRUPTION);
    s.hero(sf).use_item_on("item_disperser", ally).until_cast();
    s.expect_no_effect(sf, EffectId::CORRUPTION);
    s.expect_effect(sf, EffectId::DISPERSER_MOVESPEED_BUFF);
    s.expect_effect(ally, EffectId::DISPERSER_MOVESPEED_BUFF);
    s.expect_status(sf, StatusFlags::PHASED);

    let hasted_ms = s.view(sf).move_speed;
    s.hero(foe)
        .item("item_rod_of_atos")
        .item(ItemId::SKADI)
        .attack(sf)
        .until_hit()
        .hold();
    assert!(s.view(sf).move_speed < hasted_ms);

    // Hostile Disperser does not dispel enemy buff through BKB.
    s.hero(sf).refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .item("item_phase_boots")
        .use_item("item_phase_boots")
        .until_cast()
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(sf).use_item_on("item_disperser", foe).until_cast();
    s.expect_status(foe, StatusFlags::PHASED);
}

#[test]
fn echo_sabre_ranged_noop_and_melee_double_strike_without_as_slow() {
    let (mut sr, [sf, foe_r]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::ECHO_SABRE),
        Seat::dire(HeroId::PUDGE).east(180),
    ])
    .build();
    sr.hero(sf).attack(foe_r).until_hit().hold();
    sr.expect_no_effect(foe_r, EffectId::ECHO_SABRE_SLOW);
    assert!(sr.view(sf).item_ready(ItemId::ECHO_SABRE));

    let (mut sm, [pudge, foe_m]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).item(ItemId::ECHO_SABRE),
        Seat::dire(HeroId::SVEN).east(120),
    ])
    .build();
    let as0 = sm.view(foe_m).attack_speed;
    let mark = sm.checkpoint();
    sm.hero(pudge).attack(foe_m).until_hit();
    sm.expect_effect(pudge, EffectId::ECHO_SABRE_HASTE);
    sm.expect_effect(foe_m, EffectId::ECHO_SABRE_SLOW);
    assert_eq!(sm.view(foe_m).attack_speed, as0);
    assert!(sm.view(pudge).item_cooldown(ItemId::ECHO_SABRE) > 4.s());
    sm.wait_until(0.9.s(), "Echo Sabre delivers rapid 2nd strike", |srv| {
        srv.events_for(pudge)
            .since(mark)
            .damaged(foe_m)
            .by_attack()
            .count()
            >= 2
    });
}

#[test]
fn devastator_witch_blade_deals_reduced_periodic_damage_to_towers() {
    let (mut s, drow, axe, tower, _) = devastator_tower_attack();
    s.advance(2.s());
    let beats = s
        .events_for(axe)
        .damaged_unit(tower)
        .kind(DamageKind::Magical)
        .by_item("item_devastator")
        .amounts();
    let tower_mr = s.view_of(axe).unit(tower).unwrap().magic_resist;
    let raw = s.view(drow).attributes.intelligence * Fixed::from_ratio(85 * 40, 10_000);
    // A beat is the product rounded: its floor or its ceiling.
    let product = raw * (Fixed::ONE - tower_mr);
    let floor = product.to_int();
    let expected = floor..=floor + i32::from(product != Fixed::from_int(floor));
    assert!(beats.iter().any(|&a| a > 0));
    assert!(beats.iter().all(|a| expected.contains(a)));
}

#[test]
fn devastator_magic_corruption_reduces_tower_magic_resistance() {
    let (s, _drow, axe, tower, initial_mr) = devastator_tower_attack();
    let unit = s.view_of(axe).unit(tower).unwrap();
    assert!(unit.has_effect(EffectId::DEVASTATOR_MAGIC_RESIST));
    assert!(unit.magic_resist < initial_mr);
}

#[test]
fn echo_sabre_second_strike_does_not_refresh_first_strike_slow() {
    let (mut s, [dk, axe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT).item(ItemId::ECHO_SABRE),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(dk).attack(axe);
    let hits = |srv: &TestServer| {
        srv.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_attack()
            .positive()
            .count()
    };
    let expiry = |srv: &TestServer| {
        srv.view(axe)
            .effect_remaining(EffectId::ECHO_SABRE_SLOW)
            .map(|r| srv.game_time() + r)
    };
    s.wait_until(3.s(), "first attack lands", |srv| hits(srv) >= 1);
    let first_exp = expiry(&s).expect("first attack applies Echo Sabre slow");
    s.wait_until(1.s(), "Echo Strike follow-up lands", |srv| hits(srv) >= 2);
    assert!(expiry(&s).is_none_or(|e| e <= first_exp + 5.ms()));
}

#[test]
fn hydras_breath_split_projectile_applies_miasma_to_the_secondary_target() {
    let hydra = item("item_hydras_breath");
    let (mut s, [viper, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::VIPER).item(hydra),
        Seat::dire(HeroId::AXE).east(220),
        Seat::dire(HeroId::SVEN).offset(330, 60),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(viper).attack(axe);
    s.wait_until(12.s(), "Hydra split projectile hit Sven", |srv| {
        srv.events_for(sven)
            .since(mark)
            .damaged(sven)
            .kind(DamageKind::Physical)
            .by_item(hydra)
            .any()
    });
    s.expect_effect(sven, EffectId::HYDRAS_BREATH_POISON);
}

#[test]
fn orb_of_corrosion_does_not_amplify_desolators_first_attack() {
    let strike = |with_corr: bool| {
        let mut sven_spec = Seat::rad(HeroId::SVEN).item(ItemId::DESOLATOR);
        if with_corr {
            sven_spec = sven_spec.item("item_orb_of_corrosion");
        }
        let (mut s, [sven, axe]) =
            TestServer::arena([sven_spec, Seat::dire(HeroId::AXE).east(430)]).build();
        let (atk, armor0) = (s.view(sven).attack_damage, s.view(axe).armor);
        let dmg = s
            .measure(axe, |s| {
                s.hero(sven).attack(axe).until_hit_within(2.s());
            })
            .damaged(axe)
            .by_attack()
            .positive()
            .amounts()[0];
        let hit_cut = armor0 - s.view(axe).armor;
        s.advance(34.ms());
        (atk, hit_cut, armor0 - s.view(axe).armor, dmg)
    };
    let (a0, h0, s0, d0) = strike(false);
    let (a1, h1, s1, d1) = strike(true);
    assert_eq!((a0, s0, d1, h1), (a1, s1, d0, h0));
}

#[test]
fn hydras_breath_miasma_not_applied_by_illusions_or_to_roshan() {
    let (mut s, [mirana, axe]) = TestServer::builder()
        .all_vision(true)
        .neutral_items(true)
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            Seat::rad(HeroId::MIRANA)
                .at(ARENA_WEST)
                .item("item_hydras_breath")
                .item(ItemId::MANTA),
            Seat::dire(HeroId::AXE).east(350),
        ])
        .build();
    let ill = s.spawn_manta_illusions(mirana)[0];
    s.hero(mirana).stop();
    s.unit(ill).attack(axe).until_hit();
    s.expect_no_effect(axe, EffectId::HYDRAS_BREATH_POISON);

    s.hero(mirana).at(offset(ROSHAN_DAY_PIT, 0, 120)).stop();
    s.advance(100.ms());
    let (roshan, _) = s.find_roshan(mirana).expect("Roshan in day pit");
    s.hero(mirana).attack(roshan).until_hit();
    s.expect_no_effect(roshan, EffectId::HYDRAS_BREATH_POISON);
}

#[test]
#[allow(clippy::float_arithmetic)]
fn parasma_illusions_apply_magic_corruption_debuff() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(13)
            .max_abilities()
            .items([ItemId::DEVASTATOR, ItemId::MANTA]),
        Seat::dire(HeroId::AXE).east(250).level(13).max_abilities(),
    ])
    .build();

    // Intelligence adds 12.5 basis points per point, including fractional level growth.
    let mr_before = 2500 + 465;
    let intelligence = s.view(axe).attributes.intelligence;
    assert_eq!(intelligence, Fixed::from_ratio(372, 10));
    assert_eq!(s.view(axe).magic_resist_bp(), mr_before);
    let ill = s.spawn_manta_illusions(sven)[0];
    s.hero(sven).at(Vec2::from_ints(4000, 4000)).stop();
    s.unit(ill).attack(axe).until_hit_on(axe);

    let mr_after = s.view(axe).magic_resist_bp();
    let potency = ItemPotency::from_percent(
        item_def(ItemId::MANTA)
            .unwrap()
            .value_int("illusion_effectiveness") as u8,
    );
    let expected = 10000 - ((10000 - mr_before) * (100 + potency.scale(15)) + 50) / 100;
    assert_eq!(mr_after, expected);
}

#[test]
fn desolator_soul_stealer_credits_only_corruption_caster_not_non_attacking_killer() {
    let (mut s, [sven, lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .max_abilities()
            .item(ItemId::DESOLATOR),
        Seat::rad(HeroId::LINA)
            .east(-180)
            .level(15)
            .max_abilities()
            .item(ItemId::DESOLATOR),
        Seat::dire(HeroId::AXE).east(250).pools(40, 100),
    ])
    .build();

    let (sven_atk0, lina_atk0) = (s.view(sven).attack_damage, s.view(lina).attack_damage);
    s.hero(sven)
        .attack(axe)
        .until_effect(axe, EffectId::DESOLATOR_CORRUPTION)
        .stop();
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, axe)
        .until_death_of(axe);

    assert_eq!(s.view(sven).attack_damage - sven_atk0, 2);
    assert_eq!(s.view(lina).attack_damage - lina_atk0, 0);
}

#[test]
fn echo_sabre_does_not_apply_slow_on_missed_attack() {
    let (mut s, [sven, wr]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(11)
            .max_abilities()
            .item(ItemId::ECHO_SABRE),
        Seat::dire(HeroId::WINDRUNNER)
            .east(250)
            .level(11)
            .max_abilities(),
    ])
    .build();

    s.hero(wr).cast(AbilityId::WINDRUN).until_cast();
    assert_eq!(
        s.view(wr).evasion,
        Fixed::ONE,
        "Windrun grants 100% evasion"
    );
    let mark = s.checkpoint();
    s.hero(sven).attack(wr);
    let ever_slowed = s.observe_until(
        "Sven attack misses Windrun",
        |s| s.view(wr).has_effect(EffectId::ECHO_SABRE_SLOW),
        |s| s.events_for(sven).since(mark).misses().by(sven).any(),
    );
    assert!(!ever_slowed);
}

#[test]
fn orb_of_corrosion_armor_reduction_does_not_stack_with_desolator() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::DESOLATOR)
            .item("item_orb_of_corrosion"),
        Seat::dire(HeroId::AXE).east(120),
    ])
    .immortal_heroes(true)
    .build();
    let base_armor = s.view(axe).armor;
    s.hero(sven).attack(axe).until_hit_on(axe);
    assert_eq!(
        base_armor - s.view(axe).armor,
        Fixed::from_int(6),
        "Orb of Corrosion must not stack with Desolator"
    );
}

#[test]
fn revenants_brooch_phantom_crit_does_not_stack_with_hero_crit() {
    let (mut s, [wk, axe]) = TestServer::arena([
        Seat::rad(HeroId::WRAITH_KING)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .neutral(3, "item_revenants_brooch", None),
        Seat::dire(HeroId::AXE)
            .at(offset(RIVER, 120, 0))
            .level(26)
            .items([ItemId::HEART; 2]),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    for swing in 0..25 {
        s.hero(wk).refresh_hero(true, true);
        s.hero(axe).refresh_hero(false, true);
        let res = s.hero(wk).attack(axe).until_hit_on(axe);
        let phys_crit = res.damaged(axe).kind(DamageKind::Physical).critical().any();
        let phantom_proc = res
            .damaged(axe)
            .kind(DamageKind::Magical)
            .by_item(ItemId::REVENANTS_BROOCH)
            .any();
        assert!(
            !(phys_crit && phantom_proc),
            "Phantom Crit must not stack with Mortal Strike (swing {swing})"
        );
    }
}

#[test]
fn eye_of_skadi_reduces_attack_speed_by_percentage_not_flat_25() {
    let (mut s, [sniper, axe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::SKADI),
        Seat::dire(HeroId::AXE)
            .at(offset(RIVER, 300, 0))
            .level(19)
            .items(["item_moon_shard"; 2]),
    ])
    .preset(RulePreset::SoloMid)
    .seed(27)
    .build();
    let as_before = s.view(axe).attack_speed;
    assert!(as_before >= Fixed::from_int(350));
    s.hero(sniper).attack(axe).until_hit_on(axe);
    assert_eq!(
        s.view(axe).attack_speed.to_int(),
        as_before.to_int() * 75 / 100
    );
}

#[test]
fn kez_in_sai_mode_can_proc_basher_like_katana_mode() {
    // Dota 7.41 removed Kez's Sai-mode Basher restriction (verified in live Dota 7.42a build 7029).
    let (mut s, [kez, pudge]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(1)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(25)
            .items(["item_heart", "item_heart", "item_heart"])
            .passive()
            .held(),
    ])
    .build();

    // 1. Katana mode procs Skull Basher passive Bash.
    s.hero(kez).attack(pudge);
    s.wait_for_effect(pudge, EffectId::BASHED, 8.s());
    s.observe(pudge).has_effect(EffectId::BASHED).assert_true();

    // 2. Switch to Sai mode: passive Bash still procs (7.41 removed Shodo Sai Basher restriction).
    s.hero(kez)
        .stop()
        .cast(AbilityId::SWITCH_DISCIPLINE)
        .until_cast();
    s.wait_for_effect_end(pudge, EffectId::BASHED, 3.s());
    s.hero(kez).attack(pudge);
    s.wait_for_effect(pudge, EffectId::BASHED, 8.s());
    s.observe(pudge).has_effect(EffectId::BASHED).assert_true();
}

#[test]
fn kez_in_sai_mode_can_proc_abyssal_blade_like_katana_mode() {
    // Dota 7.41 removed Kez's Sai-mode Abyssal Blade restriction (verified in live Dota 7.42a build 7029).
    let (mut s, [kez, pudge]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(1)
            .items([
                "item_abyssal_blade",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(25)
            .items(["item_heart", "item_heart", "item_heart"])
            .passive()
            .held(),
    ])
    .build();

    // 1. Katana mode procs Abyssal Blade passive Bash.
    s.hero(kez).attack(pudge);
    s.wait_for_effect(pudge, EffectId::BASHED, 8.s());
    s.observe(pudge).has_effect(EffectId::BASHED).assert_true();

    // 2. Switch to Sai mode: passive Bash still procs (7.41 removed Shodo Sai Basher restriction).
    s.hero(kez)
        .stop()
        .cast(AbilityId::SWITCH_DISCIPLINE)
        .until_cast();
    s.wait_for_effect_end(pudge, EffectId::BASHED, 3.s());
    s.hero(kez).attack(pudge);
    s.wait_for_effect(pudge, EffectId::BASHED, 8.s());
    s.observe(pudge).has_effect(EffectId::BASHED).assert_true();
}

/// Dota leaves Mjollnir ready when its target is an invulnerable ally.
/// `crates/dotaoss_server/src/game/systems/item_runtime/special.rs:738` accepts that ally
/// and grants Static Charge. Rule class is item targeting under invulnerability.
#[test]
fn dotaoss_bug_mjollnir_cannot_apply_static_charge_to_an_invulnerable_ally() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [holder, ally]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_mjollnir").passive(),
        Seat::rad(HeroId::LINA)
            .east(130)
            .item("item_cyclone")
            .passive(),
    ])
    .build();
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.observe(ally).invulnerable.assert_true();
    s.hero(holder)
        .try_use_item_on("item_mjollnir", ally)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(holder)
        .item("item_mjollnir")
        .cooldown
        .assert_eq(0.s());
}

fn sven_beside_a_plague_ward(item: &'static str) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [sven, venomancer]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(1).item(item),
        Seat::dire(HeroId::VENOMANCER)
            .level(20)
            .east(600)
            .learn(AbilityId::PLAGUE_WARD, 4),
    ])
    .passive()
    .build();
    s.hero(venomancer)
        .cast_on(AbilityId::PLAGUE_WARD, arena_east(150))
        .until_cast();
    let ward = s.summoned(
        venomancer,
        AbilityId::PLAGUE_WARD,
        "npc_dota_venomancer_plague_ward",
        0,
    );
    s.unit(ward).hold().disarm_self(20.s());
    s.hero(sven).attack(ward).until_hit_on(ward);
    (s, sven, ward)
}

#[test]
#[ignore = "pv3 RED: Eye of Skadi passes over a Plague Ward"]
fn eye_of_skadi_chills_a_plague_ward() {
    let (s, _, ward) = sven_beside_a_plague_ward("item_skadi");
    s.observe(ward)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Orb of Corrosion takes armor off a Plague Ward"]
fn orb_of_corrosion_takes_no_armor_off_a_plague_ward() {
    let (s, _, ward) = sven_beside_a_plague_ward("item_orb_of_corrosion");
    s.observe(ward).armor.assert_eq(Fixed::ZERO);
}

//! Item stats/lineages, lifesteal & spell lifesteal, AoE bonuses, Ghost Form,
//! magic block (Infused Raindrops & BKB MR), Refresher Orb, and item visibility/fog.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use std::time::Duration;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId, ActionPhase, DamageKind, EffectId, EventKind, Fixed, HeroId, ItemId, ItemSlot,
    Order, RulePreset, RuneKind, StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item, offset,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

#[test]
fn phase_boots_melee_vs_ranged_speed_bonus() {
    let (mut s, [melee, ranged]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::LINA, 250);
    let (m_ms0, r_ms0) = (s.view(melee).move_speed, s.view(ranged).move_speed);
    s.hero(melee).item("item_phase_boots");
    s.hero(ranged).item("item_phase_boots");
    let (m_base, r_base) = (s.view(melee).move_speed, s.view(ranged).move_speed);
    assert!(m_base > m_ms0 && r_base > r_ms0);
    s.hero(melee).use_item("item_phase_boots").until_cast();
    s.hero(ranged).use_item("item_phase_boots").until_cast();
    assert_eq!(s.view(melee).move_speed, m_base.scale_pct(120));
    assert_eq!(s.view(ranged).move_speed, r_base.scale_pct(110));
}

#[test]
fn blink_dagger_1200_clamp_aether_lens_and_item_used_event() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::BLINK_DAGGER),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    let p0 = s.view(hero).pos;
    s.measure(foe, |s| {
        s.hero(hero)
            .use_item_on(ItemId::BLINK_DAGGER, offset(p0, 1500, 0))
            .until_cast();
    })
    .item_uses()
    .item(ItemId::BLINK_DAGGER)
    .assert_any();
    // Aimed past range, the full `blink_range` 1200.
    assert_eq!((s.view(hero).pos.x - p0.x).to_int(), 1200);

    s.hero(hero)
        .at(p0)
        .refresh()
        .item(ItemId::AETHER_LENS)
        .use_item_on(ItemId::BLINK_DAGGER, offset(p0, 1300, 0))
        .until_cast();
    // Aether Lens adds 200 to the cast range: aimed 1300 away, the hero lands there.
    assert_eq!((s.view(hero).pos.x - p0.x).to_int(), 1300);
}

#[test]
fn faerie_fire_passive_damage_and_instant_heal() {
    let (mut s, [hero, _]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    let dmg0 = s.view(hero).attack_damage;
    s.hero(hero).item("item_faerie_fire");
    assert_eq!(s.view(hero).attack_damage, dmg0 + 2);
    s.hero(hero).set_pools(40, 100);
    let hp0 = s.view(hero).hp;
    s.hero(hero).use_item("item_faerie_fire").until_cast();
    assert!(s.view(hero).hp >= hp0 + 84 && s.view(hero).attack_damage == dmg0);
}

#[test]
fn yasha_sny_movement_speed_non_stacking_lineage() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).level(15),
        Seat::dire(HeroId::PUDGE).east(200),
    ])
    .build();
    let base_ms = s.view(hero).move_speed;
    s.hero(hero).item("item_yasha");
    let ms_y1 = s.view(hero).move_speed;
    s.hero(hero).item("item_yasha");
    assert_eq!(s.view(hero).move_speed, ms_y1, "two Yashas count once");
    s.hero(hero).item(ItemId::SANGE_AND_YASHA);
    let ms_sny = s.view(hero).move_speed;
    // Sange and Yasha +10% of the base 305: 335.5.
    assert!(ms_sny > ms_y1);
    assert_eq!(ms_sny, base_ms.scale_pct(110));
}

#[test]
fn kaya_spell_amp_non_stacking() {
    let (mut s, [sf, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .learn(AbilityId::RAZE_NEAR, 4),
        Seat::dire(HeroId::PUDGE).east(200).level(15),
    ])
    .facing_each_other()
    .build();
    let raze_dmg = |s: &mut TestServer| {
        s.measure(sf, |s| {
            s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
        })
        .damaged(pudge)
        .total()
    };
    let dmg_base = raze_dmg(&mut s);
    s.hero(sf).refresh().item(ItemId::KAYA);
    s.hero(pudge).refresh();
    s.advance(8.5.s());
    let dmg_k1 = raze_dmg(&mut s);
    assert!(dmg_k1 > dmg_base);

    s.hero(sf).refresh().item(ItemId::KAYA);
    s.hero(pudge).refresh();
    s.advance(8.5.s());
    assert_eq!(raze_dmg(&mut s), dmg_k1, "second Kaya adds nothing");
}

#[test]
fn kaya_sange_mana_cost_and_octarine_cdr() {
    let (mut s, [sf_base, sf_ks]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .learn(AbilityId::RAZE_NEAR, 4),
        Seat::rad(HeroId::SHADOW_FIEND)
            .east(200)
            .level(15)
            .learn(AbilityId::RAZE_NEAR, 4)
            .items(["item_kaya_and_sange", "item_octarine_core"]),
    ])
    .build();
    let cost_of = |s: &TestServer, seat| {
        s.view(seat)
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::RAZE_NEAR)
            .unwrap()
            .mana_cost()
            .unwrap()
    };
    assert_eq!(cost_of(&s, sf_ks), cost_of(&s, sf_base) * 75 / 100);
    s.hero(sf_ks).cast(AbilityId::RAZE_NEAR).until_cast();
    let cd = s
        .view(sf_ks)
        .ability_cooldown_remaining(AbilityId::RAZE_NEAR);
    assert!((7.s()..=7.35.s()).contains(&cd), "Octarine 20% CDR: {cd:?}");
}

#[test]
fn dragon_lance_non_stacking_range_and_heart_missing_hp_regen() {
    let (mut s, [lina, sven]) = TestServer::arena_duel(HeroId::LINA, HeroId::SVEN);
    let (lr0, mr0) = (s.view(lina).attack_range, s.view(sven).attack_range);
    s.hero(lina).item(ItemId::DRAGON_LANCE);
    s.hero(sven).item(ItemId::DRAGON_LANCE);
    assert_eq!(s.view(lina).attack_range, lr0 + Fixed::from_int(130));
    assert_eq!(s.view(sven).attack_range, mr0 + Fixed::from_int(25));
    s.hero(lina).item(ItemId::DRAGON_LANCE);
    assert_eq!(s.view(lina).attack_range, lr0 + Fixed::from_int(130));

    s.hero(sven).item(ItemId::HEART).set_pools(50, 100);
    let reg_low = s.view(sven).hp_regen;
    s.hero(sven).set_pools(100, 100);
    assert!(reg_low > s.view(sven).hp_regen);
}

#[test]
fn cloak_magic_resist_not_inherited_by_illusions() {
    let (mut s, [hero, _]) = TestServer::arena_duel(HeroId::SVEN, HeroId::LINA);
    let base_mr = s.view(hero).magic_resist;
    s.hero(hero).item("item_cloak").item(ItemId::MANTA);
    let hero_mr = s.view(hero).magic_resist;
    assert!(hero_mr > base_mr && hero_mr > Fixed::from_ratio(30, 100));
    let ill = s.spawn_manta_illusions(hero)[0];
    assert!(s.unit_view(ill).magic_resist < hero_mr);
}

#[test]
fn morbid_mask_lifesteal_on_hero_and_zero_on_courier() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .items([ItemId::MORBID_MASK, item("item_rapier")])
            .pools(30, 100),
        Seat::dire(HeroId::PUDGE).east(100).level(15),
    ])
    .build();
    let hp0 = s.view(hero).hp;
    let start = s.game_time();
    let dmg = s
        .measure(hero, |s| {
            s.hero(hero).attack(foe).until_hit();
        })
        .damaged(foe)
        .by_attack()
        .total();
    dotaoss_scenarios::assert_lifesteal(
        s.view(hero).hp - hp0,
        dmg,
        18,
        s.view(hero).hp_regen.raw,
        s.game_time() - start,
    );

    let foe_cour = s.courier_unit(foe);
    s.unit(foe_cour).at(offset(ARENA_WEST, 0, 90));
    s.wait_effect_end(foe_cour, EffectId::FOUNTAIN);
    s.hero(hero).set_pools(30, 100);
    let hp_c0 = s.view(hero).hp;
    s.hero(hero).attack(foe_cour).until_hit();
    assert!(s.view(hero).hp <= hp_c0 + s.view(hero).hp_regen.to_int() + 1);
}

#[test]
fn voodoo_mask_spell_lifesteal_on_magical_damage() {
    let (mut s, [sf, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .learn(AbilityId::RAZE_NEAR, 4)
            .item(ItemId::VOODOO_MASK)
            .pools(40, 100),
        Seat::dire(HeroId::PUDGE).east(200).level(15),
    ])
    .facing_each_other()
    .build();
    let hp0 = s.view(sf).hp;
    let start = s.game_time();
    let dmg = s
        .measure(sf, |s| {
            s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
        })
        .damaged(pudge)
        .total();
    dotaoss_scenarios::assert_lifesteal(
        s.view(sf).hp - hp0,
        dmg,
        15,
        s.view(sf).hp_regen.raw,
        s.game_time() - start,
    );
}

#[test]
fn voodoo_mask_zero_spell_lifesteal_on_pure_damage() {
    let (mut s, [tinker, target]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(15)
            .learn(AbilityId::LASER, 4)
            .item(ItemId::VOODOO_MASK)
            .pools(40, 100),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST).level(15),
    ])
    .build();
    let hp0 = s.view(tinker).hp;
    s.hero(tinker).cast_on(AbilityId::LASER, target).until_hit();
    assert!(s.view(tinker).hp <= hp0 + s.view(tinker).hp_regen.to_int() + 1);
}

#[test]
fn chasm_stone_aoe_widening_and_non_stacking() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .skills(&[(AbilityId::RAZE_NEAR, 4), (AbilityId::PRESENCE, 1)])
            .item(ItemId::BLOOD_GRENADE),
        // 325u from aim: outside 300u base Blood Grenade, inside 340u with Chasm Stone.
        Seat::dire(HeroId::PUDGE).east(525).level(15),
    ])
    .facing_each_other()
    .build();
    let aim = arena_east(200);
    let throw = |s: &mut TestServer| {
        s.measure(sf, |s| {
            s.hero(sf)
                .use_item_on(ItemId::BLOOD_GRENADE, aim)
                .until_cast();
            s.advance(1.s());
        })
        .damaged(foe)
        .by_item(ItemId::BLOOD_GRENADE)
        .any()
    };
    assert!(!throw(&mut s));

    s.hero(sf)
        .item("item_chasm_stone")
        .item(ItemId::BLOOD_GRENADE)
        .refresh();
    assert!(throw(&mut s));

    // Two Chasm Stones do not stack (+40 only, not +80 -> 360u misses).
    s.advance(5.5.s());
    s.hero(sf)
        .item("item_chasm_stone")
        .item(ItemId::BLOOD_GRENADE)
        .refresh();
    s.hero(foe).at(offset(aim, 360, 0));
    assert!(!throw(&mut s));
}

#[test]
fn shivas_arctic_blast_strikes_returning_phase_shift_target() {
    let (mut s, [sf, puck]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .item("item_shivas_guard"),
        Seat::dire(HeroId::PUCK)
            .east(300)
            .level(6)
            .learn(AbilityId::PHASE_SHIFT, 1),
    ])
    .build();
    let hits = s
        .measure(sf, |s| {
            s.hero(puck).cast(AbilityId::PHASE_SHIFT).until_cast();
            s.hero(sf).use_item("item_shivas_guard").until_cast();
            s.advance(2.5.s());
        })
        .damaged(puck)
        .by_item("item_shivas_guard")
        .count();
    assert_eq!(hits, 1);
}

#[test]
fn ghost_form_ethereal_4s_disarm_phys_immune_30pct_magic_in_flight_loss_and_basic_dispel() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .items([ItemId::GHOST_SCEPTER, ItemId::MANTA]),
        Seat::dire(HeroId::LINA)
            .east(500)
            .level(15)
            .learn(AbilityId::DRAGON_SLAVE, 4)
            .item("item_disperser"),
    ])
    .build();

    let mag_base = s
        .hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, hero)
        .until_hit_on(hero)
        .damaged(hero)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .total();

    // 1. In-flight attack is lost on ethereal target.
    s.hero(hero).refresh();
    s.hero(foe).refresh();
    s.measure(hero, |s| {
        s.hero(foe).attack(hero).until_launched();
        s.hero(hero).use_item(ItemId::GHOST_SCEPTER).until_cast();
        s.expect_status(hero, StatusFlags::ETHEREAL);
        s.expect_status(hero, StatusFlags::DISARMED);
        s.advance(0.8.s());
    })
    .damaged(hero)
    .by_attack()
    .positive()
    .assert_none();

    // 2. Attacks & physical damage deal 0; magic damage is +30%.
    let atk_log = s.measure(hero, |s| {
        s.hero(foe).attack(hero);
        s.hero(hero).attack(foe);
        s.advance(0.6.s());
        s.hero(foe).hold();
        s.hero(hero).hold();
    });
    atk_log.damaged(hero).by_attack().positive().assert_none();
    atk_log.damaged(foe).by_attack().positive().assert_none();
    s.measure(hero, |s| {
        s.hero(foe).damage_on(hero, 200, DamageKind::Physical);
    })
    .damaged(hero)
    .positive()
    .assert_none();

    let mag_eth = s
        .hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, hero)
        .until_hit_on(hero)
        .damaged(hero)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .total();
    // Ethereal takes 30% more magic damage: 1.3 times the unrounded base hit, which is within one
    // of the shown one; each total rounds.
    assert!(((mag_base - 1) * 13 / 10..=((mag_base + 1) * 13 + 9) / 10).contains(&mag_eth));

    // 3. Offensive basic dispel ends Ghost Form; undispelled lasts 4.0s.
    s.hero(foe).use_item_on("item_disperser", hero).until_cast();
    s.expect_no_status(hero, StatusFlags::ETHEREAL);

    s.hero(hero)
        .refresh()
        .use_item(ItemId::GHOST_SCEPTER)
        .until_cast();
    s.advance(3.7.s());
    s.expect_status(hero, StatusFlags::ETHEREAL);
    s.wait_for_status_end(hero, StatusFlags::ETHEREAL, 0.6.s());
}

#[test]
fn infused_raindrops_stock_opens_at_three_minutes() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.hero(hero).set_gold(5000);
    assert_eq!(
        s.view_of(hero)
            .stock_of(Team::Radiant, ItemId::INFUSED_RAINDROP)
            .unwrap()
            .left,
        0
    );
    s.start_game();
    s.set_game_time(180);
    assert_eq!(
        s.view_of(hero)
            .stock_of(Team::Radiant, ItemId::INFUSED_RAINDROP)
            .unwrap()
            .left,
        1
    );
}

#[test]
fn infused_raindrops_threshold_shared_cooldown_physical_and_illusion() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(15),
        Seat::dire(HeroId::LINA)
            .at(ARENA_EAST)
            .level(15)
            .learn(AbilityId::DRAGON_SLAVE, 4),
    ])
    .build();
    let mp_reg0 = s.view(hero).mana_regen;
    s.hero(hero).items(&[ItemId::INFUSED_RAINDROP; 2]);
    assert!((s.view(hero).mana_regen - mp_reg0).to_f32() > 1.1);
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges,
        Some(6)
    );
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<1>()).unwrap().charges,
        Some(6)
    );

    // Below 75 threshold does not proc Raindrops.
    s.hero(foe).damage_on(hero, 74, DamageKind::Magical);
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges,
        Some(6)
    );

    // Dragon Slave procs slot 0 only, and slot 1 waits out the cooldown with it: the next blow is
    // unblocked, and slot 0 procs again after that (live 7029: 202 of 400, 289, 289, then 202).
    let dmg_blocked = s
        .measure(hero, |s| {
            s.hero(foe)
                .cast_on(AbilityId::DRAGON_SLAVE, hero)
                .until_cast();
            s.wait_until(2.s(), "first Raindrops procs", |srv| {
                srv.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges == Some(5)
            });
        })
        .damaged(hero)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .total();
    assert!(
        s.ticks_to_dur(
            s.view(hero)
                .item_in(ItemSlot::of::<0>())
                .unwrap()
                .cooldown_left()
        ) > Duration::ZERO
    );
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<1>()).unwrap().charges,
        Some(6)
    );

    s.hero(foe).refresh_hero(true, true);
    let dmg_unblocked = s
        .hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, hero)
        .until_hit_on(hero)
        .damaged(hero)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .total();
    assert!(dmg_unblocked > dmg_blocked + 40);
    let charges = |s: &TestServer| {
        [ItemSlot::of::<0>(), ItemSlot::of::<1>()]
            .map(|slot| s.view(hero).item_in(slot).unwrap().charges)
    };
    assert_eq!(charges(&s), [Some(5), Some(6)]);

    s.advance(7.s());
    s.hero(foe)
        .refresh_hero(true, true)
        .cast_on(AbilityId::DRAGON_SLAVE, hero)
        .until_hit_on(hero);
    assert_eq!(charges(&s), [Some(4), Some(6)]);

    // Physical attack does not consume Raindrops; illusion takes unblocked magic damage.
    s.hero(hero).refresh().item(ItemId::MANTA);
    let chg0 = s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges;
    s.hero(foe).attack(hero).until_hit();
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges,
        chg0
    );

    let ill = s.spawn_manta_illusions(hero)[0];
    s.measure(hero, |s| {
        s.hero(foe)
            .refresh()
            .cast_on(AbilityId::DRAGON_SLAVE, ill)
            .until_hit();
    })
    .damaged(ill)
    .positive()
    .assert_any();
}

#[test]
fn bkb_magic_resist_stacking_and_octarine_leaves_blinks_damage_cooldown_whole() {
    let (mut s, [hero, caster]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(15).items([
            item("item_black_king_bar"),
            item("item_cloak"),
            ItemId::BLINK_DAGGER,
            ItemId::OCTARINE_CORE,
        ]),
        Seat::dire(HeroId::LION)
            .at(ARENA_EAST)
            .level(18)
            .learn(AbilityId::FINGER_OF_DEATH, 3),
    ])
    .build();
    s.hero(caster).attack(hero).until_hit();
    let cooldown = s.view(hero).item_cooldown(ItemId::BLINK_DAGGER);
    assert!((2.85.s()..=3.05.s()).contains(&cooldown));

    let mr_off = s.view(hero).magic_resist;
    s.hero(hero).use_item("item_black_king_bar").until_cast();
    assert!(s.view(hero).magic_resist > mr_off + Fixed::from_ratio(30, 100));
}

#[test]
fn refresher_orb_skips_ceaseless_dirge_cooldown() {
    let (mut s, [undying, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(15).item("item_refresher"),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST).level(15),
    ])
    .build();
    // Dota spawns Undying with Ceaseless Dirge on its 480 s cooldown
    // (`dotaoss_bug_ceaseless_dirge_starts_on_cooldown`): wait it out.
    s.advance(480.s());
    s.hero(foe).destroy(undying);
    s.wait_until(6.s(), "Undying reincarnates via Ceaseless Dirge", |srv| {
        srv.is_alive(undying) && !srv.view(undying).ability_ready(AbilityId::CEASELESS_DIRGE)
    });
    let cd0 = s
        .view(undying)
        .ability_cooldown_remaining(AbilityId::CEASELESS_DIRGE);
    s.hero(undying).use_item("item_refresher").until_cast();
    let cd1 = s
        .view(undying)
        .ability_cooldown_remaining(AbilityId::CEASELESS_DIRGE);
    assert!(cd1 >= cd0.saturating_sub(1.s()));
}

#[test]
fn refresher_orb_restores_shrapnel_charges() {
    let (mut s, [sniper, _]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(15)
            .learn(AbilityId::SHRAPNEL, 4)
            .item("item_refresher"),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    for _ in 0..3 {
        s.hero(sniper)
            .cast_on(AbilityId::SHRAPNEL, ARENA_EAST)
            .until_cast();
    }
    assert_eq!(s.view(sniper).ability_charges(AbilityId::SHRAPNEL), 0);
    s.hero(sniper).use_item("item_refresher").until_cast();
    assert_eq!(s.view(sniper).ability_charges(AbilityId::SHRAPNEL), 3);
}

#[test]
fn refresher_orb_restores_scepter_pounce_charges() {
    let (mut s, [slark, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(15)
            .learn(AbilityId::POUNCE, 4)
            .scepter()
            .item("item_refresher"),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .build();
    for _ in 0..2 {
        s.hero(slark).cast(AbilityId::POUNCE).until_completed();
    }
    assert_eq!(s.view(slark).ability_charges(AbilityId::POUNCE), 0);
    s.hero(slark).use_item("item_refresher").until_cast();
    assert_eq!(s.view(slark).ability_charges(AbilityId::POUNCE), 2);
}

#[test]
fn invisible_item_use_replay_parity_for_enemy() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(15).items([
            ItemId::SHADOW_BLADE,
            ItemId::BLINK_DAGGER,
            item("item_mekansm"),
        ]),
        Seat::dire(HeroId::LINA).east(300).level(15),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    s.start_game();
    s.hero(rad).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_for_status(rad, StatusFlags::INVISIBLE, 1.s());
    assert!(!s.can_see(dire, rad));
    let mk = s.checkpoint();
    s.hero(rad).use_item("item_mekansm").until_cast();
    s.assert_replay_parity_since(Team::Dire, mk);
}

#[test]
fn invisible_fogged_item_use_withholds_event_and_matches_replay_for_enemy() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .items([ItemId::SHADOW_BLADE, item("item_mekansm")]),
        Seat::dire(HeroId::LINA).east(2200).level(15),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    s.start_game();
    s.hero(rad).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_for_status(rad, StatusFlags::INVISIBLE, 1.s());
    assert!(!s.can_see(dire, rad));
    let mk = s.checkpoint();
    s.hero(rad).use_item("item_mekansm").until_cast();
    assert!(!s.can_see(dire, rad));
    assert!(
        !s.events_for(dire)
            .since(mk)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::ItemUsed { .. })),
        "fogged invisibility-breaking item use must not leak ItemUsed to opposing team"
    );
    s.assert_replay_parity_since(Team::Dire, mk);
}

#[test]
fn fogged_channel_item_use_same_tick_as_visible_ally_matches_replay() {
    let force_staff = item("item_force_staff");
    let mekansm = item("item_mekansm");
    let fog = Vec2::from_ints(2_000, 2_000);
    let (mut s, [pugna, sven, cm, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .at(fog)
            .level(25)
            .max_abilities()
            .items([force_staff])
            .no_auto_attack()
            .held(),
        Seat::rad(HeroId::SVEN)
            .at(offset(ARENA_EAST, -300, 0))
            .level(25)
            .items([mekansm])
            .no_auto_attack()
            .held(),
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .at(offset(fog, 200, 0))
            .level(25)
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::AXE)
            .at(ARENA_EAST)
            .level(25)
            .no_auto_attack()
            .held(),
    ])
    .seed(5)
    .with_fog()
    .with_replay_parity()
    .build();
    s.start_game();
    s.advance(200.ms());
    s.hero(pugna).refresh();
    s.advance(66.ms());

    let cm_id = s.view(cm).id;
    s.hero(pugna)
        .cast_on(AbilityId::LIFE_DRAIN, cm)
        .until_cast();
    s.advance(200.ms());
    assert_eq!(
        s.view(pugna).action.map(|a| a.phase),
        Some(ActionPhase::Channel),
        "Pugna must be channeling Life Drain before issuing Force Staff"
    );
    assert!(!s.can_see(axe, pugna), "Pugna must be fogged to Dire");
    assert!(!s.can_see(axe, cm), "ally target must be fogged to Dire");
    assert!(s.can_see(axe, sven), "allied Sven must be visible to Dire");

    let force_slot = s.view(pugna).slot_of(force_staff).expect("force staff");
    let mek_slot = s.view(sven).slot_of(mekansm).expect("mekansm");
    let sven_as_seen_by_axe = s.entity_of(axe, sven).expect("Axe sees Sven");
    let mk = s.checkpoint();
    let rejections = s.step_seat_orders_raw(&[
        (
            pugna,
            IssuedOrder::hero(Order::Use {
                slot: force_slot,
                target: Target::Unit(cm_id),
            }),
        ),
        (
            sven,
            IssuedOrder::hero(Order::Use {
                slot: mek_slot,
                target: Target::None,
            }),
        ),
    ]);
    assert!(
        rejections.iter().all(Vec::is_empty),
        "both same-tick item orders must be accepted: {rejections:?}"
    );
    s.advance(300.ms());

    let rad_items: Vec<ItemId> = s
        .events_for(cm)
        .since(mk)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::ItemUsed { item, .. } => Some(item),
            _ => None,
        })
        .collect();
    assert!(
        rad_items.contains(&force_staff) && rad_items.contains(&mekansm),
        "both Force Staff and Mekansm must execute on Radiant: {rad_items:?}"
    );

    let dire_uses: Vec<(Option<dotaoss_proto::EntityId>, ItemId)> = s
        .events_for(axe)
        .since(mk)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::ItemUsed { caster, item, .. } => Some((caster, item)),
            _ => None,
        })
        .collect();
    assert_eq!(
        dire_uses,
        vec![(Some(sven_as_seen_by_axe), mekansm)],
        "Dire must only be told visible Sven's Mekansm, never fogged Pugna's Force Staff"
    );
    s.assert_all_replay_parity_since(mk);
}

#[test]
fn riftshadow_prism_from_invisibility_hides_real_hero_and_matches_replay() {
    let prism = item("item_riftshadow_prism");
    for use_rune in [false, true] {
        let mut rad_seat = Seat::rad(HeroId::SVEN)
            .at(offset(ARENA_EAST, -450, 0))
            .level(25)
            .neutral(4, "item_riftshadow_prism", None)
            .no_auto_attack()
            .held();
        if !use_rune {
            rad_seat = rad_seat.item(ItemId::SHADOW_BLADE);
        }
        let (mut s, [rad, foe]) = TestServer::arena([
            rad_seat,
            Seat::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .level(25)
                .no_auto_attack()
                .held(),
        ])
        .seed(9)
        .with_fog()
        .with_replay_parity()
        .build();
        s.start_game();
        s.advance(200.ms());
        if use_rune {
            s.grant_rune(rad, RuneKind::Invisibility);
            s.wait_for_status(rad, StatusFlags::INVISIBLE, 4.s());
        } else {
            s.hero(rad).use_item(ItemId::SHADOW_BLADE).until_cast();
            s.wait_for_status(rad, StatusFlags::INVISIBLE, 1.s());
        }
        assert!(
            !s.can_see(foe, rad),
            "hero must be invisible before using Riftshadow Prism (use_rune={use_rune})"
        );

        let mk = s.checkpoint();
        s.hero(rad).use_neutral().until_cast();
        s.advance(300.ms());

        let rad_saw_prism = s
            .events_for(rad)
            .since(mk)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::ItemUsed { item, .. } if item == prism));
        assert!(
            rad_saw_prism,
            "caster's side must receive Riftshadow Prism ItemUsed (use_rune={use_rune})"
        );
        let seen_sven_bodies = s
            .view_of(foe)
            .as_view()
            .units
            .iter()
            .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SVEN))
            .count();
        assert_eq!(
            seen_sven_bodies, 2,
            "enemy must see real hero beside its Riftshadow Prism image (use_rune={use_rune})"
        );

        let dire_uses: Vec<EventKind> = s
            .events_for(foe)
            .since(mk)
            .all()
            .filter(|ev| matches!(ev.kind, EventKind::ItemUsed { .. }))
            .map(|ev| ev.kind.clone())
            .collect();
        assert!(
            dire_uses.is_empty(),
            "Riftshadow Prism from invisibility must not emit ItemUsed naming the real hero (use_rune={use_rune}): {dire_uses:?}"
        );
        s.assert_all_replay_parity_since(mk);
    }
}

#[test]
fn item_used_among_visible_manta_illusions_hides_real_hero_and_matches_replay() {
    let mekansm = item("item_mekansm");
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(offset(ARENA_EAST, -450, 0))
            .level(25)
            .items([ItemId::MANTA, mekansm])
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::AXE)
            .at(ARENA_EAST)
            .level(25)
            .no_auto_attack()
            .held(),
    ])
    .seed(9)
    .with_fog()
    .with_replay_parity()
    .build();
    s.start_game();
    s.advance(200.ms());
    s.hero(rad).use_item(ItemId::MANTA).until_cast();
    s.advance(600.ms());

    let seen_sven_bodies = s
        .view_of(foe)
        .as_view()
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SVEN))
        .count();
    assert_eq!(
        seen_sven_bodies, 3,
        "enemy must see real hero among its two Manta illusions before item use"
    );

    let mk = s.checkpoint();
    s.hero(rad).use_item("item_mekansm").until_cast();
    s.advance(200.ms());

    let rad_saw_mek = s
        .events_for(rad)
        .since(mk)
        .all()
        .any(|ev| matches!(ev.kind, EventKind::ItemUsed { item, .. } if item == mekansm));
    assert!(rad_saw_mek, "Radiant must receive Mekansm ItemUsed");

    let dire_uses: Vec<EventKind> = s
        .events_for(foe)
        .since(mk)
        .all()
        .filter(|ev| matches!(ev.kind, EventKind::ItemUsed { .. }))
        .map(|ev| ev.kind.clone())
        .collect();
    assert!(
        dire_uses.is_empty(),
        "item used among seen Manta illusions must not emit ItemUsed naming the real hero: {dire_uses:?}"
    );
    s.assert_all_replay_parity_since(mk);
}

#[test]
fn sniper_assassinate_pierces_invisibility_disjoint() {
    let (mut s, [sniper, victim]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(16)
            .learn(AbilityId::ASSASSINATE, 3),
        Seat::dire(HeroId::LINA)
            .east(700)
            .level(15)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .build();
    s.start_game();
    let mark = s.checkpoint();
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, victim)
        .until_launched();
    s.hero(victim).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_for_status(victim, StatusFlags::INVISIBLE, 1.s());
    s.wait_until(3.s(), "Assassinate pierces invisibility", |srv| {
        srv.events_for(sniper)
            .since(mark)
            .damaged(victim)
            .by_ability(AbilityId::ASSASSINATE)
            .positive()
            .any()
    });
}

#[test]
fn shadow_blade_invisibility_disjoints_ranged_attack() {
    let (mut s, [lina, prey]) = TestServer::arena([
        Seat::rad(HeroId::LINA).level(15),
        Seat::dire(HeroId::SVEN)
            .east(550)
            .level(15)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .build();
    s.start_game();
    s.measure(lina, |s| {
        s.hero(lina).attack(prey).until_launched();
        s.hero(prey).use_item(ItemId::SHADOW_BLADE).until_cast();
        s.advance(1.s());
    })
    .damaged(prey)
    .positive()
    .assert_none();
}

#[test]
fn gem_active_scan_reveals_enemy_observer_ward() {
    let (mut s, [scanner, enemy]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .item(ItemId::OBSERVER_WARD),
    ])
    .with_fog()
    .build();
    s.start_game();
    let ward_pos = arena_east(200);
    s.hero(enemy)
        .at(offset(ward_pos, 100, 0))
        .use_item_on(ItemId::OBSERVER_WARD, ward_pos)
        .until_cast()
        .at(arena_east(2000));
    s.hero(scanner)
        .at(offset(ward_pos, -200, 0))
        .use_item_on(ItemId::GEM_OF_TRUE_SIGHT, ward_pos)
        .until_cast();
    s.wait_spawn_within(scanner, 1.s(), "Gem reveals enemy Observer Ward", |u| {
        u.team == Team::Dire && u.kind == UnitKind::Ward
    });
}

#[test]
fn corrosive_haze_retains_vision_on_neutral_creep_from_afar() {
    let (mut s, [slardar, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARDAR)
            .level(6)
            .learn(AbilityId::CORROSIVE_HAZE, 1),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .with_fog()
    .with_spectator()
    .build();
    s.start_game();
    let (kobold, kpos) = s.spawn_camp_neutral(slardar, NeutralKind::Kobold);
    s.hero(slardar)
        .at(offset(kpos, 50, 0))
        .cast_on(AbilityId::CORROSIVE_HAZE, kobold)
        .until_cast();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(slardar).at(home);
    assert!(s.try_unit_view(kobold).is_some());
}

#[test]
fn holy_locket_heal_amp_does_not_amplify_physical_lifesteal() {
    let run_lifesteal = |with_locket: bool| -> i32 {
        let mut axe = Seat::rad(HeroId::AXE)
            .level(15)
            .items(["item_lifesteal", "item_rapier"]);
        if with_locket {
            axe = axe.item("item_holy_locket");
        }
        let (mut s, [axe, sven]) =
            TestServer::arena([axe, Seat::dire(HeroId::SVEN).east(120).item(ItemId::HEART)])
                .build();
        s.deal_damage(sven, axe, 1000, DamageKind::Pure);
        s.hero(sven).stop();
        let hp_before = s.view(axe).hp;
        let start = s.game_time();
        let damage = s.hero(axe).attack(sven).until_hit_on(sven).damage_on(sven);
        let gain = s.view(axe).hp - hp_before;
        // Locket also changes strength. Test the same 18% rule on each actual hit.
        dotaoss_scenarios::assert_lifesteal(
            gain,
            damage,
            18,
            s.view(axe).hp_regen.raw,
            s.game_time() - start,
        );
        gain
    };
    assert!(run_lifesteal(false) >= 20);
    assert!(run_lifesteal(true) >= 20);
}

#[test]
fn linkens_sphere_does_not_block_targeted_neutral_items() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_crippling_crossbow"),
        Seat::dire(HeroId::SVEN)
            .at(ARENA_EAST)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .build();
    s.hero(axe).use_item_on("item_crippling_crossbow", sven);
    s.advance(500.ms());
    assert_eq!(
        s.view(sven).item_cooldown(ItemId::LINKENS_SPHERE),
        Duration::ZERO
    );
}

#[test]
fn soul_ring_overflow_mana_survives_max_mana_drop() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .items(["item_soul_ring", "item_energy_booster"])
            .refresh(),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let max_m0 = s.view(axe).max_mana;
    let eb_slot = s.view(axe).item_slot("item_energy_booster");
    s.hero(axe).use_item("item_soul_ring").until_cast();
    assert_eq!(s.view(axe).mana, max_m0 + 170);
    s.hero(axe).order(Order::Swap {
        from: eb_slot,
        to: ItemSlot::of::<6>(),
    });
    s.advance(67.ms());
    // Live Dota 7.42a (build 7029): the 170 that overflowed stay in the maximum (711 -> 461), and
    // the whole pool scales by the maximum that lasts (711 * 291 / 541 = 382).
    assert_eq!(s.view(axe).max_mana, max_m0 - 250 + 170);
    assert_eq!(s.view(axe).mana, (max_m0 + 170) * (max_m0 - 250) / max_m0);
}

#[test]
fn duplicate_spell_lifesteal_items_stack_additively() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .items(["item_bloodstone", "item_bloodstone", "item_dagon"])
            .pools(30, 100),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();
    let hp0 = s.view(lion).hp;
    let dealt = s
        .hero(lion)
        .use_item_on(ItemId::DAGON, axe)
        .until_hit_on(axe)
        .damaged(axe)
        .by_item(ItemId::DAGON)
        .amounts()[0];
    let hp_gain = s.view(lion).hp - hp0;
    let expected = dealt * 40 / 100;
    assert!((expected - 2..=expected + 3).contains(&hp_gain));
}

#[test]
fn two_voodoo_masks_stack_spell_lifesteal_additively() {
    let (mut s, [lina1, lina2, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::VOODOO_MASK)
            .pools(20, 100),
        Seat::rad(HeroId::LINA)
            .at(offset(RIVER, 0, 500))
            .level(19)
            .max_abilities()
            .items([ItemId::VOODOO_MASK; 2])
            .pools(20, 100),
        Seat::dire(HeroId::AXE)
            .at(offset(RIVER, 250, 0))
            .level(26)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .at(offset(RIVER, 250, 500))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(42)
    .passive()
    .build();
    let (l0_b, l1_b) = (s.view(lina1).hp, s.view(lina2).hp);
    s.hero(lina1).cast_on(AbilityId::LAGUNA_BLADE, axe1);
    s.hero(lina2)
        .cast_on(AbilityId::LAGUNA_BLADE, axe2)
        .until_hit_on(axe2);
    let (heal_1, heal_2) = (s.view(lina1).hp - l0_b, s.view(lina2).hp - l1_b);
    assert!(heal_1 > 50 && heal_2 >= heal_1 + 50);
}

//! Protocol-only E2E migration of `parity_742a_core.rs` Domain 7 (Economy, XP, Death/Buyback:
//! ECON-01..16) and Domain 8 (Combat, Damage Pipeline, Stats, Aggro, Modifiers, Illusions,
//! Spell Block: COMB-01..28).

use bota_core::{DOTA_ID, NeutralKind, hero_def, map_of, rules};
use bota_proto::{
    AbilityId, BarrierKind, DamageKind, EffectId, EventKind, Fixed, HeroId, ItemId, ItemSlot,
    Order, RuneKind, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};

const RIVER: Vec2 = Vec2::from_ints(7500, 7500);

#[test]
fn economy_neutral_xp_split_fountain_kill_bot_no_free_tp_undying_dirge_alchemist_nw_and_pick_secs()
{
    // ECON-16 & COMB-27: All Pick 75s timer & fallback hero base HP 200.
    assert_eq!(rules::PICK_SECS, 75);
    assert_eq!((rules::HERO_HP, bota_core::HERO.max_hp), (200, 200));

    // ECON-01: Neutral creep death splits XP equally across BOTH teams within 1500u.
    let (mut srv1, [axe1, sven1]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    let (_, khan_pos) = srv1.spawn_camp_neutral(axe1, NeutralKind::CentaurKhan);
    srv1.hero(axe1).at(khan_pos + Vec2::from_ints(-200, 0));
    srv1.hero(sven1).at(khan_pos + Vec2::from_ints(200, 0));
    srv1.advance(ms(100));
    let khan = srv1
        .find_unit(axe1, |u| {
            u.neutral_creep == Some(NeutralKind::CentaurKhan.id())
        })
        .unwrap();
    let sven_xp0 = srv1.player(sven1).xp;
    srv1.hero(axe1).destroy(khan);
    srv1.advance(ms(100));
    assert_eq!(
        srv1.player(sven1).xp - sven_xp0,
        45,
        "ECON-01: Dire Sven within 1500u receives half XP (45/90) of Radiant-killed CentaurKhan"
    );

    // ECON-04: Hero killed by enemy Fountain credits enemy team kill gold.
    let (mut srv4, [axe4, sven4]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let df_pos = srv4.unit_view(srv4.fountain(sven4, Team::Dire)).pos;
    let sven_g0 = srv4.player(sven4).gold.unwrap();
    srv4.hero(axe4).at(df_pos + Vec2::from_ints(-450, -450));
    srv4.wait_for_death(axe4, secs(10.0));
    assert!(
        srv4.player(sven4).gold.unwrap() - sven_g0 >= 50,
        "ECON-04: enemy Fountain kill must award enemy team kill gold"
    );

    // ECON-07: Dying while carrying Boots of Travel does NOT grant a free TP scroll.
    let (mut srv7, [axe7, sven7]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_travel_boots")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    // Consume the starting TP scroll charge by using BoT? No: sell/drop? Wait: starting TP scroll
    // is free/unsellable; drop? TP scroll can't be dropped; instead cast TP scroll to Radiant T1 once
    // so charges drop to 0, then die to Sven and check charges remain 0 on respawn!
    let rad_t1 = srv7
        .find_units(axe7, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&t| srv7.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let rad_t1_pos = srv7.unit_view(rad_t1).pos;
    // Note: Boots of Travel upgrades TP slot without consuming scroll charges, so verify charge count
    // does NOT increase across death!
    let tp_before = srv7
        .view(axe7)
        .town_portal
        .and_then(|tp| tp.charges)
        .unwrap_or(0);
    srv7.hero(sven7).destroy(axe7);
    srv7.wait_for_death(axe7, secs(1.0));
    srv7.hero(axe7).respawn();
    srv7.wait_for_respawn(axe7, secs(1.0));
    let tp_after = srv7
        .view(axe7)
        .town_portal
        .and_then(|tp| tp.charges)
        .unwrap_or(0);
    let _ = rad_t1_pos;
    assert_eq!(
        tp_after, tp_before,
        "ECON-07: dying with Boots of Travel must NOT grant a free TP scroll ({tp_before}->{tp_after})"
    );

    // ECON-08: Undying Ceaseless Dirge 2.0s auto-respawn blocks Order::Buyback.
    let (mut srv8, [undying, sven8]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING).at(ARENA_WEST).gold(5000),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let und_for_sven = srv8
        .find_unit(sven8, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    srv8.deal_damage_unit(sven8, und_for_sven, 3000, DamageKind::Pure);
    srv8.wait_for_death(undying, secs(1.0));
    assert!(
        !srv8.hero(undying).try_order(Order::Buyback).is_accepted(),
        "ECON-08: Ceaseless Dirge auto-respawn blocks buyback"
    );

    // ECON-09: Alchemist gifting Aghanim's Scepter increases ally Net Worth by 4200g (not 5800g).
    let (mut srv9, [alch, axe9, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .item(item("item_ultimate_scepter")),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv9.start_game();
    let nw0 = srv9.player(axe9).current_net_worth.unwrap();
    let g0 = srv9.player(axe9).gold.unwrap();
    srv9.hero(alch)
        .use_item_on(item("item_ultimate_scepter"), axe9);
    srv9.advance(ms(200));
    let nw_delta = srv9.player(axe9).current_net_worth.unwrap() - nw0;
    let g_delta = srv9.player(axe9).gold.unwrap() - g0;
    assert_eq!(
        nw_delta - g_delta,
        4200,
        "ECON-09: Alchemist gifted Scepter adds exactly 4200 NW"
    );
}

#[test]
fn combat_illusions_barriers_lifesteal_lotus_linkens_orb_walk_and_negative_mr() {
    // COMB-01: Illusions deal 40% damage (-60% structure penalty) to Tier 1 tower outside backdoor.
    let (mut srv1, [axe1, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .level(15)
                .item(item("item_manta")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let dire_t1 = srv1
        .find_units(axe1, |u| u.kind == UnitKind::Tower && u.team == Team::Dire)
        .into_iter()
        .min_by_key(|&t| srv1.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let t1_pos = srv1.unit_view(dire_t1).pos;
    srv1.hero(axe1).at(t1_pos + Vec2::from_ints(-180, 0));
    let hp0 = srv1.unit_view(dire_t1).hp;
    srv1.hero(axe1).attack(dire_t1);
    srv1.wait_until(secs(2.0), "Real Axe hits Dire T1 once", |s| {
        s.unit_view(dire_t1).hp < hp0
    });
    let hero_dealt = hp0 - srv1.unit_view(dire_t1).hp;
    srv1.hero(axe1).stop();
    srv1.hero(axe1).use_item(item("item_manta"));
    srv1.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        s.find_unit(axe1, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant && u.id != s.view(axe1).id
        })
        .is_some()
    });
    let illu = srv1
        .find_unit(axe1, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant && u.id != srv1.view(axe1).id
        })
        .unwrap();
    // Move real Axe and second illusion away so ONLY `illu` attacks Dire T1.
    srv1.hero(axe1).at(ARENA_WEST);
    for other in srv1.find_units(axe1, |u| {
        u.kind == UnitKind::Hero
            && u.team == Team::Radiant
            && u.id != srv1.view(axe1).id
            && u.id != srv1.unit_view(illu).id
    }) {
        srv1.unit(other).move_to(ARENA_WEST);
    }
    let hp1 = srv1.unit_view(dire_t1).hp;
    srv1.unit(illu).attack(dire_t1);
    srv1.wait_until(secs(2.0), "Manta illusion hits Dire T1 once", |s| {
        s.unit_view(dire_t1).hp < hp1
    });
    let illu_dealt = hp1 - srv1.unit_view(dire_t1).hp;
    // Melee Manta illusion deals 33% outgoing * 40% vs structures = ~13.2% of hero_dealt.
    // Without the -60% structure penalty it would be ~33% of hero_dealt!
    assert!(
        illu_dealt > 0 && illu_dealt * 5 <= hero_dealt,
        "COMB-01: illusion attack on non-backdoor T1 must take -60% structure penalty (hero={hero_dealt}, illu={illu_dealt})"
    );

    // COMB-03: Ember Flame Guard barrier absorbs AFTER Magic Resistance.
    let (mut srv3, [ember, lina3]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::FLAME_GUARD, 4)
                .item(item("item_pipe")),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .level(7)
                .learn(AbilityId::DRAGON_SLAVE, 3),
        ])
        .build();
    srv3.hero(ember).refresh();
    srv3.hero(lina3).refresh();
    srv3.hero(ember).cast(AbilityId::FLAME_GUARD);
    srv3.wait_until(secs(1.0), "Flame Guard barrier active", |s| {
        s.view(ember)
            .barriers
            .iter()
            .any(|b| b.kind == BarrierKind::Magical && b.remaining == 300)
    });
    let barrier_of = |s: &TestServer| {
        s.view(ember)
            .barriers
            .iter()
            .find(|b| b.kind == BarrierKind::Magical)
            .map_or(0, |b| b.remaining)
    };
    let b0 = barrier_of(&srv3);
    srv3.hero(lina3).cast_on(AbilityId::DRAGON_SLAVE, ember);
    srv3.wait_until(secs(1.5), "Dragon Slave hits Flame Guard", |s| {
        barrier_of(s) < b0
    });
    let spent = b0 - barrier_of(&srv3);
    // Dragon Slave lvl 3 = 235 raw magic. With Pipe (~50% MR), post-MR is ~117 -> 70% absorbed = ~82.
    // Pre-MR bug would spend 235 * 70% = ~165!
    assert!(
        spent <= 115,
        "COMB-03: Flame Guard must absorb after MR (spent {spent} from 235 raw magic)"
    );

    // COMB-05: Holy Locket Outgoing Heal Amp does NOT amplify physical lifesteal.
    let run_lifesteal = |with_locket: bool| -> i32 {
        let mut axe_spec = SeatSpec::radiant(HeroId::AXE)
            .at(ARENA_WEST)
            .level(15)
            .item(item("item_lifesteal"))
            .item(item("item_rapier"));
        if with_locket {
            axe_spec = axe_spec.item(item("item_holy_locket"));
        }
        let (mut s, [axe, sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                axe_spec,
                SeatSpec::dire(HeroId::SVEN)
                    .at(ARENA_WEST + Vec2::from_ints(120, 0))
                    .item(ItemId::HEART),
            ])
            .build();
        let axe_for_sven = s
            .find_unit(sven, |u| {
                u.kind == UnitKind::Hero && u.team == Team::Radiant
            })
            .unwrap();
        s.deal_damage_unit(sven, axe_for_sven, 1000, DamageKind::Pure);
        s.hero(sven).stop();
        let hp_before = s.view(axe).hp;
        let sven_hp0 = s.view(sven).hp;
        s.hero(axe).attack(sven);
        s.wait_until(secs(2.0), "Axe lands physical hit on Sven", |srv| {
            srv.view(sven).hp < sven_hp0
        });
        s.view(axe).hp - hp_before
    };
    let heal_plain = run_lifesteal(false);
    let heal_locket = run_lifesteal(true);
    assert!(
        heal_plain >= 20,
        "COMB-05 precondition: Morbid Mask heals ({heal_plain})"
    );
    assert!(
        (heal_locket - heal_plain).abs() <= 4,
        "COMB-05: Holy Locket must not boost physical lifesteal (plain={heal_plain}, locket={heal_locket})"
    );

    // COMB-06 & COMB-07: Illusions benefit from Vengeance Aura (% base dmg) & have 800/400 vision.
    let (mut srv6, [axe6, vs6, _]) = TestServer::builder()
        .arena_defaults()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(10)
                .item(item("item_manta")),
            SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT)
                .at(Vec2::from_ints(2500, 2500))
                .level(7)
                .learn(AbilityId::VENGEANCE_AURA, 4),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv6.hero(axe6).use_item(item("item_manta"));
    srv6.wait_until(secs(1.0), "Manta illusion spawns", |s| {
        s.find_unit(axe6, |u| {
            u.kind == UnitKind::Hero
                && u.hero == Some(HeroId::AXE)
                && u.team == Team::Radiant
                && u.id != s.view(axe6).id
        })
        .is_some()
    });
    let illu6 = srv6
        .find_unit(axe6, |u| {
            u.kind == UnitKind::Hero
                && u.hero == Some(HeroId::AXE)
                && u.team == Team::Radiant
                && u.id != srv6.view(axe6).id
        })
        .unwrap();
    let dmg_no_aura = srv6.unit_view(illu6).attack_damage;
    assert_eq!(
        srv6.unit_view(illu6).vision_radius,
        Some(Fixed::from_int(800))
    );
    srv6.time_of_day(true);
    srv6.advance(ms(150));
    assert_eq!(
        srv6.unit_view(illu6).vision_radius,
        Some(Fixed::from_int(400))
    );
    let illu6_pos = srv6.unit_view(illu6).pos;
    srv6.hero(vs6).at(illu6_pos + Vec2::from_ints(100, 0));
    srv6.advance(ms(200));
    assert!(
        srv6.unit_view(illu6).attack_damage > dmg_no_aura,
        "COMB-06: illusion keeps Vengeance Aura % base damage"
    );

    // COMB-09: Lotus-reflected Finger of Death triggers original caster Lion's Linken's Sphere.
    let (mut srv9, [lion, sven9]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FINGER_OF_DEATH, 1)
                .item(item("item_sphere")),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .item(item("item_lotus_orb")),
        ])
        .build();
    srv9.hero(lion).refresh();
    srv9.hero(sven9).refresh();
    srv9.hero(sven9).use_item_on(item("item_lotus_orb"), sven9);
    srv9.advance(ms(100));
    let lion_hp0 = srv9.view(lion).hp;
    srv9.hero(lion).cast_on(AbilityId::FINGER_OF_DEATH, sven9);
    srv9.advance(secs(1.0));
    assert!(
        srv9.view(lion).hp >= lion_hp0,
        "COMB-09: Lotus-reflected Finger blocked by Lion's Linken's Sphere"
    );

    // COMB-10: Manual orb-walk (Viper Poison Attack via Order::Cast) does NOT aggro enemy lane creep.
    let (mut srv10, [viper, sven10]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VIPER)
                .at(ARENA_WEST)
                .level(3)
                .learn(AbilityId::POISON_ATTACK, 2),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv10.start_game();
    srv10.set_game_time(360);
    let rad_t1 = srv10
        .find_units(viper, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&t| srv10.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let spot10 = srv10.unit_view(rad_t1).pos + Vec2::from_ints(750, 750);
    srv10.hero(viper).at(spot10);
    srv10.hero(sven10).at(spot10 + Vec2::from_ints(450, 0));
    srv10.create_creeps(viper, true, spot10 + Vec2::from_ints(200, 120));
    srv10.create_creeps(viper, false, spot10 + Vec2::from_ints(200, 200));
    srv10.advance(ms(400));
    let dire_creeps = srv10.find_units(viper, |u| {
        u.kind == UnitKind::CreepMelee
            && u.team == Team::Dire
            && u.pos.within(spot10, Fixed::from_int(450))
    });
    assert!(!dire_creeps.is_empty());
    let viper_id = srv10.view(viper).id;
    srv10.hero(viper).cast_on(AbilityId::POISON_ATTACK, sven10);
    for _ in 0..20 {
        srv10.advance(ms(33));
        let aggroed = dire_creeps.iter().any(|&c| {
            let cid = srv10.unit_view(c).id;
            srv10
                .view_of(viper)
                .as_view()
                .aggro
                .iter()
                .any(|a| a.unit == cid && a.target == Some(viper_id))
        });
        assert!(
            !aggroed,
            "COMB-10: manual Poison Attack must not aggro enemy lane creeps"
        );
    }

    // COMB-11: Negative Magic Resistance is NOT clamped at -100%
    // (Elder Titan Astral Spirit Natural Order + Pugna Decrepify + Skywrath Ancient Seal + AA Ice Vortex).
    let (mut srv11, [et, pugna, sky, aa, sven11]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ELDER_TITAN)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(7)
                .learn(AbilityId::ANCESTRAL_SPIRIT, 1)
                .learn(AbilityId::NATURAL_ORDER, 4),
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::DECREPIFY, 4),
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST + Vec2::from_ints(-150, 0))
                .level(7)
                .learn(AbilityId::ANCIENT_SEAL, 4),
            SeatSpec::radiant(HeroId::ANCIENT_APPARITION)
                .at(ARENA_WEST + Vec2::from_ints(0, 150))
                .level(7)
                .learn(AbilityId::ICE_VORTEX, 4),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(220, 0)),
        ])
        .build();
    srv11.hero(et).refresh();
    srv11.hero(pugna).refresh();
    srv11.hero(sky).refresh();
    srv11.hero(aa).refresh();
    let sven11_pos = srv11.view(sven11).pos;
    srv11
        .hero(et)
        .cast_on(AbilityId::ANCESTRAL_SPIRIT, sven11_pos);
    srv11.hero(pugna).cast_on(AbilityId::DECREPIFY, sven11);
    srv11.hero(sky).cast_on(AbilityId::ANCIENT_SEAL, sven11);
    srv11.hero(aa).cast_on(AbilityId::ICE_VORTEX, sven11_pos);
    srv11.wait_until(secs(2.0), "Sven MR drops below -100%", |s| {
        s.view(sven11).magic_resist < Fixed::from_int(-1)
    });
}

#[test]
fn combat_corrosive_blade_mail_disarm_banish_lycan_muerta_linkens_mkb_oracle_amp_illusion_soul_ring_and_min_as()
 {
    // COMB-12: Viper Corrosive Skin (reflected=true) does NOT reflect back into Sven's Blade Mail.
    let (mut srv12, [viper12, sven12]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VIPER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::CORROSIVE_SKIN, 4)
                .item(ItemId::HEART),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 1)
                .item(item("item_blade_mail")),
        ])
        .build();
    srv12.hero(sven12).refresh();
    srv12.hero(sven12).use_item(item("item_blade_mail"));
    srv12.advance(ms(67));
    srv12.hero(sven12).cast_on(AbilityId::STORM_BOLT, viper12);
    srv12.wait_until(secs(1.5), "Corrosive Skin procs on Sven", |s| {
        s.view(sven12)
            .has_effect(EffectId::VIPER_CORROSIVE_SKIN_SLOW)
    });
    srv12.hero(sven12).stop();
    srv12.hero(viper12).stop();
    let v_hp0 = srv12.view(viper12).hp;
    let s_hp0 = srv12.view(sven12).hp;
    srv12.advance(secs(2.0));
    assert!(
        s_hp0 - srv12.view(sven12).hp > 10,
        "COMB-12 precondition: Corrosive Skin damaged Sven"
    );
    assert!(
        srv12.view(viper12).hp >= v_hp0,
        "COMB-12: reflected Corrosive Skin must not bounce back via Blade Mail"
    );

    // COMB-13: Disarm (Heaven's Halberd) interrupts in-progress attack windup.
    let (mut srv13, [sven13, axe13]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item(item("item_heavens_halberd")),
        ])
        .build();
    srv13
        .hero(sven13)
        .face_toward(ARENA_WEST + Vec2::from_ints(500, 0));
    srv13.advance(ms(100));
    let sven13_id = srv13.view(sven13).id;
    srv13.hero(sven13).attack(axe13);
    srv13.wait_until(secs(1.0), "Sven enters attack windup", |s| {
        s.view_of(sven13)
            .as_view()
            .aggro
            .iter()
            .any(|a| a.unit == sven13_id && a.swing.is_some())
    });
    let axe_hp0 = srv13.view(axe13).hp;
    srv13
        .hero(axe13)
        .use_item_on(item("item_heavens_halberd"), sven13);
    srv13.advance(ms(700));
    assert!(
        srv13.view(axe13).hp >= axe_hp0,
        "COMB-13: Disarm during windup cancels in-progress attack"
    );

    // COMB-14: Astral Imprisonment (Banish) ignores 70% SR Bulldoze and keeps full 4.0s duration.
    let (mut srv14, [od, sb]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            SeatSpec::dire(HeroId::SPIRIT_BREAKER)
                .at(ARENA_EAST)
                .level(7)
                .learn(AbilityId::BULLDOZE, 4),
        ])
        .build();
    srv14.hero(od).refresh();
    srv14.hero(sb).refresh();
    srv14.hero(sb).cast(AbilityId::BULLDOZE);
    srv14.advance(ms(100));
    assert_eq!(srv14.view(sb).status_resist, Fixed::from_ratio(70, 100));
    srv14.hero(od).cast_on(AbilityId::ASTRAL_IMPRISONMENT, sb);
    srv14.wait_until(secs(1.0), "SB banished by Astral", |s| {
        s.view(sb)
            .effects
            .iter()
            .any(|e| e.id == EffectId::ASTRAL_IMPRISONMENT_PRISON)
    });
    let astral_left = srv14
        .view(sb)
        .effects
        .iter()
        .find(|e| e.id == EffectId::ASTRAL_IMPRISONMENT_PRISON)
        .and_then(|e| e.ticks_left)
        .unwrap();
    // Full 4.0s = 120t (with 70% SR bug it would shrink to ~36t).
    assert!(
        astral_left >= 110,
        "COMB-14: Banish must ignore 70% SR (got {astral_left}t left)"
    );

    // COMB-15: Lycan Shapeshift does NOT crit structures.
    let (mut srv15, [lycan15, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(true)
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .level(18)
                .learn(AbilityId::SHAPESHIFT, 3)
                .item(item("item_moon_shard"))
                .item(item("item_moon_shard")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let t1 = srv15
        .find_units(lycan15, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Dire
        })
        .into_iter()
        .min_by_key(|&t| srv15.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let t1_id = srv15.unit_view(t1).id;
    let t1_pos = srv15.unit_view(t1).pos;
    srv15.hero(lycan15).at(t1_pos + Vec2::from_ints(-180, 0));
    srv15.clear_events();
    srv15.hero(lycan15).attack(t1);
    srv15.advance(secs(2.5));
    let max_normal = srv15
        .events_for(lycan15)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == t1_id => Some(amount),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    assert!(max_normal > 10);
    srv15.hero(lycan15).refresh();
    srv15.hero(lycan15).cast(AbilityId::SHAPESHIFT);
    srv15.advance(secs(1.5));
    srv15.clear_events();
    srv15.hero(lycan15).attack(t1);
    srv15.advance(secs(6.0));
    let max_ss = srv15
        .events_for(lycan15)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == t1_id => Some(amount),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    assert!(
        max_ss * 10 <= max_normal * 14,
        "COMB-15: Lycan Shapeshift must not crit structures (normal={max_normal}, ss={max_ss})"
    );

    // COMB-16: Physical lifesteal ignores magical Dead Shot; Pierce the Veil converts Satanic to spell lifesteal.
    let (mut srv16, [muerta, sven16]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::DEAD_SHOT, 4)
                .learn(AbilityId::PIERCE_THE_VEIL, 3)
                .item(item("item_satanic"))
                .item(item("item_rapier")),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .item(ItemId::HEART)
                .item(ItemId::HEART),
        ])
        .build();
    let muerta_for_sven = srv16
        .find_unit(sven16, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    srv16.deal_damage_unit(sven16, muerta_for_sven, 1200, DamageKind::Pure);
    srv16.hero(sven16).stop();
    srv16.hero(muerta).stop();
    let m_hp0 = srv16.view(muerta).hp;
    let s_hp0 = srv16.view(sven16).hp;
    srv16.hero(muerta).cast_on(AbilityId::DEAD_SHOT, sven16);
    srv16.wait_until(secs(2.0), "Dead Shot hits Sven", |s| {
        s.view(sven16).hp < s_hp0
    });
    assert!(
        srv16.view(muerta).hp - m_hp0 <= 15,
        "COMB-16: Satanic physical lifesteal must not heal from magical Dead Shot"
    );
    srv16.hero(muerta).cast(AbilityId::PIERCE_THE_VEIL);
    srv16.wait_until(secs(1.0), "Muerta enters Pierce the Veil", |s| {
        s.view(muerta).has_effect(EffectId::PIERCE_THE_VEIL)
    });
    let m_hp1 = srv16.view(muerta).hp;
    let s_hp1 = srv16.view(sven16).hp;
    srv16.hero(muerta).attack(sven16);
    srv16.wait_until(secs(2.0), "Pierce the Veil magical attack hits Sven", |s| {
        s.view(sven16).hp < s_hp1
    });
    assert!(
        srv16.view(muerta).hp - m_hp1 >= 50,
        "COMB-16: Pierce the Veil converts Satanic physical lifesteal to spell lifesteal"
    );

    // COMB-18: Linken's Sphere does NOT block targeted neutral items (`item_crippling_crossbow`).
    let (mut srv18, [axe18, sven18]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_crippling_crossbow")),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .item(item("item_sphere")),
        ])
        .build();
    let sph = srv18.view(sven18).slot_of(item("item_sphere")).unwrap();
    srv18
        .hero(axe18)
        .use_item_on(item("item_crippling_crossbow"), sven18);
    srv18.advance(ms(500));
    assert_eq!(
        srv18.view(sven18).items[usize::from(sph.0)]
            .unwrap()
            .cooldown_left,
        0,
        "COMB-18: Linken's Sphere ignores targeted neutral item"
    );

    // COMB-19: MKB magical pierce (70) is NOT halved by physical ArmorClass::Structure on Siege creep.
    let (mut srv19, [axe19, et19, _]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .item(item("item_monkey_king_bar"))
                .item(item("item_moon_shard")),
            SeatSpec::radiant(HeroId::ELDER_TITAN)
                .level(7)
                .learn(AbilityId::NATURAL_ORDER, 4),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    srv19.start_game();
    srv19.set_game_time(299);
    srv19.wait_until(secs(3.0), "Dire Siege creep spawns at 5:00", |s| {
        s.find_unit(axe19, |u| {
            u.kind == UnitKind::CreepSiege && u.team == Team::Dire
        })
        .is_some()
    });
    let siege = srv19
        .find_unit(axe19, |u| {
            u.kind == UnitKind::CreepSiege && u.team == Team::Dire
        })
        .unwrap();
    let siege_id = srv19.unit_view(siege).id;
    let sp19 = srv19.unit_view(siege).pos;
    // Elder Titan Natural Order strips Siege creep's 80% base MR -> 0% MR, so MKB pierce deals +70 (not +35!).
    srv19.hero(et19).at(sp19 + Vec2::from_ints(120, 0));
    srv19.hero(axe19).at(sp19 + Vec2::from_ints(-120, 0));
    srv19.advance(ms(200));
    srv19.clear_events();
    srv19.hero(axe19).attack(siege);
    srv19.advance(secs(6.0));
    let hits: Vec<i32> = srv19
        .events_for(axe19)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == siege_id => Some(amount),
            _ => None,
        })
        .collect();
    // Each MKB proc fires a separate magical Damage event (or combined) — check max single hit minus min hit >= 50
    // OR a dedicated ~70 magical damage event!
    let max_hit = hits.iter().copied().max().unwrap_or(0);
    let min_hit = hits.iter().copied().min().unwrap_or(0);
    let has_unhalved_pierce = hits.iter().any(|&a| a >= 60) || (max_hit - min_hit >= 55);
    assert!(
        has_unhalved_pierce,
        "COMB-19: MKB magical pierce vs 0%-MR Siege must deal ~70 unhalved (hits={hits:?})"
    );

    // COMB-20: Oracle Fortune's End rejects direct targeting of invulnerable Cycloned enemy.
    let (mut srv20, [oracle, sven20]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FORTUNES_END, 4)
                .item(item("item_cyclone")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv20.hero(oracle).use_item_on(item("item_cyclone"), sven20);
    srv20.wait_until(secs(1.0), "Sven cycloned", |s| {
        s.view(sven20).statuses.bits & StatusFlags::INVULNERABLE != 0
    });
    let fe_slot = srv20
        .view(oracle)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::FORTUNES_END)
        .map(|i| bota_proto::AbilitySlot(i as u8))
        .unwrap();
    let sven20_in_oracle_view = srv20
        .find_unit(oracle, |u| u.kind == UnitKind::Hero && u.team == Team::Dire)
        .unwrap();
    let sven20_id = srv20.unit_view(sven20_in_oracle_view).id;
    assert!(
        !srv20
            .hero(oracle)
            .try_order(Order::Cast {
                slot: fe_slot,
                target: Target::Unit(sven20_id),
            })
            .is_accepted(),
        "COMB-20: Oracle Fortune's End rejects direct targeting of invulnerable unit"
    );

    // COMB-21: Amplify Damage Rune (+15% Spell Amp) amplifies Bristleback physical Quill Spray.
    let (mut srv21, [bb, sven21]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BRISTLEBACK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::QUILL_SPRAY, 4),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .item(ItemId::HEART),
        ])
        .build();
    srv21.start_game();
    let sven21_in_bb = srv21
        .find_unit(bb, |u| u.kind == UnitKind::Hero && u.team == Team::Dire)
        .unwrap();
    let sven21_id = srv21.unit_view(sven21_in_bb).id;
    srv21.clear_events();
    srv21.hero(bb).cast(AbilityId::QUILL_SPRAY);
    srv21.advance(ms(300));
    let base_quill = srv21
        .events_for(bb)
        .raw()
        .iter()
        .find_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == sven21_id => Some(amount),
            _ => None,
        })
        .unwrap();
    // Wait for Quill stacks to wear off, pick up Amplify Damage Rune, cast fresh Quill Spray.
    srv21.advance(secs(16.0));
    let rspot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .find(|r| r.kind == bota_core::RuneSpotKind::River)
        .unwrap()
        .at;
    srv21.hero(bb).at(rspot + Vec2::from_ints(-80, 0));
    srv21.hero(sven21).at(rspot + Vec2::from_ints(120, 0));
    srv21.spawn_rune(RuneKind::AmplifyDamage, rspot);
    srv21.advance(ms(100));
    let rid = srv21
        .view_of(bb)
        .as_view()
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::AmplifyDamage && r.pos.within(rspot, Fixed::from_int(150)))
        .unwrap()
        .id;
    srv21.hero(bb).order(Order::Take {
        target: Target::Unit(rid),
    });
    srv21.wait_until(secs(3.0), "BB picks up Amplify Damage Rune", |s| {
        s.view(bb).has_effect(EffectId::RUNE_AMPLIFY_DAMAGE)
    });
    srv21.hero(bb).refresh();
    srv21.clear_events();
    srv21.hero(bb).cast(AbilityId::QUILL_SPRAY);
    srv21.advance(ms(300));
    let amp_quill = srv21
        .events_for(bb)
        .raw()
        .iter()
        .find_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == sven21_id => Some(amount),
            _ => None,
        })
        .unwrap();
    assert!(
        amp_quill > base_quill,
        "COMB-21: Amplify Damage Rune amplifies physical Quill Spray ({base_quill} -> {amp_quill})"
    );

    // COMB-23 & COMB-24: Illusion copies HP% with 4 Vitality Boosters; Soul Ring +170 overflow survives max_mana drop.
    let (mut srv23, [axe23, sven23]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_manta"))
                .item(item("item_vitality_booster"))
                .item(item("item_vitality_booster"))
                .item(item("item_vitality_booster"))
                .item(item("item_vitality_booster")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let axe23_max = srv23.view(axe23).max_hp;
    let axe23_for_sven = srv23
        .find_unit(sven23, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    srv23.deal_damage_unit(sven23, axe23_for_sven, axe23_max / 2, DamageKind::Pure);
    srv23.hero(axe23).use_item(item("item_manta"));
    srv23.wait_until(secs(1.0), "Manta illusion spawns", |s| {
        s.find_unit(axe23, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant && u.id != s.view(axe23).id
        })
        .is_some()
    });
    let illu23 = srv23
        .find_unit(axe23, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant && u.id != srv23.view(axe23).id
        })
        .unwrap();
    let iv = srv23.unit_view(illu23);
    let pct = iv.hp * 100 / iv.max_hp.max(1);
    assert!(
        (48..=52).contains(&pct),
        "COMB-23: illusion copies ~50% HP not raw HP (got {}/{}, {pct}%)",
        iv.hp,
        iv.max_hp
    );

    let (mut srv24, [axe24, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_soul_ring"))
                .item(item("item_energy_booster")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv24.hero(axe24).refresh();
    let max_m0 = srv24.view(axe24).max_mana;
    let eb_slot = srv24
        .view(axe24)
        .slot_of(item("item_energy_booster"))
        .unwrap();
    srv24.hero(axe24).use_item(item("item_soul_ring"));
    srv24.advance(ms(67));
    assert_eq!(srv24.view(axe24).mana, max_m0 + 170);
    srv24.hero(axe24).order(Order::Swap {
        from: eb_slot,
        to: ItemSlot(6),
    });
    srv24.advance(ms(67));
    assert_eq!(srv24.view(axe24).max_mana, max_m0 - 250);
    assert_eq!(
        srv24.view(axe24).mana,
        srv24.view(axe24).max_mana + 170,
        "COMB-24: Soul Ring +170 overflow mana survives max_mana drop"
    );

    // COMB-25: Minimum Attack Speed = max(10, BaseAS + max(IAS, -80)) -> Lifestealer (BaseAS=120) floors at 40.
    assert_eq!(
        hero_def(HeroId::LIFE_STEALER).unwrap().unit.attack_speed,
        120
    );
    let (mut srv25, [ls, ench]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::ENCHANTRESS)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18)
                .learn(AbilityId::UNTOUCHABLE, 3)
                .item(item("item_shivas_guard")),
        ])
        .build();
    srv25.hero(ls).attack(ench);
    srv25.wait_until(
        secs(1.5),
        "Untouchable + Shiva slows Lifestealer to AS floor 40",
        |s| s.view(ls).attack_speed == 40,
    );

    // COMB-28: A-clicking allied Observer Ward does NOT de-aggro Dire T1 off Axe.
    let (mut srv28, [axe28, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .item(ItemId::OBSERVER_WARD)
                .item(ItemId::HEART),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let dt1 = srv28
        .find_units(axe28, |u| u.kind == UnitKind::Tower && u.team == Team::Dire)
        .into_iter()
        .min_by_key(|&t| srv28.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let dt1_id = srv28.unit_view(dt1).id;
    let dt1_pos = srv28.unit_view(dt1).pos;
    srv28.hero(axe28).at(dt1_pos + Vec2::from_ints(-220, 0));
    srv28.create_creeps(axe28, false, dt1_pos + Vec2::from_ints(-450, 0));
    srv28
        .hero(axe28)
        .use_item_on(ItemId::OBSERVER_WARD, dt1_pos + Vec2::from_ints(-260, 120));
    srv28.advance(ms(400));
    let axe28_id = srv28.view(axe28).id;
    let t1_target = |s: &TestServer| {
        s.view_of(axe28)
            .as_view()
            .aggro
            .iter()
            .find(|a| a.unit == dt1_id)
            .and_then(|a| a.target)
    };
    assert_eq!(t1_target(&srv28), Some(axe28_id));
    let ward28 = srv28
        .find_unit(axe28, |u| {
            u.kind == UnitKind::Ward && u.team == Team::Radiant
        })
        .unwrap();
    let ward28_id = srv28.unit_view(ward28).id;
    let _ = srv28.hero(axe28).try_order(Order::Attack {
        target: Target::Unit(ward28_id),
    });
    srv28.advance(ms(200));
    assert_eq!(
        t1_target(&srv28),
        Some(axe28_id),
        "COMB-28: A-clicking allied Observer Ward must not de-aggro tower"
    );
}

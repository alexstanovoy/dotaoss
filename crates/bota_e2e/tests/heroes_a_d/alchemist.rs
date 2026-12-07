//! Causal, protocol-only migration of `alchemist.rs` (12 tests).

use bota_client_core::order_legality::Verdict;
use bota_proto::{
    AbilityId, ControlKind, CreepTier, EffectId, Fixed, HeroId, ItemId, ModifierSpec, Order,
    RejectReason, RuneKind, StatusFlags, TalentSlot, Target, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, east, ms, secs};

#[test]
fn acid_spray_physical_dot_armor_reduction_and_pierces_bkb() {
    let (mut s, [alch, foe]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 300);
    s.hero(alch)
        .level(15)
        .learn(AbilityId::ACID_SPRAY, 4)
        .control(alch, ControlKind::Disarm, secs(20.0));
    s.hero(foe).spell_immune(secs(2.0));
    let armor0 = s.view(foe).armor;
    let hp0 = s.view(foe).hp;
    let __v1 = s.view(foe).pos;
    s.hero(alch)
        .cast_on(AbilityId::ACID_SPRAY, __v1)
        .until_effect(foe, EffectId::ACID_SPRAY);
    s.advance(secs(1.1));
    assert_eq!(s.view(foe).armor, armor0);
    assert!(s.view(foe).hp < hp0);

    // Once Debuff Immunity expires, rank-4 Acid Spray reduces armor by 6.
    s.wait_until(secs(2.0), "Debuff Immunity expires", |s| {
        !s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE)
    });
    assert_eq!(s.view(foe).armor, armor0 - Fixed::from_int(6));
}

#[test]
fn unstable_concoction_brew_throw_scaling_and_self_detonation() {
    let (mut s, [alch, foe]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 400);
    s.hero(alch)
        .level(20)
        .learn(AbilityId::UNSTABLE_CONCOCTION, 4)
        .control(alch, ControlKind::Disarm, secs(20.0));

    s.hero(alch)
        .cast(AbilityId::UNSTABLE_CONCOCTION)
        .until_effect(alch, EffectId::UNSTABLE_CONCOCTION_BREW);
    assert_eq!(s.view(alch).move_speed.to_int(), 336);
    s.advance(secs(3.0));
    let hp0 = s.view(foe).hp;
    s.hero(alch)
        .cast_on(AbilityId::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit();
    assert!(!s.view(alch).has_effect(EffectId::UNSTABLE_CONCOCTION_BREW));
    assert!(s.view(foe).hp < hp0 && s.view(foe).has_status(StatusFlags::STUNNED));

    // Self-detonation after 5.5s if unthrown.
    s.hero(alch).refresh();
    let self_hp0 = s.view(alch).hp;
    s.hero(alch)
        .cast(AbilityId::UNSTABLE_CONCOCTION)
        .until_effect(alch, EffectId::UNSTABLE_CONCOCTION_BREW);
    s.wait_for_effect_end(alch, EffectId::UNSTABLE_CONCOCTION_BREW, secs(6.0));
    assert!(s.view(alch).hp < self_hp0 && s.view(alch).has_status(StatusFlags::STUNNED));
}

#[test]
fn corrosive_weaponry_stacks_slow_damage_cut_and_break() {
    let (mut s, [alch, foe]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 120);
    s.hero(alch)
        .level(10)
        .learn(AbilityId::CORROSIVE_WEAPONRY, 4);
    let ms0 = s.view(foe).move_speed;
    let dmg0 = s.view(foe).attack_damage;
    s.hero(alch)
        .attack(foe)
        .until_effect(foe, EffectId::CORROSIVE_WEAPONRY);
    assert!(s.view(foe).move_speed < ms0);
    assert!(s.view(foe).attack_damage < dmg0);
}

#[test]
fn berserk_potion_shard_friendly_only_dispel_and_buff() {
    let (mut s, [alch, foe]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 350);
    s.hero(alch).level(15).shard();
    s.hero(alch)
        .try_cast_on(AbilityId::BERSERK_POTION, foe)
        .expect_any_rejected();

    s.hero(foe).apply_modifier(
        alch,
        ModifierSpec {
            move_speed: 6_000,
            ..ModifierSpec::NOMINAL
        },
        secs(4.0),
    );
    let as0 = s.view(alch).attack_speed;
    s.hero(alch)
        .cast_on(AbilityId::BERSERK_POTION, alch)
        .until_effect(alch, EffectId::BERSERK_POTION);
    assert_eq!(s.view(alch).attack_speed, as0 + 50);
}

#[test]
fn chemical_rage_dispel_bat_regen_movespeed_and_l20_talent() {
    let (mut s, [alch, foe]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 400);
    s.hero(alch)
        .level(20)
        .learn(AbilityId::CHEMICAL_RAGE, 3)
        .hold();
    s.hero(foe)
        .hold()
        .item(ItemId::DIFFUSAL_BLADE)
        .use_item_on(ItemId::DIFFUSAL_BLADE, alch);
    s.wait_until(secs(1.0), "Diffusal Blade slows Alchemist", |s| {
        s.view(alch).move_speed < Fixed::from_int(290)
    });
    let eff_bat_ms = |s: &TestServer| -> i32 {
        let v = s.view(alch);
        ((i64::from(v.attack_time) * i64::from(v.attack_speed) + 50) / 100) as i32
    };
    let bat0 = eff_bat_ms(&s);
    assert!((bat0 - 1700).abs() <= 15, "base BAT ~1700ms, got {bat0}ms");
    s.hero(alch)
        .cast(AbilityId::CHEMICAL_RAGE)
        .until_effect(alch, EffectId::CHEMICAL_RAGE);
    let bat_rage = eff_bat_ms(&s);
    assert!(
        (bat_rage - 1000).abs() <= 15,
        "L3 Chemical Rage BAT ~1000ms, got {bat_rage}ms"
    );
    assert_eq!(s.view(alch).move_speed.to_int(), 330);

    // L20R talent (slot 5): -0.1s BAT -> ~900ms.
    s.hero(alch).talent(TalentSlot(5));
    let bat_tal = eff_bat_ms(&s);
    assert!(
        (bat_tal - 900).abs() <= 15,
        "L20R Chemical Rage BAT ~900ms, got {bat_tal}ms"
    );
}

#[test]
fn goblins_greed_kill_stacks_bounty_rune_multiplier_and_break() {
    let (mut s, [alch, _foe]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 500);
    s.hero(alch).level(15);
    let c1 = s.spawn_demo_lane_creep(
        alch,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 100),
    );
    let g0 = s.player(alch).gold();
    s.hero(alch).destroy(c1);
    assert!(s.player(alch).gold() > g0);
    assert!(s.view(alch).has_effect(EffectId::GOBLINS_GREED));

    // Unbroken Alchemist gets 2x Bounty Rune gold (40 * 2 = 80).
    let spot = ARENA_WEST;
    let (r1, r1_pos) = s.spawn_and_find_rune(alch, RuneKind::Bounty, spot);
    s.hero(alch).at(r1_pos).hold();
    s.advance(ms(50));
    let g1 = s.player(alch).gold();
    s.hero(alch).take(Target::Unit(r1));
    s.wait_until(secs(1.0), "Alch picks up bounty rune", |s| {
        s.player(alch).gold() > g1
    });
    assert_eq!(s.player(alch).gold() - g1, 80);

    // Break disables 2x Bounty Rune multiplier (40 * 1 = 40).
    s.apply_silver_edge_break(alch);
    let (r2, r2_pos) = s.spawn_and_find_rune(alch, RuneKind::Bounty, spot);
    s.hero(alch).at(r2_pos).hold();
    s.advance(ms(50));
    let g2 = s.player(alch).gold();
    s.hero(alch).take(Target::Unit(r2));
    s.wait_until(secs(1.0), "Broken Alch picks up bounty rune", |s| {
        s.player(alch).gold() > g2
    });
    assert_eq!(s.player(alch).gold() - g2, 40);

    // ResetHero clears Greevil's Greed stacks.
    s.hero(alch).reset_hero();
    assert!(!s.view(alch).has_effect(EffectId::GOBLINS_GREED));
}

#[test]
fn goblins_greed_scepter_synth_gifting_grants_ally_scepter_and_caster_bonuses() {
    let (mut s, [alch, foe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .level(15)
                .item("item_ultimate_scepter"),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 800)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 200)),
        ])
        .build();
    assert!(!s.player(sven).has_scepter_blessing());
    s.hero(alch).hold();
    s.hero(foe).hold();
    s.hero(sven).hold();
    s.hero(alch).use_item_on("item_ultimate_scepter", sven);
    s.wait_until(secs(1.5), "ally receives Scepter blessing", |s| {
        s.player(sven).has_scepter_blessing()
    });
    assert!(!s.view(alch).has_item("item_ultimate_scepter"));
    let dmg_synth = s.view(alch).attack_damage;
    s.apply_silver_edge_break(alch);
    assert_eq!(dmg_synth - s.view(alch).attack_damage, 20);
}

#[test]
fn greed_pays_only_base_bounty_and_grants_no_stacks_for_enemy_illusions() {
    let (mut s, [alch, foe]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 300);
    s.hero(alch).hold();
    s.hero(foe).hold();
    let spot = s.view(foe).pos;
    let (rune, rpos) = s.spawn_and_find_rune(foe, RuneKind::Illusion, spot);
    s.hero(foe).at(rpos).hold();
    s.advance(ms(50));
    s.hero(foe).take(Target::Unit(rune));
    s.wait_until(secs(1.0), "enemy rune illusions spawn", |s| {
        !s.illusions_of(foe).is_empty()
    });
    let ill = s.illusions_of(foe)[0];
    let g0 = s.player(alch).gold();
    let dmg0 = s.view(alch).attack_damage;
    s.hero(alch).destroy(ill);
    assert_eq!(s.player(alch).gold() - g0, 2);
    assert!(!s.view(alch).has_effect(EffectId::GOBLINS_GREED));
    assert_eq!(s.view(alch).attack_damage, dmg0);
}

#[test]
fn dead_alchemist_receives_only_the_team_bounty_rune_award() {
    let (mut s, [alch, _foe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 800)),
            SeatSpec::radiant(HeroId::LION).at(east(ARENA_WEST, 150)),
        ])
        .build();
    s.hero(alch).suicide();
    assert!(!s.is_alive(alch));
    let spot = s.view(lion).pos;
    let (rune, rpos) = s.spawn_and_find_rune(lion, RuneKind::Bounty, spot);
    s.hero(lion).at(rpos).hold();
    s.advance(ms(50));
    let g0 = s.player(alch).gold();
    s.hero(lion).take(Target::Unit(rune));
    s.wait_until(secs(1.0), "Lion activates bounty rune", |s| {
        s.player(alch).gold() > g0
    });
    assert_eq!(s.player(alch).gold() - g0, 40);
}

#[test]
fn goblins_greed_refuses_gifting_borrowed_foreign_scepter() {
    let (mut s, [alch, _foe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .level(15),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 800)),
            SeatSpec::radiant(HeroId::SVEN)
                .at(east(ARENA_WEST, 100))
                .item("item_ultimate_scepter"),
        ])
        .build();
    // Sven drops his own Scepter on the ground and Alchemist picks it up (foreign-owned).
    s.hero(sven)
        .drop_item("item_ultimate_scepter", east(ARENA_WEST, 50));
    s.wait_until(secs(0.5), "Scepter dropped on floor", |s| {
        !s.view_of(alch).loot.is_empty()
    });
    let loot_id = s.view_of(alch).loot[0].id;
    s.hero(alch).take(Target::Unit(loot_id));
    s.wait_until(secs(1.0), "Alchemist holds borrowed Scepter", |s| {
        s.view(alch).has_item("item_ultimate_scepter")
    });
    let slot = s.view(alch).slot_of("item_ultimate_scepter").expect("slot");
    let sven_id = s.entity_of(alch, sven).expect("Alch sees Sven");
    let order = Order::Use {
        slot,
        target: Target::Unit(sven_id),
    };
    assert_eq!(
        s.hero(alch).assert_exact_parity(order),
        Verdict::Illegal(RejectReason::ItemRestricted)
    );
    assert!(!s.player(sven).has_scepter_blessing());
    assert!(s.view(alch).has_item("item_ultimate_scepter"));
}

#[test]
fn goblins_greed_allows_self_consuming_scepter() {
    let (mut s, [alch, _foe]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 800);
    s.hero(alch)
        .level(15)
        .item("item_ultimate_scepter")
        .use_item_on("item_ultimate_scepter", alch);
    s.wait_until(secs(1.5), "Alchemist consumes Scepter", |s| {
        s.player(alch).has_scepter_blessing()
    });
    assert!(!s.view(alch).has_item("item_ultimate_scepter"));
}

#[test]
fn unstable_concoction_respects_break_and_lotus_reflection_for_corrosive_weaponry() {
    // 1. Broken Alchemist's thrown Unstable Concoction must not apply Corrosive Weaponry.
    let (mut s, [alch, foe]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 400);
    s.hero(alch)
        .level(12)
        .learn(AbilityId::UNSTABLE_CONCOCTION, 4)
        .learn(AbilityId::CORROSIVE_WEAPONRY, 4)
        .control(alch, ControlKind::Disarm, secs(12.0));
    s.hero(foe).hold();
    s.hero(alch)
        .cast(AbilityId::UNSTABLE_CONCOCTION)
        .until_effect(alch, EffectId::UNSTABLE_CONCOCTION_BREW);
    s.advance(secs(2.0));
    s.apply_silver_edge_break(alch);
    s.hero(alch)
        .cast_on(AbilityId::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit();
    assert!(s.view(foe).has_status(StatusFlags::STUNNED));
    assert!(!s.view(foe).has_effect(EffectId::CORROSIVE_WEAPONRY));

    // 2. Lotus-reflected Unstable Concoction does not apply Corrosive Weaponry to Alchemist.
    let (mut s2, [alch2, foe2]) = TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::PUDGE, 400);
    s2.hero(alch2)
        .level(12)
        .learn(AbilityId::UNSTABLE_CONCOCTION, 4)
        .learn(AbilityId::CORROSIVE_WEAPONRY, 4)
        .control(alch2, ControlKind::Disarm, secs(12.0));
    s2.hero(foe2)
        .control(foe2, ControlKind::Disarm, secs(12.0))
        .item(ItemId::LOTUS_ORB);
    s2.hero(alch2)
        .cast(AbilityId::UNSTABLE_CONCOCTION)
        .until_effect(alch2, EffectId::UNSTABLE_CONCOCTION_BREW);
    s2.advance(secs(2.5));
    s2.hero(foe2)
        .use_item_on(ItemId::LOTUS_ORB, foe2)
        .until_effect(foe2, EffectId::LOTUS_ORB_ACTIVE);
    s2.hero(alch2)
        .cast_on(AbilityId::UNSTABLE_CONCOCTION_THROW, foe2)
        .until_hit();
    s2.wait_until(secs(1.5), "reflected Concoction stuns Alchemist", |s| {
        s.view(alch2).has_status(StatusFlags::STUNNED)
    });
    assert!(!s2.view(alch2).has_effect(EffectId::CORROSIVE_WEAPONRY));
}

#[test]
fn alchemist_gifted_scepter_adds_4200_ally_net_worth() {
    use bota_proto::{HeroId, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms};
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
fn alchemist_chemical_rage_disjoints_magic_missile() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [alch, vs]) =
        TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::VENGEFUL_SPIRIT, 1200);
    s.hero(alch).level(18).max_abilities().at(ARENA_WEST).stop();
    s.hero(vs)
        .skills(&[(AbilityId::MAGIC_MISSILE, 1)])
        .at(Vec2::from_ints(8550, 5000))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let mark = s.checkpoint();
    s.hero(vs)
        .cast_on(AbilityId::MAGIC_MISSILE, alch)
        .until_cast();
    let alch_id = s.view(alch).id;
    s.wait_until(secs(1.0), "Magic Missile projectile in flight", |s| {
        s.view_of(alch)
            .projectiles
            .iter()
            .any(|p| p.target == Some(alch_id))
    });
    s.hero(alch).cast(AbilityId::CHEMICAL_RAGE).until_cast();
    s.advance(secs(1.5));
    assert!(s.view(alch).has_effect(EffectId::CHEMICAL_RAGE));
    assert_eq!(
        s.ability_damage_since(alch, mark, AbilityId::MAGIC_MISSILE, alch),
        0
    );
}

#[test]
fn alchemist_concoction_applies_corrosive_weaponry_to_enemy() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [alch, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[alch, lina], secs(15.0));

    s.hero(alch)
        .cast(AbilityId::UNSTABLE_CONCOCTION)
        .until_cast();
    s.advance(secs(2.5));
    let mark = s.checkpoint();
    s.hero(alch)
        .cast_on(AbilityId::UNSTABLE_CONCOCTION_THROW, lina)
        .until_cast();
    s.wait_until(secs(1.5), "Concoction hits Lina", |s| {
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by(Inflictor::Ability(AbilityId::UNSTABLE_CONCOCTION_THROW))
            .any()
            || s.events_for(lina)
                .since(mark)
                .damaged(lina)
                .by(Inflictor::Ability(AbilityId::UNSTABLE_CONCOCTION))
                .any()
    });
    let stacks = s
        .view(lina)
        .effect(EffectId::CORROSIVE_WEAPONRY)
        .and_then(|e| e.stacks);
    assert!(stacks.is_some_and(|n| n >= 2), "got stacks={stacks:?}");
}

#[test]
fn alchemist_grants_aghanims_scepter_to_an_ally_across_the_map() {
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [alch, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .item("item_ultimate_scepter"),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(-3000, 0)),
        ])
        .build();
    s.hero(alch).face_toward(axe);
    s.hero(alch).use_item_on("item_ultimate_scepter", axe);
    s.wait_until(
        secs(1.0),
        "Alchemist grants Scepter blessing globally",
        |srv| srv.player(axe).has_scepter_blessing(),
    );
    assert!(s.player(axe).has_scepter_blessing());
}

#[test]
fn alchemist_acid_spray_applies_corrosive_weaponry_stacks() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::DamageKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [alch, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA)
                .level(2)
                .learn(Ab::ACID_SPRAY, 1)
                .learn(Ab::CORROSIVE_WEAPONRY, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(750)),
        ])
        .build();
    let enemy_pos = s.view(axe).pos;
    let hp0 = s.view(axe).hp;
    let m0 = s.checkpoint();
    s.hero(alch).cast_on(Ab::ACID_SPRAY, enemy_pos).until_cast();
    s.hero(alch).at(arena_east(-1000)).stop();
    s.advance(secs(2.5));

    assert!(s.view(axe).hp < hp0, "Acid Spray damages Axe");
    assert!(s.view(axe).has_effect(Ef::ACID_SPRAY));
    let pulses = s
        .events_for(axe)
        .since(m0)
        .damaged(axe)
        .kind(DamageKind::Physical)
        .count() as u32;
    assert!(pulses >= 2, "expected >= 2 Acid Spray pulses, got {pulses}");
    let stacks = s
        .view(axe)
        .effect_stacks(Ef::CORROSIVE_WEAPONRY)
        .unwrap_or(0);
    assert_eq!(
        stacks, pulses,
        "1 Corrosive Weaponry stack per Acid Spray pulse"
    );
}

#[test]
fn alchemist_corrosive_weaponry_does_not_apply_to_roshan() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [alch, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(bota_core::ROSHAN_DAY_PIT + Vec2::from_ints(120, 0))
                .learn(Ab::CORROSIVE_WEAPONRY, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    s.hero(alch).invulnerable(true);
    let roshan_id = s
        .view_of(alch)
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan in day pit")
        .id;
    let hp0 = s.view_of(alch).unit(roshan_id).unwrap().hp;
    s.hero(alch).attack(roshan_id);
    s.wait_until(secs(2.5), "Alchemist hits Roshan", |s| {
        s.view_of(alch).unit(roshan_id).is_some_and(|u| u.hp < hp0)
    });
    let rosh = s.view_of(alch).unit(roshan_id).unwrap();
    assert!(
        !rosh.has_effect(Ef::CORROSIVE_WEAPONRY),
        "Corrosive Weaponry must not apply to Roshan"
    );
}

/// Local / heroes-01 H01-016, H01-017: Alchemist's Corrosive Weaponry must reduce BASE attack damage
/// (not total including Divine Rapier).
#[test]
fn alchemist_corrosive_weaponry_reduces_base_damage_only() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [alch, axe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(15).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .max_abilities()
            .item(ItemId::RAPIER),
    ])
    .build();

    let atk_before = s.view(axe).attack_damage;
    s.hero(alch).attack(axe);
    s.advance(secs(4.0));
    let reduction = atk_before - s.view(axe).attack_damage;
    let stacks = s
        .view(axe)
        .effect_from(Inflictor::Ability(AbilityId::CORROSIVE_WEAPONRY))
        .and_then(|e| e.stacks)
        .expect("setup: Corrosive Weaponry stacks on Axe") as i32;
    // attack_dmg_per_stack 4% at level 4, taken from BASE damage only (Rapier's 350 stays).
    let base_damage = atk_before - 350;
    assert_eq!(
        reduction,
        base_damage * 4 * stacks / 100,
        "Dota 7.42a: Corrosive Weaponry reduces BASE damage only (not +350 Rapier bonus)"
    );
}

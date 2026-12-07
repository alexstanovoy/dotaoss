//! Protocol-only causal E2E tests for Spirit Breaker (`npc_dota_hero_spirit_breaker`, Dota 7.42a).

use bota_proto::{
    AbilityId, BarrierKind, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId,
    Inflictor, SlotId, TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn spirit_breaker_l1_stats_and_innate_match_742_vpk_and_replay() {
    let (s, [hero, _foe]) =
        TestServer::arena_duel_facing(HeroId::SPIRIT_BREAKER, HeroId::PUDGE, 600);
    let st = s.view(hero);
    assert_eq!(st.attributes.strength, Fixed::from_int(28));
    assert_eq!(st.attributes.agility, Fixed::from_int(17));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(14));
    assert_eq!(st.max_hp, 760);
    assert_eq!(st.max_mana, 243);
    assert_eq!(st.attack_damage_min, 62);
    assert_eq!(st.attack_damage_max, 72);
    assert_eq!(st.move_speed, Fixed::from_int(295));
    assert_eq!(st.attack_range, Fixed::from_int(170));
    assert_eq!(st.ability_level(AbilityId::BULL_RUSH), Some(1));
}

#[test]
fn charge_of_darkness_crosses_map_bashes_path_enemies_stuns_target_and_retargets_on_death() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::CHARGE_OF_DARKNESS, 4)
                .learn(AbilityId::BULLDOZE, 1)
                .learn(AbilityId::GREATER_BASH, 2),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(2000, 0))
                .level(20),
        ])
        .build();
    let mid_creep =
        s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(1500, 0));
    let mid_hp_before = s.unit_view(mid_creep).hp;
    let foe_hp_before = s.view(foe).hp;

    s.hero(hero)
        .cast_on(AbilityId::CHARGE_OF_DARKNESS, foe)
        .until_effect(hero, EffectId::CHARGE_OF_DARKNESS);
    // Cooldown stays 0 while charging.
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::CHARGE_OF_DARKNESS),
        secs(0.0)
    );
    assert!(
        s.view_of(hero)
            .seat_hero(foe)
            .unwrap()
            .has_effect(EffectId::CHARGE_OF_DARKNESS_TARGET),
        "Radiant sees Charge target indicator on foe"
    );
    assert!(
        !s.view(foe).has_effect(EffectId::CHARGE_OF_DARKNESS_TARGET),
        "Enemy target must not see Charge of Darkness indicator"
    );
    assert!(
        !bota_core::effect_def(EffectId::CHARGE_OF_DARKNESS_TARGET)
            .expect("effect")
            .harmful
    );

    // Casting Bulldoze mid-charge does NOT cancel Charge and raises MS past the 550 cap.
    s.hero(hero)
        .cast(AbilityId::BULLDOZE)
        .until_effect(hero, EffectId::BULLDOZE);
    s.advance(secs(0.5));
    assert!(s.view(hero).has_effect(EffectId::CHARGE_OF_DARKNESS));
    assert!(
        s.view(hero).move_speed > Fixed::from_int(550),
        "Charge of Darkness + Bulldoze exceed the 550 movement speed cap (got {:?})",
        s.view(hero).move_speed
    );

    // Wait for arrival.
    s.wait_for_effect_end(hero, EffectId::CHARGE_OF_DARKNESS, secs(4.0));
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::CHARGE_OF_DARKNESS),
        secs(13.0),
        "Rank 4 Charge enters 13s cooldown when charge ends"
    );
    assert!(
        s.try_unit_view(mid_creep)
            .is_none_or(|u| u.hp < mid_hp_before),
        "Intermediate enemy along charge path must be hit by Greater Bash"
    );
    assert!(s.view(foe).hp < foe_hp_before && s.view(foe).is_stunned());

    // Arrival on 1 hero + pass-through on 1 creep = 2 BULL_RUSH stacks, undispellable.
    let bull_rush_count = s
        .view(hero)
        .effects
        .iter()
        .filter(|e| e.id == EffectId::BULL_RUSH)
        .count();
    assert_eq!(bull_rush_count, 2);
    s.hero(hero).hold();
    s.basic_dispel_buffs_on(foe, hero);
    assert!(s.view(hero).has_effect(EffectId::BULL_RUSH));
    s.wait_until(secs(3.0), "Charge 1 stun ends on foe", |srv| {
        !srv.view(foe).is_stunned()
    });

    // Retargeting on primary target death + Hex cancel starts full 13s cooldown.
    s.hero(hero).refresh().at(ARENA_WEST);
    s.hero(foe)
        .refresh()
        .at(ARENA_WEST + Vec2::from_ints(1800, 100));
    let doomed = s.spawn_demo_melee_creep(hero, Team::Dire, ARENA_WEST + Vec2::from_ints(1600, 0));
    s.hero(hero)
        .cast_on(AbilityId::CHARGE_OF_DARKNESS, doomed)
        .until_effect(hero, EffectId::CHARGE_OF_DARKNESS);
    assert!(
        s.unit_view(doomed)
            .has_effect(EffectId::CHARGE_OF_DARKNESS_TARGET)
    );

    if s.try_unit_view(mid_creep).is_some() {
        s.hero(hero).destroy(mid_creep);
    }
    s.hero(hero).destroy(doomed);
    s.wait_until(secs(1.0), "Charge retargets to foe", |srv| {
        srv.entity_of(hero, foe)
            .and_then(|id| srv.view_of(hero).unit(id))
            .is_some_and(|u| u.has_effect(EffectId::CHARGE_OF_DARKNESS_TARGET))
    });
    assert!(s.view(hero).has_effect(EffectId::CHARGE_OF_DARKNESS));

    // Enemy Scythe of Vyse Hex cancels Charge of Darkness and triggers full 13s cooldown.
    let near_hero = s.view(hero).pos + Vec2::from_ints(300, 0);
    s.hero(foe).item("item_sheepstick");
    s.hero(foe).at(near_hero);
    s.hero(foe)
        .use_item_on("item_sheepstick", hero)
        .until_cast();
    s.wait_until(secs(1.0), "Hex cancels Charge", |srv| {
        !srv.view(hero).has_effect(EffectId::CHARGE_OF_DARKNESS)
    });
    assert!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::CHARGE_OF_DARKNESS)
            >= secs(12.5),
        "Hex-cancelled Charge goes on full 13s cooldown"
    );
}

#[test]
fn bulldoze_grants_speed_status_resistance_and_l20_universal_barrier() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::BULLDOZE, 4)
                .talent(TalentSlot(4)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(295));

    s.hero(hero)
        .cast(AbilityId::BULLDOZE)
        .until_effect(hero, EffectId::BULLDOZE);
    let boosted = s.view(hero);
    assert_eq!(boosted.move_speed, Fixed::from_int(354));
    assert_eq!(boosted.status_resist, Fixed::from_ratio(7, 10));
    assert_eq!(
        s.view(hero).barrier_remaining(EffectId::BULLDOZE_BARRIER),
        375
    );
    assert_eq!(s.view(hero).barrier_of_kind(BarrierKind::All), 375);

    // Pure damage is absorbed by the universal Bulldoze barrier.
    let hp_before = s.view(hero).hp;
    s.hero(foe).damage_on(hero, 200, DamageKind::Pure);
    assert_eq!(s.view(hero).hp, hp_before);
    assert_eq!(
        s.view(hero).barrier_remaining(EffectId::BULLDOZE_BARRIER),
        175
    );
}

#[test]
fn greater_bash_procs_on_attacks_pierces_bkb_and_scepter_cascades_on_collision() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::GREATER_BASH, 4)
                .learn(AbilityId::NETHER_STRIKE, 3)
                .talent(TalentSlot(7))
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(25),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));
    s.hero(foe).spell_immune(secs(15.0));

    let mut bashed_bkb = false;
    for _ in 0..30 {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(EffectId::GREATER_BASH_KNOCKBACK) {
            bashed_bkb = true;
            break;
        }
    }
    s.hero(hero).stop();
    assert!(
        bashed_bkb && s.view(foe).is_stunned(),
        "Greater Bash must proc on attacks and stun through Debuff Immunity"
    );

    // Scepter cascading bash when knocked-back enemy collides with a second enemy behind it
    // (fresh arena so prior BKB bash doesn't leave cascading_bash_cd on foe).
    let (mut sc, [hero_c, foe_c, behind_c]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::GREATER_BASH, 4)
                .scepter()
                .item("item_moon_shard")
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    sc.disarm_all(&[foe_c, behind_c], secs(20.0));
    let behind_x0 = sc.view(behind_c).pos.x;
    let behind_hp0 = sc.view(behind_c).hp;
    for _ in 0..30 {
        sc.hero(foe_c).set_pools(100, 100);
        sc.hero(hero_c).attack(foe_c).until_hit();
        if sc.view(foe_c).has_effect(EffectId::GREATER_BASH_KNOCKBACK) {
            break;
        }
    }
    sc.hero(hero_c).stop();
    assert!(sc.view(foe_c).has_effect(EffectId::GREATER_BASH_KNOCKBACK));
    sc.advance(secs(0.6));
    assert!(
        sc.view(behind_c).hp < behind_hp0 && sc.view(behind_c).pos.x > behind_x0,
        "Aghanim's Scepter Greater Bash knockback must cascade onto a collided enemy"
    );
}

#[test]
fn planar_pocket_redirects_enemy_offensive_spells_ignores_enemy_friendly_spells_and_cleans_up_on_death()
 {
    let (mut s, [hero, _foe, ally, enemy_dazzle, enemy_sven]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .level(12)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).at(ARENA_WEST + Vec2::from_ints(0, 450)),
            SeatSpec::dire(HeroId::DAZZLE)
                .at(ARENA_WEST + Vec2::from_ints(150, 450))
                .level(7)
                .learn(AbilityId::SHALLOW_GRAVE, 4),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(250, 350))
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4),
        ])
        .build();
    s.disarm_all(&[hero, ally, enemy_dazzle, enemy_sven], secs(20.0));
    assert_eq!(
        s.view(hero).ability_level(AbilityId::PLANAR_POCKET),
        Some(1)
    );

    let base_mr = s.view(hero).magic_resist;
    s.hero(hero)
        .cast_on(AbilityId::PLANAR_POCKET, ally)
        .until_effect(ally, EffectId::PLANAR_POCKET_AURA);
    let expected_mr = base_mr + (Fixed::ONE - base_mr).mul_ratio(50, 100);
    assert!(
        (s.view(hero).magic_resist - expected_mr).abs().raw <= 16,
        "Planar Pocket adds 50% multiplicative MR ({:?} vs {:?})",
        s.view(hero).magic_resist,
        expected_mr
    );

    // Enemy Dazzle casting friendly Shallow Grave on enemy Sven must NOT redirect to Spirit Breaker.
    s.hero(enemy_dazzle)
        .cast_on(AbilityId::SHALLOW_GRAVE, enemy_sven)
        .until_effect(enemy_sven, EffectId::SHALLOW_GRAVE);
    assert!(!s.view(hero).has_effect(EffectId::SHALLOW_GRAVE));

    // Enemy Sven casting Storm Bolt on ally redirects to Spirit Breaker.
    let mark = s.checkpoint();
    let sb_hp_before = s.view(hero).hp;
    s.hero(enemy_sven)
        .cast_on(AbilityId::STORM_BOLT, ally)
        .until_damage_on(hero);
    s.events_for(hero).since(mark).damaged(ally).assert_none();
    assert!(s.view(hero).hp < sb_hp_before);

    // Killing Spirit Breaker immediately cleans up PLANAR_POCKET_AURA on ally.
    s.deal_damage(enemy_sven, hero, 10_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "Spirit Breaker dies", |srv| !srv.is_alive(hero));
    assert!(!s.view(ally).has_effect(EffectId::PLANAR_POCKET_AURA));
}

#[test]
fn nether_strike_teleports_to_far_side_bashes_with_double_or_scepter_triple_knockback_and_pierces_bkb()
 {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::GREATER_BASH, 4)
                .learn(AbilityId::NETHER_STRIKE, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(15),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));
    s.activate_bkb(foe);
    let foe_x0 = s.view(foe).pos.x;

    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::NETHER_STRIKE, foe)
        .until_effect(foe, EffectId::GREATER_BASH_KNOCKBACK);
    assert!(
        s.view(hero).pos.x > foe_x0,
        "Nether Strike must teleport Spirit Breaker to the far side of the target"
    );
    assert!(s.view(foe).is_stunned(), "Nether Strike stuns through BKB");
    let dmg = s
        .events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::NETHER_STRIKE))
        .total();
    assert!(
        dmg > 80 && dmg < 140,
        "expected BKB-reduced Nether Strike damage, got {dmg}"
    );

    s.wait_for_effect_end(foe, EffectId::GREATER_BASH_KNOCKBACK, secs(2.0));
    let base_kb = (s.view(foe).pos.x - foe_x0).to_int().abs();
    assert!(
        (250..=350).contains(&base_kb),
        "Base Nether Strike applies 2x Greater Bash knockback (~324u), got {base_kb}"
    );

    // Scepter Nether Strike applies 3x knockback ((162 + 50) * 3 = 636u in sim / > base_kb).
    s.hero(hero).scepter().refresh().at(ARENA_WEST);
    s.hero(foe)
        .refresh()
        .at(ARENA_WEST + Vec2::from_ints(400, 0));
    let foe_x1 = s.view(foe).pos.x;
    s.hero(hero)
        .cast_on(AbilityId::NETHER_STRIKE, foe)
        .until_effect(foe, EffectId::GREATER_BASH_KNOCKBACK);
    s.wait_for_effect_end(foe, EffectId::GREATER_BASH_KNOCKBACK, secs(2.5));
    let scepter_kb = (s.view(foe).pos.x - foe_x1).to_int().abs();
    assert!(
        scepter_kb > base_kb + 100,
        "Scepter Nether Strike knockback ({scepter_kb}) must greatly exceed base ({base_kb})"
    );
}

#[test]
fn spirit_breaker_standard_kit_never_bashes_with_skull_basher() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .item("item_basher")
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));
    let mut std_bashes = 0;
    for _ in 0..25 {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(EffectId::BASHED) {
            std_bashes += 1;
        }
    }
    assert_eq!(
        std_bashes, 0,
        "Standard-kit Spirit Breaker must never proc Skull Basher"
    );

    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::CHARGE_OF_DARKNESS,
                AbilityId::BULLDOZE,
                AbilityId::WARCRY,
            ],
            AbilityId::NETHER_STRIKE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut ad, [ad_hero, ad_foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .item("item_basher")
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    ad.hero(ad_foe)
        .control(ad_foe, ControlKind::Disarm, secs(30.0));
    let mut ad_bashes = 0;
    for _ in 0..30 {
        ad.hero(ad_hero).attack(ad_foe).until_hit();
        if ad.view(ad_foe).has_effect(EffectId::BASHED) {
            ad_bashes += 1;
            break;
        }
    }
    assert!(
        ad_bashes > 0,
        "drafted kits without Greater Bash keep item Bash"
    );
}

#[test]
fn charge_of_darkness_continues_through_brief_banish() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::CHARGE_OF_DARKNESS, 4)
                .learn(AbilityId::GREATER_BASH, 2),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(1800, 0))
                .item("item_manta"),
        ])
        .build();
    s.hero(hero)
        .cast_on(AbilityId::CHARGE_OF_DARKNESS, foe)
        .until_effect(hero, EffectId::CHARGE_OF_DARKNESS);
    s.advance(ms(170));

    // Brief banish via real Manta split phase (0.1s out-of-world): Charge must continue!
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(ms(200));
    assert!(
        s.view(hero).has_effect(EffectId::CHARGE_OF_DARKNESS),
        "Charge of Darkness must continue through brief target banish"
    );
}

#[test]
fn spirit_breaker_empowering_haste_gains_a_stack_from_abyssal_blade_stun() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sb, axe]) = TestServer::arena_duel_at(HeroId::SPIRIT_BREAKER, HeroId::AXE, 105);
    s.hero(sb)
        .item("item_abyssal_blade")
        .use_item_on("item_abyssal_blade", axe);
    s.wait_until(secs(0.4), "Abyssal stuns Axe", |s| {
        s.view(axe).has_status(StatusFlags::STUNNED)
    });
    assert!(s.view(sb).has_effect(EffectId::BULL_RUSH));
}

#[test]
fn spirit_breaker_charge_primary_target_receives_charged_greater_bash_damage() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sb, axe]) = TestServer::arena_duel_at(HeroId::SPIRIT_BREAKER, HeroId::AXE, 1600);
    s.hero(sb)
        .learn(AbilityId::CHARGE_OF_DARKNESS, 4)
        .learn(AbilityId::GREATER_BASH, 4);
    let mark = s.checkpoint();
    s.hero(sb).cast_on(AbilityId::CHARGE_OF_DARKNESS, axe);
    let bash = Inflictor::Ability(AbilityId::GREATER_BASH);
    s.wait_until(secs(4.0), "Charge arrives and bashes Axe", |s| {
        s.events_for(axe).since(mark).damaged(axe).by(bash).any()
    });
    let dmg = s.events_for(axe).since(mark).damaged(axe).by(bash).total();
    assert!(dmg >= 190, "dmg={dmg}");
}

#[test]
fn spirit_breaker_planar_pocket_redirects_enemy_ally_spell() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let (mut s, [sb, axe, ds]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 300)),
            SeatSpec::dire(HeroId::DARK_SEER)
                .at(east(ARENA_WEST, 450))
                .learn(AbilityId::SURGE, 1),
        ])
        .build();
    s.hero(sb)
        .cast_on(AbilityId::PLANAR_POCKET, axe)
        .until_effect(axe, EffectId::PLANAR_POCKET_AURA);
    s.hero(ds).cast_on(AbilityId::SURGE, axe).until_cast();
    assert!(s.view(sb).has_effect(EffectId::DARK_SEER_SURGE));
    assert!(!s.view(axe).has_effect(EffectId::DARK_SEER_SURGE));
}

#[test]
fn spirit_breaker_planar_pocket_redirects_enemy_targeted_item_dagon() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let (mut s, [sb, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA_WEST)
                .shard(),
            SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, 250)),
            SeatSpec::dire(HeroId::LION)
                .at(east(ARENA_WEST, 500))
                .item(ItemId::DAGON_2),
        ])
        .build();
    s.hero(sb)
        .cast_on(AbilityId::PLANAR_POCKET, axe)
        .until_effect(axe, EffectId::PLANAR_POCKET_AURA);
    let mark = s.checkpoint();
    s.hero(lion).use_item_on(ItemId::DAGON_2, axe).until_cast();
    let dagon = Inflictor::Item(ItemId::DAGON_2);
    s.events_for(sb)
        .since(mark)
        .damaged(sb)
        .by(dagon)
        .assert_any();
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(dagon)
        .assert_none();
}

#[test]
fn spirit_breaker_scepter_cascading_bash_deals_20_pct_damage_to_creeps() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [sb, axe]) = TestServer::arena_duel_at(HeroId::SPIRIT_BREAKER, HeroId::AXE, 200);
    s.hero(sb)
        .level(18)
        .scepter()
        .learn(AbilityId::GREATER_BASH, 4)
        .learn(AbilityId::NETHER_STRIKE, 3);
    s.hero(axe).hold();
    s.create_creeps(sb, true, east(ARENA_WEST, 330));
    let creep_ids: Vec<_> = s
        .view_of(sb)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .map(|u| u.id)
        .collect();
    assert!(!creep_ids.is_empty());
    let mark = s.checkpoint();
    s.hero(sb)
        .cast_on(AbilityId::NETHER_STRIKE, axe)
        .until_cast();
    s.advance(secs(1.5));
    let dmgs: Vec<i32> = creep_ids
        .iter()
        .flat_map(|&cid| {
            s.events_for(sb)
                .since(mark)
                .damaged_unit(cid)
                .by(Inflictor::Ability(AbilityId::GREATER_BASH))
                .amounts()
        })
        .collect();
    assert!(!dmgs.is_empty());
    assert!((18..=28).contains(&dmgs[0]), "creep_bash_dmg={}", dmgs[0]);
}

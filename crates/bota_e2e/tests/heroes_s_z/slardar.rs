//! Protocol-only causal E2E tests for Slardar (`npc_dota_hero_slardar`, Dota 7.42a).

use bota_proto::{
    AbilityId, ControlKind, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId, SlotId,
    TalentSlot, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, ms, secs};

#[test]
fn slardar_base_stats_seaborn_sentinel_puddle_scepter_talent_and_break() {
    let (mut s, [hero, _foe]) = TestServer::arena_duel_facing(HeroId::SLARDAR, HeroId::PUDGE, 200);
    let s1 = s.view(hero);
    assert_eq!(s1.max_hp, 620);
    assert_eq!(s1.max_mana, 255);
    assert_eq!(s1.attack_damage_min, 51);
    assert_eq!(s1.attack_damage_max, 59);
    assert_eq!(s1.move_speed, Fixed::from_int(300));
    assert_eq!(s1.attack_range, Fixed::from_int(150));

    // L10L (+175 HP) stat talent.
    s.hero(hero)
        .level(20)
        .learn(AbilityId::GUARDIAN_SPRINT, 4)
        .learn(AbilityId::SLITHEREEN_CRUSH, 4)
        .learn(AbilityId::BASH_OF_THE_DEEP, 4)
        .learn(AbilityId::CORROSIVE_HAZE, 3);
    let hp_before = s.view(hero).max_hp;
    s.hero(hero).talent("special_bonus_hp_175");
    assert_eq!(s.view(hero).max_hp, hp_before + 175);

    // Move Slardar onto dry land (away from river) to verify Seaborn Sentinel is off.
    s.hero(hero).at(ARENA_WEST + Vec2::from_ints(1500, 1500));
    s.advance(ms(100));
    assert!(
        !s.view(hero)
            .has_effect(EffectId::SLARDAR_SEABORN_SENTINEL_RIVER)
    );
    let dry_ms = s.view(hero).move_speed;
    let dry_armor = s.view(hero).armor;
    let dry_regen = s.view(hero).hp_regen;
    let dry_dmg = s.view(hero).attack_damage;
    assert_eq!(dry_ms, Fixed::from_int(300));

    // Slithereen Crush creates a Water Puddle underfoot -> activates Seaborn Sentinel!
    s.hero(hero)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_effect(hero, EffectId::SLARDAR_SEABORN_SENTINEL_RIVER);
    let wet = s.view(hero);
    assert_eq!(wet.move_speed, Fixed::from_int(354));
    assert_fixed_near(
        wet.armor - dry_armor,
        Fixed::from_ratio(29, 5),
        bota_proto::Fixed { raw: 8 },
        "puddle armor 1.8 + 0.2 * 20 = 5.8",
    );
    assert_fixed_near(
        wet.hp_regen - dry_regen,
        Fixed::from_ratio(675, 100),
        bota_proto::Fixed { raw: 32 },
        "puddle hp_regen +6.75/s at L20",
    );
    assert!(wet.attack_damage > dry_dmg);
    let wet_armor = wet.armor;
    let wet_dmg = wet.attack_damage;

    // L20L (+16% river damage) increases attack damage in puddle.
    s.hero(hero).talent(TalentSlot(4));
    s.advance(ms(100));
    let wet_tal = s.view(hero);
    assert!(wet_tal.attack_damage > wet_dmg);
    assert_eq!(wet_tal.status_resist, Fixed::ZERO);

    // Aghanim's Scepter boosts puddle armor (+8), regen (+20), and status resist (+40%).
    s.hero(hero).scepter();
    s.advance(ms(100));
    let wet_scepter = s.view(hero);
    assert_fixed_near(
        wet_scepter.armor - wet_armor,
        Fixed::from_int(8),
        bota_proto::Fixed { raw: 8 },
        "Scepter puddle +8 armor",
    );
    assert_fixed_near(
        wet_scepter.status_resist,
        Fixed::from_ratio(4, 10),
        bota_proto::Fixed { raw: 8 },
        "Scepter puddle +40% status resist",
    );

    // Break disables Seaborn Sentinel even inside a puddle.
    s.apply_silver_edge_break(hero);
    s.advance(ms(100));
    assert!(
        !s.view(hero)
            .has_effect(EffectId::SLARDAR_SEABORN_SENTINEL_RIVER)
    );
}

#[test]
fn slardar_guardian_sprint_phased_unslowable_burst_and_talent() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST + Vec2::from_ints(1500, 1500))
                .level(10)
                .learn(AbilityId::GUARDIAN_SPRINT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1700, 1500)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));
    let base_ms = s.view(hero).move_speed;
    assert_eq!(base_ms, Fixed::from_int(300));

    s.hero(hero)
        .cast(AbilityId::GUARDIAN_SPRINT)
        .until_effect(hero, EffectId::SLARDAR_SPRINT);
    assert!(s.view(hero).is_phased());
    let sprint_ms = s.view(hero).move_speed;
    assert_eq!(sprint_ms, Fixed::from_int(402));

    // Unslowable during initial 2.5s burst (Shiva's Guard 30% blast slow lasts 4.0s).
    s.hero(foe).item("item_shivas_guard");
    s.hero(foe)
        .use_item("item_shivas_guard")
        .until_effect(hero, EffectId::SHIVAS_GUARD_BLAST);
    assert_eq!(
        s.view(hero).move_speed,
        sprint_ms,
        "Guardian Sprint must be unslowable during initial 2.5s burst"
    );

    // After 2.5s burst, slow takes effect while Sprint continues.
    s.advance(secs(2.7));
    assert!(s.view(hero).has_effect(EffectId::SLARDAR_SPRINT));
    assert!(
        s.view(hero).move_speed < sprint_ms,
        "After 2.5s burst, slows must affect Slardar"
    );

    // Basic dispellable by enemy Disperser.
    s.basic_dispel_buffs_on(foe, hero);
    assert!(!s.view(hero).has_effect(EffectId::SLARDAR_SPRINT));

    // L10R (+2s Guardian Sprint duration: 10s -> 12s).
    s.hero(hero).talent(TalentSlot(1)).refresh();
    s.hero(hero)
        .cast(AbilityId::GUARDIAN_SPRINT)
        .until_effect(hero, EffectId::SLARDAR_SPRINT);
    assert_eq!(
        s.view(hero).effect_duration(EffectId::SLARDAR_SPRINT),
        Some(secs(12.0))
    );
    s.advance(secs(11.9));
    assert!(s.view(hero).has_effect(EffectId::SLARDAR_SPRINT));
    s.wait_for_effect_end(hero, EffectId::SLARDAR_SPRINT, secs(0.5));
}

#[test]
fn slardar_slithereen_crush_damage_stun_slow_puddle_bkb_shard_and_talents() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::SLITHEREEN_CRUSH, 4)
                .learn(AbilityId::CORROSIVE_HAZE, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let m0 = s.checkpoint();
    s.hero(hero)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_damage_on(foe);
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SLITHEREEN_CRUSH))
            .total(),
        266
    );
    assert!(s.view(foe).has_effect(EffectId::STUNNED));
    assert!(s.view(foe).has_effect(EffectId::SLITHEREEN_CRUSH_SLOW));
    assert!(s.ground_zone_count(hero, AbilityId::SLITHEREEN_CRUSH) >= 1);

    // BKB: Physical damage lands, stun & slow blocked, Shard Corrosive Haze pierces BKB!
    s.strong_dispel_debuffs(foe);
    s.hero(foe).refresh();
    s.hero(hero).shard().refresh();
    s.activate_bkb(foe);
    let bkb_ms = s.view(foe).move_speed;
    let bkb_as = s.view(foe).attack_speed;
    let hp_bkb = s.view(foe).hp;

    s.hero(hero)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp_bkb);
    assert!(!s.view(foe).is_stunned());
    assert_eq!(s.view(foe).move_speed, bkb_ms);
    assert_eq!(s.view(foe).attack_speed, bkb_as);
    assert!(
        s.view(foe).has_effect(EffectId::SLARDAR_AMPLIFY_DAMAGE),
        "Shard Slithereen Crush must apply Corrosive Haze through BKB"
    );

    // L15R (-1.5s Crush CD) + L20R (+125 Crush damage).
    let cd_before = s
        .view(hero)
        .ability_cooldown_remaining(AbilityId::SLITHEREEN_CRUSH);
    s.hero(hero)
        .talent(TalentSlot(3))
        .talent(TalentSlot(5))
        .refresh();
    s.hero(foe).refresh();
    let m1 = s.checkpoint();
    s.hero(hero)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_damage_on(foe);
    let cd_after = s
        .view(hero)
        .ability_cooldown_remaining(AbilityId::SLITHEREEN_CRUSH);
    assert!(cd_after < cd_before);
    let dmg_tal = s
        .events_for(hero)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::SLITHEREEN_CRUSH))
        .total();
    assert!(
        dmg_tal > 350,
        "L20R +125 Crush damage + Corrosive Haze must exceed base damage, got {dmg_tal}"
    );
}

#[test]
fn slardar_bash_of_the_deep_deterministic_fourth_hit_bkb_talent_and_break() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::BASH_OF_THE_DEEP, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));
    s.hero(foe).spell_immune(secs(15.0));

    // Attacks 1, 2, 3 increment the counter without bashing.
    for expected in 1..=3u32 {
        s.hero(hero).attack(foe).until_hit();
        s.hero(hero).stop();
        assert!(!s.view(foe).has_effect(EffectId::BASHED));
        assert_eq!(
            s.view(hero).effect_stacks(EffectId::SLARDAR_BASH_COUNTER),
            Some(expected)
        );
    }

    // 4th attack procs Bash of the Deep (+200 Physical -> 177 through 13/6 armor), pierces BKB!
    let m4 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(
        s.events_for(hero)
            .since(m4)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::BASH_OF_THE_DEEP))
            .total(),
        177
    );
    assert!(s.view(foe).has_effect(EffectId::BASHED));
    assert!(s.view(foe).is_stunned());
    assert!(!s.view(hero).has_effect(EffectId::SLARDAR_BASH_COUNTER));

    // L25R (+200 Bash damage -> 400 raw -> 354 through 13/6 armor).
    s.hero(hero).talent(TalentSlot(7));
    while s.view(hero).effect_stacks(EffectId::SLARDAR_BASH_COUNTER) != Some(3) {
        s.hero(foe).set_pools(100, 100);
        s.hero(hero).attack(foe).until_hit();
        s.hero(hero).stop();
    }
    s.hero(foe).set_pools(100, 100);
    let m8 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(
        s.events_for(hero)
            .since(m8)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::BASH_OF_THE_DEEP))
            .total(),
        354
    );

    // Break prevents Bash counter buildup.
    s.hero(foe).clear_modifiers(foe);
    s.wait_until(secs(3.0), "foe unstunned", |srv| {
        !srv.view(foe).is_stunned()
    });
    s.apply_silver_edge_break(hero);
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert!(!s.view(hero).has_effect(EffectId::SLARDAR_BASH_COUNTER));
}

#[test]
fn slardar_corrosive_haze_armor_vision_puddle_trail_bkb_talents_and_teardown() {
    let (mut s, [hero, foe, bystander]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::CORROSIVE_HAZE, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .item("item_invis_sword"),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(550, 0))
                .item("item_invis_sword"),
        ])
        .build();
    s.disarm_all(&[hero, foe, bystander], secs(30.0));
    let base_armor = s.view(foe).armor;

    // Pierces BKB, reduces armor by 20, grants target-local True Sight, creates 1 Water Puddle.
    s.hero(foe).spell_immune(secs(2.0));
    s.hero(hero)
        .cast_on(AbilityId::CORROSIVE_HAZE, foe)
        .until_effect(foe, EffectId::SLARDAR_AMPLIFY_DAMAGE);
    assert_eq!(s.view(foe).armor, base_armor - Fixed::from_int(20));

    // Target-local True Sight reveals marked invisible target through fog without revealing bystander.
    let saved_pos = s.view(hero).pos;
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.hero(bystander).use_item("item_invis_sword").until_cast();
    s.wait_until(secs(1.0), "both enemies invisible", |srv| {
        srv.view(foe).is_invisible() && srv.view(bystander).is_invisible()
    });
    s.hero(hero).at(ARENA_WEST + Vec2::from_ints(4500, 0));
    assert!(
        s.entity_of(hero, foe).is_some(),
        "Corrosive Haze must reveal the marked invisible target through fog"
    );
    assert!(
        s.entity_of(hero, bystander).is_none(),
        "Corrosive Haze must not reveal an adjacent invisible enemy"
    );
    s.hero(hero).at(saved_pos);

    let puddles_initial = s.ground_zone_count(hero, AbilityId::CORROSIVE_HAZE);
    assert_eq!(puddles_initial, 1);

    // Moving the marked target leaves additional Water Puddles in its trail.
    let p0 = s.view(foe).pos;
    s.hero(foe).at(p0 + Vec2::from_ints(250, 0));
    s.advance(ms(100));
    assert!(
        s.ground_zone_count(hero, AbilityId::CORROSIVE_HAZE) > puddles_initial,
        "Corrosive Haze target movement must leave a Water Puddle trail"
    );

    // Basic dispellable by default.
    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::SLARDAR_AMPLIFY_DAMAGE));

    // L15L (-3 armor -> -23 total) + L25L (undispellable).
    s.wait_until(secs(3.0), "spell immunity expires", |srv| {
        !srv.view(foe).is_debuff_immune()
    });
    s.hero(hero)
        .talent(TalentSlot(2))
        .talent(TalentSlot(6))
        .item("item_gem")
        .refresh();
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(300, 0));
    s.hero(hero)
        .cast_on(AbilityId::CORROSIVE_HAZE, foe)
        .until_effect(foe, EffectId::SLARDAR_AMPLIFY_DAMAGE);
    assert_eq!(s.view(foe).armor, base_armor - Fixed::from_int(23));
    s.strong_dispel_debuffs(foe);
    assert!(
        s.view(foe).has_effect(EffectId::SLARDAR_AMPLIFY_DAMAGE),
        "L25L must make Corrosive Haze undispellable"
    );

    // ResetHero tears down Slardar puddles cleanly.
    s.hero(hero).reset_hero();
    assert_eq!(s.ground_zone_count(hero, AbilityId::CORROSIVE_HAZE), 0);
}

#[test]
fn slardar_corrosive_haze_is_blocked_by_linkens() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::CORROSIVE_HAZE, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    s.hero(hero)
        .cast_on(AbilityId::CORROSIVE_HAZE, foe)
        .until_cast();
    s.advance(ms(150));
    assert!(!s.view(foe).has_effect(EffectId::SLARDAR_AMPLIFY_DAMAGE));
    assert!(s.view(foe).item_cooldown(ItemId::LINKENS_SPHERE) > secs(0.0));
}

#[test]
fn slardar_corrosive_haze_lotus_single_reflection_and_linkens() {
    // 1. Lotus Orb reflects Corrosive Haze ONCE onto Slardar (2 puddles total, not 3).
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::CORROSIVE_HAZE, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    s.activate_lotus(foe);
    s.hero(hero)
        .cast_on(AbilityId::CORROSIVE_HAZE, foe)
        .until_effect(foe, EffectId::SLARDAR_AMPLIFY_DAMAGE);
    assert!(s.view(hero).has_effect(EffectId::SLARDAR_AMPLIFY_DAMAGE));
    assert_eq!(s.ground_zone_count(hero, AbilityId::CORROSIVE_HAZE), 2);

    // 2. Original caster's Linken's Sphere blocks the single Lotus reflection.
    let (mut s2, [hero2, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::CORROSIVE_HAZE, 3)
                .item(ItemId::LINKENS_SPHERE),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s2.disarm_all(&[hero2, foe2], secs(10.0));
    s2.activate_lotus(foe2);
    s2.hero(hero2)
        .cast_on(AbilityId::CORROSIVE_HAZE, foe2)
        .until_effect(foe2, EffectId::SLARDAR_AMPLIFY_DAMAGE);
    assert!(
        !s2.view(hero2).has_effect(EffectId::SLARDAR_AMPLIFY_DAMAGE),
        "Slardar's Linken's Sphere must block reflected Corrosive Haze"
    );
}

#[test]
fn slardar_standard_kit_never_bashes_with_skull_basher() {
    // Standard kit: Bash of the Deep excludes item Bash even while unlearned.
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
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
        "Standard-kit Slardar must never proc Skull Basher"
    );

    // Ability Draft kit without Bash of the Deep keeps item Bash.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::GUARDIAN_SPRINT,
                AbilityId::SLITHEREEN_CRUSH,
                AbilityId::WARCRY,
            ],
            AbilityId::CORROSIVE_HAZE,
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
            SeatSpec::radiant(HeroId::SLARDAR)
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
        "drafted kits without Bash of the Deep keep item Bash"
    );
}

#[test]
fn slardar_slithereen_crush_publishes_325u_puddle_ground_zone() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    {
        let (mut ssl, [slardar, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::SLARDAR)
                    .at(ARENA)
                    .learn(Ab::SLITHEREEN_CRUSH, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(1000)),
            ])
            .build();
        let center = ssl.view(slardar).pos;
        assert!(
            !ssl.view(slardar)
                .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        );
        ssl.hero(slardar)
            .cast(Ab::SLITHEREEN_CRUSH)
            .until_effect(slardar, Ef::SLARDAR_SEABORN_SENTINEL_RIVER);
        let sv = ssl.view_of(slardar);
        let puddles: Vec<_> = sv
            .ground_zones
            .iter()
            .filter(|z| z.ability == Ab::SLITHEREEN_CRUSH && z.team == Team::Radiant)
            .collect();
        assert!(
            matches!(puddles.as_slice(), [p] if p.center == center && p.radius == 325 && p.remaining_ticks > 0),
            "Crush publishes active 325u puddle ground zone: {puddles:?}"
        );
    }
}

#[test]
fn slardar_guardian_sprint_slow_resistance_fades_after_the_initial_burst() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [slardar, sniper]) =
        TestServer::arena_duel_at(HeroId::SLARDAR, HeroId::SNIPER, 250);
    s.hero(slardar).level(18).max_abilities().refresh().hold();
    s.hero(sniper)
        .level(7)
        .learn(AbilityId::SHRAPNEL, 4)
        .hold()
        .cast_on(AbilityId::SHRAPNEL, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(slardar, EffectId::SHRAPNEL_SLOW, secs(2.0));
    s.hero(slardar).cast(AbilityId::GUARDIAN_SPRINT);
    s.advance(secs(1.7));
    let unslowed = s.view(slardar).move_speed;
    s.advance(secs(1.3));
    assert!(s.view(slardar).has_effect(EffectId::SLARDAR_SPRINT));
    let midway = s.view(slardar).move_speed;
    s.advance(secs(1.7));
    assert!(s.view(slardar).has_effect(EffectId::SLARDAR_SPRINT));
    let later = s.view(slardar).move_speed;
    assert!(midway > later && midway < unslowed);
}

#[test]
fn slardar_shard_slithereen_crush_does_not_shorten_active_corrosive_haze() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [slardar, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA)
                .level(6)
                .learn(Ab::SLITHEREEN_CRUSH, 1)
                .learn(Ab::CORROSIVE_HAZE, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(150)),
        ])
        .build();
    s.hero(slardar)
        .cast_on(Ab::CORROSIVE_HAZE, axe)
        .until_cast();
    let rem0 = s
        .view(axe)
        .effect_remaining(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .expect("Corrosive Haze active");
    assert!(rem0 > secs(15.0));
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    let rem1 = s
        .view(axe)
        .effect_remaining(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .expect("Corrosive Haze still active");
    assert!(
        rem1 >= rem0.saturating_sub(ms(550)),
        "Shard Slithereen Crush preserves 18s Corrosive Haze deadline ({rem0:?} -> {rem1:?})"
    );
}

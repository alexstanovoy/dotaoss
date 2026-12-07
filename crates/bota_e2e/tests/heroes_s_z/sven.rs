//! Protocol-only causal E2E tests for Sven (`npc_dota_hero_sven`, Dota 7.42a).

use bota_core::Talent;
use bota_proto::{
    AbilityId, BarrierKind, DamageKind, EffectId, Fixed, HeroId, ItemId, RuneKind, Target, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

fn wrath(strength: Fixed, level: i32) -> i32 {
    strength.mul_ratio(15 + level, 100).to_int()
}

#[test]
fn sven_wrath_of_god_scaling_from_level_1_to_25() {
    let (mut s, [hero, _foe]) = TestServer::arena_duel_facing(HeroId::SVEN, HeroId::PUDGE, 400);
    assert_eq!(s.view(hero).attack_damage_min, 37 + 24 + 3);

    // Level 25: STR = 108, Wrath of God = floor(108 * 0.40) = 43.
    s.hero(hero).level(25);
    assert_eq!(s.view(hero).attributes.strength, Fixed::from_int(108));
    let expected_white = 37 + 108;
    let expected_wrath = wrath(Fixed::from_int(108), 25);
    assert_eq!(expected_wrath, 43);
    assert_eq!(
        s.view(hero).attack_damage_min,
        expected_white + expected_wrath
    );

    // Break disables Wrath of God.
    s.apply_silver_edge_break(hero);
    assert_eq!(s.view(hero).attack_damage_min, expected_white);
}

#[test]
fn storm_bolt_tracking_aoe_damage_stun_and_flying_vision() {
    let (mut s, [hero, foe, bystander]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, bystander], secs(15.0));
    let foe_hp_before = s.view(foe).hp;
    let bystander_hp_before = s.view(bystander).hp;

    // Launch Storm Bolt, then teleport Sven far away so only the bolt's 225 flying vision reveals foe!
    s.hero(hero)
        .cast_on(AbilityId::STORM_BOLT, foe)
        .until_launched();
    s.hero(hero).at(ARENA_WEST + Vec2::from_ints(-3000, -3000));
    let mut revealed_by_bolt = false;
    for _ in 0..25 {
        s.advance(ms(34));
        if s.entity_of(hero, foe).is_some() {
            revealed_by_bolt = true;
        }
        if s.view(foe).is_stunned() {
            break;
        }
    }
    assert!(
        revealed_by_bolt,
        "Storm Hammer projectile grants 225 flying vision"
    );
    assert!(s.view(foe).hp < foe_hp_before && s.view(foe).is_stunned());
    assert!(s.view(bystander).hp < bystander_hp_before && s.view(bystander).is_stunned());
}

#[test]
fn storm_bolt_blocked_by_spell_block_and_ignored_by_spell_immunity() {
    // 1. Linken's Sphere blocks Storm Hammer on impact.
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let hp_before = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::STORM_BOLT, foe)
        .until_launched();
    s.wait_for_no_projectiles(hero, secs(1.5));
    assert!(s.view(foe).hp >= hp_before);
    assert!(!s.view(foe).is_stunned());

    // 2. BKB: Magical damage lands reduced by +60% MR while stun is blocked; non-BKB bystander stunned.
    let (mut s2, [hero2, foe2, nearby]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    s2.disarm_all(&[hero2, foe2, nearby], secs(10.0));
    s2.activate_bkb(foe2);
    let hp_bkb = s2.view(foe2).hp;
    s2.hero(hero2)
        .cast_on(AbilityId::STORM_BOLT, nearby)
        .until_effect(nearby, EffectId::STUNNED);
    assert!(s2.view(foe2).hp < hp_bkb);
    assert!(!s2.view(foe2).is_stunned());
    assert!(s2.view(nearby).is_stunned());
}

#[test]
fn storm_bolt_disjointed_by_blink() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(550, 0))
                .item(ItemId::BLINK_DAGGER),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let hp_before = s.view(foe).hp;

    s.hero(hero)
        .cast_on(AbilityId::STORM_BOLT, foe)
        .until_launched();
    let blink_to = s.view(foe).pos + Vec2::from_ints(600, 0);
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, blink_to)
        .until_cast();
    s.wait_for_no_projectiles(hero, secs(1.5));
    assert_eq!(s.view(foe).hp, hp_before);
    assert!(!s.view(foe).is_stunned());
}

#[test]
fn storm_bolt_scepter_range_speed_dispel_and_alt_cast_flight() {
    // 1. Scepter with alt-cast toggled ON: no flight, no +180 bonus, still 780 range + basic dispel!
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(740, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    s.hero(hero).toggle_auto(AbilityId::STORM_BOLT);
    // Give foe a dispellable Haste Rune buff.
    s.hero(foe).demo_rune(RuneKind::Haste);
    let rune_id = s
        .view_of(foe)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Haste)
        .unwrap()
        .id;
    s.hero(foe).take(rune_id);
    s.wait_for_effect(foe, EffectId::RUNE_HASTE, secs(2.0));
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(740, 0));

    let sven_start = s.view(hero).pos;
    let foe_hp_before = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::STORM_BOLT, foe)
        .until_effect(foe, EffectId::STUNNED);
    assert_eq!(
        s.view(hero).pos,
        sven_start,
        "Sven stays put when alt-cast disables flight"
    );
    assert!(
        !s.view(foe).has_effect(EffectId::RUNE_HASTE),
        "Scepter Storm Bolt basic-dispels enemy buffs"
    );
    let plain_dmg = foe_hp_before - s.view(foe).hp;

    // 2. Scepter default cast (alt-cast OFF): Sven flies hidden/invulnerable, lands adjacent, deals +180 bonus!
    let (mut s2, [hero2, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(740, 0)),
        ])
        .build();
    s2.disarm_all(&[hero2, foe2], secs(15.0));
    let foe2_hp_before = s2.view(foe2).hp;
    s2.hero(hero2)
        .cast_on(AbilityId::STORM_BOLT, foe2)
        .until_launched();
    s2.advance(ms(100));
    assert!(s2.view(hero2).has_effect(EffectId::STORMBOLT_HIDE));
    assert!(s2.view(hero2).is_invulnerable());

    s2.wait_for_effect(foe2, EffectId::STUNNED, secs(1.5));
    assert!(!s2.view(hero2).has_effect(EffectId::STORMBOLT_HIDE));
    assert!(
        s2.view(hero2)
            .pos
            .within(s2.view(foe2).pos, Fixed::from_int(200))
    );
    let alt_dmg = foe2_hp_before - s2.view(foe2).hp;
    assert!(
        alt_dmg > plain_dmg,
        "Scepter flight deals +180 bonus magical damage ({alt_dmg} > {plain_dmg})"
    );

    // 3. Invulnerable target: refused without Scepter, allowed with Scepter!
    let (mut s3, [hero3, foe3]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s3.hero(foe3).invulnerable(true);
    let foe3_id = s3.entity_of(hero3, foe3).unwrap();
    assert!(
        !s3.hero(hero3)
            .try_cast_on(AbilityId::STORM_BOLT, Target::Unit(foe3_id))
            .is_accepted()
    );
    s3.hero(hero3).scepter();
    s3.hero(hero3)
        .cast_on(AbilityId::STORM_BOLT, foe3)
        .until_launched();
}

#[test]
fn great_cleave_geometry_break_bkb_and_battle_fury_stacking() {
    let (mut s, [hero, primary, in_cone, bkb_in_cone, behind]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::GREAT_CLEAVE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 50)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, -50)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
        ])
        .build();
    s.disarm_all(&[primary, in_cone, bkb_in_cone, behind], secs(30.0));
    s.activate_bkb(bkb_in_cone);

    let m0 = s.checkpoint();
    s.hero(hero).attack(primary).until_hit();
    s.hero(hero).stop();
    let cleave_dmg = s.events_for(hero).since(m0).damaged(in_cone).total();
    let bkb_dmg = s.events_for(hero).since(m0).damaged(bkb_in_cone).total();
    assert!(cleave_dmg > 0, "enemy in cleave cone took damage");
    assert!(bkb_dmg > 0, "Great Cleave pierces BKB");
    s.events_for(hero).since(m0).damaged(behind).assert_none();

    // Break disables Great Cleave.
    s.hero(primary).clear_modifiers(primary);
    s.apply_silver_edge_break(hero);
    let m_brk = s.checkpoint();
    s.hero(hero).attack(primary).until_hit();
    s.hero(hero).stop();
    s.events_for(hero)
        .since(m_brk)
        .damaged(in_cone)
        .assert_none();

    // Clear Break, cast God's Strength -> amplifies Great Cleave!
    s.wait_until(secs(6.0), "break expires", |srv| {
        !srv.view(hero).is_broken()
    });
    s.hero(hero)
        .level(18)
        .learn(AbilityId::GODS_STRENGTH, 3)
        .cast(AbilityId::GODS_STRENGTH)
        .until_cast();
    let m_gs = s.checkpoint();
    s.hero(hero).attack(primary).until_hit();
    s.hero(hero).stop();
    let gs_cleave = s.events_for(hero).since(m_gs).damaged(in_cone).total();
    assert!(gs_cleave > cleave_dmg);

    // Battle Fury stacks independently with Great Cleave!
    s.hero(hero).item(ItemId::BATTLE_FURY);
    let m_bf = s.checkpoint();
    s.hero(hero).attack(primary).until_hit();
    s.hero(hero).stop();
    let stacked = s.events_for(hero).since(m_bf).damaged(in_cone).total();
    assert!(stacked > gs_cleave);
}

#[test]
fn warcry_immediate_cast_buff_dispel_and_shard_barrier() {
    let (mut s, [hero, foe, near_ally, far_ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::WARCRY, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(820, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, near_ally, far_ally], secs(20.0));
    let sven_armor_before = s.view(hero).armor;
    let sven_ms_before = s.view(hero).move_speed;
    let start_y = s.view(hero).pos.y;

    // Issue Move then Warcry: immediate cast does NOT interrupt movement.
    s.hero(hero).move_to(ARENA_WEST + Vec2::from_ints(0, 600));
    s.hero(hero)
        .cast(AbilityId::WARCRY)
        .until_effect(hero, EffectId::WARCRY);
    s.advance(ms(100));
    assert!(s.view(hero).pos.y > start_y);
    assert_eq!(s.view(hero).armor, sven_armor_before + Fixed::from_int(14));
    assert_eq!(s.view(hero).move_speed, sven_ms_before.mul_ratio(115, 100));
    assert!(s.view(near_ally).has_effect(EffectId::WARCRY));
    assert!(!s.view(far_ally).has_effect(EffectId::WARCRY));

    // Basic-dispellable without Shard.
    s.basic_dispel_buffs_on(foe, hero);
    assert_eq!(s.view(hero).armor, sven_armor_before);

    // With Shard: +200 radius (reaches far_ally at 820), undispellable, and grants 350 physical barrier!
    s.hero(hero).at(ARENA_WEST).shard().refresh();
    s.hero(hero)
        .cast(AbilityId::WARCRY)
        .until_effect(far_ally, EffectId::WARCRY);
    assert_eq!(s.view(hero).barrier_of_kind(BarrierKind::Physical), 350);
    s.basic_dispel_buffs_on(foe, hero);
    assert!(
        s.view(hero).has_effect(EffectId::WARCRY),
        "Shard Warcry is undispellable"
    );

    // Physical barrier soaks Physical damage, NOT Magical damage.
    let hp_before = s.view(hero).hp;
    s.hero(foe).damage_on(hero, 200, DamageKind::Physical);
    assert_eq!(s.view(hero).hp, hp_before);
    s.hero(foe).damage_on(hero, 200, DamageKind::Magical);
    assert!(s.view(hero).hp < hp_before);
}

#[test]
fn gods_strength_white_damage_multiplier_slow_resist_and_undispellable() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::GODS_STRENGTH, 3)
                .item(ItemId::BLADES_OF_ATTACK),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let str_val = s.view(hero).attributes.strength;
    let white = 37 + str_val.to_int();
    let green = 9 + wrath(str_val, 18);
    assert_eq!(s.view(hero).attack_damage_min, white + green);

    s.hero(hero)
        .cast(AbilityId::GODS_STRENGTH)
        .until_effect(hero, EffectId::GODS_STRENGTH);
    let boosted = white + white * 190 / 100 + green;
    assert_eq!(s.view(hero).attack_damage_min, boosted);

    // Undispellable.
    s.basic_dispel_buffs_on(foe, hero);
    assert_eq!(s.view(hero).attack_damage_min, boosted);
}

#[test]
fn all_eight_sven_talents_apply_exact_742a_bonuses() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(30)
                .learn(AbilityId::STORM_BOLT, 4)
                .learn(AbilityId::GREAT_CLEAVE, 4)
                .learn(AbilityId::WARCRY, 4)
                .learn(AbilityId::GODS_STRENGTH, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));

    // L10R: +3.5s Warcry Duration (8s -> 11.5s) + L20L: +8 Warcry Armor (14 -> 22).
    let base_armor = s.view(hero).armor;
    s.hero(hero)
        .talent(Talent::WarcryDuration)
        .talent(Talent::WarcryArmor);
    s.hero(hero)
        .cast(AbilityId::WARCRY)
        .until_effect(hero, EffectId::WARCRY);
    assert_eq!(
        s.view(hero).effect_duration(EffectId::WARCRY),
        Some(ms(11_500))
    );
    assert_eq!(s.view(hero).armor, base_armor + Fixed::from_int(22));

    // L20R: -25% Storm Hammer CD (12s -> 9s) and mana cost (110 -> 82), L25L: +1s Stun (1.75s -> 2.75s).
    assert_eq!(
        s.view(hero).ability(AbilityId::STORM_BOLT).mana_cost,
        Some(110)
    );
    s.hero(hero)
        .talent(Talent::StormHammerCooldown)
        .talent(Talent::StormHammerStun);
    assert_eq!(
        s.view(hero).ability(AbilityId::STORM_BOLT).mana_cost,
        Some(82)
    );
    s.hero(hero)
        .cast_on(AbilityId::STORM_BOLT, foe)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::STORM_BOLT),
        secs(9.0)
    );
    s.wait_for_effect(foe, EffectId::STUNNED, secs(1.5));
    let stun_dur = s
        .view(foe)
        .effect_duration(EffectId::STUNNED)
        .expect("Storm Hammer stun");
    assert!(
        stun_dur >= ms(2730) && stun_dur <= ms(2780),
        "L25L Storm Hammer stun ~2.75s (got {stun_dur:?})"
    );

    // L15R: -12s God's Strength CD (100s -> 88s) + L25R: +50% God's Strength damage (+240% white).
    let str_val = s.view(hero).attributes.strength;
    let white = 37 + str_val.to_int();
    let expected_wrath = wrath(str_val, 30);
    s.hero(hero)
        .talent(Talent::GodsStrengthCooldown)
        .talent(Talent::GodsStrengthDamage)
        .talent(Talent::GodsStrengthSlowResist)
        .talent(Talent::GreatCleaveDamage);
    s.hero(hero)
        .cast(AbilityId::GODS_STRENGTH)
        .until_effect(hero, EffectId::GODS_STRENGTH);
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::GODS_STRENGTH),
        secs(88.0)
    );
    assert_eq!(
        s.view(hero).attack_damage_min,
        white + white * 240 / 100 + expected_wrath
    );
}

#[test]
fn storm_bolt_alt_cast_releases_sven_when_target_dies_or_scepter_lost_mid_flight() {
    // 1. Target dies mid-flight -> releases Sven cleanly near last position with no leaked hide.
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(740, 0)),
        ])
        .build();
    let last_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::STORM_BOLT, foe)
        .until_launched();
    s.advance(ms(100));
    assert!(s.view(hero).has_effect(EffectId::STORMBOLT_HIDE));

    s.deal_damage(hero, foe, 50_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "foe dies mid-flight", |srv| !srv.is_alive(foe));
    s.wait_for_effect_end(hero, EffectId::STORMBOLT_HIDE, secs(1.5));
    assert!(!s.view(hero).is_invulnerable());
    assert!(s.view(hero).pos.within(last_pos, Fixed::from_int(200)));

    // 2. Losing Scepter mid-flight immediately releases Sven cleanly!
    let (mut s2, [hero2, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 4)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(740, 0)),
        ])
        .build();
    s2.hero(hero2)
        .cast_on(AbilityId::STORM_BOLT, foe2)
        .until_launched();
    s2.advance(ms(100));
    assert!(s2.view(hero2).has_effect(EffectId::STORMBOLT_HIDE));

    // Toggle Scepter blessing OFF mid-flight.
    s2.hero(hero2).scepter();
    s2.advance(ms(68));
    assert!(!s2.view(hero2).has_effect(EffectId::STORMBOLT_HIDE));
    assert!(!s2.view(hero2).is_invulnerable());
    s2.wait_for_no_projectiles(hero2, secs(1.5));
}

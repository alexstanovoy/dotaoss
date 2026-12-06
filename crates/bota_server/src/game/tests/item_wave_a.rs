//! End-to-end tests for all 25 Item Wave A shop items (Tier 0 + Declarative Primitive P1).

use bota_core::{ModifierKind, item_by_key, rules};
use bota_proto::{
    DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemSlot, Order, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, full_mana, give_item_key as give_item, has_effect, order_for,
};
use crate::game::{Entity, Event, Hit, Modifier, wire_id};

/// The events of the next `ticks` ticks.
fn run(fx: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks).flat_map(|_| fx.world.step()).collect()
}

/// Every damage `events` tell of on `target`: what hit it, as which kind, for how much.
fn blows_on(events: &[Event], target: Entity) -> Vec<(Option<Inflictor>, DamageKind, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: hit,
                kind,
                amount,
                inflictor,
                ..
            } if hit == wire_id(target) => Some((inflictor, kind, amount)),
            _ => None,
        })
        .collect()
}

/// Whether two fixed-point values differ by no more than float rounding.
fn near(a: Fixed, b: Fixed) -> bool {
    (a - b).abs() <= Fixed::from_ratio(1, 1000)
}

fn use_item(fx: &mut HeroTestFixture, player_slot: u8, item_slot: u8, target: Target) {
    fx.use_item(player_slot, item_slot, target);
}

fn use_item_on(
    fx: &mut HeroTestFixture,
    player_slot: u8,
    item_slot: u8,
    target: crate::game::Entity,
) {
    fx.use_item_on(player_slot, item_slot, target);
}

#[test]
fn stout_shield_grants_melee_and_ranged_damage_block() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 300);
    give_item(&mut fx.world, fx.hero, 0, "item_stout_shield");
    let melee_block = fx.world.stats.get(fx.hero).unwrap().damage_block.unwrap();
    assert_eq!(melee_block.amount, 20);
    assert_eq!(melee_block.chance, bota_core::Odds::percent(50));

    let ranged = fx.spawn_seated(2, Team::Radiant, HeroId::LION, (0, 200));
    give_item(&mut fx.world, ranged, 0, "item_stout_shield");
    let ranged_block = fx.world.stats.get(ranged).unwrap().damage_block.unwrap();
    assert_eq!(ranged_block.amount, 8);
}

#[test]
fn orb_of_corrosion_applies_armor_slow_and_heal_cut_on_attack() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 120);
    give_item(&mut fx.world, fx.hero, 0, "item_orb_of_corrosion");
    let armor_before = fx.world.stats.get(fx.foe).unwrap().armor;
    let ms_before = fx.world.stats.get(fx.foe).unwrap().move_speed;
    let foe = fx.foe;
    fx.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(foe)),
        },
    );
    fx.step(30);
    assert!(
        has_effect(&fx.world, fx.foe, EffectId(171)),
        "Orb of Corrosion debuff should land on attack"
    );
    let stats_after = fx.world.stats.get(fx.foe).unwrap();
    // corruption_armor -2, slow_melee -8% (Sven is melee), heal_reduction 18%.
    assert_eq!(stats_after.armor, armor_before - Fixed::from_int(2));
    assert!(
        near(
            stats_after.move_speed,
            ms_before * Fixed::from_ratio(92, 100)
        ),
        "slowed to 92%: {:?} of {ms_before:?}",
        stats_after.move_speed
    );
    assert_eq!(stats_after.restoration_bp, rules::NOMINAL_BP - 1800);
}

#[test]
fn satanic_active_dispels_self_and_grants_unholy_lifesteal() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 300);
    give_item(&mut fx.world, fx.hero, 0, "item_satanic");
    // Apply a basic-dispellable debuff (Rooted).
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Rooted, fx.foe, 150);
    fx.world.refresh_stats();
    assert!(fx.world.rooted(fx.hero));
    let ls_before = fx.world.stats.get(fx.hero).unwrap().lifesteal_pct;
    assert_eq!(ls_before, 25);

    use_item(&mut fx, 0, 0, Target::None);
    assert!(
        !fx.world.rooted(fx.hero),
        "Satanic active must basic-dispel self"
    );
    assert!(has_effect(&fx.world, fx.hero, EffectId(172)));
    let ls_after = fx.world.stats.get(fx.hero).unwrap().lifesteal_pct;
    assert_eq!(ls_after, 25 + 145);
}

#[test]
fn refresher_orb_resets_abilities_and_keeps_item_cooldowns() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 300);
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    give_item(&mut fx.world, fx.hero, 0, "item_refresher");
    give_item(&mut fx.world, fx.hero, 1, "item_satanic");
    full_mana(&mut fx.world, fx.hero);
    // Give extra mana so 325 mana cost is affordable.
    fx.world.mana.get_mut(fx.hero).unwrap().mana = Fixed::from_int(500);
    // Put an ability and Satanic on cooldown.
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[0].cooldown = 200;
    let satanic_cooldown = 300;
    fx.world.inventory.get_mut(fx.hero).unwrap().slots[1]
        .as_mut()
        .unwrap()
        .cooldown = satanic_cooldown;

    use_item(&mut fx, 0, 0, Target::None);
    assert_eq!(
        fx.world.abilities.get(fx.hero).unwrap().slots[0].cooldown,
        0,
        "Refresher resets ability cooldowns"
    );
    assert_eq!(
        fx.world.inventory.get(fx.hero).unwrap().slots[1]
            .unwrap()
            .cooldown,
        satanic_cooldown - 1,
        "Satanic cooldown ticks down normally when Refresher Orb is used"
    );
    let ref_cd = fx.world.inventory.get(fx.hero).unwrap().slots[0]
        .unwrap()
        .cooldown;
    assert_eq!(
        ref_cd,
        180 * 30,
        "Refresher Orb must start its own 180s cooldown"
    );
}

#[test]
fn black_king_bar_dispels_grants_immunity_magic_resist_and_decays_9_8_7s() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 300);
    give_item(&mut fx.world, fx.hero, 0, "item_black_king_bar");
    fx.world.mana.get_mut(fx.hero).unwrap().mana = Fixed::from_int(500);
    let mr_before = fx.world.stats.get(fx.hero).unwrap().magic_resist_bp;

    // Apply dispellable debuff before first BKB activation.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Rooted, fx.foe, 150);
    use_item(&mut fx, 0, 0, Target::None);
    assert!(!fx.world.rooted(fx.hero), "BKB basic-dispels self");
    let st = fx.world.stats.get(fx.hero).unwrap();
    assert!(st.spell_immune, "BKB grants debuff immunity");
    // Pudge keeps 25% base plus 0.125% per intelligence (16): 27%. BKB multiplies what is left
    // of the resistance by 0.4: 1 - 0.73 * 0.4.
    assert_eq!(mr_before, 2700, "a hero's magic resistance");
    assert_eq!(
        st.magic_resist_bp, 7080,
        "BKB grants +60% magic resistance multiplicatively"
    );

    let first_ticks = fx
        .world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .active()
        .find(|m| m.kind.effect_id() == EffectId(173))
        .and_then(|m| m.ticks_left)
        .unwrap();
    assert_eq!(first_ticks, 9 * rules::TICKS_PER_SECOND);

    // Clear cooldown & active buff, use second time -> 8s.
    fx.world.modifiers.get_mut(fx.hero).unwrap().0.clear();
    super::support::clear_item_cooldown(&mut fx.world, fx.hero, 0);
    use_item(&mut fx, 0, 0, Target::None);
    let second_ticks = fx
        .world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .active()
        .find(|m| m.kind.effect_id() == EffectId(173))
        .and_then(|m| m.ticks_left)
        .unwrap();
    assert_eq!(second_ticks, 8 * rules::TICKS_PER_SECOND);

    // Third use -> 7s.
    fx.world.modifiers.get_mut(fx.hero).unwrap().0.clear();
    super::support::clear_item_cooldown(&mut fx.world, fx.hero, 0);
    use_item(&mut fx, 0, 0, Target::None);
    let third_ticks = fx
        .world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .active()
        .find(|m| m.kind.effect_id() == EffectId(173))
        .and_then(|m| m.ticks_left)
        .unwrap();
    assert_eq!(third_ticks, 7 * rules::TICKS_PER_SECOND);
}

#[test]
fn blade_mail_reflects_damage_with_no_infinite_loop_when_both_active() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 120);
    give_item(&mut fx.world, fx.hero, 0, "item_blade_mail");
    give_item(&mut fx.world, fx.foe, 0, "item_blade_mail");
    full_mana(&mut fx.world, fx.hero);
    full_mana(&mut fx.world, fx.foe);

    // Activate Blade Mail on BOTH heroes.
    use_item(&mut fx, 0, 0, Target::None);
    use_item(&mut fx, 1, 0, Target::None);
    assert!(has_effect(&fx.world, fx.hero, EffectId(174)));
    assert!(has_effect(&fx.world, fx.foe, EffectId(174)));

    // Hero deals 200 Pure spell damage to Foe.
    fx.world.hits.push_back(Hit::spell(
        Some(fx.hero),
        None,
        fx.foe,
        200,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    let events = run(&mut fx, 2);

    // Foe took 200 Pure; Hero took 85% of 200 = 170 Pure reflected ONCE (no infinite loop!).
    let on_foe: Vec<_> = blows_on(&events, fx.foe)
        .iter()
        .map(|b| (b.1, b.2))
        .collect();
    assert_eq!(on_foe, [(DamageKind::Pure, 200)]);
    let on_hero: Vec<_> = blows_on(&events, fx.hero)
        .iter()
        .map(|b| (b.1, b.2))
        .collect();
    assert_eq!(
        on_hero,
        [(DamageKind::Pure, 170)],
        "hero takes the 85% reflected once"
    );
}

#[test]
fn reactive_magical_damage_triggers_neither_blade_mail_nor_spell_lifesteal() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 120);
    give_item(&mut fx.world, fx.hero, 0, "item_blade_mail");
    give_item(&mut fx.world, fx.foe, 0, "item_blade_mail");
    give_item(&mut fx.world, fx.foe, 1, "item_bloodstone");
    full_mana(&mut fx.world, fx.hero);
    full_mana(&mut fx.world, fx.foe);
    use_item(&mut fx, 0, 0, Target::None);
    use_item(&mut fx, 1, 0, Target::None);
    fx.world.health.get_mut(fx.foe).unwrap().hp = Fixed::from_int(300);
    let source_before = fx.hp(fx.foe);
    fx.world.hits.push_back(
        Hit::spell(
            Some(fx.foe),
            None,
            fx.hero,
            200,
            DamageKind::Magical,
            rules::NOMINAL_BP,
        )
        .with_reactive(),
    );
    let events = run(&mut fx, 2);
    // 200 Magical through Sven’s 27% resistance, with 8% Bloodstone vulnerability.
    assert_eq!(
        super::hero_harness::damage_from(&events, fx.foe, fx.hero, None),
        Some(158)
    );
    assert!((fx.hp(fx.foe) - source_before).to_int().abs() <= 1);
}

#[test]
fn bloodstone_aura_amplifies_spell_damage_and_active_boosts_spell_lifesteal() {
    let mut fx = HeroTestFixture::new(HeroId::LION, 400);
    give_item(&mut fx.world, fx.hero, 0, "item_bloodstone");
    fx.step(2);
    assert!(
        has_effect(&fx.world, fx.foe, EffectId(176)),
        "Bloodstone enemy aura should apply within 1200 radius"
    );
    assert_eq!(fx.world.stats.get(fx.foe).unwrap().spell_amp_taken_pct, 8);
    assert_eq!(fx.world.stats.get(fx.hero).unwrap().spell_lifesteal_pct, 20);

    use_item(&mut fx, 0, 0, Target::None);
    assert!(has_effect(&fx.world, fx.hero, EffectId(175)));
    // Bloodpact raises Bloodstone's spell lifesteal to 70% in all; it once added 70 to the 20.
    assert_eq!(fx.world.stats.get(fx.hero).unwrap().spell_lifesteal_pct, 70);
}

#[test]
fn ristuls_devotion_grants_full_aura_and_supersedes_vladmir() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 500);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::LION, (200, 0));
    give_item(&mut fx.world, fx.hero, 0, "item_ristuls_devotion");
    give_item(&mut fx.world, ally, 0, "item_vladmir");
    fx.step(2);

    assert!(has_effect(&fx.world, ally, EffectId(177)));
    let st = fx.world.stats.get(ally).unwrap();
    // Only Ristul's 20% lifesteal (not 20 + 20 from Vladmir) + 18% spell lifesteal.
    assert_eq!(st.lifesteal_pct, 20);
    assert_eq!(st.spell_lifesteal_pct, 18);
}

#[test]
fn veil_of_discord_aoe_debuff_amplifies_incoming_spell_damage() {
    let mut fx = HeroTestFixture::new(HeroId::LION, 400);
    give_item(&mut fx.world, fx.hero, 0, "item_veil_of_discord");
    full_mana(&mut fx.world, fx.hero);
    use_item(&mut fx, 0, 0, Target::None);
    assert!(has_effect(&fx.world, fx.foe, EffectId(178)));
    assert_eq!(fx.world.stats.get(fx.foe).unwrap().spell_amp_taken_pct, 8);

    fx.world.hits.push_back(Hit::spell(
        Some(fx.hero),
        None,
        fx.foe,
        100,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    let events = run(&mut fx, 1);
    let on_foe: Vec<_> = blows_on(&events, fx.foe)
        .iter()
        .map(|b| (b.1, b.2))
        .collect();
    assert_eq!(
        on_foe,
        [(DamageKind::Pure, 108)],
        "Veil +8% amplifies 100 Pure spell damage to 108"
    );
}

#[test]
fn mask_of_madness_silences_self_and_grants_berserk_stats() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    give_item(&mut fx.world, fx.hero, 0, "item_mask_of_madness");
    full_mana(&mut fx.world, fx.hero);
    let as_before = fx.world.stats.get(fx.hero).unwrap().attack_speed;
    let armor_before = fx.world.stats.get(fx.hero).unwrap().armor;

    use_item(&mut fx, 0, 0, Target::None);
    assert!(
        fx.world.silenced(fx.hero),
        "Mask of Madness silences its user"
    );
    let st = fx.world.stats.get(fx.hero).unwrap();
    assert_eq!(st.attack_speed - as_before, Fixed::from_int(100));
    assert_eq!(armor_before - st.armor, Fixed::from_int(7));
}

#[test]
fn crimson_guard_grants_max_hp_scaled_damage_block_and_lockout() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 500);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (200, 0));
    give_item(&mut fx.world, fx.hero, 0, "item_crimson_guard");
    full_mana(&mut fx.world, fx.hero);
    let caster_max_hp = fx.max_hp(fx.hero).to_int();

    use_item(&mut fx, 0, 0, Target::None);
    assert!(has_effect(&fx.world, ally, EffectId(180)));
    assert!(
        has_effect(&fx.world, ally, EffectId(181)),
        "lockout modifier applied"
    );
    // block_damage_active 70 plus max_hp_pct 2 of Sven's maximum health.
    let blocked = 70 + caster_max_hp * 2 / 100;
    let mut attack = Hit::spell(
        Some(fx.foe),
        None,
        ally,
        200 + blocked,
        DamageKind::Physical,
        rules::NOMINAL_BP,
    );
    attack.attack = true;
    attack.spell = false;
    fx.world.hits.push_back(attack);
    let events = run(&mut fx, 1);
    // What is left of 200 meets the ally's 13 / 6 armor plus the aura's 2: a 0.8 multiplier.
    let on_ally: Vec<_> = blows_on(&events, ally).iter().map(|b| (b.1, b.2)).collect();
    assert_eq!(on_ally, [(DamageKind::Physical, 160)]);
}

#[test]
fn crimson_guard_guards_heroes_but_no_creep_or_summon_in_its_radius() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 500);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (200, 0));
    let near = fx.world.pos(fx.hero).expect("standing") + Vec2::from_ints(0, 150);
    let creep = fx
        .world
        .spawn_unit(&bota_core::MELEE_CREEP, Team::Radiant, near);
    let summon = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        near + Vec2::from_ints(0, 100),
    );
    let owner = *fx.world.owner.get(fx.hero).expect("a seat");
    fx.world.owner.insert(summon, owner);
    fx.world.settle();
    for unit in [creep, summon] {
        fx.world.fill_pools(unit);
        assert!(fx.world.alive(unit));
    }
    give_item(&mut fx.world, fx.hero, 0, "item_crimson_guard");
    full_mana(&mut fx.world, fx.hero);

    use_item(&mut fx, 0, 0, Target::None);
    assert!(has_effect(&fx.world, ally, EffectId(180)));
    assert!(!has_effect(&fx.world, creep, EffectId(180)), "a creep");
    assert!(!has_effect(&fx.world, summon, EffectId(180)), "a summon");
}

#[test]
fn pavise_grants_physical_barrier_to_ally() {
    let mut fx = HeroTestFixture::new(HeroId::LION, 500);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    give_item(&mut fx.world, fx.hero, 0, "item_pavise");
    full_mana(&mut fx.world, fx.hero);

    use_item(&mut fx, 0, 0, Target::Unit(wire_id(ally)));
    assert!(has_effect(&fx.world, ally, EffectId(182)));

    let hp_before = fx.hp(ally);
    fx.world.hits.push_back(Hit::spell(
        Some(fx.foe),
        None,
        ally,
        150,
        DamageKind::Physical,
        rules::NOMINAL_BP,
    ));
    fx.step(1);
    assert_eq!(
        fx.hp(ally).to_int(),
        hp_before.to_int(),
        "Pavise 250 physical barrier absorbs 150 physical damage"
    );
}

#[test]
fn solar_crest_grants_full_buff_to_ally_and_half_efficacy_on_self() {
    let mut fx = HeroTestFixture::new(HeroId::LION, 500);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    give_item(&mut fx.world, fx.hero, 0, "item_solar_crest");
    full_mana(&mut fx.world, fx.hero);
    let ally_as_before = fx.world.stats.get(ally).unwrap().attack_speed;

    use_item(&mut fx, 0, 0, Target::Unit(wire_id(ally)));
    assert!(has_effect(&fx.world, ally, EffectId(183)));
    assert_eq!(
        fx.world.stats.get(ally).unwrap().attack_speed - ally_as_before,
        Fixed::from_int(60)
    );

    // Reset cooldown & cast on self -> 50% efficacy (+30 AS).
    super::support::clear_item_cooldown(&mut fx.world, fx.hero, 0);
    full_mana(&mut fx.world, fx.hero);
    let self_as_before = fx.world.stats.get(fx.hero).unwrap().attack_speed;
    let hero = fx.hero;
    use_item_on(&mut fx, 0, 0, hero);
    assert_eq!(
        fx.world.stats.get(fx.hero).unwrap().attack_speed - self_as_before,
        Fixed::from_int(30)
    );
}

#[test]
fn heavens_halberd_disarms_enemy_and_requires_strong_dispel() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 300);
    give_item(&mut fx.world, fx.hero, 0, "item_heavens_halberd");
    full_mana(&mut fx.world, fx.hero);

    let foe = fx.foe;
    use_item_on(&mut fx, 0, 0, foe);
    assert!(fx.world.disarmed(fx.foe));
    assert!(has_effect(&fx.world, fx.foe, EffectId(184)));

    // Basic dispel does NOT remove Halberd disarm; Strong dispel DOES.
    fx.world.dispel(
        fx.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert!(
        fx.world.disarmed(fx.foe),
        "Halberd disarm survives basic dispel"
    );
    fx.world.dispel(
        fx.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Strong,
    );
    assert!(
        !fx.world.disarmed(fx.foe),
        "Halberd disarm removed by strong dispel"
    );
}

#[test]
fn skypiercer_disarms_enemy_and_accelerates_cooldown_near_enemy_hero() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 300);
    give_item(&mut fx.world, fx.hero, 0, "item_skypiercer");
    full_mana(&mut fx.world, fx.hero);

    let foe = fx.foe;
    use_item_on(&mut fx, 0, 0, foe);
    assert!(fx.world.disarmed(fx.foe));
    let cd_start = fx.world.inventory.get(fx.hero).unwrap().slots[0]
        .unwrap()
        .cooldown;
    // Enemy hero is within 500 units -> +125% cooldown speed (2.25x).
    fx.step(40);
    let cd_after = fx.world.inventory.get(fx.hero).unwrap().slots[0]
        .unwrap()
        .cooldown;
    let ticked = cd_start - cd_after;
    assert_eq!(ticked, 90, "40 ticks at 2.25x reduce the cooldown by 90");
}

#[test]
fn skypiercer_clocks_accelerate_with_a_nearby_hero_in_fog() {
    use super::hero_harness::spawn_seated;
    use crate::game::World;

    let mut world = World::on_map(bota_core::map_of(bota_core::DOTA_ID));
    let low = Vec2::from_ints(7906, 10338);
    let high = Vec2::from_ints(8192, 10624);
    let hero = spawn_seated(&mut world, 0, Team::Radiant, HeroId::SVEN, low);
    let foe = spawn_seated(&mut world, 1, Team::Dire, HeroId::PUDGE, high);
    let item = item_by_key("item_skypiercer").unwrap();
    give_item(&mut world, hero, 0, "item_skypiercer");
    world.settle();
    assert!(low.within(high, rules::units(500)));
    assert!(!world.stats.get(foe).unwrap().hides);
    assert!(world.view(Team::Radiant).unit(wire_id(foe)).is_none());

    world.start_item_cooldown(hero, item, 100);
    world.step();

    // Dota 7.42a: Skypiercer Riposte detects non-invisible enemy heroes in fog of war,
    // advancing cooldowns at 2.25x speed (2 ticks on the first step: 100 -> 98).
    let wait_key = bota_core::item_wait_key(item);
    assert_eq!(world.item_clocks_of(hero), &[(wait_key, 98)]);
    assert_eq!(
        world.inventory.get(hero).unwrap().slots[0]
            .unwrap()
            .cooldown,
        98
    );
}

#[test]
fn rod_of_atos_launches_tracking_projectile_that_roots_enemy() {
    let mut fx = HeroTestFixture::new(HeroId::LION, 500);
    give_item(&mut fx.world, fx.hero, 0, "item_rod_of_atos");
    full_mana(&mut fx.world, fx.hero);
    let atos_def = bota_core::item_def(bota_core::item_by_key("item_rod_of_atos").expect("atos"))
        .expect("atos def");
    assert!(
        matches!(
            atos_def.effect,
            bota_core::UseSpec::TargetEffect(spec) if spec.projectile_speed == Some(1900)
        ),
        "Rod of Atos projectile speed must be 1900 (L2)"
    );

    let foe = fx.foe;
    use_item_on(&mut fx, 0, 0, foe);
    assert!(!fx.world.rooted(fx.foe), "projectile still in flight");
    fx.step(20);
    assert!(
        fx.world.rooted(fx.foe),
        "Atos projectile roots target on impact"
    );
    assert!(has_effect(&fx.world, fx.foe, EffectId(185)));
}

#[test]
fn gungir_gleipnir_aoe_roots_enemies_with_widened_radius() {
    let mut fx = HeroTestFixture::new(HeroId::LION, 600);
    give_item(&mut fx.world, fx.hero, 0, "item_gungir");
    full_mana(&mut fx.world, fx.hero);
    // Gleipnir has base radius 340 + its own 60 aoe_bonus = 400.
    // Aim 370 units from foe (outside 340, inside 400!).
    let aim_point = fx.mid + Vec2::from_ints(230, 0);
    use_item(&mut fx, 0, 0, Target::Pos(aim_point));
    fx.step(25);
    assert!(
        fx.world.rooted(fx.foe),
        "Gleipnir AoE (340 + 60 = 400) should root enemy 370 units from center"
    );
}

#[test]
fn sheepstick_hexes_hero_and_instantly_destroys_illusions() {
    let mut fx = HeroTestFixture::new(HeroId::LION, 400);
    give_item(&mut fx.world, fx.hero, 0, "item_sheepstick");
    full_mana(&mut fx.world, fx.hero);

    let foe = fx.foe;
    use_item_on(&mut fx, 0, 0, foe);
    assert!(has_effect(&fx.world, fx.foe, EffectId(186)));
    assert!(fx.world.silenced(fx.foe));
    assert!(fx.world.disarmed(fx.foe));
    assert!(fx.world.muted(fx.foe));
    assert_eq!(
        fx.world.stats.get(fx.foe).unwrap().move_speed,
        Fixed::from_int(140)
    );

    // Cast on an enemy illusion -> destroys it immediately!
    let illu = fx.spawn_seated(3, Team::Dire, HeroId::SVEN, (300, 0));
    super::support::put_from(&mut fx.world, illu, ModifierKind::Illusion, fx.foe, 600);
    super::support::clear_item_cooldown(&mut fx.world, fx.hero, 0);
    full_mana(&mut fx.world, fx.hero);
    use_item(&mut fx, 0, 0, Target::Unit(wire_id(illu)));
    fx.step(1);
    assert!(
        !fx.world.alive(illu),
        "Scythe of Vyse must destroy illusions"
    );
}

#[test]
fn abyssal_blade_overwhelm_pierces_bkb_and_stuns() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 120);
    give_item(&mut fx.world, fx.hero, 0, "item_abyssal_blade");
    give_item(&mut fx.world, fx.foe, 0, "item_black_king_bar");
    full_mana(&mut fx.world, fx.hero);
    full_mana(&mut fx.world, fx.foe);

    // Foe activates BKB.
    use_item(&mut fx, 1, 0, Target::None);
    assert!(fx.world.stats.get(fx.foe).unwrap().spell_immune);

    let hp_before = fx.hp(fx.foe);
    let foe = fx.foe;
    use_item_on(&mut fx, 0, 0, foe);
    fx.step(1);
    assert!(
        fx.world.held(fx.foe),
        "Abyssal Blade Overwhelm must pierce BKB and stun"
    );
    assert!(has_effect(&fx.world, fx.foe, EffectId(187)));
    assert_eq!(fx.hp(fx.foe), hp_before, "7.42a: Overwhelm deals 0 damage");
}

#[test]
fn orchid_silences_and_bursts_30pct_damage_at_expiry() {
    let mut fx = HeroTestFixture::new(HeroId::LION, 400);
    give_item(&mut fx.world, fx.hero, 0, "item_orchid");
    full_mana(&mut fx.world, fx.hero);

    for unit in [fx.hero, fx.foe] {
        fx.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
        );
    }
    let foe = fx.foe;
    use_item_on(&mut fx, 0, 0, foe);
    assert!(fx.world.silenced(fx.foe));
    assert!(has_effect(&fx.world, fx.foe, EffectId(188)));

    // Deal 400 Pure damage during Soul Burn.
    fx.world.hits.push_back(Hit::spell(
        Some(fx.hero),
        None,
        fx.foe,
        400,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    fx.step(1);
    // Advance past 5.0s duration (150 ticks).
    let damage = fx.step_hits_of(
        152,
        fx.foe,
        bota_proto::Inflictor::Item(item_by_key("item_orchid").unwrap()),
    );
    assert!(!fx.world.silenced(fx.foe));
    // Soul Burn deals 30% of 400 through 27% resistance.
    assert_eq!(damage, [88]);
}

#[test]
fn bloodthorn_grants_true_strike_and_bonus_magic_without_amplifying_spell_damage() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 120);
    give_item(&mut fx.world, fx.hero, 0, "item_bloodthorn");
    give_item(&mut fx.world, fx.foe, 0, "item_butterfly");
    full_mana(&mut fx.world, fx.hero);

    let foe = fx.foe;
    use_item_on(&mut fx, 0, 0, foe);
    assert!(fx.world.silenced(fx.foe));
    let st = fx.world.stats.get(fx.foe).unwrap();
    assert!(
        !st.true_strike_taken,
        "the target has no global True Strike debuff"
    );
    assert_eq!(st.spell_amp_taken_pct, 0);
    assert_eq!(st.attack_proc_hero_magic, 50);

    // Attack foe with Butterfly evasion -> must hit (True Strike) and deal bonus magic damage.
    let foe = fx.foe;
    fx.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(foe)),
        },
    );
    let events = run(&mut fx, 20);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event.kind(), EventKind::Missed { .. })),
        "True Strike beats Butterfly's evasion"
    );
    assert!(fx.hp(fx.foe) < fx.max_hp(fx.foe));
    // Bloodthorn’s 50 Magical attack rider through 27% resistance.
    let magic: Vec<_> = blows_on(&events, fx.foe)
        .iter()
        .filter_map(|&(_, kind, amount)| (kind == DamageKind::Magical).then_some(amount))
        .collect();
    assert_eq!(magic, [37]);
}

#[test]
fn ethereal_blade_enemy_applies_ethereal_slow_nuke_and_ally_is_safe() {
    let mut fx = HeroTestFixture::new(HeroId::LION, 400);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    give_item(&mut fx.world, fx.hero, 0, "item_ethereal_blade");
    full_mana(&mut fx.world, fx.hero);

    let foe = fx.foe;
    use_item_on(&mut fx, 0, 0, foe);
    let damage = fx.step_hits_of(
        20,
        fx.foe,
        bota_proto::Inflictor::Item(item_by_key("item_ethereal_blade").unwrap()),
    );
    assert!(fx.world.stats.get(fx.foe).unwrap().ethereal);
    assert!(has_effect(&fx.world, fx.foe, EffectId(190)));
    // 50 base + 1× Lion’s total attributes (18 + 18 + 19, plus 25 each from the
    // item), with 30% vulnerability through Pudge’s 27% resistance.
    assert_eq!(damage, [171]);

    // Reset cooldown & cast on ally -> Ethereal with no damage.
    super::support::clear_item_cooldown(&mut fx.world, fx.hero, 0);
    full_mana(&mut fx.world, fx.hero);
    use_item(&mut fx, 0, 0, Target::Unit(wire_id(ally)));
    let events = run(&mut fx, 15);
    assert!(fx.world.stats.get(ally).unwrap().ethereal);
    assert!(
        blows_on(&events, ally).is_empty(),
        "ally cast deals no damage"
    );
}

#[test]
fn nullifier_projectile_continuously_dispels_ghost_form_and_buffs() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    give_item(&mut fx.world, fx.hero, 0, "item_nullifier");
    give_item(&mut fx.world, fx.foe, 0, "item_ghost");

    // Foe activates Ghost Scepter.
    use_item(&mut fx, 1, 0, Target::None);
    assert!(fx.world.stats.get(fx.foe).unwrap().ethereal);

    // Hero casts Nullifier -> projectile lands and strips Ghost Form immediately.
    let foe = fx.foe;
    use_item_on(&mut fx, 0, 0, foe);
    fx.step(15);
    assert!(has_effect(&fx.world, fx.foe, EffectId(191)));
    assert!(
        !fx.world.stats.get(fx.foe).unwrap().ethereal,
        "Nullifier strips Ghost Form"
    );

    // Re-applying a basic-dispellable buff while Nullified is stripped on the next pulse!
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(
            ModifierKind::Ethereal { pct: 40 },
            Some(fx.foe),
            Some(Inflictor::Item(item_by_key("item_ghost").unwrap())),
            Some(120),
        ),
    );
    fx.world.refresh_stats();
    assert!(fx.world.stats.get(fx.foe).unwrap().ethereal);
    fx.step(7);
    assert!(
        !fx.world.stats.get(fx.foe).unwrap().ethereal,
        "Nullifier continuously dispels newly applied buffs"
    );
}

#[test]
fn soul_ring_non_lethal_hp_cost_grants_temp_mana_and_removes_unspent_on_expiry() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    give_item(&mut fx.world, fx.hero, 0, "item_soul_ring");
    // Set HP low (50 < 170 cost) to verify non-lethal health cost.
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(50);
    fx.world.mana.get_mut(fx.hero).unwrap().mana = Fixed::from_int(100);

    use_item(&mut fx, 0, 0, Target::None);
    assert_eq!(
        fx.hp(fx.hero),
        Fixed::ONE,
        "Soul Ring HP cost must be non-lethal"
    );
    assert!(has_effect(&fx.world, fx.hero, EffectId(192)));
    let mp_after = fx.world.mana.get(fx.hero).unwrap().mana.to_int();
    assert_eq!(mp_after, 270, "Soul Ring grants +170 temp mana to 100");

    // Advance past 10s duration (300 ticks) without spending mana -> unspent 170 is removed!
    fx.step(305);
    assert!(!has_effect(&fx.world, fx.hero, EffectId(192)));
    let mp_expired = fx.world.mana.get(fx.hero).unwrap().mana.to_int();
    assert!(
        mp_expired < 150,
        "Unspent temp mana removed on expiry (plus ~10s regen), got {mp_expired}"
    );
}

#[test]
fn moon_shard_consumes_permanently_onto_self_or_ally_and_does_not_stack() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 500);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::LION, (200, 0));
    give_item(&mut fx.world, fx.hero, 0, "item_moon_shard");
    let as_with_carried = fx.world.stats.get(fx.hero).unwrap().attack_speed;

    // Consume on self: loses +140 carried AS, gains +60 permanent AS (net -80).
    let hero = fx.hero;
    use_item_on(&mut fx, 0, 0, hero);
    assert!(fx.world.upgrades_of(fx.hero).moon_shard);
    assert!(fx.world.inventory.get(fx.hero).unwrap().slots[0].is_none());
    assert_eq!(
        as_with_carried - fx.world.stats.get(fx.hero).unwrap().attack_speed,
        Fixed::from_int(80)
    );

    // Consuming a second Moon Shard on self fails (item not spent).
    give_item(&mut fx.world, fx.hero, 0, "item_moon_shard");
    order_for(
        &mut fx.world,
        0,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(fx.hero)),
        },
    );
    assert!(
        fx.world.inventory.get(fx.hero).unwrap().slots[0].is_some(),
        "Second Moon Shard cannot be consumed on a hero that already has it"
    );

    // Consuming that same Moon Shard on an ally succeeds!
    let ally_as_before = fx.world.stats.get(ally).unwrap().attack_speed;
    use_item(&mut fx, 0, 0, Target::Unit(wire_id(ally)));
    assert!(fx.world.upgrades_of(ally).moon_shard);
    assert!(fx.world.inventory.get(fx.hero).unwrap().slots[0].is_none());
    assert_eq!(
        fx.world.stats.get(ally).unwrap().attack_speed - ally_as_before,
        Fixed::from_int(60)
    );
}

/// What `hero`, standing at 300 health beside a foe 120 away, mends in two ticks after its
/// spell blow of 200 `kind` damage on the foe, carrying a Voodoo Mask or not.
fn spell_blow_mends(hero: HeroId, kind: DamageKind, mask: bool) -> Fixed {
    let mut fx = HeroTestFixture::new(hero, 120);
    if mask {
        give_item(&mut fx.world, fx.hero, 0, "item_voodoo_mask");
    }
    fx.step(1);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(300);
    let before = fx.hp(fx.hero);
    fx.world.hits.push_back(Hit::spell(
        Some(fx.hero),
        None,
        fx.foe,
        200,
        kind,
        rules::NOMINAL_BP,
    ));
    fx.step(2);
    fx.hp(fx.hero) - before
}

#[test]
fn a_voodoo_mask_mends_nothing_of_a_pure_spell_but_for_a_succubus() {
    // Build 6997: Tinker's pure Laser of 75 mends him nothing through a Voodoo Mask or a
    // Bloodstone, while Queen of Pain's Succubus lets the Mask's share of a pure Culling Blade
    // of 275 through (88 mended with it, 46 without). Magical spells pay the Mask as before.
    let lion = |kind, mask| spell_blow_mends(HeroId::LION, kind, mask);
    assert_eq!(
        lion(DamageKind::Pure, true),
        lion(DamageKind::Pure, false),
        "no mend of pure damage without a Succubus"
    );
    assert!(
        near(
            lion(DamageKind::Magical, true) - lion(DamageKind::Magical, false),
            Fixed::from_ratio(219, 10)
        ),
        "Voodoo Mask heals 15% of the exact 146 Magical loss"
    );
    let queen = |mask| spell_blow_mends(HeroId::QUEEN_OF_PAIN, DamageKind::Pure, mask);
    let (with, without) = (queen(true), queen(false));
    assert!(
        near(with - without, Fixed::from_int(30)),
        "15% of a pure 200 through the Mask"
    );
}

/// Compare the damage landed during the silence with its eventual magical burst.
fn soul_burn_burst(key: &str, recorded: i32) -> Vec<i32> {
    let mut fx = HeroTestFixture::new(HeroId::LION, 400);
    give_item(&mut fx.world, fx.hero, 0, key);
    full_mana(&mut fx.world, fx.hero);
    let foe = fx.foe;
    for unit in [fx.hero, foe] {
        fx.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(400)),
        );
    }
    use_item_on(&mut fx, 0, 0, foe);
    assert!(fx.world.silenced(foe));
    fx.world.hits.push_back(Hit::spell(
        Some(fx.hero),
        None,
        foe,
        recorded,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    let item = item_by_key(key).expect("catalogued");
    if key == "item_bloodthorn" {
        // The attack's magical rider carries the same item ID as the expiry hit.
        let mut rider = Hit::spell(
            Some(fx.hero),
            Some(bota_proto::Inflictor::Item(item)),
            foe,
            50,
            DamageKind::Magical,
            rules::NOMINAL_BP,
        );
        rider.spell = false;
        fx.world.hits.push_back(rider);
    }
    let mut landed = 0;
    for event in fx.world.step() {
        if let bota_proto::EventKind::Damaged { target, amount, .. } = event.kind()
            && target == wire_id(foe)
        {
            landed += amount;
        }
    }
    assert!(landed > 0, "the pure blow landed during the silence");
    let mut bursts = Vec::new();
    for _ in 0..160 {
        for event in fx.world.step() {
            if let bota_proto::EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Magical,
                inflictor: Some(bota_proto::Inflictor::Item(by)),
                ..
            } = event.kind()
                && target == wire_id(foe)
                && by == item
            {
                bursts.push(amount);
            }
        }
    }
    assert!(!fx.world.silenced(foe), "the silence is over");
    bursts
}

/// Orchid's end burst is exactly 30% of what was dealt during the silence, as magic damage;
/// the old `>= 60` check let a 20% burst pass.
#[test]
fn orchid_end_burst_is_exactly_thirty_percent_after_magic_resistance() {
    // silence_damage_percent 30 of the 400 Pure: 120 Magical through Pudge's 27 % magic
    // resistance, 87.6, reported 88.
    assert_eq!(soul_burn_burst("item_orchid", 400), [88]);
}

/// The Build 6997 probe dealt 40 spell damage and one 24-damage expiry burst at zero resistance.
#[test]
fn bloodthorn_end_burst_lands_once_at_sixty_percent() {
    // silence_damage_percent 60 of what landed: the 400 Pure and the rider's 50 Magical through
    // Pudge's 27 % (36.5), 436.5; 261.9 Magical through 27 %, 191.19, reported 192.
    assert_eq!(soul_burn_burst("item_bloodthorn", 400), [192]);
}

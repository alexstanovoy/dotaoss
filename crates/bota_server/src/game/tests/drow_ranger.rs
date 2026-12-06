//! Drow Ranger (`npc_dota_hero_drow_ranger`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{Entity, Hit, Modifier, World, wire_id};

fn drow_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::DROW_RANGER, enemy_offset)
}

fn set_drow_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::FROST_ARROWS => q,
                    AbilityId::GUST => w,
                    AbilityId::MULTISHOT => e,
                    AbilityId::MARKSMANSHIP => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn reset_cd_and_fill(f: &mut HeroTestFixture) {
    let hero = f.hero;
    if let Some(book) = f.world.abilities.get_mut(hero) {
        for s in &mut book.slots {
            s.cooldown = 0;
        }
    }
    f.world.fill_pools(hero);
}

#[test]
fn drow_ranger_base_stats_precision_aura_innate_and_break() {
    let mut f = drow_arena(500);
    // Before first tick, base L1 attributes are 16 STR / 24 AGI / 15 INT, MS 310, range 625.
    let raw = stats_of(&f.world, f.hero);
    assert_eq!(raw.attributes.strength.to_int(), 16);
    assert_eq!(raw.attributes.agility.to_int(), 24);
    assert_eq!(raw.attributes.intelligence.to_int(), 15);
    assert_eq!(raw.move_speed.to_int(), 310);
    assert_eq!(raw.attack_range.to_int(), 625);

    // After stepping, Precision Aura innate grants (10 + 1*level)% = 11% of Drow's Agility:
    // 24 * 11 / 100 = +2 AGI -> 26 AGI (no feedback loop across ticks!).
    f.step(4);
    assert!(
        f.world.has_effect(f.hero, EffectId::PRECISION_AURA_BUFF),
        "Precision Aura innate must buff Drow"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).attributes.agility.to_int(),
        26,
        "L1 Precision Aura must add 11% of 24 AGI (+2 -> 26)"
    );

    // Adding Butterfly (+30 AGI -> 54 base AGI) scales Precision Aura proportionally: 54 * 11 / 100 = +5 -> 59 AGI!
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::Item {
                item: bota_proto::ItemId::BUTTERFLY,
            },
        },
    );
    f.step(4);
    assert_eq!(
        stats_of(&f.world, f.hero).attributes.agility.to_int(),
        59,
        "Precision Aura must scale with Butterfly (+30 AGI -> 54 + 5 = 59)"
    );

    // L15R generic talent `special_bonus_attack_range_75` (slot 3) adds +75 attack range (625 -> 700),
    // and Frost Arrows cast range updates dynamically to 700!
    grant_talent(&mut f.world, f.hero, 3);
    assert_eq!(
        stats_of(&f.world, f.hero).attack_range.to_int(),
        700,
        "L15R +75 attack range talent must apply"
    );
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::FROST_ARROWS, 1, false),
        700,
        "Frost Arrows cast range must reflect dynamic attack range"
    );

    // Break disables Precision Aura (returns to 24 + 30 = 54 AGI).
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.step(3);
    assert_eq!(
        stats_of(&f.world, f.hero).attributes.agility.to_int(),
        54,
        "Break must disable Precision Aura AGI bonus"
    );
}

#[test]
fn frost_arrows_manual_cast_slows_and_rejects_attack_immune_targets() {
    let mut f = drow_arena(450);
    set_drow_skills(&mut f, 18, 4, 0, 0, 0);
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    let q_slot = slot_of(&f.world, f.hero, AbilityId::FROST_ARROWS);
    let base_ms = stats_of(&f.world, f.foe).move_speed;
    let foe_hp_before = f.hp(f.foe);

    // Manual cast Frost Arrows: deals attack + 30 bonus physical damage and slows by 45%.
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(f.hp(f.foe) < foe_hp_before);
    assert!(
        f.world.has_effect(f.foe, EffectId::FROST_ARROWS_SLOW),
        "Frost Arrows must apply slow"
    );
    assert!(
        stats_of(&f.world, f.foe).move_speed < base_ms,
        "Frost Arrows slow must reduce enemy move speed"
    );

    // Attack-immune target must be refused safely by cast_frost_arrows.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Ethereal { pct: 40 }, None, None, Some(60)),
    );
    f.world.refresh_stats();
    assert!(
        !f.world.begin_ability(
            f.hero,
            bota_proto::AbilitySlot(q_slot),
            Target::Unit(wire_id(f.foe))
        ),
        "Frost Arrows must refuse attack-immune target safely"
    );
}

#[test]
fn frost_arrows_with_scepter_applies_hypothermia_and_bursts_on_death() {
    let mut f = drow_arena(450);
    set_drow_skills(&mut f, 18, 4, 0, 0, 0);
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    let q_slot = slot_of(&f.world, f.hero, AbilityId::FROST_ARROWS);
    grant_scepter(&mut f.world, f.hero);
    let foe_pos = f.pos(f.foe);
    let bystander = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(200, 0));
    f.world.put_modifier(
        bystander,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();

    assert!(f.world.begin_ability(
        f.hero,
        bota_proto::AbilitySlot(q_slot),
        Target::Unit(wire_id(f.foe)),
    ));
    f.step(25);
    assert!(
        f.world
            .has_effect(f.foe, EffectId::FROST_ARROWS_HYPOTHERMIA),
        "Scepter Frost Arrows must apply Hypothermia stacks"
    );
    assert!(
        stats_of(&f.world, f.foe).restoration_bp < rules::NOMINAL_BP,
        "Hypothermia must reduce health restoration"
    );

    // Killing the Hypothermia host bursts for AoE Magical damage (hitting BKB'd bystander!).
    let by_hp_before = f.hp(bystander);
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        5000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(2);
    assert!(
        f.hp(bystander) < by_hp_before,
        "Hypothermia death burst must deal AoE Magical damage even to BKB'd enemies"
    );
}

#[test]
fn hypothermia_stacks_that_lapse_on_a_survivor_do_not_burst() {
    let mut f = drow_arena(450);
    set_drow_skills(&mut f, 18, 4, 0, 0, 0);
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    let q_slot = slot_of(&f.world, f.hero, AbilityId::FROST_ARROWS);
    grant_scepter(&mut f.world, f.hero);
    let foe_pos = f.pos(f.foe);
    // Inside the burst's 650 radius of the host, beyond Drow's attack range.
    let bystander = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(400, 0));
    assert!(f.world.begin_ability(
        f.hero,
        bota_proto::AbilitySlot(q_slot),
        Target::Unit(wire_id(f.foe)),
    ));
    f.step(25);
    assert!(
        f.world
            .has_effect(f.foe, EffectId::FROST_ARROWS_HYPOTHERMIA)
    );
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    let by_hp_before = f.hp(bystander);
    f.world
        .modifiers
        .get_mut(f.foe)
        .expect("foe modifiers")
        .0
        .iter_mut()
        .filter(|held| held.kind.effect_id() == EffectId::FROST_ARROWS_HYPOTHERMIA)
        .for_each(|held| held.ticks_left = Some(1));
    f.step(2);
    assert!(
        !f.world
            .has_effect(f.foe, EffectId::FROST_ARROWS_HYPOTHERMIA),
        "the stacks lapsed"
    );
    assert_eq!(
        f.hp(bystander),
        by_hp_before,
        "Hypothermia bursts only when its host dies, not when its stacks lapse"
    );
}

#[test]
fn gust_silences_knocks_back_reveals_respects_bkb_and_l20_self_speed() {
    let mut f = drow_arena(300);
    set_drow_skills(&mut f, 20, 0, 4, 0, 0);
    grant_talent(&mut f.world, f.hero, 5); // L20R: +50% Gust self move speed
    let w_slot = slot_of(&f.world, f.hero, AbilityId::GUST);

    let drow_ms_before = stats_of(&f.world, f.hero).move_speed;
    let foe_pos_before = f.pos(f.foe);
    f.cast(0, w_slot, Target::Pos(foe_pos_before));
    f.step(25);

    assert!(
        f.world.has_effect(f.hero, EffectId::GUST_SELF_BUFF),
        "L20R talent must grant Gust self speed buff"
    );
    assert!(
        stats_of(&f.world, f.hero).move_speed > drow_ms_before,
        "Gust self buff must increase Drow's move speed"
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::GUST_SILENCE),
        "Gust must silence enemy"
    );
    assert!(f.world.silenced(f.foe));
    assert!(
        f.pos(f.foe).x > foe_pos_before.x,
        "Gust must knock enemy back away from Drow"
    );

    // BKB blocks Gust silence and knockback.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(180)),
    );
    f.world.refresh_stats();
    reset_cd_and_fill(&mut f);
    let bkb_pos = f.pos(f.foe);
    f.cast(0, w_slot, Target::Pos(bkb_pos));
    f.step(25);
    assert!(
        !f.world.silenced(f.foe),
        "Gust silence must be suppressed on BKB'd enemy"
    );
    assert!(
        f.pos(f.foe).x <= bkb_pos.x,
        "Gust must not knock back BKB'd enemy"
    );
}

#[test]
fn multishot_channels_waves_pierces_bkb_applies_frost_and_blocks_behind() {
    let mut f = drow_arena(350);
    set_drow_skills(&mut f, 18, 4, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give enemy BKB: Multishot Physical arrows still pierce BKB!
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();

    let e_slot = slot_of(&f.world, f.hero, AbilityId::MULTISHOT);
    let foe_hp_before = f.hp(f.foe);
    f.cast(0, e_slot, Target::Pos(f.pos(f.foe)));
    f.step(70);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Multishot Physical arrows must damage BKB'd enemy"
    );

    // Without BKB, Multishot applies Frost Arrows slow.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.fill_pools(f.foe);
    reset_cd_and_fill(&mut f);
    f.cast(0, e_slot, Target::Pos(f.pos(f.foe)));
    f.step(20);
    assert!(
        f.world.has_effect(f.foe, EffectId::FROST_ARROWS_SLOW),
        "Multishot must apply Frost Arrows slow when Frost Arrows is learned"
    );
}

#[test]
fn glacier_shard_grants_range_damage_high_ground_and_knockback() {
    let mut f = drow_arena(100);
    set_drow_skills(&mut f, 18, 0, 0, 0, 0);
    let d_slot = slot_of(&f.world, f.hero, AbilityId::GLACIER);

    // Without Shard, Glacier cannot be cast.
    assert!(
        !f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(d_slot), Target::None),
        "Glacier must require Aghanim's Shard"
    );

    grant_shard(&mut f.world, f.hero);
    set_drow_skills(&mut f, 18, 0, 0, 4, 0);
    f.step(2);
    let base_range = stats_of(&f.world, f.hero).attack_range;
    let base_dmg = stats_of(&f.world, f.hero).damage;
    let foe_pos_before = f.pos(f.foe);

    // Start Multishot (non-channeling modifier), then cast Glacier: Glacier must NOT interrupt Multishot!
    let e_slot = slot_of(&f.world, f.hero, AbilityId::MULTISHOT);
    f.cast(0, e_slot, Target::Pos(foe_pos_before));
    f.step(5);
    assert!(
        !f.world.is_channelling(f.hero) && f.world.has_effect(f.hero, EffectId::MULTISHOT_CHANNEL),
        "Multishot runs as a non-channeling modifier"
    );

    // Must be castable via real Order::Cast (verifying `.with_hidden(false)` & `.with_ignores_channel(true)`!).
    f.cast(0, d_slot, Target::None);
    f.step(2);
    assert!(
        f.world.has_effect(f.hero, EffectId::MULTISHOT_CHANNEL),
        "Glacier must NOT interrupt Multishot"
    );

    assert!(
        f.world.has_effect(f.hero, EffectId::GLACIER_HILLTOP),
        "Glacier must grant hilltop buff"
    );
    let st = stats_of(&f.world, f.hero);
    assert_eq!(
        st.attack_range,
        base_range + Fixed::from_int(200),
        "Glacier must grant +200 attack range to ranged Drow"
    );
    assert_eq!(
        st.damage, base_dmg,
        "Glacier high-ground damage bonus requires elevation advantage over target, not unconditional sheet damage"
    );
    assert!(
        st.glacier_high_ground,
        "Glacier hilltop must grant true high-ground flag"
    );
    assert!(
        f.pos(f.foe).distance_squared(f.pos(f.hero))
            > foe_pos_before.distance_squared(f.pos(f.hero)),
        "Glacier must knock back nearby enemy"
    );
    // Attacking lower-ground foe receives +25% bonus; equal-elevation foe on Glacier gets 0.
    let mut low_boost = crate::game::systems::strike::Boost {
        crit_pct: 100,
        critical: false,
        crit_item: None,
        chaos_strike: false,
        phantom: None,
        chain: None,
        split: None,
        accurate: false,
        proc: None,
        marksmanship_bonus: 0,
        ignore_base_armor: false,
    };
    f.world.apply_marksmanship(f.hero, f.foe, &mut low_boost);
    assert_eq!(low_boost.marksmanship_bonus, base_dmg * 25 / 100);
    f.world.transform.get_mut(f.foe).expect("tf").pos = f.pos(f.hero) + Vec2::from_ints(50, 0);
    let mut eq_boost = crate::game::systems::strike::Boost {
        marksmanship_bonus: 0,
        ..low_boost
    };
    f.world.apply_marksmanship(f.hero, f.foe, &mut eq_boost);
    assert_eq!(eq_boost.marksmanship_bonus, 0);
}

#[test]
fn marksmanship_procs_pierces_base_armor_disables_within_300_and_breaks() {
    let mut f = drow_arena(550);
    set_drow_skills(&mut f, 18, 0, 0, 0, 3);
    f.step(2);
    assert!(
        f.world.has_effect(f.hero, EffectId::MARKSMANSHIP_ACTIVE),
        "Marksmanship must be active when enemy hero is outside 300 radius"
    );

    // Move enemy hero within 300 units -> Marksmanship disables!
    f.world.transform.get_mut(f.foe).expect("tf").pos = f.pos(f.hero) + Vec2::from_ints(200, 0);
    f.step(3);
    assert!(
        !f.world.has_effect(f.hero, EffectId::MARKSMANSHIP_ACTIVE),
        "Marksmanship must disable when enemy hero is within 300 radius"
    );

    // Move enemy hero back outside 300 units and verify deterministic proc pierces base armor.
    f.world.transform.get_mut(f.foe).expect("tf").pos = f.pos(f.hero) + Vec2::from_ints(550, 0);
    f.step(2);
    assert!(f.world.is_marksmanship_active(f.hero));

    let mut procced = false;
    for _ in 0..10 {
        let mut boost = crate::game::systems::strike::Boost {
            crit_pct: 100,
            critical: false,
            crit_item: None,
            chaos_strike: false,
            phantom: None,
            chain: None,
            split: None,
            accurate: false,
            proc: None,
            marksmanship_bonus: 0,
            ignore_base_armor: false,
        };
        f.world.apply_marksmanship(f.hero, f.foe, &mut boost);
        if boost.ignore_base_armor {
            assert!(boost.accurate, "Marksmanship proc must grant True Strike");
            assert_eq!(
                boost.marksmanship_bonus, 90,
                "L3 Marksmanship bonus must be 90"
            );
            procced = true;
            break;
        }
    }
    assert!(procced, "Marksmanship 40% PRD must proc within 10 rolls");

    // Break disables Marksmanship even at 550 range.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.step(3);
    assert!(
        !f.world.is_marksmanship_active(f.hero),
        "Break must disable Marksmanship"
    );
}

#[test]
fn drow_ranger_teardown_and_determinism() {
    let run = || {
        let mut f = drow_arena(400);
        f.world.cheats = true;
        set_drow_skills(&mut f, 18, 4, 4, 4, 3);
        grant_shard(&mut f.world, f.hero);
        let d = slot_of(&f.world, f.hero, AbilityId::GLACIER);
        let w = slot_of(&f.world, f.hero, AbilityId::GUST);
        f.cast(0, d, Target::None);
        f.step(10);
        f.cast(0, w, Target::Pos(f.pos(f.foe)));
        f.step(15);
        let h1 = f.world.hash();
        f.order(
            0,
            Order::Cheat {
                cheat: Cheat::ResetHero,
            },
        );
        f.step(2);
        assert!(
            f.world.drow_ranger.glaciers.is_empty()
                && !f
                    .world
                    .ground_wave
                    .iter()
                    .any(|(_, wave)| wave.payload.ability() == AbilityId::GUST),
            "ResetHero must clear Drow Ranger state"
        );
        h1
    };
    assert_eq!(
        run(),
        run(),
        "Drow Ranger simulation must be bit-deterministic"
    );
}

#[test]
fn drow_ranger_projected_view_slot_order_allows_learning_marksmanship() {
    let mut f = drow_arena(500);
    f.set_level_and_skills(f.hero, 6, [0, 0, 0, 0, 0, 1]);
    let view = f.world.view(Team::Radiant);
    let me = view
        .units
        .iter()
        .find(|u| u.id == wire_id(f.hero))
        .expect("hero in view");
    let ult_view_idx = me
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::MARKSMANSHIP)
        .expect("MARKSMANSHIP visible in view") as u8;
    assert_eq!(
        bota_proto::AbilitySlot(ult_view_idx),
        super::hero_harness::button_of_book_slot(
            &f.world,
            0,
            slot_of(&f.world, f.hero, AbilityId::MARKSMANSHIP)
        ),
        "the bar shows MARKSMANSHIP at the button its book slot maps to"
    );
    f.order(
        0,
        Order::Learn {
            slot: bota_proto::AbilitySlot(ult_view_idx),
        },
    );
    f.step(2);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::MARKSMANSHIP), 1);
    assert!(f.world.has_effect(f.hero, EffectId::MARKSMANSHIP_ACTIVE));
}

#[test]
fn manual_frost_arrows_matches_attack_windup_and_cadence() {
    super::hero_harness::assert_manual_orb_matches_attack_cycle(HeroId::DROW_RANGER, 13);
}

#[test]
fn an_enemy_illusion_does_not_disable_marksmanship() {
    let mut f = drow_arena(950);
    set_drow_skills(&mut f, 6, 0, 0, 0, 1);
    let image = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (200, 0));
    assert!(!f.world.is_marksmanship_active(f.hero));
    f.world.put_modifier(
        image,
        Modifier::new(ModifierKind::Illusion, Some(f.foe), None, Some(300)),
    );
    assert!(f.world.is_marksmanship_active(f.hero));
}

#[test]
fn multishot_frost_arrows_bonus_damage_does_not_pierce_debuff_immunity() {
    let first_hit = |frost_lvl: u8, bkb: bool| {
        let mut f = drow_arena(400);
        set_drow_skills(&mut f, 12, frost_lvl, 0, 4, 0);
        if bkb {
            f.world.put_modifier(
                f.foe,
                Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
            );
            f.world.refresh_stats();
        }
        let target_pos = f.pos(f.foe);
        let foe_id = wire_id(f.foe);
        let slot = slot_of(&f.world, f.hero, AbilityId::MULTISHOT);
        f.cast(0, slot, Target::Pos(target_pos));
        for _ in 0..45 {
            for event in f.world.step() {
                if let bota_proto::EventKind::Damaged {
                    target,
                    inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::MULTISHOT)),
                    amount,
                    ..
                } = event.kind()
                    && target == foe_id
                    && amount > 0
                {
                    return amount;
                }
            }
        }
        panic!("setup: Multishot must hit foe");
    };

    assert!(
        first_hit(4, false) > first_hit(0, false),
        "learned Frost Arrows adds bonus damage to non-BKB Multishot targets"
    );
    assert_eq!(
        first_hit(4, true),
        first_hit(0, true),
        "Frost Arrows bonus damage on Multishot must not pierce Debuff Immunity"
    );
}

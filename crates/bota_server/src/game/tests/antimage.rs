//! Anti-Mage (`npc_dota_hero_antimage`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Odds};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::{Dispel, DispelPower, Entity, IllusionLifetime, IllusionSpec, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};

const BLINK: u8 = 1;
const COUNTERSPELL: u8 = 2;
const MANA_VOID: u8 = 3;

fn am_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::ANTIMAGE, enemy_offset)
}

fn mp(fx: &HeroTestFixture, unit: Entity) -> Fixed {
    fx.world.mana.get(unit).expect("mana").mana
}

/// The health `target` loses to `ability` over the next `ticks` ticks.
fn dealt_over(
    world: &mut crate::game::World,
    ticks: u32,
    target: Entity,
    ability: AbilityId,
) -> i32 {
    let target = wire_id(target);
    (0..ticks)
        .flat_map(|_| world.advance_trusted(&[]))
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target: on,
                inflictor: Some(bota_proto::Inflictor::Ability(with)),
                amount,
                ..
            } if on == target && with == ability => Some(amount),
            _ => None,
        })
        .sum()
}

/// Magic resistance `bp` stacked with a `pct` percent source, as Dota multiplies them.
fn stacked_resistance(bp: i32, pct: i32) -> i32 {
    10_000 - (10_000 - bp) * (100 - pct) / 100
}

#[test]
fn antimage_base_stats_innate_persecutor_and_stat_talents() {
    let mut fx = am_fixture(150);
    let s1 = stats_of(&fx.world, fx.hero);
    assert_eq!(s1.max_hp, Fixed::from_int(620));
    assert_eq!(s1.max_mana, Fixed::from_int(219));
    assert_eq!(s1.damage, 54);
    assert_eq!(s1.damage_spread, 4);
    assert_eq!(s1.move_speed, Fixed::from_int(315));
    assert_eq!(s1.attack_time, 1400);
    assert_eq!(s1.attack_range, Fixed::from_int(150));
    assert_eq!(s1.magic_resist_bp, 2650);

    // Persecutor does not slow when enemy mana >= 60%.
    let max_mp = stats_of(&fx.world, fx.foe).max_mana;
    fx.world.mana.get_mut(fx.foe).unwrap().mana = max_mp * Fixed::from_ratio(70, 100);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(!fx.has_effect(fx.foe, EffectId::PERSECUTOR_SLOW));

    // At 30% mana (halfway below 60% threshold), Persecutor slows and is Basic dispellable.
    fx.world.mana.get_mut(fx.foe).unwrap().mana = max_mp * Fixed::from_ratio(30, 100);
    let base_foe_ms = stats_of(&fx.world, fx.foe).move_speed;
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(fx.has_effect(fx.foe, EffectId::PERSECUTOR_SLOW));
    let slowed_half = stats_of(&fx.world, fx.foe).move_speed;
    assert!(slowed_half < base_foe_ms);
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!fx.has_effect(fx.foe, EffectId::PERSECUTOR_SLOW));

    // At 0% mana, slow is stronger; L15 Persecutor talent (slot 3) increases slow further.
    fx.world.mana.get_mut(fx.foe).unwrap().mana = Fixed::ZERO;
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    let slowed_zero = stats_of(&fx.world, fx.foe).move_speed;
    assert!(slowed_zero < slowed_half);

    fx.set_level_and_skills(fx.hero, 15, [0, 4, 4, 2]);
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(3)));
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    let slowed_talented = stats_of(&fx.world, fx.foe).move_speed;
    assert!(slowed_talented < slowed_zero);

    // Break on Anti-Mage prevents Persecutor application.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.world.refresh_stats();
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(!fx.has_effect(fx.foe, EffectId::PERSECUTOR_SLOW));
}

#[test]
fn antimage_mana_break_scepter_empowered_illusions_bkb_and_talent() {
    let mut fx = am_fixture(150);
    fx.set_level_and_skills(fx.hero, 10, [4, 4, 0, 0]);
    let foe_max = stats_of(&fx.world, fx.foe).max_mana;
    let foe_max_mp = foe_max.to_int();
    let regen = stats_of(&fx.world, fx.foe).mana_regen;
    let mp0 = mp(&fx, fx.foe);

    // L4 Mana Break: burns `mana_per_hit` 40 + `mana_per_hit_pct` 4.5% of max_mana; the tick after
    // the blow mends one tick of regeneration.
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    let expected_burn = Fixed::from_int(40) + foe_max.mul_ratio(45, 1000);
    assert_eq!(mp(&fx, fx.foe), mp0 - expected_burn + regen);

    // P1 #1: Under Debuff Immunity (BKB), Mana Break & Persecutor do not burn mana or slow.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    fx.world.mana.get_mut(fx.foe).unwrap().mana = Fixed::from_int(100);
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        30,
    );
    fx.world.refresh_stats();
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(
        mp(&fx, fx.foe) >= Fixed::from_int(100),
        "Mana Break must not burn mana through BKB"
    );
    assert!(
        !fx.has_effect(fx.foe, EffectId::PERSECUTOR_SLOW),
        "Persecutor must not slow through BKB"
    );
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Expired, |m| {
            m.kind == ModifierKind::SpellImmunity
        });
    fx.world.refresh_stats();

    // L10 +10% Mana Break Damage Per Burn talent (slot 0: 65% -> 75%).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    fx.world.mana.get_mut(fx.foe).unwrap().mana = Fixed::from_int(foe_max_mp);
    let hp_before = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(fx.hp(fx.foe) < hp_before - Fixed::from_int(30));

    // Aghanim's Scepter: Blink grants Empowered Mana Break (+20% max mana burn + 1.5% passive)
    // and applies undispellable 6s mana-lock debuff (`EMPOWERED_MANA_BREAK_DEBUFF`).
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.mana.get_mut(fx.foe).unwrap().mana = Fixed::from_int(foe_max_mp);
    let am_pos = fx.pos(fx.hero);
    fx.cast(0, BLINK, Target::Pos(am_pos + Vec2::from_ints(200, 0)));
    fx.step(15);
    assert!(fx.has_effect(fx.hero, EffectId::EMPOWERED_MANA_BREAK));

    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(!fx.has_effect(fx.hero, EffectId::EMPOWERED_MANA_BREAK));
    assert!(fx.has_effect(fx.foe, EffectId::EMPOWERED_MANA_BREAK_DEBUFF));
    // 40 + (4.5 + 1.5 Scepter) % + `empowered_max_burn_pct` 20 %; the debuff stops regeneration.
    let expected_emp = Fixed::from_int(40) + foe_max.mul_ratio(260, 1000);
    assert_eq!(mp(&fx, fx.foe), foe_max - expected_emp);

    // Undispellable by Strong Dispel, locks mana regen to 0, and blocks refill_pools mana gain;
    // while BKB suppresses the mana lock so refill_pools works under Debuff Immunity.
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(fx.has_effect(fx.foe, EffectId::EMPOWERED_MANA_BREAK_DEBUFF));
    assert_eq!(stats_of(&fx.world, fx.foe).mana_regen, Fixed::ZERO);
    let locked_mp = mp(&fx, fx.foe);
    fx.world.refill_pools(fx.foe, fx.foe, 0, 100);
    assert_eq!(mp(&fx, fx.foe), locked_mp);
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        10,
    );
    fx.world.refresh_stats();
    fx.world.refill_pools(fx.foe, fx.foe, 0, 50);
    assert_eq!(mp(&fx, fx.foe), locked_mp + Fixed::from_int(50));
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Expired, |m| {
            m.kind == ModifierKind::SpellImmunity
        });
    fx.world.refresh_stats();

    // Illusion burns 25% of normal Mana Break mana.
    let tf = *fx.world.transform.get(fx.hero).unwrap();
    let ill = fx
        .world
        .spawn_illusion(IllusionSpec {
            owner: fx.hero,
            template_unit: fx.hero,
            pos: tf.pos,
            facing: tf.facing,
            dealt_bp: 3300,
            taken_bp: 30000,
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .unwrap();
    fx.world.transform.get_mut(fx.hero).unwrap().pos = Vec2::from_ints(7000, 9000);
    fx.world.mana.get_mut(fx.foe).unwrap().mana = foe_max;
    push_attack_hit(&mut fx.world, ill, fx.foe, 10);
    fx.step(1);
    // `illusion_percentage` 25 of 40 + (4.5 + 1.5 Scepter) %; regeneration is still locked.
    let normal_scepter_burn = Fixed::from_int(40) + foe_max.mul_ratio(60, 1000);
    assert_eq!(
        mp(&fx, fx.foe),
        foe_max - normal_scepter_burn.mul_ratio(25, 100)
    );
}

/// An Empowered Mana Break burns 40 plus 26% of a large pool, and deals 65% of the burn: past
/// 504 burned, `burned * 65` once overflowed before its `/ 100`, stopping a debug build and
/// capping a release one at 327.
#[test]
fn empowered_mana_break_on_a_two_thousand_mana_foe_deals_sixty_five_percent_of_the_burn() {
    let mut fx = am_fixture(150);
    fx.set_level_and_skills(fx.hero, 10, [4, 4, 0, 0]);
    for slot in 0..5 {
        super::hero_harness::give_item_key(&mut fx.world, fx.foe, slot, "item_soul_booster");
    }
    let foe_max = stats_of(&fx.world, fx.foe).max_mana;
    // Pudge: `StatusMana` 75 + 16 intelligence * 12 + five Soul Boosters' `bonus_mana` 425.
    assert_eq!(foe_max, Fixed::from_int(75 + 16 * 12 + 5 * 425));
    grant_scepter(&mut fx.world, fx.hero);
    let am_pos = fx.pos(fx.hero);
    fx.cast(0, BLINK, Target::Pos(am_pos + Vec2::from_ints(200, 0)));
    fx.step(15);
    assert!(fx.has_effect(fx.hero, EffectId::EMPOWERED_MANA_BREAK));
    fx.world.mana.get_mut(fx.foe).unwrap().mana = foe_max;

    let mut blow = crate::game::Hit::spell(
        Some(fx.hero),
        None,
        fx.foe,
        10,
        bota_proto::DamageKind::Physical,
        bota_core::rules::NOMINAL_BP,
    );
    blow.attack = true;
    blow.spell = false;
    fx.world.hits.push_back(blow);
    let events: Vec<_> = (0..2).flat_map(|_| fx.world.advance_trusted(&[])).collect();
    let burned = foe_max - mp(&fx, fx.foe);
    let expected = Fixed::from_int(40) + foe_max.mul_ratio(260, 1000);
    assert_eq!(burned, expected);
    let dealt = super::hero_harness::damage_from(
        &events,
        fx.hero,
        fx.foe,
        Some(bota_proto::Inflictor::Ability(AbilityId::MANA_BREAK)),
    );
    // Attack-carried Mana Break converts 65% of the burned mana into a whole physical packet.
    let armor = fx.world.stats.get(fx.foe).unwrap().armor;
    let damage = bota_core::Damage::whole(expected.scale_pct(65).to_int()).mitigate(
        bota_proto::DamageKind::Physical,
        armor,
        0,
    );
    assert_eq!(dealt, Some(damage.ceil()));
}

#[test]
fn antimage_blink_clamp_disjoint_and_cast_range_talent() {
    let mut fx = am_fixture(3000);
    fx.set_level_and_skills(fx.hero, 20, [0, 4, 0, 0]);
    let start = fx.pos(fx.hero);

    // Short blink (< 200u) clamps out to 200u minimum distance.
    fx.cast(0, BLINK, Target::Pos(start + Vec2::from_ints(50, 0)));
    fx.step(15);
    let pos1 = fx.pos(fx.hero);
    assert_eq!((pos1.x - start.x).to_int(), 200);

    // Wait for cooldown, test L4 max range clamp (1100u) and projectile disjoint.
    fx.step(200);
    fx.world.spawn_spell_projectile(
        fx.foe,
        fx.hero,
        AbilityId::STORM_BOLT,
        600,
        true,
        200,
        bota_proto::DamageKind::Magical,
        30,
        None,
        0,
        0,
        false,
        true,
    );
    fx.cast(0, BLINK, Target::Pos(pos1 + Vec2::from_ints(2000, 0)));
    fx.step(15);
    let pos2 = fx.pos(fx.hero);
    assert_eq!((pos2.x - pos1.x).to_int(), 1100);
    let hp_after_disjoint = fx.hp(fx.hero);
    fx.step(40);
    assert_eq!(fx.hp(fx.hero), hp_after_disjoint, "projectile disjointed");

    // L20 +125 Blink Cast Range talent (slot 5 -> 1225u).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(5)));
    fx.step(200);
    let pos3_start = fx.pos(fx.hero);
    fx.cast(
        0,
        BLINK,
        Target::Pos(pos3_start + Vec2::from_ints(-2000, 0)),
    );
    fx.step(30);
    assert_eq!((pos3_start.x - fx.pos(fx.hero).x).to_int(), 1225);
}

#[test]
fn antimage_counterspell_passive_active_reflect_talents_and_shard_illusion() {
    let mut fx = am_fixture(400);
    let lion = fx.spawn_seated(2, Team::Dire, HeroId::LION, (350, 0));
    let pa = fx.spawn_seated(3, Team::Dire, HeroId::PHANTOM_ASSASSIN, (300, 0));
    let base_mr = stats_of(&fx.world, fx.hero).magic_resist_bp;
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 3]);
    fx.set_level_and_skills(lion, 12, [4, 4, 0, 2]);
    fx.set_level_and_skills(pa, 12, [4, 4, 0, 2]);
    let l4_mr = stats_of(&fx.world, fx.hero).magic_resist_bp;
    assert!(l4_mr > base_mr, "L4 Counterspell adds 35% passive MR");

    // L15 +10% Counterspell Magic Resistance talent (slot 2) & Break disables passive MR.
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(2)));
    fx.step(1);
    let tal_mr = stats_of(&fx.world, fx.hero).magic_resist_bp;
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, lion, 10);
    fx.world.refresh_stats();
    let broken_mr = stats_of(&fx.world, fx.hero).magic_resist_bp;
    // `magic_resistance` 35 at level 4, + 10 from special_bonus_unique_antimage_4.
    assert_eq!(l4_mr, stacked_resistance(broken_mr, 35));
    assert_eq!(tal_mr, stacked_resistance(broken_mr, 45));
    fx.step(12);

    // L10 +25% Reflected Debuff Duration talent (slot 1).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(1)));
    grant_shard(&mut fx.world, fx.hero);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::LINKENS_SPHERE);
    fx.step(1);

    assert_counterspell_reflection(&mut fx, lion);
    assert_phantom_strike_reflection(&mut fx);
    assert_shard_illusion_cap(&mut fx, lion);
}

fn assert_counterspell_reflection(fx: &mut HeroTestFixture, lion: Entity) {
    // Activate Counterspell and have Lion cast Hex (slot 1) on Anti-Mage.
    fx.cast(0, COUNTERSPELL, Target::None);
    fx.step(1);
    assert!(fx.has_effect(fx.hero, EffectId::COUNTERSPELL));
    let cd = fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(COUNTERSPELL)].cooldown;
    assert_eq!(
        cd,
        90 - 1,
        "L4 Counterspell CD is 3.0s (90t), one tick after the cast"
    );

    fx.cast(2, 1, Target::Unit(wire_id(fx.hero)));
    fx.step(5);
    assert!(!fx.has_effect(fx.hero, EffectId::LION_VOODOO));
    assert!(fx.has_effect(lion, EffectId::LION_VOODOO));
    let linken_cd = fx
        .world
        .inventory
        .get(fx.hero)
        .unwrap()
        .slot(0)
        .unwrap()
        .unwrap()
        .cooldown;
    assert_eq!(linken_cd, 0, "Counterspell blocks before Linken's Sphere");
    let lion_hex_ticks = fx
        .world
        .modifiers
        .get(lion)
        .unwrap()
        .active()
        .find(|m| m.kind.effect_id() == EffectId::LION_VOODOO)
        .and_then(|m| m.ticks_left)
        .unwrap();
    // Hex `duration` 3.2 s at level 4, +25% from special_bonus_unique_antimage_7: 4 s, five ticks on.
    assert_eq!(
        lion_hex_ticks,
        120 - 5,
        "expected +25% reflected hex duration"
    );
}

fn assert_phantom_strike_reflection(fx: &mut HeroTestFixture) {
    // Phantom Strike settles stats during reflection. Anti-Mage's debuff amplification must recover.
    fx.cast(3, 1, Target::Unit(wire_id(fx.hero)));
    fx.step(10);
    assert_eq!(
        stats_of(&fx.world, fx.hero).debuff_amp_pct,
        0,
        "Reflecting Phantom Strike must not corrupt Anti-Mage debuff_amp_pct"
    );
}

fn assert_shard_illusion_cap(fx: &mut HeroTestFixture, lion: Entity) {
    // P1 #4: Counterspell Shard illusions are capped at 8 per owner, and ResetHero despawns them.
    for _ in 0..12 {
        fx.world.on_counterspell_reflect(fx.hero, lion);
    }
    let illusions_capped = fx
        .world
        .entities
        .iter()
        .filter(|&e| fx.world.illusion.get(e).is_some_and(|i| i.of == fx.hero))
        .count();
    assert_eq!(
        illusions_capped, 8,
        "Counterspell Shard illusions capped at 8"
    );
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    let illusions_after_reset = fx
        .world
        .entities
        .iter()
        .filter(|&e| fx.world.illusion.get(e).is_some_and(|i| i.of == fx.hero))
        .count();
    assert_eq!(
        illusions_after_reset, 0,
        "ResetHero must despawn all active illusions owned by the reset hero"
    );
}

#[test]
fn mana_void_keeps_fractional_missing_mana_through_resistance() {
    let mut fx = am_fixture(400);
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 1]);
    fx.world.refresh_stats();

    let target = stats_of(&fx.world, fx.foe);
    let missing = Fixed::from_ratio(201, 2);
    fx.world.mana.get_mut(fx.foe).unwrap().mana = target.max_mana - missing;
    let before = fx.hp(fx.foe);

    assert!(
        fx.world
            .cast_mana_void(fx.hero, 0, Target::Unit(wire_id(fx.foe)))
    );
    let hit = fx.world.hits.pop_front().expect("Mana Void queues its hit");
    fx.world.resolve_single_hit_now(hit);

    // The KV grants one raw damage per missing mana. Apply magic resistance
    // before rounding the damage report up; the health pool keeps the fraction.
    let loss = missing.mul_ratio(10_000 - target.magic_resist_bp, 10_000);
    assert_eq!(before - fx.hp(fx.foe), loss);
    let report = (loss.raw + Fixed::ONE.raw - 1) / Fixed::ONE.raw;
    assert_eq!(
        dealt_over(&mut fx.world, 1, fx.foe, AbilityId::MANA_VOID),
        report
    );
}

#[test]
fn antimage_mana_void_ministun_aoe_bkb_single_widening_linkens_lotus_and_talents() {
    let mut fx = am_fixture(400);
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 3]);
    let neighbor = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (400, 400));
    // P1 #3: With +60 AoE bonus (`ItemId::GUNGIR`), L3 Mana Void (500u base + 60u + 24u hull = 584u)
    // hits `in_widened` at 560u from primary target, but NOT `out_double` at 620u!
    let in_widened = fx.spawn_seated(3, Team::Dire, HeroId::SVEN, (400, 560));
    let out_double = fx.spawn_seated(4, Team::Dire, HeroId::LION, (400, 620));
    give_item(
        &mut fx.world,
        fx.hero,
        SlotId(0),
        bota_core::item_by_key("item_gungir").unwrap(),
    );
    for u in [fx.foe, neighbor, in_widened, out_double] {
        super::support::put_on(&mut fx.world, u, ModifierKind::Rooted, 200);
    }
    // P1 #2: `neighbor` has BKB (Debuff Immunity), yet Mana Void's Magical AoE damage still hits!
    super::support::put_from(
        &mut fx.world,
        neighbor,
        ModifierKind::SpellImmunity,
        neighbor,
        100,
    );
    fx.world.refresh_stats();

    // L20 +0.8s Mana Void Ministun (slot 4) and L25 -50s Mana Void Cooldown (slot 6).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(4)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(6)));
    fx.world.mana.get_mut(fx.foe).unwrap().mana = Fixed::ZERO;
    let foe_hp0 = fx.hp(fx.foe);
    let neighbor_hp0 = fx.hp(neighbor);
    let in_hp0 = fx.hp(in_widened);
    let out_hp0 = fx.hp(out_double);

    fx.cast(0, MANA_VOID, Target::Unit(wire_id(fx.foe)));
    fx.step(12);
    assert!(fx.has_effect(fx.foe, EffectId::STUNNED));
    assert!(fx.hp(fx.foe) < foe_hp0 - Fixed::from_int(150));
    assert!(
        fx.hp(neighbor) < neighbor_hp0 - Fixed::from_int(30),
        "BKB enemy in Mana Void AoE must still take Magical damage"
    );
    assert!(
        fx.hp(in_widened) < in_hp0 - Fixed::from_int(100),
        "enemy at 560u hit by single-widened (500 + 75) Mana Void AoE"
    );
    assert!(
        fx.hp(out_double) >= out_hp0,
        "enemy at 640u must not be hit (no double AoE widening)"
    );
    let mv_cd = fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(MANA_VOID)].cooldown;
    // Level 3 `AbilityCooldown` 70 - 50 (special_bonus_unique_antimage_2): 600 ticks from the
    // cast, which lands 9 ticks (0.3 s cast point) after the order, three of the 12 ticks ago.
    assert_eq!(mv_cd, 600 - 3, "Mana Void CD with -50s talent");

    // Linken's Sphere blocks Mana Void on cast; Lotus Orb reflects it onto Anti-Mage.
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(MANA_VOID)].cooldown = 0;
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx.step(20);
    let foe_hp1 = fx.hp(fx.foe);
    fx.cast(0, MANA_VOID, Target::Unit(wire_id(fx.foe)));
    let foe = fx.foe;
    assert_eq!(
        dealt_over(&mut fx.world, 12, foe, AbilityId::MANA_VOID),
        0,
        "Linken's blocked Mana Void"
    );
    assert!(fx.hp(fx.foe) >= foe_hp1);

    // Lotus Orb reflection while Linken's is on cooldown.
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(MANA_VOID)].cooldown = 0;
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LOTUS_ORB);
    // The first Mana Void left the foe without the mana Lotus Orb costs.
    fx.world.fill_pools(fx.foe);
    fx.use_item_on(1, 1, fx.foe);
    fx.step(2);
    assert!(fx.wears(fx.foe, ModifierKind::EchoShell), "Lotus Orb is up");
    fx.world.mana.get_mut(fx.hero).unwrap().mana = Fixed::from_int(250);
    fx.cast(0, MANA_VOID, Target::Unit(wire_id(fx.foe)));
    let hero = fx.hero;
    assert!(
        dealt_over(&mut fx.world, 12, hero, AbilityId::MANA_VOID) > 0,
        "Lotus Orb reflected Mana Void back onto Anti-Mage"
    );

    // ResetHero cleans up modifiers and cooldowns.
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    assert_eq!(
        fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(MANA_VOID)].cooldown,
        0
    );
    let _ = Odds::NEVER;
}

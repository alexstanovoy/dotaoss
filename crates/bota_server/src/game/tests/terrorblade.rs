//! Terrorblade (`npc_dota_hero_terrorblade`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, Inflictor, ItemId, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use crate::game::{Dispel, DispelPower, wire_id};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};

const REFLECTION: u8 = 0;
const CONJURE_IMAGE: u8 = 1;
const METAMORPHOSIS: u8 = 2;
const DEMON_ZEAL: u8 = 3;
const TERROR_WAVE: u8 = 4;
const SUNDER: u8 = 5;

fn tb_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::TERRORBLADE, enemy_offset)
}

fn item_by_key(key: &str) -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == key)
        .expect("item exists")
        .id
}

fn assert_fixed_near(actual: Fixed, expected: Fixed, why: &str) {
    // Q16.16 rounding of a percentage only.
    assert!(
        (actual - expected).abs().raw <= 4,
        "{why}: expected {expected:?}, got {actual:?}"
    );
}

fn owned_illusions(fx: &HeroTestFixture) -> Vec<crate::engine::Entity> {
    fx.world
        .entities
        .iter()
        .filter(|&e| {
            fx.world.alive(e)
                && fx
                    .world
                    .illusion
                    .get(e)
                    .is_some_and(|ill| ill.owner() == fx.hero)
        })
        .collect()
}

#[test]
fn terrorblade_l1_stats_and_dark_unity_innate_distance_and_break() {
    let mut fx = tb_fixture(500);
    let s = stats_of(&fx.world, fx.hero);
    // 26 base min + 23 starting agi = 49; spread 6; MS 315; attack_range 150.
    assert_eq!(s.damage, 49);
    assert_eq!(s.damage_spread, 6);
    assert_eq!(s.move_speed, Fixed::from_int(315));
    assert_eq!(s.attack_range, Fixed::from_int(150));

    // Spawn a Conjure Image illusion right next to TB -> Dark Unity grants +60% outgoing damage.
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0, 0, 0, 1]);
    fx.cast(0, CONJURE_IMAGE, Target::None);
    fx.step(8);
    let ills = owned_illusions(&fx);
    assert_eq!(ills.len(), 1);
    let ill = ills[0];
    assert!(
        fx.has_effect(ill, EffectId::DARK_UNITY),
        "Nearby illusion must receive Dark Unity aura"
    );
    let dmg_near = stats_of(&fx.world, ill).damage;

    // Move illusion far away (> 1200 units) and let aura linger expire (15 ticks).
    let tb_pos = fx.pos(fx.hero);
    fx.world.transform.get_mut(ill).unwrap().pos = tb_pos + Vec2::from_ints(1800, 0);
    fx.step(20);
    assert!(
        !fx.has_effect(ill, EffectId::DARK_UNITY),
        "Distant illusion must lose Dark Unity aura"
    );
    let dmg_far = stats_of(&fx.world, ill).damage;
    assert_eq!(
        dmg_near,
        dmg_far * 160 / 100,
        "Dark Unity's +60% applies to a nearby illusion's damage exactly once"
    );

    // A source Break disables a Dark Unity modifier that is still present.
    fx.world.transform.get_mut(ill).unwrap().pos = tb_pos + Vec2::from_ints(100, 0);
    fx.step(1);
    assert_eq!(stats_of(&fx.world, ill).damage, dmg_near);
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 60);
    fx.world.ensure_stats(ill);
    assert!(fx.has_effect(ill, EffectId::DARK_UNITY));
    assert_eq!(stats_of(&fx.world, ill).damage, dmg_far);
}

#[test]
fn reflection_spawns_invulnerable_illusion_slows_enemy_and_despawns_on_dispel() {
    let mut fx = tb_fixture(350);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0, 0, 0, 1]);
    let foe_pos = fx.pos(fx.foe);

    fx.cast(0, REFLECTION, Target::Pos(foe_pos));
    fx.step(12);

    assert!(
        fx.has_effect(fx.foe, EffectId::REFLECTION_SLOW),
        "Reflection must slow enemy hero"
    );
    // Pudge 280 MS, move_slow 30% at rank 4.
    assert_fixed_near(
        stats_of(&fx.world, fx.foe).move_speed,
        Fixed::from_int(196),
        "Reflection rank 4 slows move speed by 30%",
    );
    let ills = owned_illusions(&fx);
    assert_eq!(
        ills.len(),
        1,
        "Reflection must spawn 1 illusion per enemy hero"
    );
    let refl = ills[0];
    assert!(
        stats_of(&fx.world, refl).invulnerable,
        "Reflection illusion must be invulnerable"
    );
    assert_eq!(fx.world.team.get(refl), fx.world.team.get(fx.hero));

    // Basic dispelling Reflection slow on the victim despawns the Reflection illusion.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    fx.step(2);
    assert!(
        owned_illusions(&fx).is_empty(),
        "Dispelling Reflection must despawn its illusion"
    );
}

#[test]
fn metamorphosis_transforms_tb_and_nearby_illusions_to_ranged_with_bonus_damage() {
    let mut fx = tb_fixture(600);
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 4, 0, 0, 0, 1]);

    let pre_stats = stats_of(&fx.world, fx.hero);
    assert!(pre_stats.projectile_speed.is_none(), "TB starts melee");

    // Spawn an illusion before Metamorphosis.
    fx.cast(0, CONJURE_IMAGE, Target::None);
    fx.step(8);
    let ill = owned_illusions(&fx)[0];
    assert!(stats_of(&fx.world, ill).projectile_speed.is_none());

    // Cast Metamorphosis -> TB and nearby illusion become ranged with +450 range and +80 base damage.
    fx.cast(0, METAMORPHOSIS, Target::None);
    fx.step(9);
    assert!(!fx.has_effect(fx.hero, EffectId::METAMORPHOSIS));
    fx.step(2);
    let meta_stats = stats_of(&fx.world, fx.hero);
    assert!(
        meta_stats.projectile_speed.is_some(),
        "Metamorphosis must turn TB ranged"
    );
    assert_eq!(meta_stats.attack_range, Fixed::from_int(600));
    assert_eq!(meta_stats.damage, pre_stats.damage + 80);
    assert_eq!(meta_stats.attack_time, 1500);

    let ill_meta = stats_of(&fx.world, ill);
    assert!(
        ill_meta.projectile_speed.is_some(),
        "Nearby illusion must inherit Metamorphosis ranged form"
    );
    assert_eq!(ill_meta.attack_range, Fixed::from_int(600));
}

#[test]
fn demon_zeal_shard_costs_non_lethal_hp_and_buffs_tb_and_illusions() {
    let mut fx = tb_fixture(500);
    fx.set_level_and_skills(fx.hero, 7, [0, 2, 0, 0, 0, 0, 1]);

    grant_shard(&mut fx.world, fx.hero);
    fx.cast(0, CONJURE_IMAGE, Target::None);
    fx.step(8);
    let ill = owned_illusions(&fx)[0];

    let hp_before = fx.hp(fx.hero);
    let ms_before = stats_of(&fx.world, fx.hero).move_speed;
    let as_before = stats_of(&fx.world, fx.hero).attack_speed;

    fx.cast(0, DEMON_ZEAL, Target::None);
    fx.step(8);

    assert!(
        fx.hp(fx.hero) < hp_before && fx.hp(fx.hero) >= Fixed::ONE,
        "Demon Zeal must spend 20% current HP non-lethally"
    );
    assert!(fx.has_effect(fx.hero, EffectId::DEMON_ZEAL));
    assert!(fx.has_effect(ill, EffectId::DEMON_ZEAL));
    let s = stats_of(&fx.world, fx.hero);
    assert_eq!(s.move_speed, ms_before + Fixed::from_int(60));
    assert_eq!(s.attack_speed, as_before + Fixed::from_int(90));
}

#[test]
fn terror_wave_scepter_expands_ring_fears_damages_and_grants_metamorphosis() {
    let mut fx = tb_fixture(450);
    fx.set_level_and_skills(fx.hero, 7, [0, 0, 1, 0, 0, 0, 1]);
    grant_scepter(&mut fx.world, fx.hero);

    let hp_before = fx.hp(fx.foe);
    fx.cast(0, TERROR_WAVE, Target::None);
    fx.step(2);
    assert!(
        fx.has_effect(fx.hero, EffectId::METAMORPHOSIS),
        "Terror Wave must immediately grant brief Metamorphosis"
    );

    // Wait past 0.6s spawn delay (18 ticks) + travel time to 450 units (~14 ticks).
    fx.step(40);
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Terror Wave ring must deal Magical damage"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::TERROR_WAVE_FEAR),
        "Terror Wave ring must apply Fear debuff"
    );
    assert!(fx.world.feared(fx.foe), "Enemy must be feared");
}

#[test]
fn sunder_swaps_hp_with_floor_works_on_allies_and_respects_bkb() {
    let mut fx = tb_fixture(300);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 0, 3, 1]); // hit_point_minimum_pct = 25%

    // Drop TB to 10% HP while enemy is at 100% HP.
    let tb_max = fx.max_hp(fx.hero);
    let foe_max = fx.max_hp(fx.foe);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed {
        raw: tb_max.raw / 10,
    };

    fx.cast(0, SUNDER, Target::Unit(wire_id(fx.foe)));
    fx.step(15);

    // TB rises to 100%, enemy drops to 25% minimum floor (not 10%).
    assert_eq!(fx.hp(fx.hero), tb_max);
    let expected_foe = Fixed {
        raw: (i64::from(foe_max.raw) * 25 / 100) as i32,
    };
    assert!(
        (fx.hp(fx.foe).raw - expected_foe.raw).abs() <= Fixed::ONE.raw,
        "Enemy HP must clamp to 25% Sunder floor: got {}, expected {}",
        fx.hp(fx.foe).to_int(),
        expected_foe.to_int()
    );

    // 7.42 BKB: Sunder does NOT pierce Debuff Immunity on enemies.
    let mut fx_bkb = tb_fixture(300);
    fx_bkb.set_level_and_skills(fx_bkb.hero, 6, [0, 0, 0, 0, 0, 1, 1]);
    give_item(
        &mut fx_bkb.world,
        fx_bkb.foe,
        SlotId(1),
        item_by_key("item_black_king_bar"),
    );
    fx_bkb.use_item(1, 0, Target::None);
    fx_bkb.step(2);
    let tb_max2 = fx_bkb.max_hp(fx_bkb.hero);
    fx_bkb.world.health.get_mut(fx_bkb.hero).unwrap().hp = Fixed {
        raw: tb_max2.raw / 5,
    };
    let foe_hp_bkb = fx_bkb.hp(fx_bkb.foe);
    let caster_hp_bkb = fx_bkb.hp(fx_bkb.hero);
    let immune = stats_of(&fx_bkb.world, fx_bkb.foe).spell_immune;
    assert!(immune);
    assert!(!fx_bkb.world.begin_ability(
        fx_bkb.hero,
        bota_proto::AbilitySlot(SUNDER),
        Target::Unit(wire_id(fx_bkb.foe))
    ));
    assert_eq!(fx_bkb.hp(fx_bkb.foe), foe_hp_bkb);
    assert_eq!(fx_bkb.hp(fx_bkb.hero), caster_hp_bkb);

    // Ally Sunder works without triggering Linken's/Lotus.
    let mut fx_ally = tb_fixture(2000);
    fx_ally.set_level_and_skills(fx_ally.hero, 18, [0, 0, 0, 0, 0, 3, 1]);
    let ally = fx_ally.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    let ally_max = fx_ally.max_hp(ally);
    fx_ally.world.health.get_mut(ally).unwrap().hp = Fixed {
        raw: ally_max.raw / 5,
    };
    fx_ally.cast(0, SUNDER, Target::Unit(wire_id(ally)));
    fx_ally.step(15);
    assert_eq!(
        fx_ally.hp(ally),
        ally_max,
        "Ally Sunder must heal ally to TB's HP%"
    );
}

#[test]
fn sunder_swaps_health_in_both_directions_under_ice_blast() {
    for caster_gains_hp in [false, true] {
        let mut f = tb_fixture(250);
        f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
        f.set_level_and_skills(f.hero, 6, [0, 0, 0, 0, 0, 1, 1]);
        let (low, high) = if caster_gains_hp {
            (f.hero, f.foe)
        } else {
            (f.foe, f.hero)
        };
        f.world.health.get_mut(low).unwrap().hp = Fixed::from_int(200);
        let high_hp = f.hp(high);
        for unit in [f.hero, f.foe] {
            f.world.apply_ability_mod(
                unit,
                ModifierKind::IceBlast {
                    dps: 0,
                    kill_pct: 12,
                    since: 0,
                    damage_amp_bp: 10_000,
                },
                Some(f.foe),
                AbilityId::ICE_BLAST,
                Some(300),
            );
        }
        f.cast(0, SUNDER, Target::Unit(wire_id(f.foe)));
        f.step(16);
        assert!(f.has_effect(low, EffectId::ICE_BLAST));
        assert!(f.has_effect(high, EffectId::ICE_BLAST));
        assert_eq!(f.hp(low), f.max_hp(low));
        assert!(f.hp(high) < high_hp);
    }
}

#[test]
fn sunder_refuses_debuff_immune_targets_before_windup() {
    use crate::game::{Command, PendingCast};
    use bota_proto::{AbilitySlot, RejectReason};

    for side in [Team::Radiant, Team::Dire] {
        let mut f = tb_fixture(300);
        let mark = f.spawn_seated(2, side, HeroId::PUDGE, (250, 0));
        f.set_level_and_skills(f.hero, 6, [0, 0, 0, 0, 0, 1, 1]);
        give_item(
            &mut f.world,
            mark,
            SlotId(2),
            item_by_key("item_black_king_bar"),
        );
        f.use_item(2, 0, Target::None);
        assert!(f.world.is_debuff_immune(mark));
        f.world.health.get_mut(f.hero).unwrap().hp = Fixed {
            raw: f.max_hp(f.hero).raw / 5,
        };
        f.world.fill_pools(mark);
        let button = super::hero_harness::button_of_book_slot(&f.world, 0, SUNDER);
        let slot = AbilitySlot(SUNDER);
        let target = Target::Unit(wire_id(mark));
        let order = Order::Cast {
            slot: button,
            target,
        };
        assert_eq!(
            f.world.check_order(SlotId(0), None, &order, false),
            Err(RejectReason::WrongTargetKind)
        );
        for _ in 0..2 {
            f.world.advance_trusted(&[Command {
                slot: SlotId(0),
                unit: None,
                queue: false,
                seq: 0,
                order,
            }]);
            assert!(!f.world.is_casting(f.hero));
            assert_eq!(f.world.pending_cast(f.hero), None);
        }
        f.world
            .order_cast(f.hero, PendingCast::Ability { slot, target });
        f.step(1);
        assert!(!f.world.is_casting(f.hero));
        assert_eq!(f.world.pending_cast(f.hero), None);

        let mana = f.world.mana.get(f.hero).unwrap().mana;
        let own_hp = f.hp(f.hero);
        let target_hp = f.hp(mark);
        assert!(!f.world.begin_ability(f.hero, slot, target));
        assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
        assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
        assert_eq!(f.hp(f.hero), own_hp);
        assert_eq!(f.hp(mark), target_hp);
    }
}

#[test]
fn terrorblade_talents_illusion_cap_and_reset_teardown() {
    let mut fx = tb_fixture(400);
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 0, 0, 3, 1]);

    // L10L (-2s Conjure Image cooldown: 16s -> 14s) and L25R (-30s Sunder cooldown: 40s -> 10s).
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, AbilityId::CONJURE_IMAGE, 4),
        16 * rules::TICKS_PER_SECOND
    );
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
    );
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, AbilityId::CONJURE_IMAGE, 4),
        14 * rules::TICKS_PER_SECOND
    );

    assert_eq!(
        fx.world.ability_cooldown(fx.hero, AbilityId::SUNDER, 3),
        40 * rules::TICKS_PER_SECOND
    );
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    );
    assert_eq!(
        fx.world.ability_cooldown(fx.hero, AbilityId::SUNDER, 3),
        10 * rules::TICKS_PER_SECOND
    );

    // Conjure Image bounded cap (10).
    let mut first = None;
    for index in 0..11 {
        if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
            for s in &mut book.slots {
                s.cooldown = 0;
            }
        }
        let max_mana = fx.world.stats.get(fx.hero).unwrap().max_mana;
        if let Some(m) = fx.world.mana.get_mut(fx.hero) {
            m.mana = max_mana;
        }
        fx.cast(0, CONJURE_IMAGE, Target::None);
        fx.step(6);
        if index == 0 {
            first = owned_illusions(&fx).first().copied();
            assert!(first.is_some());
        }
        assert_eq!(owned_illusions(&fx).len(), (index + 1).min(10));
    }
    assert!(!fx.world.entities.contains(first.unwrap()));
    let conjure_count = owned_illusions(&fx)
        .into_iter()
        .filter(|&e| {
            fx.world.modifiers.get(e).is_some_and(|m| {
                m.active().any(|h| {
                    h.kind == ModifierKind::Illusion
                        && h.inflictor == Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE))
                })
            })
        })
        .count();
    assert_eq!(conjure_count, 10);

    fx.cast(0, REFLECTION, Target::Pos(fx.pos(fx.foe)));
    fx.step(10);
    let max_mana = stats_of(&fx.world, fx.hero).max_mana;
    fx.world.mana.get_mut(fx.hero).unwrap().mana = max_mana;
    grant_scepter(&mut fx.world, fx.hero);
    fx.cast(0, TERROR_WAVE, Target::None);
    assert!(!fx.world.terrorblade.reflections.is_empty());
    assert!(!fx.world.terrorblade.terror_waves.is_empty());
    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    assert!(owned_illusions(&fx).is_empty());
    assert!(fx.world.terrorblade.terror_waves.is_empty());
    assert!(fx.world.terrorblade.reflections.is_empty());
    assert!(
        fx.world
            .abilities
            .get(fx.hero)
            .is_some_and(|b| b.slots.len() <= 8)
    );
}

#[test]
fn reflection_has_no_player_authority_or_shared_vision_and_shows_only_its_own_sheet() {
    let mut fx = tb_fixture(350);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0, 0, 0, 1]);
    fx.cast(0, REFLECTION, Target::Pos(fx.pos(fx.foe)));
    fx.step(12);
    let reflection = owned_illusions(&fx)[0];
    let unit = wire_id(reflection);
    assert_eq!(
        fx.world
            .illusion
            .get(reflection)
            .unwrap()
            .item_potency
            .basis_points(),
        2500
    );
    assert!(fx.has_effect(reflection, EffectId::DARK_UNITY));
    for seat in [SlotId(0), SlotId(1)] {
        assert_eq!(
            fx.world.check_order(
                seat,
                Some(unit),
                &Order::Move {
                    target: Target::None
                },
                false
            ),
            Err(bota_proto::RejectReason::NotYourUnit)
        );
    }
    let another = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (300, 0));
    assert!(!fx.world.can_see_of(reflection, another));

    fx.world.all_vision = false;
    fx.world.transform.get_mut(fx.hero).unwrap().pos = fx.mid + Vec2::from_ints(-3500, 0);
    fx.world.refresh_sight();
    assert!(!fx.world.shows(Team::Dire, fx.hero));
    assert!(!fx.world.can_see_point(Team::Radiant, fx.pos(reflection)));
    let view = fx.world.view(Team::Dire);
    let copy = view.units.iter().find(|entry| entry.id == unit).unwrap();
    assert_eq!(copy.owner, None);
    assert_eq!(copy.hero, Some(HeroId::PUDGE));
    assert_eq!(copy.level, 1);
    assert_eq!(copy.vision_radius, None);
    assert_eq!(
        fx.world.view_full().unit(unit).unwrap().vision_radius,
        Some(Fixed::ZERO)
    );
    assert!(
        copy.effects
            .iter()
            .any(|effect| effect.id == EffectId::ILLUSION)
    );
    assert!(!view.units.iter().any(|entry| entry.id == wire_id(fx.hero)));
}

#[test]
fn reflection_activates_if_bkb_expires_before_its_own_slow() {
    let mut fx = tb_fixture(350);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0, 0, 0, 1]);
    give_item(
        &mut fx.world,
        fx.foe,
        SlotId(1),
        item_by_key("item_black_king_bar"),
    );
    fx.use_item(1, 0, Target::None);
    fx.step(2);
    let speed = stats_of(&fx.world, fx.foe).move_speed;
    assert!(stats_of(&fx.world, fx.foe).spell_immune);
    fx.cast(0, REFLECTION, Target::Pos(fx.pos(fx.foe)));
    fx.step(10);
    assert!(owned_illusions(&fx).is_empty());
    assert_eq!(stats_of(&fx.world, fx.foe).move_speed, speed);
    assert!(fx.has_effect(fx.foe, EffectId::REFLECTION_SLOW));

    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Expired, |held| {
            held.inflictor == Some(Inflictor::Item(item_by_key("item_black_king_bar")))
        });
    fx.world.ensure_stats(fx.foe);
    fx.step(1);
    assert_eq!(owned_illusions(&fx).len(), 1);
    assert_fixed_near(
        stats_of(&fx.world, fx.foe).move_speed,
        speed.mul_ratio(70, 100), // move_slow 30% at rank 4
        "the slow lands once the immunity ends",
    );

    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    fx.step(1);
    assert!(owned_illusions(&fx).is_empty());
    assert!(fx.world.terrorblade.reflections.is_empty());
}

#[test]
fn sunder_lotus_reflection_uses_the_original_talent_floor_through_linkens() {
    let mut fx = tb_fixture(300);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 0, 3, 1]);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(2),
        },
    );
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LOTUS_ORB);
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx.use_item_on(1, 0, fx.foe);
    assert!(fx.wears(fx.foe, ModifierKind::EchoShell));
    let hero_max = fx.max_hp(fx.hero);
    let foe_max = fx.max_hp(fx.foe);
    fx.world.health.get_mut(fx.foe).unwrap().hp = Fixed {
        raw: foe_max.raw / 10,
    };
    assert!(fx.world.begin_ability(
        fx.hero,
        bota_proto::AbilitySlot(SUNDER),
        Target::Unit(wire_id(fx.foe))
    ));
    assert_eq!(fx.hp(fx.foe), foe_max);
    let percent_bp = i64::from(foe_max.raw / 10) * 10_000 / i64::from(foe_max.raw);
    let expected = Fixed {
        raw: (i64::from(hero_max.raw) * percent_bp / 10_000) as i32,
    };
    assert_eq!(fx.hp(fx.hero), expected);
    assert!(
        fx.world.inventory.get(fx.foe).unwrap().slots[1]
            .as_ref()
            .unwrap()
            .cooldown
            > 0
    );
}

#[test]
fn metamorphosis_removes_zeal_and_terror_wave_preserves_remaining_form() {
    let mut fx = tb_fixture(650);
    fx.set_level_and_skills(fx.hero, 7, [0, 0, 4, 0, 0, 0, 1]);
    grant_shard(&mut fx.world, fx.hero);
    grant_scepter(&mut fx.world, fx.hero);
    fx.cast(0, DEMON_ZEAL, Target::None);
    fx.step(7);
    assert!(fx.has_effect(fx.hero, EffectId::DEMON_ZEAL));
    fx.cast(0, METAMORPHOSIS, Target::None);
    fx.step(12);
    assert!(fx.has_effect(fx.hero, EffectId::METAMORPHOSIS));
    assert!(!fx.has_effect(fx.hero, EffectId::DEMON_ZEAL));
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[3].cooldown = 0;
    assert_eq!(
        fx.world.check_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: bota_proto::AbilitySlot(3),
                target: Target::None,
            },
            false
        ),
        Err(bota_proto::RejectReason::Disabled)
    );
    fx.cast(0, TERROR_WAVE, Target::None);
    let form = fx
        .world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::METAMORPHOSIS)
        .unwrap();
    assert!(form.ticks_left.unwrap() > 45 * rules::TICKS_PER_SECOND);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_range,
        Fixed::from_int(600)
    );
}

#[test]
fn terror_wave_damages_a_creep_without_fearing_it() {
    let mut fx = tb_fixture(550);
    let position = fx.mid + Vec2::from_ints(375, 0);
    let creep = super::hero_harness::spawn_creep(&mut fx.world, Team::Dire, position);
    grant_scepter(&mut fx.world, fx.hero);
    let events = fx.cast_events((0, TERROR_WAVE, Target::None), 36);
    let wave: Vec<i32> = events
        .iter()
        .filter_map(|event| match event {
            crate::game::Event::Fact {
                kind:
                    bota_proto::EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Ability(AbilityId::TERROR_WAVE)),
                        ..
                    },
                ..
            } if *target == wire_id(creep) => Some(*amount),
            _ => None,
        })
        .collect();
    assert_eq!(wave, [250], "a creep has no magic resistance");
    assert!(!fx.has_effect(creep, EffectId::TERROR_WAVE_FEAR));
}

#[test]
fn conjure_image_is_identified_as_an_illusion_in_enemy_snapshots() {
    let mut f = tb_fixture(400);
    f.set_level_and_skills(f.hero, 1, [0, 1, 0, 0, 0, 0, 1]);
    f.cast(0, CONJURE_IMAGE, Target::None);
    f.step(7);
    let image = owned_illusions(&f)[0];
    let view = f.world.view(Team::Dire);
    let copy = view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(image))
        .unwrap();
    assert!(
        copy.effects
            .iter()
            .any(|effect| effect.id == EffectId::ILLUSION)
    );
}

#[test]
fn reflection_keeps_other_casters_link_when_one_slow_is_removed() {
    let mut f = tb_fixture(350);
    let other = f.spawn_seated(2, Team::Radiant, HeroId::TERRORBLADE, (0, 300));
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 0, 0, 1]);
    f.set_level_and_skills(other, 7, [4, 0, 0, 0, 0, 0, 1]);
    let target = Target::Pos(f.pos(f.foe));
    f.cast(0, REFLECTION, target);
    f.cast(2, REFLECTION, target);
    f.step(12);
    assert_eq!(f.world.terrorblade.reflections.len(), 2);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Expired, |held| {
            held.kind.effect_id() == EffectId::REFLECTION_SLOW && held.source == Some(f.hero)
        });
    f.step(1);
    assert!(owned_illusions(&f).is_empty());
    assert_eq!(f.world.terrorblade.reflections.len(), 1);
    assert_eq!(f.world.terrorblade.reflections[0].owner, other);
}

#[test]
fn sunder_refuses_debuff_immune_enemies_before_payment() {
    let mut f = tb_fixture(300);
    f.set_level_and_skills(f.hero, 6, [0, 0, 0, 0, 0, 1, 1]);
    f.world.put_modifier(
        f.foe,
        crate::game::Modifier::new(ModifierKind::SpellImmunity, None, None, Some(120)),
    );
    let mana = f.world.mana.get(f.hero).unwrap().mana;
    let slot = bota_proto::AbilitySlot(SUNDER);
    assert!(
        f.world
            .validate_order(
                SlotId(0),
                None,
                &Order::Cast {
                    slot,
                    target: Target::Unit(wire_id(f.foe)),
                },
            )
            .is_err()
    );
    assert!(
        !f.world
            .begin_ability(f.hero, slot, Target::Unit(wire_id(f.foe)))
    );
    assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
    assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
}

#[test]
fn sunder_refuses_debuff_immune_ally_before_windup() {
    let mut f = tb_fixture(300);
    f.set_level_and_skills(f.hero, 6, [0, 0, 0, 0, 0, 1, 1]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    f.world.put_modifier(
        ally,
        crate::game::Modifier::new(ModifierKind::SpellImmunity, None, None, Some(120)),
    );
    let mana = f.world.mana.get(f.hero).unwrap().mana;
    let slot = bota_proto::AbilitySlot(SUNDER);
    assert!(
        f.world
            .validate_order(
                SlotId(0),
                None,
                &Order::Cast {
                    slot,
                    target: Target::Unit(wire_id(ally)),
                },
            )
            .is_err()
    );
    assert!(
        !f.world
            .begin_ability(f.hero, slot, Target::Unit(wire_id(ally)))
    );
    assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
    assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
}

#[test]
fn dark_unity_renews_a_held_aura_without_rederiving_the_illusion() {
    let mut fx = tb_fixture(500);
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0, 0, 0, 1]);
    fx.cast(0, CONJURE_IMAGE, Target::None);
    fx.step(8);
    let ill = owned_illusions(&fx)[0];
    let held = *fx
        .world
        .modifiers
        .get(ill)
        .expect("illusion modifiers")
        .active()
        .find(|held| held.kind.effect_id() == EffectId::DARK_UNITY)
        .expect("Dark Unity on the nearby illusion");
    let full = held.ticks_left.expect("an aura's modifier lingers");
    let damage = stats_of(&fx.world, ill).damage;
    fx.world.flush_dirty_stats();

    // Unchanged but for its timer: only the timer is renewed.
    let fresh = held;
    fx.world
        .modifiers
        .get_mut_untracked(ill)
        .expect("illusion modifiers")
        .0
        .iter_mut()
        .filter(|on| on.kind.effect_id() == EffectId::DARK_UNITY)
        .for_each(|on| on.ticks_left = Some(1));
    fx.world.renew_or_put_stat_modifier(ill, fresh);
    assert!(
        !fx.world.modifiers.stat_changed(ill.index()),
        "renewing an unchanged aura must not mark the illusion's stats dirty"
    );
    let renewed: Vec<_> = fx
        .world
        .modifiers
        .get(ill)
        .unwrap()
        .active()
        .copied()
        .collect();
    let renewed: Vec<_> = renewed
        .iter()
        .filter(|on| on.kind.effect_id() == EffectId::DARK_UNITY)
        .collect();
    assert_eq!(renewed.len(), 1);
    assert_eq!(renewed[0].ticks_left, Some(full));
    assert_eq!(renewed[0].ticks_total, Some(full));

    // A changed bonus is put on again and re-derived.
    let ModifierKind::StatMod {
        effect,
        stackable,
        mut delta,
        flags,
    } = held.kind
    else {
        panic!("Dark Unity is a stat modifier");
    };
    delta.outgoing_damage_pct = 0;
    let weaker = crate::game::Modifier {
        kind: ModifierKind::StatMod {
            effect,
            stackable,
            delta,
            flags,
        },
        ..held
    };
    fx.world.renew_or_put_stat_modifier(ill, weaker);
    assert_eq!(stats_of(&fx.world, ill).damage * 160 / 100, damage);
}

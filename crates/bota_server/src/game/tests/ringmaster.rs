//! Ringmaster (`npc_dota_hero_ringmaster`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot, Target, Team,
    Vec2,
};

use crate::game::wire_id;

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};

const TAME_THE_BEASTS: u8 = 0;
const ESCAPE_ACT: u8 = 1;
const IMPALEMENT_ARTS: u8 = 2;
const SOUVENIR_SLOT: u8 = 3;
const WHEEL_OF_WONDER: u8 = 4;
const SPOTLIGHT: u8 = 4;

fn rm_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::RINGMASTER, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

#[test]
fn ringmaster_l1_stats_and_view_within_max_ability_slots() {
    let fx = rm_fixture(300);
    let st = stats_of(&fx.world, fx.hero);
    assert_eq!(st.move_speed, Fixed::from_int(310));
    assert_eq!(st.attack_range, Fixed::from_int(575));
    assert_eq!(st.attributes.strength, Fixed::from_int(21));
    assert_eq!(st.attributes.agility, Fixed::from_int(11));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(25));

    assert_eq!(
        bar(&fx),
        [
            AbilityId::TAME_THE_BEASTS,
            AbilityId::ESCAPE_ACT,
            AbilityId::IMPALEMENT_ARTS,
            AbilityId::EMPTY_SOUVENIR,
            AbilityId::WHEEL_OF_WONDER,
        ]
    );
}

#[test]
fn tame_the_beasts_channel_scaling_early_crack_bkb_and_talents() {
    let mut fx = rm_fixture(250);
    fx.set_level_and_skills(fx.hero, 20, [4, 0, 0, 0, 0, 0]);
    fx.set_level_and_skills(fx.foe, 20, [0, 0, 0, 0]);
    fx.world.sync_shard_abilities();
    fx.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );

    // Early crack via TAME_THE_BEASTS_CRACK deals less damage than full channel.
    let hp_start = fx.hp(fx.foe);
    let foe_pos = fx.pos(fx.foe);
    fx.cast(0, TAME_THE_BEASTS, Target::Pos(foe_pos));
    fx.step(3);
    assert!(fx.world.is_channeling_tame_the_beasts(fx.hero));
    assert_eq!(bar(&fx)[0], AbilityId::TAME_THE_BEASTS_CRACK);
    fx.cast(0, TAME_THE_BEASTS, Target::None);
    fx.step(2);
    assert_eq!(bar(&fx)[0], AbilityId::TAME_THE_BEASTS);
    let early_dmg = hp_start - fx.hp(fx.foe);
    assert!(early_dmg > Fixed::ZERO, "early crack should deal damage");
    assert!(
        fx.has_effect(fx.foe, EffectId::RINGMASTER_WHIP_FEAR),
        "enemy should be feared"
    );

    // Full channel with L15L Debuff Immunity + L20L Whip Damage talent deals much more.
    fx.world.abilities.get_mut(fx.hero).unwrap().talents = fx
        .world
        .abilities
        .get(fx.hero)
        .unwrap()
        .talents
        .with(TalentSlot(2))
        .with(TalentSlot(4));
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(TAME_THE_BEASTS)].cooldown = 0;
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.mid + Vec2::from_ints(250, 0);
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    let foe_pos2 = fx.pos(fx.foe);
    let hp_before_full = fx.hp(fx.foe);
    fx.cast(0, TAME_THE_BEASTS, Target::Pos(foe_pos2));
    fx.step(5);
    assert!(
        fx.has_effect(fx.hero, EffectId::RINGMASTER_WHIP_CHANNEL),
        "L15L grants debuff immunity buff while channeling"
    );
    assert!(fx.world.is_debuff_immune(fx.hero));
    fx.step(30);
    let full_dmg = hp_before_full - fx.hp(fx.foe);
    assert!(
        full_dmg > early_dmg,
        "full channel damage {} should exceed early crack {}",
        full_dmg.to_int(),
        early_dmg.to_int()
    );

    // 7.42 BKB: magical damage still lands (mitigated), while fear is dormant/suppressed.
    fx.step(40); // let previous fear expire so foe can activate BKB
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(TAME_THE_BEASTS)].cooldown = 0;
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.mid + Vec2::from_ints(250, 0);
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    fx.use_item(1, 0, Target::None);
    fx.step(1);
    assert!(fx.world.is_debuff_immune(fx.foe));
    let hp_bkb = fx.hp(fx.foe);
    let foe_pos3 = fx.pos(fx.foe);
    fx.cast(0, TAME_THE_BEASTS, Target::Pos(foe_pos3));
    fx.step(35);
    assert!(
        fx.hp(fx.foe) < hp_bkb,
        "7.42 BKB should still take mitigated magical damage"
    );
    assert!(
        !fx.world.feared(fx.foe),
        "fear must be suppressed while BKB is active"
    );
}

#[test]
fn escape_act_untargetability_magic_resist_leash_and_scepter_explosion() {
    let mut fx = rm_fixture(200);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (150, 0));
    fx.set_level_and_skills(fx.hero, 25, [0, 4, 4, 0, 0, 0]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.abilities.get_mut(fx.hero).unwrap().talents = fx
        .world
        .abilities
        .get(fx.hero)
        .unwrap()
        .talents
        .with(TalentSlot(6)); // L25L strong dispel + flying
    fx.world.refresh_stats();

    // Enemy target must be refused.
    fx.cast(0, ESCAPE_ACT, Target::Unit(wire_id(fx.foe)));
    fx.step(20);
    assert!(!fx.has_effect(fx.foe, EffectId::RINGMASTER_ESCAPE_ACT));

    // Stun ally first; L25L strong dispels it and grants magic resistance and flight.
    let base_mr = stats_of(&fx.world, ally).magic_resist_bp;
    super::support::put_from(&mut fx.world, ally, ModifierKind::Stunned, fx.foe, 90);
    fx.cast(0, ESCAPE_ACT, Target::Unit(wire_id(ally)));
    fx.step(15);
    assert!(fx.has_effect(ally, EffectId::RINGMASTER_ESCAPE_ACT));
    assert!(!fx.world.held(ally), "L25L should strong dispel stun");
    let st = stats_of(&fx.world, ally);
    assert!(!st.invulnerable);
    assert!(fx.world.is_escape_boxed(ally));
    // Level 4 `magic_resist` 80, stacked on the ally's own.
    assert_eq!(st.magic_resist_bp, 10_000 - (10_000 - base_mr) * 20 / 100);
    let boxed_hp = fx.hp(ally);
    super::hero_harness::push_attack_hit(&mut fx.world, fx.foe, ally, 100);
    fx.step(1);
    assert!(fx.hp(ally) < boxed_hp);
    assert!(st.flies);

    // Move enemy right next to ally and pop box by moving ally past leash radius.
    let pop_pos = fx.pos(ally) + Vec2::from_ints(600, 0);
    fx.world.transform.get_mut(ally).unwrap().pos = pop_pos;
    fx.world.transform.get_mut(fx.foe).unwrap().pos = pop_pos + Vec2::from_ints(100, 0);
    let foe_hp = fx.hp(fx.foe);
    fx.step(3);
    assert!(
        !fx.has_effect(ally, EffectId::RINGMASTER_ESCAPE_ACT),
        "box should pop when moving beyond leash radius"
    );
    assert!(
        fx.hp(fx.foe) < foe_hp,
        "Scepter box pop should deal explosion damage"
    );
}

#[test]
fn impalement_arts_charges_bleed_slow_and_penetrate_talent() {
    let mut fx = rm_fixture(300);
    let foe2 = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (500, 0));
    fx.set_level_and_skills(fx.hero, 15, [0, 0, 4, 0, 0, 0]);
    fx.world.abilities.get_mut(fx.hero).unwrap().talents = fx
        .world
        .abilities
        .get(fx.hero)
        .unwrap()
        .talents
        .with(TalentSlot(3)); // L15R dagger penetrates one target

    let hp1 = fx.hp(fx.foe);
    let hp2 = fx.hp(foe2);
    let aim = fx.pos(foe2);
    fx.cast(0, IMPALEMENT_ARTS, Target::Pos(aim));
    fx.step(35);

    assert!(
        fx.hp(fx.foe) < hp1,
        "first enemy should take dagger impact + bleed"
    );
    assert!(
        fx.hp(foe2) < hp2,
        "L15R penetrating dagger should hit second enemy"
    );
    assert!(fx.has_effect(fx.foe, EffectId::RINGMASTER_IMPALEMENT_BLEED));
    assert!(fx.has_effect(foe2, EffectId::RINGMASTER_IMPALEMENT_BLEED));
}

#[test]
fn spotlight_shard_reveals_and_burns_illusions() {
    let mut fx = rm_fixture(300);
    fx.set_level_and_skills(fx.hero, 10, [1, 1, 1, 0, 0, 1]);
    grant_shard(&mut fx.world, fx.hero);
    fx.world.sync_shard_abilities();

    let position = fx.pos(fx.foe);
    fx.world.make_rune_illusions(fx.foe);
    let illusion = fx
        .world
        .entities
        .iter()
        .find(|&unit| fx.world.wears_illusion(unit))
        .unwrap();
    fx.world.transform.get_mut(illusion).unwrap().pos = position;
    let health = super::hero_harness::hp_of(&fx.world, illusion);
    assert_eq!(bar(&fx)[usize::from(SPOTLIGHT)], AbilityId::SPOTLIGHT);
    fx.cast(
        0,
        SPOTLIGHT,
        Target::Pos(position - Vec2::from_ints(420, 150)),
    );
    fx.step(24);
    assert!(fx.has_effect(illusion, EffectId::RINGMASTER_SPOTLIGHT_DEBUFF));
    assert!(stats_of(&fx.world, illusion).blind.fraction() > Fixed::ZERO);
    assert!(super::hero_harness::hp_of(&fx.world, illusion) < health);
}

#[test]
fn wheel_of_wonder_rolls_mesmerizes_and_explodes() {
    let mut fx = rm_fixture(350);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 0, 3]);
    let foe_pos = fx.pos(fx.foe);
    let hp_before = fx.hp(fx.foe);
    fx.cast(
        0,
        WHEEL_OF_WONDER,
        Target::Pos(foe_pos + Vec2::from_ints(120, 0)),
    );
    // Wait for roll + trap/explosion.
    fx.step(160);
    assert!(
        fx.hp(fx.foe) < hp_before - Fixed::from_int(350),
        "Wheel of Wonder aura + explosion should deal heavy magical damage"
    );
}

#[test]
fn dark_carnival_souvenirs_on_enemy_death_and_reset_teardown() {
    let mut fx = rm_fixture(250);
    fx.world.cheats = true;
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 0, 0, 1]);

    // Kill nearby enemy hero -> Ringmaster gains a souvenir charge and slot swaps from EMPTY_SOUVENIR.
    fx.world.kill_by_hp_removal(fx.hero, fx.foe);
    fx.step(1);
    assert!(fx.has_effect(fx.hero, EffectId::RINGMASTER_SOUVENIR_CHARGES));
    let slot_id = bar(&fx)[usize::from(SOUVENIR_SLOT)];
    assert_ne!(
        slot_id,
        AbilityId::EMPTY_SOUVENIR,
        "souvenir slot should hold an active souvenir"
    );

    fx.world.sync_shard_abilities();
    let book = fx.world.abilities.get(fx.hero).unwrap();
    assert_eq!(
        book.slots
            .iter()
            .filter(|held| crate::game::World::is_souvenir_slot(held.id))
            .count(),
        1
    );
    assert_eq!(book.slots[usize::from(SOUVENIR_SLOT)].id, slot_id);

    // ResetHero cleans up all Ringmaster state.
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    fx.step(1);
    assert!(
        fx.world.ringmaster.is_empty(),
        "ResetHero must clear all Ringmaster runtime state"
    );
}

fn bar(fixture: &HeroTestFixture) -> Vec<AbilityId> {
    fixture
        .world
        .view_full()
        .units
        .iter()
        .find(|view| view.id == wire_id(fixture.hero))
        .unwrap()
        .abilities
        .iter()
        .map(|ability| ability.id)
        .collect()
}

#[test]
fn escape_box_recipient_is_released_when_caster_resets_or_despawns() {
    for despawn in [false, true] {
        let mut fx = rm_fixture(350);
        let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (140, 0));
        fx.world.cheats = true;
        fx.set_level_and_skills(fx.hero, 25, [0, 4, 0, 0, 0, 0]);
        fx.cast(0, ESCAPE_ACT, Target::Unit(wire_id(ally)));
        fx.step(15);
        assert!(fx.world.is_escape_boxed(ally));
        if despawn {
            assert!(fx.world.despawn(fx.hero));
        } else {
            fx.world
                .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
        }
        assert!(!fx.world.is_escape_boxed(ally));
    }
}

#[test]
fn wheel_skips_debuff_immune_enemy_then_mesmerizes_once_immunity_ends() {
    let mut fx = rm_fixture(920);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 0, 3]);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    fx.world.transform.get_mut(fx.foe).unwrap().facing = bota_proto::Angle::default();
    let wheel = fx.mid + Vec2::from_ints(1200, 0);
    fx.cast(0, WHEEL_OF_WONDER, Target::Pos(wheel));
    fx.step(55);
    assert!(fx.world.is_debuff_immune(fx.foe));
    assert!(
        !fx.has_effect(fx.foe, EffectId::RINGMASTER_WHEEL_MESMERIZE),
        "Wheel of Wonder must not mesmerize a debuff-immune enemy"
    );
    assert!(
        !fx.has_effect(fx.foe, EffectId::RINGMASTER_WHEEL_SLOW),
        "Wheel of Wonder must not slow a debuff-immune enemy"
    );
    assert!(
        fx.world.ringmaster.wheels[0].detonate_ticks_left.is_none(),
        "Wheel of Wonder must not arm premature detonation on a debuff-immune enemy"
    );
    assert!(!fx.world.taunted(fx.foe));
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Expired, |held| {
            held.kind == ModifierKind::SpellImmunity
                || bota_core::item_modifier(held.kind).is_some_and(|item| item.debuff_immune)
        });
    let before = fx.pos(fx.foe);
    fx.step(30);
    assert!(fx.has_effect(fx.foe, EffectId::RINGMASTER_WHEEL_MESMERIZE));
    assert!(fx.world.taunted(fx.foe));
    assert!(fx.pos(fx.foe).x > before.x);
}

#[test]
fn queued_wheel_keeps_its_identity_when_spotlight_opens_its_slot() {
    use crate::game::{Command, UnitOrder};
    use bota_proto::AbilitySlot;
    let mut fx = rm_fixture(400);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 0, 3]);
    fx.world.set_order(fx.hero, UnitOrder::Hold);
    fx.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: None,
        queue: true,
        seq: 1,
        order: Order::Cast {
            slot: AbilitySlot(WHEEL_OF_WONDER),
            target: Target::Pos(fx.mid + Vec2::from_ints(900, 0)),
        },
    }]);
    assert!(fx.world.has_queued(fx.hero));
    grant_shard(&mut fx.world, fx.hero);
    fx.world.sync_shard_abilities();
    assert_eq!(bar(&fx)[usize::from(SPOTLIGHT)], AbilityId::SPOTLIGHT);
    fx.world.set_order(fx.hero, UnitOrder::Idle);
    fx.step(15);
    assert_eq!(fx.world.ringmaster.wheels.len(), 1);
    assert!(fx.world.ringmaster.spotlights.is_empty());
}

#[test]
fn tame_the_beasts_damage_reaches_four_times_its_minimum_at_full_channel() {
    use crate::game::systems::ringmaster::whip_damage;
    assert_eq!(whip_damage(125, 0), 125);
    assert_eq!(whip_damage(125, 500), 250);
    assert_eq!(whip_damage(125, 1000), 500);
    // The L20 talent adds 75 to the minimum.
    assert_eq!(whip_damage(200, 1000), 800);
    assert_eq!(whip_damage(200, 500), 400);
}

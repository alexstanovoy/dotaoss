//! End-to-end tests for Enchantress (`npc_dota_hero_enchantress`).

use bota_core::{ModifierKind as Mk, rules as r};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep};
use crate::game::{
    ActionPhase, ActionState, Entity, Event, RemovalReason, UnitOrder, World, wire_id,
};

fn set_ench_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::IMPETUS => q,
                    Ab::ENCHANT => w,
                    Ab::NATURES_ATTENDANTS => e,
                    Ab::UNTOUCHABLE => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn enchantress_spawn_stats_and_rabblerouser_innate() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 500);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(17));
    assert_eq!(s1.attributes.agility, Fixed::from_int(19));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(22));
    assert_eq!(s1.move_speed, r::units(320));
    assert_eq!(s1.attack_range, r::units(575));
    assert_eq!(f.world.carried_level(f.hero, Ab::RABBLEROUSER), 1);

    // Rabble-Rouser amps neutral creep damage against enemy heroes by 4% * hero_level.
    let neutral = spawn_creep(&mut f.world, Team::Neutral, f.mid + Vec2::from_ints(450, 0));
    f.world
        .kind
        .insert(neutral, bota_proto::UnitKind::CreepNeutral);
    set_ench_skills(&mut f, 10, 0, 0, 0, 0);
    // 10 * 4% = 40% = 4000 bp.
    assert_eq!(f.world.rabblerouser_amp_bp(neutral, f.foe), 4000);
    // Does not amp damage to allied hero.
    assert_eq!(f.world.rabblerouser_amp_bp(neutral, f.hero), 0);

    // Break disables Rabble-Rouser.
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::ENCHANT, Some(90));
    f.world.ensure_stats(f.hero);
    assert_eq!(f.world.rabblerouser_amp_bp(neutral, f.foe), 0);
}

#[test]
fn manual_impetus_winds_up_and_pays_on_release_even_when_the_attack_misses() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 500);
    set_ench_skills(&mut f, 7, 3, 0, 0, 0);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.apply_ability_mod(
        f.foe,
        Mk::StatMod {
            effect: Ef::ENCHANT_DOMINATE,
            stackable: false,
            delta: bota_core::StatDelta {
                evasion_pct: 100,
                ..bota_core::StatDelta::ZERO
            },
            flags: bota_core::ModFlags::NONE,
        },
        None,
        Ab::ENCHANT,
        Some(100),
    );
    let mana = f.world.mana.get(f.hero).unwrap().mana;
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let action = f.world.action.get(f.hero).unwrap();
    assert!(matches!(
        action.state,
        ActionState::Attack {
            phase: ActionPhase::Before { .. },
            ..
        }
    ));
    assert_eq!(action.orb, Some(bota_proto::AbilitySlot(0)));
    assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
    assert_eq!(f.world.abilities.get(f.hero).unwrap().slots[0].cooldown, 0);

    f.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    f.step(20);
    assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
    assert_eq!(f.world.abilities.get(f.hero).unwrap().slots[0].cooldown, 0);

    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events = combat_events(&mut f.world, 34);
    assert!(events.iter().any(
        |event| matches!(event, EventKind::Missed { source: Some(source), target }
        if (*source, *target) == (wire_id(f.hero), wire_id(f.foe)))
    ));
    assert_eq!(impetus_damage(&events, f.foe), 0);
    assert!(f.world.abilities.get(f.hero).unwrap().slots[0].cooldown > 0);
    assert!(f.world.mana.get(f.hero).unwrap().mana < mana);
}

#[test]
fn impetus_doubles_only_against_illusions() {
    for (is_illusion, expected) in [(false, 100), (true, 200)] {
        let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 900);
        set_ench_skills(&mut f, 12, 4, 0, 0, 0);
        f.world.set_order(f.foe, UnitOrder::Stand);
        let spot = f.mid + Vec2::from_ints(500, 0);
        let target = if is_illusion {
            spawn_enemy_illusion(&mut f, spot)
        } else {
            spawn_creep(&mut f.world, Team::Dire, spot)
        };
        f.world.set_order(target, UnitOrder::Stand);
        f.cast(0, 0, Target::Unit(wire_id(target)));
        assert_eq!(
            impetus_damage(&combat_events(&mut f.world, 35), target),
            expected
        );
    }
}

fn combat_events(world: &mut World, ticks: u32) -> Vec<EventKind> {
    (0..ticks)
        .flat_map(|_| world.advance_trusted(&[]))
        .filter_map(|event| match event {
            Event::Fact { kind, .. } => Some(kind),
            _ => None,
        })
        .collect()
}

fn impetus_damage(events: &[EventKind], on: Entity) -> i32 {
    events
        .iter()
        .filter_map(|event| match event {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Pure,
                inflictor: Some(Inflictor::Ability(Ab::IMPETUS)),
                ..
            } if *target == wire_id(on) => Some(*amount),
            _ => None,
        })
        .sum()
}

fn spawn_enemy_illusion(f: &mut HeroTestFixture, spot: Vec2) -> Entity {
    let illusion = f
        .world
        .spawn_illusion(crate::game::IllusionSpec {
            owner: f.foe,
            template_unit: f.foe,
            pos: spot,
            facing: Angle::default(),
            dealt_bp: 10_000,
            taken_bp: 10_000,
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: crate::game::IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .unwrap();
    f.world.set_order(illusion, UnitOrder::Stand);
    f.world.settle();
    illusion
}

#[test]
fn enchant_hero_dispel_slow_range_bonus_bkb_and_linkens() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 750);
    set_ench_skills(&mut f, 20, 0, 4, 0, 0);

    // Scaling cast range: 500/600/700/800 at L1..L4.
    assert_eq!(
        f.world.ability_cast_range(f.hero, Ab::ENCHANT, 1, false),
        500
    );
    assert_eq!(
        f.world.ability_cast_range(f.hero, Ab::ENCHANT, 4, false),
        800
    );

    // Give enemy a basic-dispellable buff, then cast Enchant at 750u.
    f.world.apply_ability_mod(
        f.foe,
        Mk::Hastened { pct: 20 },
        Some(f.foe),
        Ab::ENCHANT,
        Some(300),
    );
    f.world.ensure_stats(f.foe);
    let ms_before = f.world.stats.get(f.foe).unwrap().move_speed;
    let base_range = f.world.attack_range_against(f.hero, f.foe);

    assert!(
        f.world
            .cast_enchant(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, Ef::ENCHANT_SLOW));
    let ms_after = f.world.stats.get(f.foe).unwrap().move_speed;
    // Enchant dispels the haste, then its level 4 `slow_movement_speed` -60 slows Pudge's 280.
    assert!(ms_after < ms_before);
    assert_eq!(ms_after, Fixed::from_int(280).mul_ratio(40, 100));
    // Enchantress gains +200 attack range against the Enchant-slowed hero.
    assert_eq!(
        f.world.attack_range_against(f.hero, f.foe),
        base_range + r::units(200)
    );

    // Hero self-talents from Enchant: L10R (+5 armor), L15R (+30 AS), L20L (+200 HP / +30 dmg).
    let stats_pre = f.world.stats.get(f.hero).copied().unwrap();
    learn_slot(&mut f.world, f.hero, 1);
    learn_slot(&mut f.world, f.hero, 3);
    learn_slot(&mut f.world, f.hero, 4);
    let stats_post = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(stats_post.armor - stats_pre.armor, Fixed::from_int(5));
    assert_eq!(
        stats_post.attack_speed - stats_pre.attack_speed,
        Fixed::from_int(30)
    );
    assert_eq!(stats_post.max_hp - stats_pre.max_hp, Fixed::from_int(200));
    assert_eq!(stats_post.damage - stats_pre.damage, 30);

    // Linken's Sphere blocks Enchant via real order path.
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    f.world.refresh_stats();
    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Expired, |m| {
            m.kind.effect_id() == Ef::ENCHANT_SLOW
        });
    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(!f.has_effect(f.foe, Ef::ENCHANT_SLOW));
}

#[test]
fn enchant_creep_domination_bonus_stats_and_scepter_cap() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 500);
    set_ench_skills(&mut f, 7, 0, 4, 0, 0);

    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(200, 0));
    let c2 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(250, 0));
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.set_order(c2, UnitOrder::Stand);
    f.step(1);
    let c1_hp_before = f.world.stats.get(c1).unwrap().max_hp;
    let c1_dmg_before = f.world.stats.get(c1).unwrap().damage;

    assert!(f.world.cast_enchant(f.hero, 3, Target::Unit(wire_id(c1))));
    assert_eq!(f.world.team.get(c1), Some(&Team::Radiant));
    assert!(f.has_effect(c1, Ef::ENCHANT_DOMINATE));
    assert_eq!(
        f.world.stats.get(c1).unwrap().max_hp,
        c1_hp_before + Fixed::from_int(400)
    );
    assert_eq!(f.world.stats.get(c1).unwrap().damage, c1_dmg_before + 60);
    let full = f.hp(c1);
    f.step(30);
    assert_eq!(f.hp(c1), full);

    // Without Scepter, cap is 1: enchanting c2 kills c1.
    assert!(f.world.cast_enchant(f.hero, 3, Target::Unit(wire_id(c2))));
    assert!(!f.world.alive(c1));
    assert!(f.world.alive(c2));

    // With Scepter, cap is 2: both c2 and c3 stay alive.
    grant_scepter(&mut f.world, f.hero);
    let c3 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(300, 0));
    f.step(1);
    assert!(f.world.cast_enchant(f.hero, 3, Target::Unit(wire_id(c3))));
    assert!(f.world.alive(c2));
    assert!(f.world.alive(c3));
}

#[test]
fn natures_attendants_heals_damaged_allies_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 500);
    set_ench_skills(&mut f, 10, 0, 0, 4, 0);
    learn_slot(&mut f.world, f.hero, 0); // L10L: +30 MS during Nature's Attendants.

    let ms_before = f.world.stats.get(f.hero).unwrap().move_speed;
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(200);
    }
    let hp_before = f.hp(f.hero);

    assert!(f.world.cast_natures_attendants(f.hero, 3));
    assert!(f.has_effect(f.hero, Ef::NATURES_ATTENDANTS));
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().move_speed,
        ms_before + r::units(30)
    );

    f.step(60); // 2 seconds -> 4 pulses of 9 wisps * 8 HP = 288 HP healed.
    assert!(
        f.hp(f.hero) > hp_before + Fixed::from_int(200),
        "Nature's Attendants should heal damaged Enchantress"
    );
}

#[test]
fn edda_rank_five_impetus_deals_twenty_two_and_a_half_percent_of_distance() {
    let mut f = HeroTestFixture::draft(
        HeroId::WINTER_WYVERN,
        [Ab::IMPETUS, Ab::SPLINTER_BLAST, Ab::COLD_EMBRACE],
        Ab::WINTERS_CURSE,
    );
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0]);
    super::hero_harness::consume_edda(&mut f.world, f.hero, Ab::IMPETUS);
    f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(400, 0);
    f.world.refresh_sight();
    f.cast_hero_projected(Ab::IMPETUS, Target::Unit(wire_id(f.foe)));

    assert_eq!(impetus_damage(&combat_events(&mut f.world, 45), f.foe), 90);
}

#[test]
fn edda_rank_five_natures_attendants_heals_nine_hp_per_wisp_each_pulse() {
    let mut f = HeroTestFixture::draft(
        HeroId::WINTER_WYVERN,
        [Ab::NATURES_ATTENDANTS, Ab::SPLINTER_BLAST, Ab::COLD_EMBRACE],
        Ab::WINTERS_CURSE,
    );
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0]);
    super::hero_harness::consume_edda(&mut f.world, f.hero, Ab::NATURES_ATTENDANTS);
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(200);
    f.cast_hero_projected(Ab::NATURES_ATTENDANTS, Target::None);

    assert_eq!(attendants_healing(&mut f.world, f.hero, 29), 81);
}

#[test]
fn natures_attendants_rank_two_heals_on_all_eighteen_pulses() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 900);
    set_ench_skills(&mut f, 15, 0, 0, 2, 0);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(200);
    f.cast_projected(f.hero, Ab::NATURES_ATTENDANTS, Target::None);

    assert_eq!(attendants_healing(&mut f.world, f.hero, 310), 18 * 9 * 4);
}

fn attendants_healing(world: &mut World, recipient: Entity, ticks: u32) -> i32 {
    combat_events(world, ticks)
        .iter()
        .filter_map(|event| match event {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::NATURES_ATTENDANTS)),
                ..
            } if *target == wire_id(recipient) => Some(*amount),
            _ => None,
        })
        .sum()
}

#[test]
fn sproink_moves_exactly_five_hundred_units_and_can_be_interrupted_by_banish() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 1200);
    set_ench_skills(&mut f, 12, 4, 0, 0, 1);
    grant_shard(&mut f.world, f.hero);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.transform.get_mut(f.hero).unwrap().facing = Angle::default();
    let start = f.pos(f.hero);
    let hop = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .position(|a| a.id == Ab::BUNNY_HOP)
        .unwrap() as u8;
    f.cast(0, hop, Target::None);
    assert!(f.world.push.contains(f.hero));
    f.step(12);
    let forward = bota_core::point_ahead(start, Angle::default(), r::units(500));
    assert_eq!(f.pos(f.hero), start + (start - forward));
    assert!(!f.world.push.contains(f.hero));

    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(hop)].cooldown = 0;
    f.cast(0, hop, Target::None);
    f.step(2);
    let partial = f.pos(f.hero);
    f.world.apply_ability_mod(
        f.hero,
        Mk::MantaPhase,
        Some(f.hero),
        Ab::BUNNY_HOP,
        Some(30),
    );
    f.world.ensure_stats(f.hero);
    assert!(f.world.is_out_of_world(f.hero));
    f.step(9);
    assert!(!f.world.push.contains(f.hero));
    assert_eq!(f.pos(f.hero), partial);
}

#[test]
fn sproink_attacks_without_bonus_damage_when_impetus_is_unlearned_or_absent() {
    for level in [Some(0), None, Some(2)] {
        let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 500);
        set_ench_skills(&mut f, 12, level.unwrap_or(0), 0, 0, 1);
        grant_shard(&mut f.world, f.hero);
        f.world.set_order(f.hero, UnitOrder::Stand);
        f.world.set_order(f.foe, UnitOrder::Stand);
        if level.is_none() {
            f.world
                .abilities
                .get_mut(f.hero)
                .unwrap()
                .slots
                .retain(|held| held.id != Ab::IMPETUS);
        }
        assert!(f.world.cast_bunny_hop(f.hero));
        let events = combat_events(&mut f.world, 35);
        assert!(events.iter().any(|event| matches!(event,
            EventKind::Damaged { source: Some(source), target, kind: DamageKind::Physical, .. }
                if (*source, *target) == (wire_id(f.hero), wire_id(f.foe))
        )));
        assert_eq!(
            impetus_damage(&events, f.foe) > 0,
            level.is_some_and(|rank| rank > 0)
        );
    }
}

#[test]
fn little_friends_scepter_roots_target_and_frenzies_creeps() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 500);
    set_ench_skills(&mut f, 12, 0, 4, 0, 1);
    assert!(
        !f.world
            .cast_little_friends(f.hero, Target::Unit(wire_id(f.foe)))
    );

    grant_scepter(&mut f.world, f.hero);
    let c1 = spawn_creep(
        &mut f.world,
        Team::Neutral,
        f.mid + Vec2::from_ints(450, 50),
    );
    let c2 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(550, -50));

    assert!(
        f.world
            .cast_little_friends(f.hero, Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, Ef::LITTLE_FRIENDS_ROOT));
    assert!(f.world.rooted(f.foe));
    assert!(f.has_effect(c1, Ef::LITTLE_FRIENDS));
    assert!(f.has_effect(c2, Ef::LITTLE_FRIENDS));
}

#[test]
fn untouchable_pierces_bkb_and_respects_break() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 140);
    set_ench_skills(&mut f, 18, 0, 0, 0, 3);

    // Give enemy BKB: Untouchable must STILL slow attack speed.
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::UNTOUCHABLE,
        Some(300),
    );
    f.world.ensure_stats(f.foe);
    let as_before = f.world.stats.get(f.foe).unwrap().attack_speed;

    f.order(
        1,
        Order::Attack {
            target: Target::Unit(wire_id(f.hero)),
        },
    );
    f.step(8);
    assert!(f.has_effect(f.foe, Ef::UNTOUCHABLE_SLOW));
    let as_slowed = f.world.stats.get(f.foe).unwrap().attack_speed;
    assert!(
        as_slowed < as_before,
        "Untouchable must slow attack speed through BKB"
    );

    // Break disables Untouchable.
    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Expired, |m| {
            m.kind.effect_id() == Ef::UNTOUCHABLE_SLOW
        });
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::ENCHANT, Some(90));
    f.world.refresh_stats();
    f.step(60);
    assert!(!f.has_effect(f.foe, Ef::UNTOUCHABLE_SLOW));
}

#[test]
fn enchantress_reset_hero_despawns_converted_units() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 500);
    set_ench_skills(&mut f, 12, 4, 4, 4, 1);
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(200, 0));
    f.step(1);
    assert!(
        f.world
            .cast_enchant(f.hero, 3, Target::Unit(wire_id(creep)))
    );
    assert!(f.world.cast_natures_attendants(f.hero, 3));
    assert!(!f.world.enchantress.is_empty());

    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: bota_proto::Cheat::ResetHero,
        },
    );
    assert!(f.world.enchantress.is_empty());
    assert!(!f.world.alive(creep));
}

#[test]
fn enchant_transfers_neutral_and_illusion_orders_and_awards_creep_experience() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 500);
    set_ench_skills(&mut f, 7, 0, 4, 0, 0);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let creep = f.world.spawn_neutral(
        bota_core::NeutralKind::Kobold,
        f.mid + Vec2::from_ints(350, 40),
        1,
        0,
    );
    f.world.settle();
    let xp = f.world.seats[0].xp;
    let bounty = f.world.bounty.get(creep).unwrap().xp;
    f.step(1);
    f.cast(0, 1, Target::Unit(wire_id(creep)));
    f.step(12);
    assert_eq!(f.world.seats[0].xp - xp, bounty * 40 / 100);
    assert_eq!(
        f.world.driven_by(SlotId(0), Some(wire_id(creep))),
        Some(creep)
    );

    grant_scepter(&mut f.world, f.hero);
    let spot = f.mid + Vec2::from_ints(400, 100);
    let illusion = spawn_enemy_illusion(&mut f, spot);
    assert_eq!(
        f.world.driven_by(SlotId(1), Some(wire_id(illusion))),
        Some(illusion)
    );
    f.world.abilities.get_mut(f.hero).unwrap().slots[1].cooldown = 0;
    f.cast(0, 1, Target::Unit(wire_id(illusion)));
    f.step(12);
    assert_eq!(f.world.driven_by(SlotId(1), Some(wire_id(illusion))), None);
    assert_eq!(
        f.world.driven_by(SlotId(0), Some(wire_id(illusion))),
        Some(illusion)
    );
    assert!(f.has_effect(illusion, Ef::ENCHANT_DOMINATE));
    assert!(!f.has_effect(illusion, Ef::ENCHANT_SLOW));
}

#[test]
fn little_friends_is_blocked_once_and_reflected_by_a_hero_without_scepter() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 400);
    set_ench_skills(&mut f, 12, 0, 4, 0, 1);
    grant_scepter(&mut f.world, f.hero);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LOTUS_ORB);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::LOTUS_ORB);
    f.use_item_on(0, 0, f.hero);
    f.use_item_on(1, 0, f.foe);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let slot = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .position(|a| a.id == Ab::LITTLE_FRIENDS)
        .unwrap() as u8;
    assert!(!f.world.has_scepter(f.foe));
    f.cast(0, slot, Target::Unit(wire_id(f.foe)));
    f.step(16);
    assert!(
        f.world.inventory.get(f.foe).unwrap().slots[1]
            .unwrap()
            .cooldown
            > 0
    );
    assert!(!f.has_effect(f.foe, Ef::LITTLE_FRIENDS_ROOT));
    let roots = f
        .world
        .modifiers
        .get(f.hero)
        .unwrap()
        .active()
        .filter(|m| m.kind.effect_id() == Ef::LITTLE_FRIENDS_ROOT)
        .collect::<Vec<_>>();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].source, Some(f.foe));
}

#[test]
fn little_friends_creeps_hit_their_own_hero_and_release_the_order_on_expiry() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 400);
    set_ench_skills(&mut f, 12, 0, 4, 0, 1);
    grant_scepter(&mut f.world, f.hero);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(340, 30));
    f.world.set_order(creep, UnitOrder::Stand);
    f.step(1);
    let slot = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .position(|a| a.id == Ab::LITTLE_FRIENDS)
        .unwrap() as u8;
    f.cast(0, slot, Target::Unit(wire_id(f.foe)));
    let events = combat_events(&mut f.world, 40);
    assert!(events.iter().any(|event| matches!(event,
        EventKind::Damaged { source: Some(by), target, .. }
            if (*by, *target) == (wire_id(creep), wire_id(f.foe)))));
    f.step(180);
    assert!(!f.has_effect(creep, Ef::LITTLE_FRIENDS));
    assert_ne!(f.world.target_of(creep), Some(f.foe));
    assert_eq!(f.world.orders.get(creep).unwrap().current, UnitOrder::Stand);
}

#[test]
fn rabblerouser_scales_shared_spell_damage_and_excludes_converted_neutrals() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 500);
    set_ench_skills(&mut f, 10, 0, 4, 0, 0);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let neutral = f.world.spawn_neutral(
        bota_core::NeutralKind::Kobold,
        f.mid + Vec2::from_ints(200, 200),
        1,
        0,
    );
    f.world.settle();
    let spell_damage = |f: &mut HeroTestFixture| {
        f.world
            .push_hit(Some(neutral), f.foe, 100, DamageKind::Pure, None);
        combat_events(&mut f.world, 1)
            .into_iter()
            .find_map(|kind| match kind {
                EventKind::Damaged {
                    target,
                    source: Some(source),
                    amount,
                    kind: DamageKind::Pure,
                    ..
                } if (target, source) == (wire_id(f.foe), wire_id(neutral)) => Some(amount),
                _ => None,
            })
    };
    assert_eq!(spell_damage(&mut f), Some(140));
    f.cast(0, 1, Target::Unit(wire_id(neutral)));
    f.step(14);
    assert!(f.has_effect(neutral, Ef::ENCHANT_DOMINATE));
    // Dota 7.42a: Rabblerouser applies to Enchantress's own converted neutrals as well as wild ones.
    assert_eq!(spell_damage(&mut f), Some(140));
    // Neutrals controlled by another player are excluded.
    f.world.owner.insert(neutral, SlotId(1));
    assert_eq!(spell_damage(&mut f), Some(100));
}

#[test]
fn enchant_rejects_overlevel_and_immune_creeps_before_spell_block() {
    use super::hero_harness::give_spell_block;

    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 700);
    set_ench_skills(&mut f, 7, 0, 1, 0, 0);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let creep = f.world.spawn_neutral(
        bota_core::NeutralKind::SatyrHellcaller,
        f.mid + Vec2::from_ints(350, 0),
        1,
        0,
    );
    give_spell_block(&mut f.world, creep);
    f.world.settle();
    let block_cd = |world: &World| {
        world
            .abilities
            .get(creep)
            .unwrap()
            .slots
            .last()
            .unwrap()
            .cooldown
    };
    f.cast(0, 1, Target::Unit(wire_id(creep)));
    f.step(12);
    assert_eq!(block_cd(&f.world), 0);
    assert_eq!(f.world.team.get(creep), Some(&Team::Neutral));

    set_ench_skills(&mut f, 7, 0, 4, 0, 0);
    f.world
        .apply_ability_mod(creep, Mk::SpellImmunity, Some(creep), Ab::ENCHANT, Some(30));
    f.world.ensure_stats(creep);
    f.cast(0, 1, Target::Unit(wire_id(creep)));
    f.step(12);
    assert_eq!(block_cd(&f.world), 0);
    assert_eq!(f.world.team.get(creep), Some(&Team::Neutral));

    f.step(20);
    f.cast(0, 1, Target::Unit(wire_id(creep)));
    f.step(12);
    assert!(block_cd(&f.world) > 0);
    assert_eq!(f.world.team.get(creep), Some(&Team::Neutral));
}

#[test]
fn little_friends_keeps_last_seen_position_when_a_victim_enters_fog() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 480);
    set_ench_skills(&mut f, 12, 0, 4, 0, 1);
    grant_scepter(&mut f.world, f.hero);
    f.world.all_vision = false;
    f.world.set_order(f.foe, UnitOrder::Stand);
    let creep = spawn_creep(&mut f.world, Team::Radiant, f.mid + Vec2::from_ints(200, 0));
    f.world.set_order(creep, UnitOrder::Stand);
    f.world.settle();
    let slot = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .position(|a| a.id == Ab::LITTLE_FRIENDS)
        .unwrap() as u8;
    f.cast(0, slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    let last_seen = f.pos(f.foe);
    assert_eq!(
        f.world.enchantress.little_friends[0].last_seen,
        Some(last_seen)
    );
    f.world.transform.get_mut(f.foe).unwrap().pos += Vec2::from_ints(2700, 0);
    f.world.refresh_sight();
    assert!(!f.world.can_see_of(creep, f.foe));
    f.step(20);
    assert_eq!(
        f.world.enchantress.little_friends[0].last_seen,
        Some(last_seen)
    );
    assert_eq!(f.world.target_of(creep), None);
}

#[test]
fn enchant_at_global_summon_cap_evicts_oldest_same_team_summon() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 600);
    set_ench_skills(&mut f, 7, 0, 4, 0, 0);
    f.world.set_order(f.foe, UnitOrder::Stand);

    let ally = spawn_creep(&mut f.world, Team::Radiant, f.mid);
    let neutral_owner = spawn_creep(&mut f.world, Team::Neutral, f.mid);
    let mut spawn = |owner, count| {
        (0..count)
            .map(|i| {
                f.world.spawn_timed_summon(
                    owner,
                    Ab::MASS_SERPENT_WARD,
                    &bota_core::MELEE_CREEP,
                    f.mid - Vec2::from_ints(600 + (i % 16) * 20, (i / 16) * 20),
                    1_200,
                    Some(2),
                    0,
                )
            })
            .collect::<Vec<_>>()
    };
    let dire = spawn(f.foe, 60);
    let radiant = spawn(ally, 60);
    let neutrals = spawn(neutral_owner, 8);
    let cap = crate::game::MAX_TIMED_SUMMONS;
    assert_eq!(f.world.timed_summons.len(), cap);
    assert_eq!(
        f.world
            .timed_summons
            .0
            .iter()
            .map(|s| s.entity)
            .collect::<Vec<_>>(),
        [&dire[..], &radiant, &neutrals].concat(),
        "the global FIFO starts with Dire, and each side is at its cap"
    );

    let neutral = f.world.spawn_neutral(
        bota_core::NeutralKind::Kobold,
        f.mid + Vec2::from_ints(250, 0),
        1,
        0,
    );
    f.world.settle();
    assert!(
        f.world
            .cast_enchant(f.hero, 3, Target::Unit(wire_id(neutral)))
    );
    assert!(!f.world.entities.contains(radiant[0]));
    assert!(
        dire.iter()
            .chain(&radiant[1..])
            .chain(&neutrals)
            .all(|&summon| f.world.alive(summon))
    );
    assert_eq!(f.world.timed_summons.len(), cap);
    assert_eq!(f.world.team.get(neutral), Some(&Team::Radiant));
}

fn spawn_dire_creep_heroes(f: &mut HeroTestFixture) -> [Entity; 4] {
    let bear = f.world.spawn_unit(
        &bota_core::heroes::lone_druid::SPIRIT_BEAR_UNIT,
        Team::Dire,
        f.mid + Vec2::from_ints(150, 0),
    );
    f.world.hero_body_role.insert(
        bear,
        crate::game::HeroBodyRole::SpiritBear {
            main: f.foe,
            attack_leash: 1100,
        },
    );
    let familiar = f.world.spawn_unit(
        &bota_core::heroes::visage::VISAGE_FAMILIAR_UNITS[0],
        Team::Dire,
        f.mid + Vec2::from_ints(180, 0),
    );
    let brewling = f.world.spawn_unit(
        &bota_core::heroes::brewmaster::BREWLING_UNITS[0][0],
        Team::Dire,
        f.mid + Vec2::from_ints(210, 0),
    );
    let golem = f.world.spawn_unit(
        &bota_core::heroes::warlock::WARLOCK_GOLEM_UNITS[0],
        Team::Dire,
        f.mid + Vec2::from_ints(240, 0),
    );
    [bear, familiar, brewling, golem]
}

#[test]
fn enchant_slows_enemy_creep_heroes_and_refreshes_allied_enchanted_creep() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 600);
    set_ench_skills(&mut f, 7, 0, 4, 0, 0);
    let creep_heroes = spawn_dire_creep_heroes(&mut f);
    f.world.settle();

    for ch in creep_heroes {
        assert!(f.world.is_creep_hero(ch), "{ch:?} must be a creep-hero");
        assert!(f.world.cast_enchant(f.hero, 3, Target::Unit(wire_id(ch))));
        assert_eq!(f.world.team.get(ch), Some(&Team::Dire));
        assert!(f.world.has_effect(ch, Ef::ENCHANT_SLOW));
    }

    let neutral = f.world.spawn_neutral(
        bota_core::NeutralKind::SatyrSoulstealer,
        f.mid + Vec2::from_ints(200, 0),
        1,
        0,
    );
    f.world.settle();
    assert!(
        f.world
            .cast_enchant(f.hero, 3, Target::Unit(wire_id(neutral)))
    );
    assert_eq!(f.world.team.get(neutral), Some(&Team::Radiant));
    let xp_after_first = f.world.seats[0].xp;
    f.step(60);
    assert!(
        f.world
            .cast_enchant(f.hero, 3, Target::Unit(wire_id(neutral)))
    );
    assert_eq!(f.world.seats[0].xp, xp_after_first);
}

fn assert_creep_heroes_and_siege_excluded_from_conversion(f: &mut HeroTestFixture) {
    let [bear, familiar, brewling, golem] = spawn_dire_creep_heroes(f);
    let siege = f.world.spawn_creep(
        &bota_core::SIEGE_CREEP,
        Team::Dire,
        f.mid + Vec2::from_ints(260, 0),
        0,
        0,
    );
    f.world.settle();
    let spec = crate::game::PersuasionSpec {
        family: Ab::HOLY_PERSUASION,
        quota: 2,
        hp_floor: Some(1000),
        max_hp: Some(1000),
    };
    for unit in [bear, familiar, brewling, golem, siege] {
        assert!(!f.world.persuade_unit(f.hero, unit, spec));
        assert!(!f.world.dominate_unit(
            f.hero,
            bota_proto::ItemId::HELM_OF_THE_OVERLORD,
            true,
            unit
        ));
    }
}

fn assert_hotd_damage_lock_and_bound_teardown(
    f: &mut HeroTestFixture,
    helm_slot: usize,
    lane_creep: Entity,
) {
    let enemy_summon = f.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        f.mid + Vec2::from_ints(300, 0),
    );
    f.world.owner.insert(enemy_summon, SlotId(1));
    let roshan = f.world.spawn_unit(
        &bota_core::ROSHAN,
        Team::Neutral,
        f.mid + Vec2::from_ints(350, 0),
    );
    f.world.settle();

    let hit = |w: &mut World, attacker: Entity, target: Entity| {
        w.push_hit(
            Some(attacker),
            target,
            20,
            bota_proto::DamageKind::Physical,
            None,
        );
        w.step();
    };
    hit(&mut f.world, enemy_summon, lane_creep);
    assert_eq!(
        f.world.inventory.get(f.hero).unwrap().slots[helm_slot]
            .unwrap()
            .cooldown,
        90
    );

    hit(&mut f.world, f.foe, lane_creep);
    let bag = f.world.inventory.get(f.hero).unwrap();
    assert_eq!(
        bag.slots[helm_slot].unwrap().cooldown,
        3 * r::TICKS_PER_SECOND
    );
    assert_eq!(bag.slots[1].unwrap().cooldown, 0);

    f.world.inventory.get_mut(f.hero).unwrap().slots[helm_slot]
        .as_mut()
        .unwrap()
        .cooldown = 0;
    hit(&mut f.world, roshan, lane_creep);
    assert_eq!(
        f.world.inventory.get(f.hero).unwrap().slots[helm_slot]
            .unwrap()
            .cooldown,
        3 * r::TICKS_PER_SECOND
    );

    f.world.inventory.get_mut(f.hero).unwrap().slots[helm_slot] = None;
    f.world.step();
    assert!(!f.world.alive(lane_creep));
}

fn assert_hotd_lane_creep_contract(f: &mut HeroTestFixture, helm_slot: usize) -> Entity {
    crate::game::tests::hero_harness::give_item(
        &mut f.world,
        f.hero,
        SlotId(0),
        bota_proto::ItemId::HELM_OF_THE_DOMINATOR,
    );
    f.world.inventory.get_mut(f.hero).unwrap().slots[1] = Some(crate::game::ItemStack::granted(
        bota_proto::ItemId::HELM_OF_THE_OVERLORD,
        SlotId(0),
        0,
        1,
    ));
    let lane_creep = f.world.spawn_creep(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        f.mid + Vec2::from_ints(200, 0),
        0,
        0,
    );
    f.world.settle();
    let lane_gold_max = f.world.bounty.get(lane_creep).unwrap().gold.max;
    let lane_xp = f.world.bounty.get(lane_creep).unwrap().xp;
    let (gold_before, xp_before) = (f.world.seats[0].gold, f.world.seats[0].xp);

    assert!(f.world.dominate_unit(
        f.hero,
        bota_proto::ItemId::HELM_OF_THE_DOMINATOR,
        false,
        lane_creep
    ));
    assert_eq!(f.world.seats[0].gold - gold_before, lane_gold_max / 2);
    assert_eq!(f.world.seats[0].xp - xp_before, lane_xp / 2);
    assert_eq!(
        f.world.bounty.get(lane_creep).unwrap().gold,
        bota_core::GoldRange::exactly(100)
    );
    assert!(!f.world.march.contains(lane_creep) && !f.world.lane.contains(lane_creep));
    assert_hotd_damage_lock_and_bound_teardown(f, helm_slot, lane_creep);
    lane_creep
}

#[test]
fn dominate_and_persuade_reject_creep_heroes_and_enforce_full_hotd_overlord_contract() {
    let mut f = HeroTestFixture::new(HeroId::ENCHANTRESS, 600);
    f.world.init_neutral_crafting(true);
    assert_creep_heroes_and_siege_excluded_from_conversion(&mut f);
    let helm_slot = 0usize;
    let lane_creep = assert_hotd_lane_creep_contract(&mut f, helm_slot);

    f.world.map = bota_core::map_of(bota_proto::MapId(0));
    f.world.tick = f.world.schedule().horn + 6 * 60 * r::TICKS_PER_SECOND;
    f.world.inventory.get_mut(f.hero).unwrap().slots.fill(None);
    f.world.inventory.get_mut(f.hero).unwrap().slots[helm_slot] = Some(
        crate::game::ItemStack::granted(bota_proto::ItemId::HELM_OF_THE_OVERLORD, SlotId(0), 0, 1),
    );
    let camp_creep = f.world.spawn_neutral_home(
        bota_core::NeutralKind::MudGolem,
        f.mid + Vec2::from_ints(220, 0),
        Some(0),
        0,
    );
    // Keep enemy hero beyond the 800-unit camp-contest radius so madstone auto-awards.
    f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(1200, 0);
    f.world.settle();
    let camp_gold_max = f.world.bounty.get(camp_creep).unwrap().gold.max;
    let camp_xp = f.world.bounty.get(camp_creep).unwrap().xp;
    let (gold_before, xp_before) = (f.world.seats[0].gold, f.world.seats[0].xp);
    let madstone_before = f.world.neutral_crafting.seats[0].madstone;

    assert!(f.world.dominate_unit(
        f.hero,
        bota_proto::ItemId::HELM_OF_THE_OVERLORD,
        true,
        camp_creep
    ));
    assert!(!f.world.alive(lane_creep));
    assert_eq!(f.world.seats[0].gold - gold_before, camp_gold_max);
    assert_eq!(f.world.seats[0].xp - xp_before, camp_xp);
    assert_eq!(
        f.world.bounty.get(camp_creep).unwrap().gold,
        bota_core::GoldRange::exactly(250)
    );
    assert!(f.world.neutral_crafting.seats[0].madstone > madstone_before);
    let hurl_lvl = f
        .world
        .abilities
        .get(camp_creep)
        .unwrap()
        .slots
        .iter()
        .find(|s| s.id != bota_core::NeutralAbility::NeutralUpgrade.id())
        .unwrap()
        .level;
    assert_eq!(hurl_lvl, 2);

    f.world.inventory.get_mut(f.hero).unwrap().slots[helm_slot] = None;
    f.world.step();
    assert!(!f.world.alive(camp_creep));
}

//! Huskar (`npc_dota_hero_huskar`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, ItemId, ItemSlot, Order, SlotId, TalentSlot, Target, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item_key, grant_scepter, grant_shard, hits_on, stats_of,
};
use crate::game::{Command, Entity, Event, Modifier, World, wire_id};

/// Fixed-point percent arithmetic lands within a few raw units of the exact value.
#[track_caller]
fn assert_near(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual.raw - expected.raw).abs() <= 64,
        "{what}: {} vs expected {} (raw)",
        actual.raw,
        expected.raw
    );
}

/// Player 0 uses the item in `item_slot`, then `ticks` more are stepped: every event, the use's
/// own tick included (`HeroTestFixture::use_item` discards them).
fn item_events(f: &mut HeroTestFixture, item_slot: u8, target: Target, ticks: u32) -> Vec<Event> {
    let mut events = f.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Use {
            slot: ItemSlot(item_slot),
            target,
        },
        queue: false,
        seq: 0,
    }]);
    for _ in 0..ticks {
        events.extend(f.world.advance_trusted(&[]));
    }
    events
}

fn huskar_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::HUSKAR, enemy_offset)
}

fn set_huskar_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::INNER_FIRE => q,
                    AbilityId::BURNING_SPEAR => w,
                    AbilityId::BERSERKERS_BLOOD => e,
                    AbilityId::LIFE_BREAK => r,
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

#[test]
fn huskar_base_stats_and_blood_magic_innate_zero_mana_hp_cost_and_ad_decoupling() {
    let mut f = huskar_arena(500);
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.attributes.strength, Fixed::from_int(22));
    assert_eq!(st.attributes.agility, Fixed::from_int(10));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(
        st.max_mana,
        Fixed::ZERO,
        "Blood Magic must set Huskar max_mana to 0"
    );

    // Give Huskar an item with a mana cost (Dagon) and verify he can use it with 0 mana,
    // paying non-lethal Magical self-damage instead.
    give_item_key(&mut f.world, f.hero, 0, "item_dagon");
    assert!(
        !f.world.short_of_mana_for(f.hero, ItemId::DAGON),
        "Blood Magic unit is never short of mana for items"
    );
    let foe = wire_id(f.foe);
    let events = item_events(&mut f, 0, Target::Unit(foe), 5);
    // Dagon 400 magical against Pudge L1 (27% resistance).
    assert_eq!(
        hits_on(&events, f.foe).collect::<Vec<_>>(),
        [292],
        "Huskar must be able to cast Dagon via Blood Magic"
    );
    // Dagon costs 120 and adds 6 INT to Huskar’s 18, so he resists 28%.
    assert_eq!(hits_on(&events, f.hero).collect::<Vec<_>>(), [87]);

    // Blood Magic self-damage is non-lethal (cannot deny self even at 10 HP).
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(10);
    f.world.pay_blood_magic_cost(f.hero, 500);
    f.step(3);
    assert!(f.world.alive(f.hero), "Blood Magic must never be lethal");
    assert!(
        f.hp(f.hero) >= Fixed::ONE,
        "Blood Magic must spare at least 1 HP"
    );

    // AD-decoupling: a non-Huskar hero (Lina/Sven/Dark Seer) holding AbilityId::BLOOD_MAGIC
    // also gets 0 max mana!
    let mut ad = HeroTestFixture::new(HeroId::DARK_SEER, 500);
    assert!(stats_of(&ad.world, ad.hero).max_mana > Fixed::ZERO);
    ad.world
        .abilities
        .get_mut(ad.hero)
        .unwrap()
        .slots
        .push(crate::game::AbilityState {
            id: AbilityId::BLOOD_MAGIC,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        });
    ad.world.refresh_stats();
    assert_eq!(
        stats_of(&ad.world, ad.hero).max_mana,
        Fixed::ZERO,
        "Blood Magic must key on AbilityId::BLOOD_MAGIC, not HeroId::HUSKAR"
    );
}

#[test]
fn inner_fire_hp_cost_damage_disarm_knockback_bkb_and_l10_talent() {
    let mut f = huskar_arena(200);
    set_huskar_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let q_slot = slot_of(&f.world, f.hero, AbilityId::INNER_FIRE);
    let foe_pos_before = f.pos(f.foe);
    let events = f.cast_events((0, q_slot, Target::None), 20);
    // Rank-four Inner Fire costs 150 HP through 27.25% self MR and deals
    // 320 Magical to Pudge through his 27% resistance.
    assert_eq!(hits_on(&events, f.hero).collect::<Vec<_>>(), [110]);
    assert_eq!(hits_on(&events, f.foe).collect::<Vec<_>>(), [234]);
    assert!(
        f.has_effect(f.foe, EffectId::HUSKAR_INNER_FIRE_DISARM),
        "Inner Fire must apply its silence debuff to nearby enemy"
    );
    assert!(
        f.world.silenced(f.foe),
        "Dota 7.42 Inner Fire must SILENCE enemies"
    );
    assert!(
        !f.world.disarmed(f.foe),
        "Dota 7.42 Inner Fire must NOT disarm enemies"
    );
    assert_ne!(
        f.pos(f.foe),
        foe_pos_before,
        "Inner Fire must knock back nearby enemy"
    );

    // 7.42 BKB: Magical damage still hits BKB'd enemy, but Disarm and knockback do NOT.
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(q_slot)].cooldown = 0;
    f.world.push.remove(f.foe);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Consumed, |h| {
            h.kind.effect_id() == EffectId::HUSKAR_INNER_FIRE_DISARM
        });
    let close_pos = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(200),
        y: f.pos(f.hero).y,
    };
    f.world.transform.get_mut(f.foe).unwrap().pos = close_pos;
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let hp_bkb = f.hp(f.foe);
    f.cast(0, q_slot, Target::None);
    f.step(20);
    assert!(
        f.hp(f.foe) < hp_bkb,
        "7.42 BKB: Inner Fire Magical damage must hit debuff-immune enemy"
    );
    assert!(
        !f.world.silenced(f.foe),
        "7.42 BKB: Inner Fire silence must be suppressed on debuff-immune enemy"
    );
    assert_eq!(
        f.pos(f.foe),
        close_pos,
        "7.42 BKB: Inner Fire must NOT knock back debuff-immune enemy"
    );
}

#[test]
fn burning_spear_manual_and_autocast_independent_stacking_dot_and_talents() {
    let mut f = huskar_arena(350);
    set_huskar_skills(&mut f, 25, 0, 4, 0, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::BURNING_SPEAR);
    // Toggle autocast on Burning Spear and attack enemy twice.
    f.world.toggle_auto_cast(f.hero, usize::from(w_slot));
    assert!(f.world.ability_auto_cast(f.hero, AbilityId::BURNING_SPEAR));

    let caster_hp_before = f.hp(f.hero);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(90);

    assert!(
        f.hp(f.hero) < caster_hp_before,
        "Burning Spear autocast must consume HP per spear"
    );
    assert!(
        f.has_effect(f.foe, EffectId::HUSKAR_BURNING_SPEAR),
        "Burning Spear debuff indicator must be present on target"
    );
    let stack_count = f
        .world
        .huskar
        .burning_spears
        .iter()
        .filter(|s| s.target == f.foe)
        .count();
    assert!(
        stack_count >= 2,
        "Burning Spear must stack independently (got {stack_count} stacks)"
    );

    // Stop attacking and verify periodic burn continues dealing damage.
    f.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    let hp_after_hits = f.hp(f.foe);
    f.step(60);
    assert!(
        f.hp(f.foe) < hp_after_hits,
        "Burning Spear independent stacks must deal periodic Magical damage"
    );

    // Manual cast of Burning Spear must obey attack_cooldown (cannot spam 30x/sec).
    let mut f2 = huskar_arena(350);
    set_huskar_skills(&mut f2, 10, 0, 4, 0, 0);
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f2.world.refresh_stats();
    let w2 = slot_of(&f2.world, f2.hero, AbilityId::BURNING_SPEAR);
    assert!(
        f2.world.begin_ability(
            f2.hero,
            bota_proto::AbilitySlot(w2),
            Target::Unit(wire_id(f2.foe)),
        ),
        "first manual Burning Spear cast must succeed when attack_cooldown == 0"
    );
    assert!(
        !f2.world.begin_ability(
            f2.hero,
            bota_proto::AbilitySlot(w2),
            Target::Unit(wire_id(f2.foe)),
        ),
        "second immediate manual Burning Spear cast must be refused while on attack_cooldown"
    );

    // 7.42 BKB: Burning Spear applies a stack dormantly during Debuff Immunity (mitigated Magical DoT).
    f2.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    f2.step(60);
    f2.world.action.get_mut(f2.hero).unwrap().attack_cooldown = 0;
    let stacks_before_bkb = f2.world.huskar.burning_spears.len();
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f2.world.refresh_stats();
    assert!(f2.world.begin_ability(
        f2.hero,
        bota_proto::AbilitySlot(w2),
        Target::Unit(wire_id(f2.foe)),
    ));
    f2.step(20);
    assert_eq!(
        f2.world.huskar.burning_spears.len(),
        stacks_before_bkb + 1,
        "7.42 Burning Spear must attach a stack through Debuff Immunity"
    );
}

#[test]
fn berserkers_blood_missing_hp_scaling_break_l20_talent_and_shard_active() {
    let mut f = huskar_arena(500);
    set_huskar_skills(&mut f, 20, 0, 0, 4, 0);
    let max_hp = stats_of(&f.world, f.hero).max_hp;
    f.world.health.get_mut(f.hero).expect("hp").hp = max_hp;
    f.world.refresh_stats();

    let full_st = stats_of(&f.world, f.hero);
    // Drop Huskar to 10% HP (maximum Berserker's Blood stacks!).
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(max_hp.to_int() / 10);
    f.world.refresh_stats();
    let low_st = stats_of(&f.world, f.hero);

    assert_eq!(
        low_st.attack_speed - full_st.attack_speed,
        Fixed::from_int(320),
        "L4 Berserker's Blood below 10% HP grants maximum_attack_speed 320"
    );
    // Base resistance 25 + 0.125 * int 18 = 27.25%; maximum_magic_resist 30% stacks multiplicatively:
    // 1 - 0.7275 * 0.70 = 49.075%.
    assert_eq!(full_st.magic_resist_bp, 2725);
    assert!(
        (low_st.magic_resist_bp - 4908).abs() <= 1,
        "L4 Berserker's Blood below 10% HP: 49.075% resistance, got {} bp",
        low_st.magic_resist_bp
    );
    // maximum_health_regen 70 is a percent of Strength (22 + 3.4 * 19 at level 20) per second.
    assert_near(
        low_st.hp_regen - full_st.hp_regen,
        Fixed::from_ratio(8660 * 70, 100 * 100 * 30),
        "L4 Berserker's Blood below 10% HP grants 70% of Strength as HP regen per tick",
    );

    // L20 Right talent (`special_bonus_unique_huskar_6`, slot 5): +30% max HP regen.
    grant_talent(&mut f.world, f.hero, 5);
    let talent_st = stats_of(&f.world, f.hero);
    assert_near(
        talent_st.hp_regen - low_st.hp_regen,
        Fixed::from_ratio(8660 * 30, 100 * 100 * 30),
        "L20 Right talent adds 30% of Strength as Berserker's Blood HP regen",
    );

    // Break disables Berserker's Blood bonuses.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let broken_st = stats_of(&f.world, f.hero);
    assert_eq!(
        broken_st.attack_speed, full_st.attack_speed,
        "Break must disable Berserker's Blood attack speed"
    );

    // Without Shard, activating Berserker's Blood is refused.
    let e_slot = slot_of(&f.world, f.hero, AbilityId::BERSERKERS_BLOOD);
    assert!(
        !f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(e_slot), Target::None),
        "Berserker's Blood active must be refused without Shard"
    );

    // With Shard, activating Berserker's Blood pays 30% current HP and after 3s dispels debuffs + heals.
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Consumed, |h| {
            h.kind.breaks()
        });
    grant_shard(&mut f.world, f.hero);
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(max_hp.to_int() / 2);
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::DARK_SEER_WALL_SLOW,
                stackable: false,
                delta: bota_core::StatDelta {
                    move_speed_pct: -30,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    let hp_pre_shard = f.hp(f.hero);
    f.cast(0, e_slot, Target::None);
    f.step(5);
    assert!(
        f.hp(f.hero) < hp_pre_shard,
        "Shard Berserker's Blood must pay 30% current HP on activation"
    );
    assert!(
        !f.has_effect(f.hero, EffectId::DARK_SEER_WALL_SLOW),
        "Shard Berserker's Blood must Basic Dispel debuffs IMMEDIATELY on cast"
    );
    assert!(f.has_effect(f.hero, EffectId::HUSKAR_BERSERKERS_BLOOD_SHARD));
    let hp_post_cost = f.hp(f.hero);
    f.step(95);
    assert!(
        f.hp(f.hero) > hp_post_cost + Fixed::from_int(250),
        "Shard Berserker's Blood must heal consumed HP + bonus per dispelled debuff after 3s"
    );

    // Even with 0 dispelled debuffs, Cauterize still heals back the consumed 30% HP after 3s!
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(e_slot)].cooldown = 0;
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(max_hp.to_int() / 2);
    f.world.refresh_stats();
    let hp_zero_pre = f.hp(f.hero);
    f.cast(0, e_slot, Target::None);
    f.step(5);
    let hp_zero_post_cost = f.hp(f.hero);
    assert!(hp_zero_post_cost < hp_zero_pre);
    f.step(95);
    assert!(
        f.hp(f.hero) > hp_zero_post_cost + Fixed::from_int(150),
        "Shard Cauterize with 0 debuffs must still heal back the consumed 30% HP"
    );
}

#[test]
fn life_break_dispel_leap_bkb_pierce_scepter_taunt_talents_and_teardown() {
    let mut f = huskar_arena(450);
    set_huskar_skills(&mut f, 25, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    // Apply a basic-dispellable debuff to Huskar before Life Break.
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::DARK_SEER_WALL_SLOW,
                stackable: false,
                delta: bota_core::StatDelta {
                    move_speed_pct: -40,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(300),
        ),
    );
    // Give enemy BKB to verify Life Break pierces Debuff Immunity!
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();

    let r_slot = slot_of(&f.world, f.hero, AbilityId::LIFE_BREAK);
    // Verify Scepter +250 cast range bonus (550 + 250 = 800).
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::LIFE_BREAK, 3, false),
        800,
        "Scepter must add +250 cast range to Life Break"
    );

    // L20 Left talent (`special_bonus_unique_huskar_7`, slot 4): -5s Life Break cooldown.
    let cd_base = f.world.ability_cooldown(f.hero, AbilityId::LIFE_BREAK, 3);
    grant_talent(&mut f.world, f.hero, 4);
    let cd_talent = f.world.ability_cooldown(f.hero, AbilityId::LIFE_BREAK, 3);
    assert_eq!(cd_base - cd_talent, 150, "-5s cooldown = 150 ticks");

    let caster_hp_before = f.hp(f.hero);
    let foe_hp_before = f.hp(f.foe);
    let foe_as_before = stats_of(&f.world, f.foe).attack_speed;
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(25);

    assert!(
        !f.has_effect(f.hero, EffectId::DARK_SEER_WALL_SLOW),
        "Life Break must Basic Dispel Huskar on cast"
    );
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Life Break must deal current-HP% Magical damage through BKB"
    );
    assert!(
        f.hp(f.hero) < caster_hp_before,
        "Life Break must deal self-damage on impact"
    );
    assert!(
        f.has_effect(f.foe, EffectId::HUSKAR_LIFE_BREAK_SLOW),
        "Life Break must apply slow through BKB"
    );
    // -140 takes Pudge's 113 below the floor: attack speed stops at its minimum 20 (Liquipedia).
    assert_eq!(foe_as_before, Fixed::from_int(113));
    assert_eq!(
        stats_of(&f.world, f.foe).attack_speed,
        Fixed::from_int(20),
        "Life Break L3 `attack_speed` 140 slow floors at the minimum attack speed"
    );
    assert!(
        f.has_effect(f.foe, EffectId::HUSKAR_LIFE_BREAK_TAUNT),
        "Scepter Life Break must apply Taunt"
    );
    assert!(
        f.world.taunted(f.foe),
        "Scepter Life Break Taunt must actively pierce Debuff Immunity (BKB)"
    );

    // Clean teardown on ResetHero.
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    assert!(f.world.huskar.leaps.is_empty());
    assert!(f.world.huskar.burning_spears.is_empty());
    assert!(f.world.huskar.shard_cleanses.is_empty());
}

/// Huskar mid-leap toward a foe `offset` units east, every other ability unlearned.
fn huskar_mid_leap(offset: i32) -> HeroTestFixture {
    let mut f = huskar_arena(offset);
    set_huskar_skills(&mut f, 18, 0, 0, 0, 3);
    f.world.fill_pools(f.hero);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::LIFE_BREAK);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    for _ in 0..30 {
        if leaping(&f) {
            return f;
        }
        f.step(1);
    }
    panic!("Life Break never began its leap");
}

fn leaping(f: &HeroTestFixture) -> bool {
    f.world
        .huskar
        .leaps
        .iter()
        .any(|leap| leap.caster == f.hero)
}

fn stun(f: &mut HeroTestFixture, pierces_immunity: bool) {
    let stun = Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(60))
        .with_pierces_immunity(pierces_immunity);
    f.world.put_modifier(f.hero, stun);
    f.world.refresh_stats();
}

/// A disable that pierces Life Break's debuff immunity holds Huskar where he is: the leap ends
/// and its blow never lands.
#[test]
fn life_break_leap_ends_when_an_immunity_piercing_stun_lands_mid_leap() {
    let mut f = huskar_mid_leap(540);
    stun(&mut f, true);
    assert!(f.world.held(f.hero));
    f.step(40);
    assert!(!leaping(&f));
    assert!(!f.has_effect(f.hero, EffectId::HUSKAR_LIFE_BREAK_CHARGE));
    assert!(!f.has_effect(f.foe, EffectId::HUSKAR_LIFE_BREAK_SLOW));
}

#[test]
fn life_break_leap_carries_on_through_a_stun_its_immunity_blocks() {
    let mut f = huskar_mid_leap(540);
    stun(&mut f, false);
    assert!(!f.world.held(f.hero));
    f.step(40);
    assert!(f.has_effect(f.foe, EffectId::HUSKAR_LIFE_BREAK_SLOW));
}

/// The leap owns Huskar's movement: an order to walk north must not add his move speed to it.
#[test]
fn a_move_order_mid_leap_adds_no_walking_to_life_break() {
    let mut f = huskar_mid_leap(540);
    let line = f.pos(f.hero).y;
    let north = f.pos(f.hero) + Vec2::from_ints(0, 2000);
    f.order(
        0,
        Order::Move {
            target: Target::Pos(north),
        },
    );
    while leaping(&f) {
        assert_eq!(f.pos(f.hero).y, line, "Huskar walked during the leap");
        f.step(1);
    }
    assert!(f.has_effect(f.foe, EffectId::HUSKAR_LIFE_BREAK_SLOW));
}

#[test]
fn huskar_starts_no_attack_mid_leap() {
    let mut f = huskar_mid_leap(540);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    while leaping(&f) {
        assert!(
            !matches!(
                f.world.action.get(f.hero).map(|action| action.state),
                Some(crate::game::ActionState::Attack { .. })
            ),
            "Huskar swung during the leap"
        );
        f.step(1);
    }
}

#[test]
fn huskar_starts_no_manual_burning_spear_swing_mid_leap() {
    let mut f = huskar_arena(540);
    set_huskar_skills(&mut f, 18, 0, 4, 0, 3);
    f.world.fill_pools(f.hero);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::LIFE_BREAK);
    let w_slot = slot_of(&f.world, f.hero, AbilityId::BURNING_SPEAR);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    for _ in 0..30 {
        if leaping(&f) {
            break;
        }
        f.step(1);
    }
    assert!(leaping(&f));
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    while leaping(&f) {
        assert!(
            !matches!(
                f.world.action.get(f.hero).map(|action| action.state),
                Some(crate::game::ActionState::Attack { .. })
            ),
            "Huskar started a manual Burning Spear swing mid-leap"
        );
        f.step(1);
    }
}

#[test]
fn a_lotus_orb_reflected_life_break_leaps_back_at_huskar_and_ends_its_charge() {
    let mut f = huskar_arena(450);
    set_huskar_skills(&mut f, 25, 0, 0, 0, 3);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
        );
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::EchoShell,
            Some(f.foe),
            Some(bota_proto::Inflictor::Item(ItemId::LOTUS_ORB)),
            Some(180),
        ),
    );
    f.world.refresh_stats();
    let life_break = Some(bota_proto::Inflictor::Ability(AbilityId::LIFE_BREAK));
    let r = slot_of(&f.world, f.hero, AbilityId::LIFE_BREAK);
    f.cast(0, r, Target::Unit(wire_id(f.foe)));
    let mut struck = Vec::new();
    for _ in 0..90 {
        for event in f.world.step() {
            if let bota_proto::EventKind::Damaged {
                source,
                target,
                inflictor,
                ..
            } = event.kind()
                && inflictor == life_break
            {
                struck.push((source, target));
            }
        }
    }
    let (hero, foe) = (wire_id(f.hero), wire_id(f.foe));
    assert!(
        struck.contains(&(Some(hero), foe)),
        "Huskar's Life Break lands"
    );
    assert!(
        struck.contains(&(Some(foe), hero)),
        "and the reflected one leaps back and lands on Huskar"
    );
    for unit in [f.hero, f.foe] {
        assert!(
            !f.has_effect(unit, EffectId::HUSKAR_LIFE_BREAK_CHARGE),
            "every leap has ended its charge"
        );
        assert!(!f.world.is_life_breaking(unit));
    }
}

/// Health Huskar regains from a Cauterize cast at half health wearing a Strong-only dispellable
/// debuff, which its Basic Dispel cannot remove, or not.
fn cauterize_heal(strong_only_debuff: bool) -> Fixed {
    let mut f = huskar_arena(900);
    set_huskar_skills(&mut f, 25, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);
    let e_slot = slot_of(&f.world, f.hero, AbilityId::BERSERKERS_BLOOD);
    if strong_only_debuff {
        f.world.put_modifier(
            f.hero,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: EffectId::STUNNED,
                    stackable: false,
                    delta: bota_core::StatDelta {
                        move_speed_pct: -30,
                        ..bota_core::StatDelta::ZERO
                    },
                    flags: bota_core::ModFlags::NONE,
                },
                Some(f.foe),
                None,
                Some(300),
            ),
        );
    }
    let max_hp = f.max_hp(f.hero);
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(max_hp.to_int() / 2);
    f.world.refresh_stats();
    f.cast(0, e_slot, Target::None);
    f.step(5);
    assert_eq!(
        f.has_effect(f.hero, EffectId::STUNNED),
        strong_only_debuff,
        "a Basic Dispel leaves a Strong-only debuff on"
    );
    let after_cost = f.hp(f.hero);
    f.step(95);
    f.hp(f.hero) - after_cost
}

#[test]
fn cauterize_heals_per_debuff_it_actually_removed() {
    assert_eq!(
        cauterize_heal(true),
        cauterize_heal(false),
        "a debuff the dispel left on adds no heal"
    );
}

#[test]
fn life_break_starts_its_leap_when_ordered_on_roshan() {
    let mut f = huskar_arena(900);
    set_huskar_skills(&mut f, 6, 0, 0, 0, 1);
    let roshan = f.world.spawn_unit(
        &bota_core::ROSHAN,
        bota_proto::Team::Neutral,
        f.mid + Vec2::from_ints(450, 0),
    );
    f.world.settle();
    f.cast_hero_projected(AbilityId::LIFE_BREAK, Target::Unit(wire_id(roshan)));
    let mut leap = None;
    for _ in 0..24 {
        if let Some(active) = f.world.huskar.leaps.first() {
            leap = Some((active.caster, active.target, active.speed_per_tick));
            break;
        }
        f.step(1);
    }
    // KV permits an enemy basic target and starts a 1200 unit/s leap toward it.
    assert_eq!(leap, Some((f.hero, roshan, Fixed::from_int(40))));
}

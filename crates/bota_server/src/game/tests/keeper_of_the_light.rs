//! Keeper of the Light (`npc_dota_hero_keeper_of_the_light`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EventKind, Fixed, HeroId, ItemId, Order, SlotId,
    TalentSlot, Target, Team, Vec2,
};

use crate::game::{Dispel, DispelPower, wire_id};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};

const ILLUMINATE: u8 = 0;
const BLINDING_LIGHT: u8 = 1;
const CHAKRA_MAGIC: u8 = 2;
const SOLAR_BIND: u8 = 3;
const WILL_O_WISP: u8 = 4;
const SPIRIT_FORM: u8 = 5;

fn kotl_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::KEEPER_OF_THE_LIGHT, enemy_offset)
}

fn item_by_key(key: &str) -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == key)
        .unwrap_or_else(|| panic!("missing item {key}"))
        .id
}

fn refill(world: &mut crate::game::World, entity: crate::engine::Entity) {
    let st = stats_of(world, entity);
    if let Some(h) = world.health.get_mut(entity) {
        h.hp = st.max_hp;
    }
    if let Some(m) = world.mana.get_mut(entity) {
        m.mana = st.max_mana;
    }
}

#[test]
fn kotl_l1_stats_and_bright_speed_innate_break() {
    let mut fx = kotl_fixture(400);
    let s = stats_of(&fx.world, fx.hero);
    // Base MS 310 + Bright Speed (24 INT / 3 = +8 MS) = 318.
    assert_eq!(s.move_speed, Fixed::from_int(318));
    assert_eq!(s.attack_range, Fixed::from_int(600));

    // Break suppresses Bright Speed bonus MS.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(310)
    );
    fx.world
        .dispel(fx.hero, Dispel::Debuffs, DispelPower::Strong);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(318)
    );
}

#[test]
fn bright_speed_sight_expires_without_spawning_entities() {
    let mut fx = kotl_fixture(6000);
    fx.world.all_vision = false;
    fx.world.refresh_sight();
    let before = fx.world.entities.len();
    let origin = fx.pos(fx.hero);
    fx.step(1);
    let at = origin + Vec2::from_ints(350, 0);
    fx.world.transform.get_mut(fx.hero).unwrap().pos = at;
    fx.step(1);
    let spot = at + Vec2::from_ints(-200, 0);
    assert!(fx.world.fow_viewers.iter().any(|viewer| viewer.at == at));
    fx.world.transform.get_mut(fx.hero).unwrap().pos = origin + Vec2::from_ints(4000, 0);
    fx.step(1);
    assert!(fx.world.can_see_point(Team::Radiant, spot));
    assert!(!fx.world.can_see_point(Team::Dire, spot));
    fx.step(3 * rules::TICKS_PER_SECOND);
    assert!(!fx.world.can_see_point(Team::Radiant, spot));
    assert!(fx.world.fow_viewers.is_empty());
    assert_eq!(fx.world.entities.len(), before);
}

#[test]
fn kotl_illuminate_channel_early_release_bkb_and_talents() {
    let mut fx = kotl_fixture(500);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 0, 0, 4, 1]);
    refill(&mut fx.world, fx.hero);

    let foe_pos = fx.pos(fx.foe);
    let hp_before = fx.hp(fx.foe);

    // The Illuminate button releases the charge in place.
    fx.cast(0, ILLUMINATE, Target::Pos(foe_pos));
    fx.step(45);
    assert!(fx.world.has_active_illuminate_charge(fx.hero));
    fx.cast(0, ILLUMINATE, Target::None);
    assert!(!fx.world.has_active_illuminate_charge(fx.hero));
    fx.step(40);
    assert!(
        fx.hp(fx.foe) < hp_before,
        "early-released Illuminate must damage enemy"
    );

    // L10L (-2s CD: 13s -> 11s) and L25L (+175 damage: 500 -> 675).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(6)));
    assert_eq!(
        fx.world.ability_cooldown(fx.hero, AbilityId::ILLUMINATE, 4),
        11 * rules::TICKS_PER_SECOND
    );

    // 7.42 BKB: Illuminate Magical damage still hits BKB'd enemies (mitigated by +60% MR).
    refill(&mut fx.world, fx.hero);
    refill(&mut fx.world, fx.foe);
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[usize::from(ILLUMINATE)].cooldown = 0;
    }
    give_item(
        &mut fx.world,
        fx.foe,
        SlotId(1),
        item_by_key("item_black_king_bar"),
    );
    fx.use_item(1, 0, Target::None);
    let bkb_hp = fx.hp(fx.foe);
    fx.cast(0, ILLUMINATE, Target::Pos(foe_pos));
    fx.step(130);
    assert!(
        fx.hp(fx.foe) < bkb_hp,
        "7.42 Illuminate magical wave must still deal damage through BKB"
    );
}

#[test]
fn kotl_spirit_form_ghost_illuminate_heal_shard_and_talents() {
    let mut fx = kotl_fixture(3000);
    fx.set_level_and_skills(fx.hero, 20, [4, 0, 0, 1, 0, 3, 4, 1]);
    // L15R (+25 MS) and L20R (+15s duration).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(3)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(5)));
    refill(&mut fx.world, fx.hero);

    let ms_before = stats_of(&fx.world, fx.hero).move_speed;
    let cr_before = stats_of(&fx.world, fx.hero).cast_range_bonus;
    fx.cast(0, SPIRIT_FORM, Target::None);
    fx.step(1);
    assert!(fx.world.has_spirit_form(fx.hero));
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(310) + (ms_before - Fixed::from_int(310)) * Fixed::from_ratio(175, 100)
    );
    assert_eq!(
        stats_of(&fx.world, fx.hero).cast_range_bonus,
        cr_before + 200
    );

    // Spawn an injured ally in the wave path (far from foe so foe doesn't kill it).
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (250, 0));
    fx.set_level_and_skills(ally, 10, [0, 0, 0, 0, 0]);
    if let Some(h) = fx.world.health.get_mut(ally) {
        h.hp = Fixed::from_int(200);
    }

    for (shard, expected) in [(false, 300), (true, 500)] {
        if shard {
            grant_shard(&mut fx.world, fx.hero);
        }
        refill(&mut fx.world, fx.hero);
        fx.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(200);
        fx.world.abilities.get_mut(fx.hero).unwrap().slots[0].cooldown = 0;
        let aim = fx.mid + Vec2::from_ints(800, 0);
        fx.cast(0, ILLUMINATE, Target::Pos(aim));
        assert!(!fx.world.is_channelling(fx.hero));
        let healed: Vec<_> = (0..120)
            .flat_map(|_| fx.world.advance_trusted(&[]))
            .filter_map(|event| match event.kind() {
                EventKind::Healed {
                    target,
                    amount,
                    inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::ILLUMINATE)),
                    ..
                } if target == wire_id(ally) => Some(amount),
                _ => None,
            })
            .collect();
        assert_eq!(healed, [expected]);
    }
}

#[test]
fn kotl_blinding_light_damage_blind_knockback_bkb_and_talents() {
    let mut fx = kotl_fixture(450);
    fx.set_level_and_skills(fx.hero, 15, [0, 4, 0, 0, 0, 0, 0, 1]);
    // L10R (+40% miss rate -> 85%) and L15L (+90 damage -> 330).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(1)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(2)));
    refill(&mut fx.world, fx.hero);

    // Cast range scales with level: L4 = 725.
    assert_eq!(
        fx.world
            .ability_cast_range(fx.hero, AbilityId::BLINDING_LIGHT, 4, false),
        725
    );

    let foe_pos = fx.pos(fx.foe);
    let aim = foe_pos - Vec2::from_ints(100, 0);
    let hp_before = fx.hp(fx.foe);
    fx.cast(0, BLINDING_LIGHT, Target::Pos(aim));
    // Cast point 0.3s (9 ticks) -> Blinding Light fires and starts 18-tick knockback.
    fx.step(10);
    let x_at_impact = fx.pos(fx.foe).x;
    fx.step(18);
    assert!(fx.hp(fx.foe) < hp_before, "Blinding Light must deal damage");
    assert!(
        fx.has_effect(fx.foe, EffectId::BLINDING_LIGHT),
        "Blinding Light must apply blind debuff"
    );
    let foe_after = fx.pos(fx.foe);
    assert!(
        foe_after.x > x_at_impact + rules::units(50),
        "Blinding Light must knock enemy away from center (impact={}, after={})",
        x_at_impact.to_int(),
        foe_after.x.to_int()
    );

    // Under BKB: Magical damage still lands, but knockback does not move the BKB'd enemy.
    refill(&mut fx.world, fx.hero);
    refill(&mut fx.world, fx.foe);
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[usize::from(BLINDING_LIGHT)].cooldown = 0;
    }
    give_item(
        &mut fx.world,
        fx.foe,
        SlotId(1),
        item_by_key("item_black_king_bar"),
    );
    fx.use_item(1, 0, Target::None);
    let bkb_pos = fx.pos(fx.foe);
    let bkb_hp = fx.hp(fx.foe);
    let bkb_aim = bkb_pos - Vec2::from_ints(80, 0);
    fx.cast(0, BLINDING_LIGHT, Target::Pos(bkb_aim));
    fx.step(12);
    assert!(fx.hp(fx.foe) < bkb_hp, "Blinding Light damage hits BKB");
    assert!(
        fx.world.kotl.knockbacks.is_empty(),
        "Blinding Light must not queue knockback on BKB'd target"
    );
    assert!(
        fx.pos(fx.foe).x <= bkb_pos.x,
        "Blinding Light must not push BKB'd target away"
    );
}

#[test]
fn kotl_chakra_magic_mana_cdr_and_strong_dispel() {
    let mut fx = kotl_fixture(400);
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 0, 0, 3, 4, 1]);
    // L25R: Chakra Magic applies Strong Dispel.
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(7)));

    // Refuses enemy target.
    assert!(!fx.world.begin_ability(
        fx.hero,
        AbilitySlot(CHAKRA_MAGIC),
        Target::Unit(wire_id(fx.foe))
    ));

    // Cast on a stunned ally to verify Strong Dispel + mana restore + basic CD reduction.
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.set_level_and_skills(ally, 10, [1, 0, 0, 0, 0]);
    if let Some(m) = fx.world.mana.get_mut(ally) {
        m.mana = Fixed::from_int(10);
    }
    if let Some(book) = fx.world.abilities.get_mut(ally) {
        book.slots[0].cooldown = 300;
    }
    super::support::put_from(&mut fx.world, ally, ModifierKind::Stunned, fx.foe, 60);
    fx.world.refresh_stats();

    fx.cast(0, CHAKRA_MAGIC, Target::Unit(wire_id(ally)));
    fx.step(12);
    assert!(
        !fx.has_effect(ally, EffectId::STUNNED),
        "L25R Chakra Magic must apply Strong Dispel"
    );
    assert!(
        fx.world.mana.get(ally).map_or(0, |m| m.mana.to_int()) >= 300,
        "Chakra Magic L4 must restore 300 mana to ally"
    );
    assert!(
        fx.world.abilities.get(ally).unwrap().slots[0].cooldown < 200,
        "Chakra Magic L4 must reduce basic ability cooldown by 5.5s"
    );
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots[usize::from(CHAKRA_MAGIC)].cooldown = 0;
    book.slots[usize::from(ILLUMINATE)].cooldown = 300;
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(CHAKRA_MAGIC),
        Target::Unit(wire_id(fx.hero))
    ));
    assert_eq!(
        fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(ILLUMINATE)].cooldown,
        85
    );

    // Chakra Magic also reduces charge-restore time on basic charge-based abilities (S14-05).
    let sniper = fx.spawn_seated(3, Team::Radiant, HeroId::SNIPER, (200, 100));
    fx.set_level_and_skills(sniper, 6, [1, 0, 0, 0]);
    fx.cast(3, 0, Target::Pos(fx.pos(sniper) + Vec2::from_ints(300, 0)));
    fx.step(12);
    let shrapnel_slot = fx.world.abilities.get(sniper).unwrap().slots[0];
    let restore_before = fx.world.project_ability_charges(sniper, &shrapnel_slot).1;
    assert!(
        restore_before > 800,
        "Shrapnel must be recharging a spent charge"
    );
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(CHAKRA_MAGIC)].cooldown = 0;
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(CHAKRA_MAGIC),
        Target::Unit(wire_id(sniper))
    ));
    let shrapnel_slot = fx.world.abilities.get(sniper).unwrap().slots[0];
    let restore_after = fx.world.project_ability_charges(sniper, &shrapnel_slot).1;
    assert_eq!(
        restore_before - restore_after,
        165,
        "L4 Chakra Magic must reduce basic ability charge-restore timer by 5.5s (165 ticks)"
    );
}

#[test]
fn kotl_solar_bind_spirit_form_distance_slow_mr_linkens_and_shard_charges() {
    let mut fx = kotl_fixture(450);
    fx.set_level_and_skills(fx.hero, 20, [4, 4, 4, 1, 0, 3, 4, 1]);
    // L20L (+8% Solar Bind magic resistance reduction -> 40% at Spirit Form L3).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(4)));
    refill(&mut fx.world, fx.hero);

    give_item(&mut fx.world, fx.foe, SlotId(1), item_by_key("item_sphere"));
    // Refused outside Spirit Form without spending Linken's.

    assert!(!fx.world.begin_ability(
        fx.hero,
        AbilitySlot(SOLAR_BIND),
        Target::Unit(wire_id(fx.foe))
    ));

    assert!(
        fx.world.try_spell_block(fx.foe, Team::Radiant),
        "out-of-form cast spent Linken's"
    );

    // Enter Spirit Form -> Solar Bind succeeds and reduces MR.
    fx.cast(0, SPIRIT_FORM, Target::None);
    fx.step(1);
    let mr_before = stats_of(&fx.world, fx.foe).magic_resist_bp;
    let ms_before = stats_of(&fx.world, fx.foe).move_speed;
    grant_shard(&mut fx.world, fx.hero);
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(SOLAR_BIND),
        Target::Unit(wire_id(fx.foe))
    ));
    assert!(fx.has_effect(fx.foe, EffectId::SOLAR_BIND));
    assert!(
        stats_of(&fx.world, fx.foe).magic_resist_bp < mr_before,
        "Solar Bind must reduce target magic resistance"
    );
    // Shard 2 charges: cooldown stays 0 after 1st cast!
    assert_eq!(
        fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(SOLAR_BIND)].cooldown,
        0,
        "Shard Solar Bind must have 2 charges (0 cd after 1st cast)"
    );

    // Moving increases Solar Bind slow.
    let ms_initial_slow = stats_of(&fx.world, fx.foe).move_speed;
    assert_eq!(ms_initial_slow, ms_before);
    let p = fx.pos(fx.foe);
    if let Some(t) = fx.world.transform.get_mut(fx.foe) {
        t.pos = p + Vec2::from_ints(400, 0);
    }
    fx.step(2);
    assert!(
        stats_of(&fx.world, fx.foe).move_speed < ms_initial_slow,
        "Solar Bind slow must intensify as target moves"
    );

    // Linken's Sphere blocks Solar Bind.
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = p;
    fx.world.inventory.get_mut(fx.foe).unwrap().slots[0]
        .as_mut()
        .unwrap()
        .cooldown = 0;
    for seat in &mut fx.world.seats {
        seat.item_clocks.clear();
    }
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(SOLAR_BIND),
        Target::Unit(wire_id(fx.foe))
    ));
    let slot = fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(SOLAR_BIND)];
    let def = bota_core::ability_def(slot.id).expect("Solar Bind def");
    assert!(fx.world.cast_wait(fx.hero, slot, def) > 0);
    let (charges_left, recharge_left) = fx.world.project_ability_charges(fx.hero, &slot);
    assert_eq!(charges_left, 0);
    assert!(recharge_left > 0);
    assert!(!fx.world.begin_ability(
        fx.hero,
        AbilitySlot(SOLAR_BIND),
        Target::Unit(wire_id(fx.foe))
    ));
    assert!(
        !fx.has_effect(fx.foe, EffectId::SOLAR_BIND),
        "Linken's Sphere must block Solar Bind"
    );
}

#[test]
fn kotl_will_o_wisp_scepter_pulses_pull_and_teardown() {
    let mut fx = kotl_fixture(400);
    fx.set_level_and_skills(fx.hero, 18, [4, 4, 4, 1, 0, 3, 4, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.sync_shard_abilities();
    refill(&mut fx.world, fx.hero);

    let foe_pos = fx.pos(fx.foe);
    let aim = foe_pos - Vec2::from_ints(200, 0);
    let hp_before = fx.hp(fx.foe);

    fx.cast(0, WILL_O_WISP, Target::Pos(aim));
    fx.step(5);
    assert_eq!(fx.world.kotl.wisps.len(), 1);

    // Wait past initial 1.0s off duration + half of 1st pulse.
    fx.step(45);
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Will-O-Wisp pulse must deal Magical damage"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::WILL_O_WISP),
        "Will-O-Wisp pulse must apply hypnosis"
    );
    let pulled_pos = fx.pos(fx.foe);
    assert!(
        pulled_pos.x < foe_pos.x,
        "Will-O-Wisp must pull hypnotized enemy toward beacon"
    );

    // ResetHero tears down Will-O-Wisp beacon cleanly.
    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    assert!(fx.world.kotl.wisps.is_empty());
    assert!(fx.world.kotl.charges.is_empty());
}

#[test]
fn solar_bind_reflection_uses_incoming_rank_and_checks_the_return_shield() {
    let mut fx = kotl_fixture(450);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 1, 0, 3, 0, 1]);
    grant_shard(&mut fx.world, fx.hero);
    refill(&mut fx.world, fx.hero);
    let world = &mut fx.world;
    let target = Target::Unit(wire_id(fx.foe));
    assert!(world.begin_ability(fx.hero, AbilitySlot(SPIRIT_FORM), Target::None));
    super::support::put_from(world, fx.foe, ModifierKind::EchoShell, fx.foe, 60);
    super::support::put_from(world, fx.hero, ModifierKind::SpellBlock, fx.hero, 60);
    assert!(world.begin_ability(fx.hero, AbilitySlot(SOLAR_BIND), target));
    assert!(!world.wears(fx.hero, ModifierKind::SpellBlock));
    assert!(!world.has_effect(fx.hero, EffectId::SOLAR_BIND));
    assert!(world.begin_ability(fx.hero, AbilitySlot(SOLAR_BIND), target));
    let reflected = world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::SOLAR_BIND)
        .unwrap();
    assert!(matches!(reflected.kind, ModifierKind::StatMod { delta, .. }
        if delta.magic_resist_pct == -32 && delta.move_speed_pct == 0));
    assert_eq!(world.modifiers.extra(reflected).move_speed_bp, 0);
    assert!(!world.begin_ability(fx.hero, AbilitySlot(SOLAR_BIND), target));
}

#[test]
fn wisp_hypnotizes_mid_pulse_without_interrupting_and_despawns_by_source() {
    let mut fx = kotl_fixture(1100);
    fx.set_level_and_skills(fx.hero, 18, [4, 0, 0, 0, 0, 3, 0, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    let mage = fx.spawn_seated(2, Team::Dire, HeroId::CRYSTAL_MAIDEN, (1100, 200));
    fx.set_level_and_skills(mage, 18, [0, 0, 0, 0, 3]);
    refill(&mut fx.world, mage);
    let at = fx.mid + Vec2::from_ints(200, 0);
    assert!(fx.world.cast_will_o_wisp(fx.hero, 0, Target::Pos(at)));
    assert!(
        fx.world
            .cast_will_o_wisp(fx.hero, 0, Target::Pos(at + Vec2::from_ints(0, 70)))
    );
    fx.step(35);
    assert!(!fx.has_effect(mage, EffectId::WILL_O_WISP));
    fx.cast(2, 4, Target::None);
    fx.step(12);
    assert!(fx.world.is_channelling(mage));
    fx.world.transform.get_mut(mage).unwrap().pos = at + Vec2::from_ints(300, 0);
    fx.step(3);
    let [first, second] = fx.world.kotl.wisps.as_slice() else {
        panic!("two beacons")
    };
    let (first, second) = (first.beacon, second.beacon);
    let hypnosis_from = |fx: &HeroTestFixture, source| {
        fx.has_modifier(mage, |held| {
            held.source == Some(source) && held.kind.effect_id() == EffectId::WILL_O_WISP
        })
    };
    assert!(hypnosis_from(&fx, first));
    assert!(hypnosis_from(&fx, second));
    assert!(fx.world.is_channelling(mage));
    fx.world.despawn(first);
    assert!(!hypnosis_from(&fx, first));
    assert!(hypnosis_from(&fx, second));
}

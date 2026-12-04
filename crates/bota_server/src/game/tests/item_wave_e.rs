//! End-to-end tests for Item Wave E (final 13 Dota 7.42 shop items).

use bota_core::{ModifierKind, NeutralKind, item_def, rules};
use bota_proto::{
    DamageKind, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order, SlotId, Target, Team,
    Vec2,
};

use crate::game::{Entity, Event, Modifier, World, wire_id};

use super::hero_harness::{HeroTestFixture, give_item_slot as give_item, order_for};

/// Every amount of health `target` lost to `item`'s damage in `events`.
fn item_losses(events: &[Event], target: Entity, item: ItemId) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: on,
                amount,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if on == wire_id(target) && id == item => Some(amount),
            _ => None,
        })
        .collect()
}

fn seat_idx(world: &World, hero: Entity) -> usize {
    world
        .seats
        .iter()
        .position(|s| s.unit == Some(hero))
        .expect("hero seat")
}

fn issue(world: &mut World, slot: SlotId, order: Order) {
    order_for(world, slot.0, order);
}

#[test]
fn manta_style_basic_dispels_invuln_splits_and_spawns_two_illusions() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fx.hero;
    let slot = give_item(&mut fx.world, hero, ItemId::MANTA);
    let debuff = ModifierKind::MeteorBurn {
        dps: 60,
        slow_pct: 15,
        building_pct: 100,
        since: fx.world.tick,
        damage_amp_bp: rules::NOMINAL_BP,
    };
    fx.world
        .put_modifier(hero, Modifier::new(debuff, Some(fx.foe), None, Some(150)));
    fx.world.settle();
    assert!(fx.world.wears(hero, debuff));

    let mut events = Vec::new();
    assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
    assert!(
        !fx.world.wears(hero, debuff),
        "Manta applies basic dispel immediately"
    );
    assert!(
        fx.world.wears(hero, ModifierKind::MantaPhase),
        "Manta grants 0.1s split invulnerability"
    );
    assert!(
        fx.world.stats.get(hero).expect("stats").invulnerable,
        "hero is invulnerable during Manta split"
    );

    fx.step(4);
    assert!(!fx.world.wears(hero, ModifierKind::MantaPhase));
    let illusions: Vec<Entity> = fx
        .world
        .entities
        .iter()
        .filter(|&e| fx.world.illusion.get(e).is_some_and(|i| i.of == hero))
        .collect();
    assert_eq!(illusions.len(), 2, "Manta spawns 2 illusions");
    let ill = fx.world.illusion.get(illusions[0]).expect("illusion data");
    assert_eq!(ill.dealt_bp, 3300, "melee Manta illusions deal 33% damage");
    assert_eq!(ill.taken_bp, 30_000, "Manta illusions take 300% damage");
    assert_eq!(ill.item_potency.basis_points(), 3500, "35% item potency");
}

#[test]
fn manta_and_illusion_rune_share_spawn_illusion_ratios_and_inventory_snapshot() {
    // 1. Ranged Manta Style: 25% outgoing, 300% incoming, 18s duration, snapshot inventory.
    let mut ranged = HeroTestFixture::new(HeroId::SHADOW_FIEND, 2000);
    let sf = ranged.hero;
    let manta_slot = give_item(&mut ranged.world, sf, ItemId::MANTA);
    give_item(&mut ranged.world, sf, ItemId::DIFFUSAL_BLADE);
    let mut events = Vec::new();
    assert!(
        ranged
            .world
            .use_item(sf, manta_slot, Target::None, &mut events)
    );
    ranged.step(4);
    let ranged_ills: Vec<Entity> = ranged
        .world
        .entities
        .iter()
        .filter(|&e| ranged.world.illusion.get(e).is_some_and(|i| i.of == sf))
        .collect();
    assert_eq!(ranged_ills.len(), 2, "ranged Manta spawns 2 illusions");
    // Give the hero another item AFTER split — illusions must keep the spawn-time snapshot only.
    give_item(&mut ranged.world, sf, ItemId::DESOLATOR);
    let expected_ranged_bp = (100
        + item_def(ItemId::MANTA)
            .expect("manta")
            .value_int("images_do_damage_percent_ranged"))
        * rules::NOMINAL_BP
        / 100;
    assert_eq!(expected_ranged_bp, 2500, "Dota 7.42 ranged Manta is 25%");
    for ill_e in ranged_ills {
        let ill = ranged.world.illusion.get(ill_e).expect("illusion");
        assert_eq!(
            ill.dealt_bp, expected_ranged_bp,
            "ranged Manta deals exact item_def ranged damage ratio"
        );
        assert_eq!(ill.taken_bp, 30_000, "ranged Manta takes 300% damage");
        let dur = ranged
            .world
            .modifiers
            .get(ill_e)
            .and_then(|m| {
                m.active()
                    .find(|h| h.kind == ModifierKind::Illusion)
                    .and_then(|h| h.ticks_total)
            })
            .expect("illusion duration");
        let expected_dur = item_def(ItemId::MANTA)
            .expect("manta")
            .value_ticks("illusion_duration");
        assert_eq!(
            dur, expected_dur,
            "Manta illusion lasts exact item_def duration"
        );
        let bag = ranged.world.inventory.get(ill_e).expect("illusion bag");
        let ids: Vec<ItemId> = bag
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .map(|s| s.id)
            .collect();
        assert!(
            ids.contains(&ItemId::DIFFUSAL_BLADE),
            "illusion snapshots items carried at spawn"
        );
        assert!(
            !ids.contains(&ItemId::DESOLATOR),
            "illusion inventory must not mutate when hero acquires items later"
        );
    }

    // 2. Illusion Rune: 35% outgoing, 200% melee / 300% ranged incoming, 75s duration.
    let mut melee = HeroTestFixture::new(HeroId::SVEN, 2000);
    let sven = melee.hero;
    give_item(&mut melee.world, sven, ItemId::DIFFUSAL_BLADE);
    melee.world.make_rune_illusions(sven);
    let melee_rune_ills: Vec<Entity> = melee
        .world
        .entities
        .iter()
        .filter(|&e| {
            melee.world.illusion.get(e).is_some_and(|i| {
                i.of == sven && i.item_potency == bota_core::ItemPotency::ILLUSION_RUNE
            })
        })
        .collect();
    assert_eq!(melee_rune_ills.len(), 2, "Illusion Rune spawns 2 illusions");
    let mi = melee.world.illusion.get(melee_rune_ills[0]).expect("ill");
    assert_eq!(mi.dealt_bp, bota_core::ILLUSION_DEALT_BP);
    assert_eq!(mi.taken_bp, bota_core::ILLUSION_MELEE_TAKEN_BP);
    let mdur = melee
        .world
        .modifiers
        .get(melee_rune_ills[0])
        .and_then(|m| {
            m.active()
                .find(|h| h.kind == ModifierKind::Illusion)
                .and_then(|h| h.ticks_total)
        })
        .expect("rune illusion duration");
    assert_eq!(mdur, bota_core::ILLUSION_RUNE_TICKS);

    ranged.world.make_rune_illusions(sf);
    let ranged_rune_ills: Vec<Entity> = ranged
        .world
        .entities
        .iter()
        .filter(|&e| {
            ranged.world.illusion.get(e).is_some_and(|i| {
                i.of == sf && i.item_potency == bota_core::ItemPotency::ILLUSION_RUNE
            })
        })
        .collect();
    assert_eq!(ranged_rune_ills.len(), 2);
    let ri = ranged.world.illusion.get(ranged_rune_ills[0]).expect("ill");
    assert_eq!(ri.dealt_bp, bota_core::ILLUSION_DEALT_BP);
    assert_eq!(ri.taken_bp, bota_core::ILLUSION_RANGED_TAKEN_BP);
}

#[test]
fn armlet_toggles_ramps_strength_and_drains_non_lethally() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fx.hero;
    let slot = give_item(&mut fx.world, hero, ItemId::ARMLET);
    let base_max_hp = fx.world.stats.get(hero).expect("stats").max_hp.to_int();
    let base_dmg = fx.world.stats.get(hero).expect("stats").damage;
    let base_armor = fx.world.stats.get(hero).expect("stats").armor;

    let mut events = Vec::new();
    assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
    fx.step(18);

    let active_stats = fx.world.stats.get(hero).expect("stats");
    assert_eq!(
        active_stats.max_hp.to_int(),
        base_max_hp + 25 * rules::HP_PER_STRENGTH,
        "Armlet ramps +25 Strength"
    );
    // Real server (oracle run F4): Sven's average attack damage is 81 off and 145 on, +64 with
    // 25 more Strength; Armlet's `unholy_bonus_damage` 35 and Strength 25 explain only 60 of it.
    assert_eq!(
        active_stats.damage,
        base_dmg + 64,
        "Armlet grants +35 bonus dmg + 25 primary Str dmg"
    );
    assert_eq!(
        active_stats.armor,
        base_armor + Fixed::from_int(4),
        "Armlet grants +4 armor"
    );

    // Drain is non-lethal: drop hero to 5 HP and tick for 1 second -> stays at >= 1 HP.
    fx.world.health.get_mut(hero).expect("hp").hp = Fixed::from_int(5);
    fx.step(30);
    assert!(
        fx.world.alive(hero),
        "Armlet drain must never kill the wearer"
    );
    assert!(
        fx.world.health.get(hero).expect("hp").hp >= Fixed::ONE,
        "HP clamped to at least 1"
    );

    // Toggling off is also non-lethal.
    assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
    assert!(fx.world.alive(hero));
    assert!(fx.world.health.get(hero).expect("hp").hp >= Fixed::ONE);
    assert_eq!(
        fx.world.stats.get(hero).expect("stats").max_hp.to_int(),
        base_max_hp
    );
}

#[test]
fn berserkers_sabatons_toggles_phase_ms_slow_resist_and_ramps_strength() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    let hero = fx.hero;
    let slot = give_item(&mut fx.world, hero, ItemId::BERSERKERS_SABATONS);
    let base_max_hp = fx.world.stats.get(hero).expect("stats").max_hp.to_int();
    let base_ms = fx.world.stats.get(hero).expect("stats").move_speed;
    assert!(!fx.world.stats.get(hero).expect("stats").phased);

    let mut events = Vec::new();
    assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
    fx.step(18);

    fx.world.ensure_stats(hero);
    let s = fx.world.stats.get(hero).expect("stats");
    assert_eq!(
        s.max_hp.to_int(),
        base_max_hp + 30 * rules::HP_PER_STRENGTH,
        "Berserker's Sabatons ramps +30 Strength"
    );
    assert!(s.phased, "Berserker's Sabatons grants phased movement");
    let health_fraction = fx.hp(hero) / s.max_hp;
    let expected = (Fixed::from_int(4000) * health_fraction).to_int();
    assert_eq!(
        s.slow_resist_bp, expected,
        "Sabatons slow resistance follows its wearer's health fraction"
    );

    // Sven walks at 325 and the boots add 55: the 20% of the active comes on top of 380.
    assert_eq!(base_ms, Fixed::from_int(380));
    assert_eq!(
        s.move_speed,
        Fixed::from_int(456),
        "Berserker's Sabatons grants +20% melee phased MS"
    );
}

#[test]
fn aeon_disk_clamps_a_lethal_blow_at_70_pct_and_prevents_damage_during_combo_breaker() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 200);
    let (hero, enemy) = (fx.hero, fx.foe);
    let slot = give_item(&mut fx.world, hero, ItemId::AEON_DISK);
    fx.world.inventory.get_mut(hero).unwrap().slots[slot]
        .as_mut()
        .unwrap()
        .touched = false;
    let max_hp = fx.world.stats.get(hero).expect("stats").max_hp;
    // Apply a strong-dispellable stun.
    fx.world.put_modifier(
        hero,
        Modifier::new(ModifierKind::Stunned, Some(enemy), None, Some(120)),
    );
    fx.world.settle();

    let threshold = bota_core::Damage::fixed(max_hp).percent(70).health();
    let big_dmg = max_hp.to_int() * 2;
    fx.world
        .push_hit(Some(enemy), hero, big_dmg, DamageKind::Pure, None);
    fx.world.step();

    assert!(
        fx.world.wears(hero, ModifierKind::ComboBreaker),
        "Aeon Disk triggers Combo Breaker"
    );
    assert!(
        super::support::slot_of(&fx.world, hero, slot)
            .unwrap()
            .touched
    );
    assert!(
        !fx.world.wears(hero, ModifierKind::Stunned),
        "Combo Breaker applies a strong dispel"
    );
    assert_eq!(
        fx.world.health.get(hero).expect("hp").hp,
        threshold,
        "the triggering blow stops at the proc floor"
    );
    assert_eq!(
        fx.world.stats.get(hero).expect("stats").status_resist_bp,
        7500,
        "Combo Breaker grants 75% status resist"
    );
    let disk = super::support::slot_of(&fx.world, hero, slot).unwrap();
    assert_eq!(disk.cooldown, 105 * rules::TICKS_PER_SECOND);
    // While Combo Breaker is active: 0 incoming AND 0 outgoing damage!
    let hero_before = fx.world.health.get(hero).expect("hp").hp;
    let enemy_hp_before = fx.world.health.get(enemy).expect("enemy hp").hp;
    fx.world
        .push_hit(Some(enemy), hero, 300, DamageKind::Pure, None);
    fx.world
        .push_hit(Some(hero), enemy, 300, DamageKind::Pure, None);
    fx.world.step();
    assert_eq!(
        fx.world.health.get(hero).expect("hp").hp,
        hero_before + fx.world.stats.get(hero).expect("stats").hp_regen,
        "the blow does nothing and the tick's regeneration still mends"
    );
    assert_eq!(
        fx.world.health.get(enemy).expect("enemy hp").hp,
        enemy_hp_before,
        "0 outgoing damage during Combo Breaker"
    );
}

#[test]
fn aeon_disk_cooldown_escalates_on_a_second_proc() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 200);
    let (hero, enemy) = (fx.hero, fx.foe);
    let slot = give_item(&mut fx.world, hero, ItemId::AEON_DISK);
    let big_dmg = fx.world.stats.get(hero).unwrap().max_hp.to_int() * 2;
    fx.world
        .push_hit(Some(enemy), hero, big_dmg, DamageKind::Pure, None);
    fx.world.step();
    fx.step(80);
    assert!(!fx.world.wears(hero, ModifierKind::ComboBreaker));
    fx.world.inventory.get_mut(hero).expect("bag").slots[slot]
        .as_mut()
        .expect("aeon")
        .cooldown = 0;
    fx.world
        .push_hit(Some(enemy), hero, big_dmg, DamageKind::Pure, None);
    fx.world.step();
    let second_cd = fx
        .world
        .inventory
        .get(hero)
        .and_then(|b| b.slots[slot])
        .expect("aeon disk")
        .cooldown;
    assert_eq!(
        second_cd,
        125 * rules::TICKS_PER_SECOND,
        "second Aeon Disk cooldown escalates to 125s"
    );
}

#[test]
fn hand_of_midas_keeps_its_charge_against_an_enemys_dominated_creep() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 800);
    let hero = fx.hero;
    let slot = give_item(&mut fx.world, hero, ItemId::HAND_OF_MIDAS);
    let held = fx
        .world
        .spawn_neutral(NeutralKind::Kobold, fx.mid + Vec2::from_ints(250, 0), 0, 0);
    fx.world.set_team(held, Team::Dire);
    fx.world.put_modifier(
        held,
        crate::game::Modifier::new(
            bota_core::ModifierKind::Dominated { overlord: false },
            None,
            None,
            None,
        ),
    );
    fx.world.settle();
    let charges_before = super::support::slot_of(&fx.world, hero, slot)
        .expect("Midas")
        .charges;
    let mut events = Vec::new();
    assert!(
        !fx.world
            .use_item(hero, slot, Target::Unit(wire_id(held)), &mut events),
        "Transmute refuses an enemy's dominated creep"
    );
    assert!(fx.world.alive(held));
    assert_eq!(
        super::support::slot_of(&fx.world, hero, slot)
            .expect("Midas")
            .charges,
        charges_before
    );
}

#[test]
fn hand_of_midas_pays_unreliable_gold_and_native_xp_and_rejects_ancients() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 800);
    let hero = fx.hero;
    let slot = give_item(&mut fx.world, hero, ItemId::HAND_OF_MIDAS);
    let ancient = fx.world.spawn_neutral(
        NeutralKind::BlackDragon,
        fx.mid + Vec2::from_ints(200, 0),
        0,
        0,
    );
    let normal =
        fx.world
            .spawn_neutral(NeutralKind::Kobold, fx.mid + Vec2::from_ints(250, 0), 0, 0);
    fx.world.settle();

    let mut events = Vec::new();
    assert!(
        !fx.world
            .use_item(hero, slot, Target::Unit(wire_id(ancient)), &mut events),
        "Midas cannot target Ancient neutrals"
    );
    assert!(fx.world.alive(ancient));

    let seat = seat_idx(&fx.world, hero);
    fx.world.seats[seat].earn_gold(200, crate::game::GoldPool::Reliable);
    let gold_before = fx.world.seats[seat].gold;
    let unreliable_before = fx.world.seats[seat].unreliable_gold();
    let xp_before = fx.world.seats[seat].xp;
    let creep_xp = fx.world.bounty.get(normal).expect("bounty").xp;

    assert!(
        fx.world
            .use_item(hero, slot, Target::Unit(wire_id(normal)), &mut events)
    );
    assert!(
        !fx.world.alive(normal),
        "Transmute instantly kills the creep"
    );

    assert_eq!(fx.world.seats[seat].gold - gold_before, 160);
    assert_eq!(
        fx.world.seats[seat].unreliable_gold() - unreliable_before,
        160
    );
    assert_eq!(fx.world.seats[seat].xp - xp_before, creep_xp);
    let stack = fx
        .world
        .inventory
        .get(hero)
        .and_then(|b| b.slots[slot])
        .expect("Midas stays in inventory at 0 charges to recharge");
    assert_eq!(stack.charges, 0);
}

#[test]
fn helm_of_the_dominator_and_overlord_take_over_creeps_and_replace_previous() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 800);
    let hero = fx.hero;
    let dom_slot = give_item(&mut fx.world, hero, ItemId::HELM_OF_THE_DOMINATOR);
    let ancient = fx.world.spawn_neutral(
        NeutralKind::BlackDragon,
        fx.mid + Vec2::from_ints(200, 0),
        0,
        0,
    );
    let creep_a =
        fx.world
            .spawn_neutral(NeutralKind::Kobold, fx.mid + Vec2::from_ints(250, 0), 0, 0);
    let creep_b =
        fx.world
            .spawn_neutral(NeutralKind::Kobold, fx.mid + Vec2::from_ints(300, 0), 0, 0);
    fx.world.settle();

    let mut events = Vec::new();
    assert!(
        !fx.world
            .use_item(hero, dom_slot, Target::Unit(wire_id(ancient)), &mut events),
        "Dominator cannot dominate Ancients"
    );
    assert!(
        fx.world
            .use_item(hero, dom_slot, Target::Unit(wire_id(creep_a)), &mut events)
    );
    assert_eq!(fx.world.team.get(creep_a), Some(&Team::Radiant));
    assert_eq!(fx.world.owner.get(creep_a), Some(&SlotId(0)));
    let dom_stats = fx.world.stats.get(creep_a).expect("dominated stats");
    // `health_min` and `speed_base` of the Helm of the Dominator.
    assert_eq!(dom_stats.max_hp, Fixed::from_int(1000));
    assert_eq!(dom_stats.move_speed, Fixed::from_int(370));

    // Reset CD and dominate a second creep -> replaces (kills) the first!
    super::support::clear_item_cooldown(&mut fx.world, hero, dom_slot);
    assert!(
        fx.world
            .use_item(hero, dom_slot, Target::Unit(wire_id(creep_b)), &mut events)
    );
    assert!(
        !fx.world.alive(creep_a),
        "Dominating a new creep replaces the previous one"
    );
    assert_eq!(fx.world.team.get(creep_b), Some(&Team::Radiant));

    // Helm of the Overlord CAN dominate Ancients; its 1900 `health_min` is a floor, so the
    // Black Dragon keeps its own 2000 HP, and the creep gets the 380 base MS.
    // Clear the shared dominate cooldown from the Helm of the Dominator cast above.
    let ov_slot = give_item(&mut fx.world, hero, ItemId::HELM_OF_THE_OVERLORD);
    super::support::clear_item_cooldown(&mut fx.world, hero, ov_slot);
    assert!(fx.world.def.get(ancient).expect("def").0.ancient);
    assert!(
        fx.world
            .use_item(hero, ov_slot, Target::Unit(wire_id(ancient)), &mut events)
    );
    assert_eq!(fx.world.team.get(ancient), Some(&Team::Radiant));
    let ov_stats = fx.world.stats.get(ancient).expect("overlord stats");
    assert_eq!(ov_stats.max_hp, Fixed::from_int(2000));
    assert_eq!(ov_stats.move_speed, Fixed::from_int(380));
}

#[test]
fn travel_boots_1_and_2_override_tp_scroll_for_creeps_and_heroes() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fx.hero;
    let ally_hero = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (1200, 0));
    let ally_creep =
        fx.world
            .spawn_neutral(NeutralKind::Kobold, fx.mid + Vec2::from_ints(900, 0), 0, 0);
    fx.world.set_team(ally_creep, Team::Radiant);
    let tp_slot = bota_proto::TOWN_PORTAL_SLOT;
    give_item(&mut fx.world, hero, ItemId::TRAVEL_BOOTS);
    fx.world.settle();

    assert_eq!(
        fx.world.item_cooldown(hero, ItemId::TOWN_PORTAL_SCROLL),
        40 * rules::TICKS_PER_SECOND,
        "Travel Boots overrides TP cooldown to 40s"
    );

    let mut events = Vec::new();
    // Travel Boots 1 cannot target allied heroes, CAN target allied creeps.
    assert!(
        !fx.world
            .use_item(hero, tp_slot, Target::Unit(wire_id(ally_hero)), &mut events),
        "Travel Boots 1 cannot target allied heroes"
    );
    let charges_before = fx.world.charges_in(hero, tp_slot);
    assert!(fx.world.use_item(
        hero,
        tp_slot,
        Target::Unit(wire_id(ally_creep)),
        &mut events
    ));
    fx.step(95);
    assert!(
        fx.world
            .pos(hero)
            .expect("pos")
            .within(fx.mid + Vec2::from_ints(900, 0), Fixed::from_int(300)),
        "Travel Boots 1 teleports to allied creep"
    );
    assert_eq!(
        fx.world.charges_in(hero, tp_slot),
        charges_before,
        "Travel Boots does not consume TP scroll charges"
    );

    // Upgrade to Travel Boots 2: can target allied heroes with 2s (60 ticks) channel!
    give_item(&mut fx.world, hero, ItemId::TRAVEL_BOOTS_2);
    let seat = seat_idx(&fx.world, hero);
    fx.world.seats[seat].item_clocks.clear();
    assert!(
        fx.world
            .use_item(hero, tp_slot, Target::Unit(wire_id(ally_hero)), &mut events)
    );
    fx.step(65);
    assert!(
        fx.world
            .pos(hero)
            .expect("pos")
            .within(fx.mid + Vec2::from_ints(1200, 0), Fixed::from_int(300)),
        "Travel Boots 2 teleports to allied hero in 2s"
    );
}

#[test]
fn meteor_hammer_and_starforge_channel_land_building_damage_and_starforge_passive() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 300);
    let (hero, enemy) = (fx.hero, fx.foe);
    let tower = fx.world.spawn_building(
        bota_core::tower_def(1),
        Team::Dire,
        fx.mid + Vec2::from_ints(350, 0),
        crate::game::Place::Tower { lane: 1, tier: 1 },
    );
    let slot = give_item(&mut fx.world, hero, ItemId::METEOR_HAMMER);
    let mut events = Vec::new();
    assert!(fx.world.use_item(
        hero,
        slot,
        Target::Pos(fx.mid + Vec2::from_ints(325, 0)),
        &mut events
    ));
    // 2s (60 ticks) channel + 0.5s (15 ticks) land delay = 75 ticks.
    let landed: Vec<Event> = (0..76)
        .flat_map(|_| fx.world.advance_trusted(&[]))
        .collect();

    assert!(
        fx.world.wears(enemy, ModifierKind::Stunned),
        "Meteor Hammer stuns enemy on impact"
    );
    // Held for W0: 150 Magical with the item's 6% spell amp through Pudge's 27% magic
    // resistance is the fractional 116.07.
    assert_eq!(
        item_losses(&landed, enemy, ItemId::METEOR_HAMMER).len(),
        1,
        "Meteor Hammer deals impact damage to enemy hero"
    );
    // Held for W0: the tower (no magic resistance) takes building_damage_pct 75 of 150 * 1.06,
    // the fractional 119.25 (bota tells 118).
    assert_eq!(
        item_losses(&landed, tower, ItemId::METEOR_HAMMER).len(),
        1,
        "Meteor Hammer deals 75% building damage to enemy tower"
    );

    // Starforge passive Frostfire Burn:
    // (a) Arbitrary non-stun damage does NOT trigger Frostfire Burn!
    let hero2 = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (1000, 0));
    let enemy2 = fx.spawn_seated(3, Team::Dire, HeroId::SVEN, (1200, 0));
    give_item(&mut fx.world, hero2, ItemId::STARFORGE);
    fx.world
        .push_hit(Some(hero2), enemy2, 50, DamageKind::Physical, None);
    fx.world.step();
    assert!(
        !fx.world.modifiers.get(enemy2).is_some_and(|m| m
            .active()
            .any(|h| matches!(h.kind, ModifierKind::StarforgeFrostfireBurn { .. }))),
        "Starforge passive Frostfire Burn must NOT trigger on arbitrary damage"
    );

    // (b) When a stun from the Starforge holder expires, Frostfire Burn applies as a distinct
    // modifier that stacks concurrently with active MeteorBurn!
    fx.world.put_modifier(
        enemy2,
        Modifier::new(
            ModifierKind::MeteorBurn {
                dps: 60,
                slow_pct: 20,
                building_pct: 75,
                since: fx.world.tick,
                damage_amp_bp: rules::NOMINAL_BP,
            },
            Some(hero2),
            Some(bota_proto::Inflictor::Item(ItemId::STARFORGE)),
            Some(180),
        ),
    );
    fx.world.put_modifier(
        enemy2,
        Modifier::new(ModifierKind::Stunned, Some(hero2), None, Some(10)),
    );
    fx.step(5);
    assert!(
        !fx.world.modifiers.get(enemy2).is_some_and(|m| m
            .active()
            .any(|h| matches!(h.kind, ModifierKind::StarforgeFrostfireBurn { .. }))),
        "Frostfire Burn must not apply while stun is still active"
    );
    fx.step(6);
    let has_meteor = fx.world.modifiers.get(enemy2).is_some_and(|m| {
        m.active()
            .any(|h| matches!(h.kind, ModifierKind::MeteorBurn { .. }))
    });
    let has_frostfire = fx.world.modifiers.get(enemy2).is_some_and(|m| {
        m.active()
            .any(|h| matches!(h.kind, ModifierKind::StarforgeFrostfireBurn { .. }))
    });
    assert!(
        has_frostfire,
        "Starforge passive Frostfire Burn must apply on stun expiry"
    );
    assert!(
        has_meteor,
        "Frostfire Burn must stack concurrently without overwriting active MeteorBurn"
    );
}

/// Static Charge once keyed its roll by `tick % 251`, so a holder hit 251 ticks apart drew
/// the same number, and every blow of one tick drew the same number too.
#[test]
fn static_charge_rolls_never_repeat_across_ticks_251_apart_or_within_a_tick() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 500);
    let hero = fx.hero;
    let base = fx.world.tick;
    let window = |world: &mut World, start: u32| -> Vec<u32> {
        (0..64)
            .map(|offset| {
                world.tick = start + offset;
                world.roll_static_charge(hero)
            })
            .collect()
    };
    let first = window(&mut fx.world, base);
    let later = window(&mut fx.world, base + 251);
    assert_ne!(
        first, later,
        "rolls 251 ticks apart must come from different draws"
    );

    fx.world.tick = base + 1000;
    let same_tick: Vec<u32> = (0..8).map(|_| fx.world.roll_static_charge(hero)).collect();
    assert!(
        same_tick.iter().any(|&roll| roll != same_tick[0]),
        "blows of one tick take successive draws, got {same_tick:?}"
    );
    fx.world.tick = base + 1001;
    fx.world.roll_static_charge(hero);
    assert_eq!(
        fx.world.item_wave_e.static_charge_draws.len(),
        1,
        "only the latest tick's draw counts are kept"
    );
    fx.world.tick = base + 1000;
    assert_eq!(
        fx.world.roll_static_charge(hero),
        same_tick[0],
        "a tick's first roll is a pure function of holder and tick"
    );
}

#[test]
fn mjollnir_chain_lightning_and_static_charge_proc_with_internal_cd() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 500);
    let (hero, enemy) = (fx.hero, fx.foe);
    fx.world.put_modifier(
        hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    fx.world.put_modifier(
        enemy,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    fx.world.settle();
    let slot = give_item(&mut fx.world, hero, ItemId::MJOLLNIR);
    let def = item_def(ItemId::MJOLLNIR).expect("mjollnir");
    assert_eq!(
        def.carried.strikes.len(),
        1,
        "Mjollnir carries Chain Lightning"
    );

    let mut events = Vec::new();
    assert!(
        fx.world
            .use_item(hero, slot, Target::Unit(wire_id(hero)), &mut events)
    );
    assert!(
        fx.world.modifiers.get(hero).is_some_and(|m| m
            .active()
            .any(|h| matches!(h.kind, ModifierKind::StaticCharge { .. }))),
        "Static Charge buff applied"
    );

    // 20% of the hits proc; the first proc inside 40 hits is not up to the data.
    let mut proc_damage = Vec::new();
    for _ in 0..40 {
        fx.world
            .push_hit(Some(enemy), hero, 20, DamageKind::Physical, None);
        let events = fx.world.step();
        proc_damage = item_losses(&events, enemy, ItemId::MJOLLNIR);
        if !proc_damage.is_empty() {
            break;
        }
    }
    // Held for W0: 225 magical less the 27% of Pudge's magic resistance is the fractional 164.25.
    assert_eq!(
        proc_damage.len(),
        1,
        "Static Charge procs 225 Magical damage on enemy hits"
    );

    // Immediately next ticks (inside 1s internal CD): must NOT proc again.
    let mut later = Vec::new();
    for _ in 0..10 {
        fx.world
            .push_hit(Some(enemy), hero, 20, DamageKind::Physical, None);
        later.extend(item_losses(&fx.world.step(), enemy, ItemId::MJOLLNIR));
    }
    assert!(
        later.is_empty(),
        "Static Charge respects 1s internal cooldown: {later:?}"
    );
}

#[test]
fn divine_rapier_drops_on_death_toggles_attack_spell_and_enforces_free_muted_ownership() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 80);
    let (owner, enemy) = (fx.hero, fx.foe);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (50, 0));
    let base_dmg = fx.world.stats.get(owner).expect("stats").damage;
    let base_amp = fx.world.stats.get(owner).expect("stats").spell_amp_pct;

    let slot = give_item(&mut fx.world, owner, ItemId::RAPIER);
    assert_eq!(
        fx.world.stats.get(owner).expect("stats").damage,
        base_dmg + 350,
        "Rapier default Attack mode grants +350 attack damage (Dota 7.42a)"
    );

    let mut events = Vec::new();
    assert!(fx.world.use_item(owner, slot, Target::None, &mut events));
    assert_eq!(
        fx.world.stats.get(owner).expect("stats").damage,
        base_dmg + 100,
        "Rapier Spell mode grants +100 base damage"
    );
    assert_eq!(
        fx.world.stats.get(owner).expect("stats").spell_amp_pct,
        base_amp + 25,
        "Rapier Spell mode grants +25% spell amp"
    );
    let rapier_cd = fx
        .world
        .inventory
        .get(owner)
        .and_then(|b| b.slots[slot])
        .expect("rapier")
        .cooldown;
    assert_eq!(
        rapier_cd,
        6 * rules::TICKS_PER_SECOND,
        "Rapier toggle enforces 6s cooldown"
    );
    assert!(
        !fx.world.use_item(owner, slot, Target::None, &mut events),
        "Rapier cannot toggle again while on 6s cooldown"
    );

    // Toggle back to Attack mode (clear 6s CD first) and kill owner -> Rapier drops!
    super::support::clear_item_cooldown(&mut fx.world, owner, slot);
    assert!(fx.world.use_item(owner, slot, Target::None, &mut events));
    fx.world.kill_by_hp_removal(enemy, owner);
    assert!(
        fx.world
            .inventory
            .get(owner)
            .expect("bag")
            .slots
            .iter()
            .flatten()
            .all(|s| s.id != ItemId::RAPIER),
        "Rapier leaves dead hero's inventory"
    );
    let loot = fx
        .world
        .entities
        .iter()
        .find(|&e| {
            fx.world
                .loot
                .get(e)
                .is_some_and(|l| l.0.id == ItemId::RAPIER)
        })
        .expect("Rapier dropped on the ground");

    // Teammate picks up original Rapier -> MUTED (0 bonus damage)!
    let ally_base_dmg = fx.world.stats.get(ally).expect("stats").damage;
    issue(
        &mut fx.world,
        SlotId(2),
        Order::Take {
            target: Target::Unit(wire_id(loot)),
        },
    );
    fx.step(5);
    assert_eq!(
        fx.world.stats.get(ally).expect("stats").damage,
        ally_base_dmg,
        "Original Rapier is muted on teammate"
    );

    // Teammate drops it; enemy picks it up -> becomes FREE (+250 dmg active)!
    let ally_rapier_slot = fx
        .world
        .inventory
        .get(ally)
        .expect("bag")
        .slots
        .iter()
        .position(|s| s.is_some_and(|st| st.id == ItemId::RAPIER))
        .expect("ally holds rapier");
    issue(
        &mut fx.world,
        SlotId(2),
        Order::Put {
            slot: ItemSlot(ally_rapier_slot as u8),
            target: Target::Pos(fx.mid + Vec2::from_ints(60, 0)),
        },
    );
    fx.step(5);
    let loot2 = fx
        .world
        .entities
        .iter()
        .find(|&e| {
            fx.world
                .loot
                .get(e)
                .is_some_and(|l| l.0.id == ItemId::RAPIER)
        })
        .expect("Rapier dropped again");
    let enemy_base_dmg = fx.world.stats.get(enemy).expect("stats").damage;
    issue(
        &mut fx.world,
        SlotId(1),
        Order::Take {
            target: Target::Unit(wire_id(loot2)),
        },
    );
    fx.step(5);
    assert_eq!(
        fx.world.stats.get(enemy).expect("stats").damage,
        enemy_base_dmg + 350,
        "Enemy pickup makes Rapier Free and active (+350 dmg)"
    );
}

#[test]
fn midas_and_overlord_reject_roshan_heroes_and_wards() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 300);
    let hero = fx.hero;
    let midas_slot = give_item(&mut fx.world, hero, ItemId::HAND_OF_MIDAS);
    let ov_slot = give_item(&mut fx.world, hero, ItemId::HELM_OF_THE_OVERLORD);
    let roshan = fx.world.spawn_unit(
        &bota_core::ROSHAN,
        Team::Neutral,
        fx.mid + Vec2::from_ints(150, 0),
    );
    let ward = fx.world.spawn_unit(
        &bota_core::OBSERVER_WARD,
        Team::Dire,
        fx.mid + Vec2::from_ints(200, 0),
    );
    fx.world.settle();

    let mut events = Vec::new();
    for (name, target) in [("Roshan", roshan), ("enemy hero", fx.foe), ("ward", ward)] {
        assert!(
            !fx.world
                .use_item(hero, midas_slot, Target::Unit(wire_id(target)), &mut events),
            "Hand of Midas must reject {name}"
        );
        assert!(
            !fx.world
                .use_item(hero, ov_slot, Target::Unit(wire_id(target)), &mut events),
            "Helm of the Overlord must reject {name}"
        );
    }
    assert!(fx.world.alive(roshan), "Roshan stays alive");
    assert_eq!(
        fx.world.team.get(roshan),
        Some(&Team::Neutral),
        "Roshan stays Neutral"
    );
}

#[test]
fn aeon_disk_ignores_tower_and_creep_damage_and_procs_only_on_enemy_player_damage() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
    let (hero, enemy) = (fx.hero, fx.foe);
    let slot = give_item(&mut fx.world, hero, ItemId::AEON_DISK);
    let tower = fx.world.spawn_building(
        bota_core::tower_def(1),
        Team::Dire,
        fx.mid + Vec2::from_ints(1500, 0),
        crate::game::Place::Tower { lane: 1, tier: 1 },
    );
    let neutral =
        fx.world
            .spawn_neutral(NeutralKind::Kobold, fx.mid + Vec2::from_ints(1600, 0), 0, 0);
    fx.world.settle();

    let max_hp = fx.world.stats.get(hero).expect("stats").max_hp.to_int();
    let chunk = max_hp * 20 / 100;

    // Tower damage dropping hero below 70% HP must NOT trigger Aeon Disk.
    fx.world
        .push_hit(Some(tower), hero, chunk * 2, DamageKind::Pure, None);
    fx.world.step();
    assert!(
        !fx.world.wears(hero, ModifierKind::ComboBreaker),
        "Tower damage must not trigger Aeon Disk"
    );
    assert_eq!(
        fx.world
            .inventory
            .get(hero)
            .and_then(|b| b.slots[slot])
            .expect("aeon")
            .cooldown,
        0
    );

    // Neutral creep damage while below 70% HP must NOT trigger Aeon Disk.
    fx.world
        .push_hit(Some(neutral), hero, chunk, DamageKind::Pure, None);
    fx.world.step();
    assert!(
        !fx.world.wears(hero, ModifierKind::ComboBreaker),
        "Neutral creep damage must not trigger Aeon Disk"
    );

    // Enemy player-controlled hero damage DOES trigger Aeon Disk!
    fx.world
        .push_hit(Some(enemy), hero, chunk, DamageKind::Pure, None);
    fx.world.step();
    assert!(
        fx.world.wears(hero, ModifierKind::ComboBreaker),
        "Enemy player-controlled damage triggers Aeon Disk"
    );
}

#[test]
fn starforge_frostfire_burn_triggers_on_take_modifier_stun_removal() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    let (hero, foe) = (fx.hero, fx.foe);
    give_item(&mut fx.world, hero, ItemId::STARFORGE);
    fx.world.settle();

    fx.world.put_modifier(
        foe,
        Modifier::new(ModifierKind::Stunned, Some(hero), None, Some(60)),
    );
    assert!(
        !fx.world.modifiers.get(foe).is_some_and(|list| list
            .0
            .iter()
            .any(|m| matches!(m.kind, ModifierKind::StarforgeFrostfireBurn { .. }))),
        "Frostfire Burn must not apply while stun is still active"
    );

    // Removing the stun via take_modifier (e.g., cancelled channel) must trigger Frostfire Burn.
    fx.world
        .take_modifier(foe, ModifierKind::Stunned, Some(hero));
    assert!(
        fx.world.modifiers.get(foe).is_some_and(|list| list
            .0
            .iter()
            .any(|m| matches!(m.kind, ModifierKind::StarforgeFrostfireBurn { .. }))),
        "Starforge Frostfire Burn must trigger when a stun is removed via take_modifier"
    );
}

#[test]
fn travel_boots_one_rejects_allied_heroes_and_illusions_while_travel_boots_two_accepts_them() {
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fixture.hero;
    let ally = fixture.spawn_seated(2, Team::Radiant, HeroId::SVEN, (1200, 0));
    let creep = fixture.world.spawn_creep(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        fixture.mid + bota_proto::Vec2::from_ints(900, 0),
        0,
        0,
    );
    fixture.world.make_rune_illusions(ally);
    let illusion = fixture
        .world
        .entities
        .iter()
        .find(|&unit| {
            fixture
                .world
                .illusion
                .get(unit)
                .is_some_and(|illusion| illusion.of == ally)
        })
        .expect("allied illusion");
    give_item(&mut fixture.world, hero, ItemId::TRAVEL_BOOTS);
    fixture.world.settle();
    assert!(!fixture.world.use_item(
        hero,
        bota_proto::TOWN_PORTAL_SLOT,
        Target::Unit(wire_id(ally)),
        &mut Vec::new()
    ));
    assert!(!fixture.world.use_item(
        hero,
        bota_proto::TOWN_PORTAL_SLOT,
        Target::Unit(wire_id(illusion)),
        &mut Vec::new()
    ));
    assert!(fixture.world.use_item(
        hero,
        bota_proto::TOWN_PORTAL_SLOT,
        Target::Unit(wire_id(creep)),
        &mut Vec::new()
    ));
    fixture.world.seats[0].teleport = None;
    fixture.world.seats[0].item_clocks.clear();
    if let Some(bag) = fixture.world.inventory.get_mut(hero) {
        for tp in bag.town_portal.iter_mut().flatten() {
            tp.cooldown = 0;
        }
    }
    give_item(&mut fixture.world, hero, ItemId::TRAVEL_BOOTS_2);
    fixture.world.settle();
    assert!(fixture.world.use_item(
        hero,
        bota_proto::TOWN_PORTAL_SLOT,
        Target::Unit(wire_id(illusion)),
        &mut Vec::new()
    ));
}

#[test]
fn travel_boots_two_rejects_an_out_of_world_ally() {
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fixture.hero;
    let ally = fixture.spawn_seated(2, Team::Radiant, HeroId::SVEN, (1200, 0));
    give_item(&mut fixture.world, hero, ItemId::TRAVEL_BOOTS_2);
    fixture.world.put_modifier(
        ally,
        crate::game::Modifier::new(
            bota_core::ModifierKind::StatMod {
                effect: bota_proto::EffectId::PHASE_SHIFT,
                stackable: false,
                delta: bota_core::StatDelta::ZERO,
                flags: bota_core::ModFlags::OUT_OF_WORLD,
            },
            None,
            None,
            Some(300),
        ),
    );
    fixture.world.settle();
    assert!(fixture.world.is_out_of_world(ally));
    assert!(!fixture.world.use_item(
        hero,
        bota_proto::TOWN_PORTAL_SLOT,
        Target::Unit(wire_id(ally)),
        &mut Vec::new()
    ));
}

#[test]
fn travel_boots_two_can_target_ally_under_guardian_angel_and_ally_is_not_hidden() {
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fixture.hero;
    let omni = fixture.spawn_seated(2, Team::Radiant, HeroId::OMNIKNIGHT, (1200, 0));
    fixture.set_level_and_skills(omni, 6, [0, 0, 0, 1]);
    give_item(&mut fixture.world, hero, ItemId::TRAVEL_BOOTS_2);
    fixture.world.settle();

    let ult_slot = fixture
        .world
        .abilities
        .get(omni)
        .and_then(|b| {
            b.slots
                .iter()
                .position(|s| s.id == bota_proto::AbilityId::GUARDIAN_ANGEL)
        })
        .expect("Guardian Angel slot") as u8;
    order_for(
        &mut fixture.world,
        2,
        Order::Cast {
            slot: bota_proto::AbilitySlot(ult_slot),
            target: Target::None,
        },
    );
    fixture.step(15);

    assert!(
        fixture
            .world
            .has_effect(omni, bota_proto::EffectId::GUARDIAN_ANGEL),
        "Guardian Angel must be active on ally"
    );
    let stats = fixture.world.stats.get(omni).expect("ally stats");
    assert!(
        !fixture.world.is_out_of_world(omni),
        "Guardian Angel must not mark ally out-of-world"
    );
    assert!(!stats.hides, "Guardian Angel must not hide ally");
    assert!(
        !stats.invulnerable,
        "Guardian Angel grants physical immunity, not invulnerability"
    );
    assert!(
        !stats.true_sight_immune,
        "Guardian Angel must not grant true-sight immunity"
    );
    assert!(
        fixture.world.use_item(
            hero,
            bota_proto::TOWN_PORTAL_SLOT,
            Target::Unit(wire_id(omni)),
            &mut Vec::new(),
        ),
        "Boots of Travel 2 must be able to target an ally under Guardian Angel"
    );
}

#[test]
fn a_courier_cannot_take_rapier_and_a_free_rapier_cannot_be_put_or_given() {
    let (mut world, hero) = super::support::match_hero();
    let courier = super::support::the_courier(&world);
    let at = world.pos(hero).expect("hero");
    let rapier = crate::game::ItemStack::granted(ItemId::RAPIER, SlotId(u8::MAX), 0, 0);
    let loot = world.lay_loot(rapier, at);
    world.settle();
    let take = Order::Take {
        target: Target::Unit(wire_id(loot)),
    };
    assert_eq!(
        world.validate_order(SlotId(0), Some(wire_id(courier)), &take),
        Err(bota_proto::RejectReason::WrongTargetKind),
    );
    assert!(!world.take_item(courier, wire_id(loot)));
    assert!(world.take_item(hero, wire_id(loot)));
    world.tick_handling();
    let ally = world.spawn_hero(Team::Radiant, at, SlotId(2), HeroId::LION);
    world.settle();
    for target in [Target::None, Target::Unit(wire_id(ally))] {
        let order = Order::Put {
            slot: ItemSlot(0),
            target,
        };
        assert_eq!(
            world.validate_order(SlotId(0), None, &order),
            Err(bota_proto::RejectReason::ItemRestricted),
        );
        assert!(!world.put_item(hero, 0, target));
    }
}

#[test]
fn spirit_bear_freeing_an_enemy_rapier_uses_its_actual_bearer() {
    let mut fixture = HeroTestFixture::new(HeroId::LONE_DRUID, 2000);
    let druid = fixture.hero;
    fixture.set_level_and_skills(druid, 1, [0, 0, 0, 1, 0]);
    super::hero_harness::full_mana(&mut fixture.world, druid);
    assert!(
        fixture
            .world
            .begin_ability(druid, bota_proto::AbilitySlot(3), Target::None)
    );
    fixture.step(20);
    let bear = fixture.world.spirit_bear_of(druid).expect("bear summoned");
    let at = fixture.world.pos(bear).expect("bear standing");
    let rapier = crate::game::ItemStack::granted(ItemId::RAPIER, SlotId(1), 0, 0);
    let loot = fixture.world.lay_loot(rapier, at);
    assert!(fixture.world.take_item(bear, wire_id(loot)));
    fixture.world.tick_handling();
    let stack = super::support::slot_of(&fixture.world, bear, 0).expect("bear has rapier");
    assert_eq!((stack.id, stack.owner), (ItemId::RAPIER, SlotId(u8::MAX)));
    assert!(fixture.world.toggle_rapier(bear, 0));
    assert!(!fixture.world.put_item(bear, 0, Target::None));
}

#[test]
fn helmets_pay_their_capture_share_and_remove_their_creep_on_sale() {
    for (item, percent) in [
        (ItemId::HELM_OF_THE_DOMINATOR, 50),
        (ItemId::HELM_OF_THE_OVERLORD, 100),
    ] {
        let mut fixture = HeroTestFixture::new(HeroId::SVEN, 800);
        let hero = fixture.hero;
        let slot = give_item(&mut fixture.world, hero, item);
        let at = fixture.mid + Vec2::from_ints(230, 0);
        let creep = fixture.world.spawn_neutral(NeutralKind::Kobold, at, 0, 0);
        let bounty = fixture.world.bounty.get_mut(creep).expect("creep bounty");
        bounty.gold = bota_core::GoldRange::exactly(120);
        bounty.xp = 80;
        fixture.world.settle();
        let before = fixture.world.seats[0].unreliable_gold();
        let xp = fixture.world.seats[0].xp;
        assert!(
            fixture
                .world
                .use_item(hero, slot, Target::Unit(wire_id(creep)), &mut Vec::new())
        );
        assert_eq!(
            fixture.world.seats[0].unreliable_gold() - before,
            120 * percent / 100
        );
        assert_eq!(fixture.world.seats[0].xp - xp, 80 * percent / 100);
        assert_eq!(fixture.world.owner.get(creep), Some(&SlotId(0)));

        fixture.world.transform.get_mut(hero).unwrap().pos = fixture.world.map.fountains[0];
        assert!(fixture.world.sell_item(SlotId(0), hero, slot));
        assert!(!fixture.world.alive(creep));
    }
}

#[test]
fn helm_dominated_creep_blocks_enemy_recapture_enchant_and_arrow() {
    let mut fx = HeroTestFixture::new(HeroId::MIRANA, 300);
    fx.set_level_and_skills(fx.hero, 6, [0, 1, 0, 0]);
    let foe_ench = fx.spawn_seated(2, Team::Dire, HeroId::ENCHANTRESS, (260, 0));
    fx.set_level_and_skills(foe_ench, 6, [0, 4, 0, 0]);
    let kobold =
        fx.world
            .spawn_neutral(NeutralKind::Kobold, fx.mid + Vec2::from_ints(150, 0), 0, 0);
    fx.world.refresh_stats();
    fx.world.refresh_sight();
    let overlord = bota_core::item_by_key("item_helm_of_the_overlord").unwrap();
    let dominator = bota_core::item_by_key("item_helm_of_the_dominator").unwrap();
    give_item(&mut fx.world, fx.hero, overlord);
    fx.world.refresh_stats();
    assert!(fx.world.dominate_unit(fx.hero, overlord, true, kobold));
    assert!(fx.world.is_creep_hero(kobold));
    let foe_gold_before = fx.world.seats[1].gold;
    assert!(
        !fx.world.dominate_unit(fx.foe, dominator, false, kobold),
        "opposing Helm must not recapture a dominated creep-hero"
    );
    assert_eq!(fx.world.seats[1].gold, foe_gold_before);
    assert!(
        fx.world
            .cast_enchant(foe_ench, 3, Target::Unit(wire_id(kobold)))
    );
    assert_eq!(
        fx.world.team.get(kobold),
        Some(&Team::Radiant),
        "Enchant must treat dominated creep-hero as hero-like slow, not steal it"
    );
    // Enemy Sacred Arrow must deal normal magical damage instead of instant creep execute.
    let enemy_mirana = fx.spawn_seated(3, Team::Dire, HeroId::MIRANA, (280, 0));
    fx.set_level_and_skills(enemy_mirana, 6, [0, 1, 0, 0]);
    let kpos = fx.pos(kobold);
    assert!(
        fx.world
            .begin_ability(enemy_mirana, bota_proto::AbilitySlot(1), Target::Pos(kpos))
    );
    fx.step(20);
    assert!(
        fx.world.alive(kobold),
        "Sacred Arrow must not instant-kill a dominated creep-hero"
    );
}

#[test]
fn dropped_rapier_and_gem_do_not_inflate_buyback_net_worth() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    fx.world.seats[0].gold = 1300;
    let base_cost = fx.world.buyback_cost_of(&fx.world.seats[0]);
    let rapier = crate::game::ItemStack::bought(ItemId::RAPIER, SlotId(0), fx.world.tick).unwrap();
    let gem = crate::game::ItemStack::bought(ItemId::GEM_OF_TRUE_SIGHT, SlotId(0), fx.world.tick)
        .unwrap();
    fx.world.lay_loot(rapier, fx.mid + Vec2::from_ints(50, 0));
    fx.world.lay_loot(gem, fx.mid + Vec2::from_ints(80, 0));
    assert_eq!(
        fx.world.buyback_cost_of(&fx.world.seats[0]),
        base_cost,
        "dropped Rapier and Gem must not contribute to net worth or buyback cost"
    );
}

#[test]
fn borrowed_non_shareable_items_grant_no_passive_or_active_effects() {
    let bkb = bota_core::item_by_key("item_black_king_bar").unwrap();
    let mut fx = HeroTestFixture::new(HeroId::LONE_DRUID, 800);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (120, 0));
    let regen_before = fx.world.stats.get(ally).unwrap().hp_regen;
    let r_slot = give_item(&mut fx.world, fx.hero, ItemId::RING_OF_REGEN);
    let b_slot = give_item(&mut fx.world, fx.hero, bkb);
    assert!(
        fx.world
            .put_item(fx.hero, r_slot, Target::Unit(wire_id(ally)))
    );
    fx.step(3);
    assert!(
        fx.world
            .put_item(fx.hero, b_slot, Target::Unit(wire_id(ally)))
    );
    fx.step(3);
    let ally_bag = fx.world.inventory.get(ally).unwrap();
    let bkb_slot = ally_bag
        .slots
        .iter()
        .position(|s| s.is_some_and(|st| st.id == bkb))
        .expect("ally received BKB");
    assert!(
        ally_bag
            .slots
            .iter()
            .any(|s| s.is_some_and(|st| st.id == ItemId::RING_OF_REGEN)),
        "ally received Ring of Regen"
    );
    fx.world.refresh_stats();
    assert_eq!(
        fx.world.stats.get(ally).unwrap().hp_regen,
        regen_before,
        "borrowed Ring of Regen owned by another seat must not grant HP regen"
    );
    let mut events = Vec::new();
    assert!(
        !fx.world.use_item(ally, bkb_slot, Target::None, &mut events),
        "borrowed non-shareable BKB owned by another seat must not activate"
    );
}

#[test]
fn borrowed_aeon_disk_raindrops_and_urn_do_not_trigger_passives() {
    let raindrops = bota_core::item_by_key("item_infused_raindrop").unwrap();
    let urn = bota_core::item_by_key("item_urn_of_shadows").unwrap();
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 400);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::LION, (120, 0));
    let mut aeon = crate::game::ItemStack::granted(ItemId::AEON_DISK, SlotId(0), 0, 0);
    aeon.mute = 0;
    let mut drop_stack = crate::game::ItemStack::granted(raindrops, SlotId(0), 0, 6);
    drop_stack.mute = 0;
    let mut urn_stack = crate::game::ItemStack::granted(urn, SlotId(0), 0, 0);
    urn_stack.mute = 0;
    let bag = fx.world.inventory.get_mut(ally).unwrap();
    bag.slots[0] = Some(aeon);
    bag.slots[1] = Some(drop_stack);
    bag.slots[2] = Some(urn_stack);
    fx.world.refresh_stats();

    fx.world.push_hit(
        Some(fx.foe),
        ally,
        300,
        bota_proto::DamageKind::Magical,
        None,
    );
    fx.world
        .push_hit(Some(fx.foe), ally, 400, bota_proto::DamageKind::Pure, None);
    fx.step(2);
    assert!(
        !fx.has_effect(ally, bota_proto::EffectId::AEON_DISK_BUFF),
        "borrowed Aeon Disk must not trigger Combo Breaker"
    );
    assert_eq!(
        fx.world.inventory.get(ally).unwrap().slots[1]
            .unwrap()
            .charges,
        6,
        "borrowed Infused Raindrops must not trigger magic block"
    );

    fx.world.push_hit(
        Some(fx.hero),
        fx.foe,
        10_000,
        bota_proto::DamageKind::Pure,
        None,
    );
    fx.step(2);
    assert_eq!(
        fx.world.inventory.get(ally).unwrap().slots[2]
            .unwrap()
            .charges,
        0,
        "borrowed Urn of Shadows must not collect kill charges"
    );
}

#[test]
fn borrowed_magic_stick_wand_and_locket_do_not_collect_or_steal_cast_charges() {
    let stick = bota_core::item_by_key("item_magic_stick").unwrap();
    let wand = bota_core::item_by_key("item_magic_wand").unwrap();
    let mut fx = HeroTestFixture::with_foe(HeroId::SVEN, HeroId::LION, 400);
    fx.set_level_and_skills(fx.foe, 6, [1, 0, 0, 0]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::LINA, (150, 0));
    let ally2 = fx.spawn_seated(3, Team::Radiant, HeroId::CRYSTAL_MAIDEN, (180, 0));

    // Ally carries only a borrowed Magic Stick and borrowed Holy Locket (owned by seat 0).
    let bag1 = fx.world.inventory.get_mut(ally).unwrap();
    bag1.slots[0] = Some(crate::game::ItemStack::granted(stick, SlotId(0), 0, 0));
    bag1.slots[1] = Some(crate::game::ItemStack::granted(
        ItemId::HOLY_LOCKET,
        SlotId(0),
        0,
        0,
    ));
    // Ally2 carries a borrowed Magic Wand (slot 0, higher cap) and its own Magic Stick (slot 1).
    let bag2 = fx.world.inventory.get_mut(ally2).unwrap();
    bag2.slots[0] = Some(crate::game::ItemStack::granted(wand, SlotId(0), 0, 0));
    bag2.slots[1] = Some(crate::game::ItemStack::granted(stick, SlotId(3), 0, 0));
    fx.world.refresh_stats();
    fx.world.refresh_sight();

    let cast_pos = fx.pos(fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.foe, bota_proto::AbilitySlot(0), Target::Pos(cast_pos),)
    );
    fx.step(12);

    let ally_bag = fx.world.inventory.get(ally).unwrap();
    assert_eq!(
        ally_bag.slots[0].unwrap().charges,
        0,
        "borrowed Stick gains 0"
    );
    assert_eq!(
        ally_bag.slots[1].unwrap().charges,
        0,
        "borrowed Locket gains 0"
    );
    let ally2_bag = fx.world.inventory.get(ally2).unwrap();
    assert_eq!(
        ally2_bag.slots[0].unwrap().charges,
        0,
        "borrowed Wand must not steal charge"
    );
    assert_eq!(
        ally2_bag.slots[1].unwrap().charges,
        1,
        "owned Stick must receive the cast charge when paired with a borrowed Wand"
    );
}

#[test]
fn borrowed_linkens_sphere_does_not_block_hostile_spells() {
    let mut fx = HeroTestFixture::with_foe(HeroId::LION, HeroId::SVEN, 400);
    fx.set_level_and_skills(fx.hero, 6, [0, 1, 0, 0]);
    let mut sphere = crate::game::ItemStack::granted(ItemId::LINKENS_SPHERE, SlotId(0), 0, 0);
    sphere.mute = 0;
    fx.world.inventory.get_mut(fx.foe).unwrap().slots[0] = Some(sphere);
    fx.world.refresh_stats();
    fx.world.refresh_sight();

    assert!(fx.world.begin_ability(
        fx.hero,
        bota_proto::AbilitySlot(1),
        Target::Unit(wire_id(fx.foe)),
    ));
    fx.step(5);
    assert!(
        fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            bota_core::ModifierKind::Hexed { .. }
        )),
        "borrowed Linken's Sphere must not absorb hostile targeted spells"
    );
    assert_eq!(
        fx.world.inventory.get(fx.foe).unwrap().slots[0]
            .unwrap()
            .cooldown,
        0,
        "borrowed Linken's Sphere must not enter cooldown"
    );
}

#[test]
fn borrowed_scepter_does_not_grant_spell_upgrades_or_objurgation_barrier() {
    let mut fx = HeroTestFixture::new(HeroId::LUNA, 400);
    fx.set_level_and_skills(fx.hero, 6, [1, 0, 0, 1]);
    let mut scepter = crate::game::ItemStack::granted(bota_core::SCEPTER_ITEM, SlotId(1), 0, 0);
    scepter.mute = 0;
    fx.world.inventory.get_mut(fx.hero).unwrap().slots[0] = Some(scepter);
    fx.world.refresh_stats();
    assert!(
        !fx.world.has_scepter(fx.hero),
        "borrowed ordinary Aghanim's Scepter must not satisfy has_scepter"
    );
    let ground = fx.pos(fx.foe);
    assert!(
        !fx.world
            .begin_ability(fx.hero, bota_proto::AbilitySlot(3), Target::Pos(ground)),
        "borrowed Scepter must not unlock Luna Eclipse ground targeting"
    );

    let mut od = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 400);
    od.set_level_and_skills(od.hero, 6, [0, 0, 4, 0]);
    let mut od_scepter = crate::game::ItemStack::granted(bota_core::SCEPTER_ITEM, SlotId(1), 0, 0);
    od_scepter.mute = 0;
    od.world.inventory.get_mut(od.hero).unwrap().slots[0] = Some(od_scepter);
    od.world.refresh_stats();
    let max_hp = od.world.stats.get(od.hero).unwrap().max_hp.to_int();
    od.world.health.get_mut(od.hero).unwrap().hp = Fixed::from_int(max_hp * 25 / 100);
    od.world.push_hit(
        Some(od.foe),
        od.hero,
        max_hp * 10 / 100,
        bota_proto::DamageKind::Pure,
        None,
    );
    od.step(2);
    assert!(
        !od.has_effect(od.hero, bota_proto::EffectId::OBJURGATION_BARRIER),
        "borrowed ordinary Aghanim's Scepter must not trigger OD Objurgation barrier"
    );
}

/// The ramp count Unholy Strength shows its own side, while it is on.
fn unholy_stacks(world: &World, hero: Entity) -> Option<Option<u32>> {
    super::support::shown(world, Some(Team::Radiant), hero)
        .effects
        .iter()
        .find(|effect| effect.id == bota_proto::EffectId::UNHOLY_STRENGTH)
        .map(|effect| effect.stacks)
}

#[test]
fn unholy_strength_shows_its_ramp_and_lends_the_health_toggling_off_takes_back() {
    // Health follows whole points of the ramped strength: Armlet's 12.5 at tick 9 lends 240.
    for (item, half, full) in [
        (ItemId::ARMLET, 240, 500),
        (ItemId::BERSERKERS_SABATONS, 300, 600),
    ] {
        let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
        let hero = fx.hero;
        let slot = give_item(&mut fx.world, hero, item);
        assert!(!fx.world.item_slot_active(hero, slot), "{item:?}");
        assert_eq!(unholy_stacks(&fx.world, hero), None);
        let mut events = Vec::new();
        assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
        assert!(fx.world.item_slot_active(hero, slot));
        for tick in 0..=bota_core::UNHOLY_RAMP_TICKS + 6 {
            let ramp = tick.min(bota_core::UNHOLY_RAMP_TICKS);
            assert_eq!(unholy_stacks(&fx.world, hero), Some(Some(u32::from(ramp))));
            assert_eq!(
                fx.world.unholy_borrowed_hp(hero),
                bota_core::unholy_borrowed_hp(item, ramp),
                "{item:?} at tick {tick}"
            );
            fx.step(1);
        }
        let lent = |ramp| bota_core::unholy_borrowed_hp(item, ramp);
        assert_eq!(lent(0), Fixed::ZERO);
        assert_eq!(lent(9), Fixed::from_int(half), "{item:?}");
        assert_eq!(lent(18), Fixed::from_int(full), "{item:?}");
        let max_hp = fx.world.stats.get(hero).expect("stats").max_hp;
        fx.world.health.get_mut(hero).expect("hp").hp = max_hp;
        assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
        assert!(!fx.world.item_slot_active(hero, slot));
        assert_eq!(fx.world.unholy_borrowed_hp(hero), Fixed::ZERO);
        assert_eq!(unholy_stacks(&fx.world, hero), None);
        assert_eq!(
            fx.world.health.get(hero).expect("hp").hp,
            max_hp - lent(18),
            "toggling off takes back what it lent"
        );
    }
}

#[test]
fn item_slot_active_tracks_radiance_and_the_stonefeather_satchel_toggles() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fx.hero;
    let radiance = bota_core::item_by_key("item_radiance").expect("Radiance");
    let slot = give_item(&mut fx.world, hero, radiance);
    let satchel = bota_core::item_by_key("item_stonefeather_satchel").expect("satchel");
    let owner = fx.world.seats[seat_idx(&fx.world, hero)].slot;
    fx.world.inventory.get_mut(hero).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: crate::game::ItemStack::granted(satchel, owner, 0, 1),
        enchantment: crate::game::ItemStack::granted(satchel, owner, 0, 1),
        tier: 1,
    });
    fx.world.settle();
    let neutral = bota_proto::NEUTRAL_SLOT;
    let mut events = Vec::new();
    for (at, toggled) in [(slot, "Radiance"), (neutral, "Stonefeather Satchel")] {
        let before = fx.world.item_slot_active(hero, at);
        for flip in [!before, before] {
            // The Satchel's toggle cools down for six seconds.
            fx.step(6 * rules::TICKS_PER_SECOND + 1);
            assert!(
                fx.world.use_item(hero, at, Target::None, &mut events),
                "{toggled}"
            );
            fx.step(1);
            assert_eq!(fx.world.item_slot_active(hero, at), flip, "{toggled}");
            assert_eq!(
                fx.world.neutral_item_active(hero),
                fx.world.item_slot_active(hero, neutral)
            );
        }
    }
    assert!(
        !fx.world.item_slot_active(hero, 5),
        "an empty slot is never on"
    );
}

/// Moves the stack of `from` into the first backpack slot.
fn backpack(world: &mut World, hero: Entity, from: usize) -> usize {
    let bag = world.inventory.get_mut(hero).expect("bag");
    let stack = bag.slots[from].take();
    let at = rules::INVENTORY_SLOTS;
    bag.slots[at] = stack;
    world.settle();
    at
}

#[test]
fn item_slot_active_is_off_in_the_backpack_and_for_items_without_a_toggle() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fx.hero;
    let radiance = bota_core::item_by_key("item_radiance").expect("Radiance");
    let slot = give_item(&mut fx.world, hero, radiance);
    assert!(
        fx.world.item_slot_active(hero, slot),
        "Radiance burns from the start"
    );
    let packed = backpack(&mut fx.world, hero, slot);
    assert!(
        !fx.world.item_slot_active(hero, packed),
        "a backpacked Radiance burns nothing"
    );
    let armlet = give_item(&mut fx.world, hero, ItemId::ARMLET);
    let mut events = Vec::new();
    assert!(fx.world.use_item(hero, armlet, Target::None, &mut events));
    assert!(fx.world.item_slot_active(hero, armlet));
    let second = give_item(&mut fx.world, hero, ItemId::ARMLET);
    let second = backpack(&mut fx.world, hero, second);
    assert!(
        !fx.world.item_slot_active(hero, second),
        "the backpacked Armlet is off"
    );
    for item in [ItemId::BLINK_DAGGER, ItemId::TANGO] {
        let at = give_item(&mut fx.world, hero, item);
        assert!(
            !fx.world.item_slot_active(hero, at),
            "{item:?} has no toggle"
        );
    }
    assert!(!fx.world.item_slot_active(hero, rules::TOWN_PORTAL_SLOT));
}

#[test]
fn item_slot_active_is_off_for_a_muted_a_foreign_or_a_fallen_bearers_item() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fx.hero;
    let radiance = bota_core::item_by_key("item_radiance").expect("Radiance");
    let slot = give_item(&mut fx.world, hero, radiance);
    let stack = |world: &mut World| {
        world.inventory.get_mut(hero).expect("bag").slots[slot]
            .as_mut()
            .copied()
            .expect("Radiance")
    };
    assert!(fx.world.item_slot_active(hero, slot));
    let fresh = stack(&mut fx.world);
    let set = |world: &mut World, held: crate::game::ItemStack| {
        world.inventory.get_mut(hero).expect("bag").slots[slot] = Some(held);
    };
    set(&mut fx.world, crate::game::ItemStack { mute: 90, ..fresh });
    assert!(!fx.world.item_slot_active(hero, slot), "muted");
    assert!(
        !bota_core::item_def(radiance)
            .expect("Radiance")
            .shareable_with_allies()
    );
    set(
        &mut fx.world,
        crate::game::ItemStack {
            owner: SlotId(7),
            ..fresh
        },
    );
    assert!(
        !fx.world.item_slot_active(hero, slot),
        "another seat's Radiance"
    );
    set(&mut fx.world, fresh);
    assert!(fx.world.item_slot_active(hero, slot));
    fx.world.kill_by_hp_removal_from(None, hero, None);
    assert!(!fx.world.alive(hero));
    assert!(
        !fx.world.item_slot_active(hero, slot),
        "a fallen bearer burns nothing"
    );
}

#[test]
fn item_slot_active_reads_the_rapiers_spell_mode() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
    let hero = fx.hero;
    let slot = give_item(&mut fx.world, hero, ItemId::RAPIER);
    let level = |world: &World| {
        world.inventory.get(hero).expect("bag").slots[slot]
            .as_ref()
            .expect("Rapier")
            .level
    };
    assert_eq!(level(&fx.world), 1);
    assert!(!fx.world.item_slot_active(hero, slot), "attack mode");
    let mut events = Vec::new();
    for (mode, spell) in [(2, true), (1, false)] {
        // The toggle cools down for six seconds.
        fx.step(6 * rules::TICKS_PER_SECOND + 1);
        assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
        fx.step(1);
        assert_eq!(level(&fx.world), mode);
        assert_eq!(fx.world.item_slot_active(hero, slot), spell, "level {mode}");
    }
}

#[test]
fn backpacking_or_losing_an_unholy_item_takes_back_its_lent_health() {
    for (item, ramp_steps, lent) in [
        (ItemId::ARMLET, 9, 240),
        (ItemId::ARMLET, bota_core::UNHOLY_RAMP_TICKS, 500),
        (ItemId::BERSERKERS_SABATONS, 9, 300),
        (
            ItemId::BERSERKERS_SABATONS,
            bota_core::UNHOLY_RAMP_TICKS,
            600,
        ),
    ] {
        for via_backpack in [true, false] {
            let mut fx = HeroTestFixture::new(HeroId::SVEN, 2000);
            let hero = fx.hero;
            let owner = fx.world.seats[seat_idx(&fx.world, hero)].slot;
            let base_max = fx.world.stats.get(hero).expect("stats").max_hp;
            fx.world.health.get_mut(hero).expect("hp").hp = Fixed::ONE;
            let slot = give_item(&mut fx.world, hero, item);
            let mut events = Vec::new();
            assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
            fx.step(u32::from(ramp_steps));
            assert_eq!(fx.world.unholy_borrowed_hp(hero), Fixed::from_int(lent));
            if via_backpack {
                assert!(
                    fx.world
                        .move_item(owner, hero, slot, rules::INVENTORY_SLOTS)
                );
                fx.step(1);
            } else {
                fx.world.inventory.get_mut(hero).expect("bag").slots[slot] = None;
                fx.world.ensure_stats(hero);
            }
            assert_eq!(fx.world.unholy_borrowed_hp(hero), Fixed::ZERO);
            assert_eq!(unholy_stacks(&fx.world, hero), None);
            assert_eq!(fx.world.stats.get(hero).expect("stats").max_hp, base_max);
            let hp_after = fx.world.health.get(hero).expect("hp").hp;
            // The lent health goes back unconverted: the hero is where he began, at 1 HP, plus
            // the one regeneration tick that the backpack path steps.
            let regen_ticks = if via_backpack {
                Fixed::ONE
            } else {
                Fixed::ZERO
            };
            assert_eq!(
                hp_after,
                Fixed::ONE + fx.world.stats.get(hero).expect("stats").hp_regen * regen_ticks,
                "{item:?} ramp={ramp_steps} backpack={via_backpack} converted borrowed HP into {hp_after:?}"
            );
        }
    }

    // Mid-pool (500 HP) toggle-off and backpack swap must never heal above the pre-toggle HP.
    for (item, ramp_steps) in [
        (ItemId::ARMLET, 9),
        (ItemId::ARMLET, bota_core::UNHOLY_RAMP_TICKS),
        (ItemId::BERSERKERS_SABATONS, 9),
        (ItemId::BERSERKERS_SABATONS, bota_core::UNHOLY_RAMP_TICKS),
    ] {
        for via_backpack in [false, true] {
            let mut fx = HeroTestFixture::new(HeroId::PUDGE, 2000);
            let hero = fx.hero;
            let owner = fx.world.seats[seat_idx(&fx.world, hero)].slot;
            let start_hp = Fixed::from_int(500);
            fx.world.health.get_mut(hero).expect("hp").hp = start_hp;
            let slot = give_item(&mut fx.world, hero, item);
            let mut events = Vec::new();
            assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
            fx.step(u32::from(ramp_steps));
            if via_backpack {
                assert!(
                    fx.world
                        .move_item(owner, hero, slot, rules::INVENTORY_SLOTS)
                );
            } else {
                assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
            }
            fx.step(2);
            let hp_after = fx.world.health.get(hero).expect("hp").hp;
            assert!(
                hp_after <= start_hp,
                "{item:?} ramp={ramp_steps} backpack={via_backpack} healed 500 HP into {hp_after:?}"
            );
        }
    }
}

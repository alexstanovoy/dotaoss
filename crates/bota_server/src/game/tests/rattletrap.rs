//! End-to-end tests for Clockwerk (`npc_dota_hero_rattletrap`).

use bota_core::ModifierKind as Mk;
use bota_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard};
use crate::game::{Entity, World};

fn set_cw_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::BATTERY_ASSAULT => q,
                    Ab::POWER_COGS => w,
                    Ab::ROCKET_FLARE => e,
                    Ab::HOOKSHOT => r,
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
fn clockwerk_spawn_stats_and_armor_power_innate() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 400);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(26));
    assert_eq!(s1.attributes.agility, Fixed::from_int(13));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(s1.move_speed, Fixed::from_int(310));
    assert_eq!(f.world.carried_level(f.hero, Ab::ARMOR_POWER), 1);
    // Armor Power grants positive outgoing damage amp scaling with total armor.
    // KV damage_per_armor 0.55845 (%) of total armor 1 + 13 / 6 = 3.1667: 1.7685% -> 176 bp.
    assert_eq!(s1.physical_amp_bp, 10_176);
    assert_eq!(s1.magic_amp_bp, 10_176);

    // Break disables Armor Power.
    f.world.apply_ability_mod(
        f.hero,
        Mk::Broken,
        Some(f.foe),
        Ab::BATTERY_ASSAULT,
        Some(90),
    );
    f.world.ensure_stats(f.hero);
    let s_broken = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s_broken.physical_amp_bp, bota_core::rules::NOMINAL_BP);
}

#[test]
fn battery_assault_periodic_damage_ministun_and_bkb() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 200);
    set_cw_skills(&mut f, 7, 4, 0, 0, 0);

    f.cast(0, 0, Target::None);
    let damage = f.step_hits_of(
        25,
        f.foe,
        bota_proto::Inflictor::Ability(Ab::BATTERY_ASSAULT),
    );
    assert!(f.has_effect(f.hero, Ef::BATTERY_ASSAULT));
    // Rank-four Battery Assault deals 95 Magical, with Armor Power and 27% resistance.
    assert_eq!(damage, [72, 72]);

    // 7.42 BKB: Magical damage still hits BKB'd enemy (mitigated by +60% MR), stun is suppressed.
    let bkb_foe = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (150, 0));
    f.world.apply_ability_mod(
        bkb_foe,
        Mk::SpellImmunity,
        Some(bkb_foe),
        Ab::BATTERY_ASSAULT,
        Some(300),
    );
    f.world.ensure_stats(bkb_foe);
    // Avatar reduces the Armor Power-amplified 95 Magical by another 60%.
    let damage = f.step_hits_of(
        90,
        bkb_foe,
        bota_proto::Inflictor::Ability(Ab::BATTERY_ASSAULT),
    );
    assert!(!damage.is_empty());
    assert!(damage.iter().all(|&amount| amount == 29), "{damage:?}");
    assert!(!f.world.held(bkb_foe));
}

#[test]
fn power_cogs_spawns_eight_cogs_and_shocks_outside_enemy() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 260);
    set_cw_skills(&mut f, 7, 0, 4, 0, 0);
    let hp_before = f.hp(f.foe);
    let mp_before = f.world.mana.get(f.foe).unwrap().mana;
    let pos_before = f.pos(f.foe);

    // Kept weak below: the shock's damage mixes spell damage and a mana_burn_as_damage_pct share.
    f.cast(0, 1, Target::None);
    f.step(12);
    let cogs: usize = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.owner == f.hero && f.world.is_power_cog(s.entity))
        .count();
    assert_eq!(cogs, 8);
    assert!(
        f.hp(f.foe) < hp_before,
        "outside enemy near cog should take shock damage"
    );
    assert!(
        f.world.mana.get(f.foe).unwrap().mana < mp_before,
        "cog shock should burn mana"
    );
    assert_ne!(f.pos(f.foe), pos_before, "cog shock should knock back foe");
}

#[test]
fn rocket_flare_global_damage_slow_vision_and_l25_charges() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 1200);
    set_cw_skills(&mut f, 25, 0, 0, 4, 0);
    // L25R (+3 Rocket Flare Charges).
    learn_slot(&mut f.world, f.hero, 7);
    let foe_pos = f.pos(f.foe);

    f.cast(0, 2, Target::Pos(foe_pos));
    // Rank-four Rocket Flare deals 200 Magical with Armor Power and 27% resistance.
    assert_eq!(
        f.step_hits_of(30, f.foe, bota_proto::Inflictor::Ability(Ab::ROCKET_FLARE)),
        [157]
    );
    // With 3 charges, slot cooldown after 1 cast is only 0.25s (<= 8 ticks), now 0 after 30 ticks.
    assert_eq!(f.world.abilities.get(f.hero).unwrap().slots[2].cooldown, 0);
}

#[test]
fn hookshot_latches_pulls_and_pierces_bkb_stun() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 1200);
    set_cw_skills(&mut f, 18, 0, 0, 0, 3);
    // Give foe BKB to verify Hookshot stun pierces Debuff Immunity.
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::HOOKSHOT,
        Some(300),
    );
    f.world.ensure_stats(f.foe);
    let foe_pos = f.pos(f.foe);

    f.cast(0, 5, Target::Pos(foe_pos));
    // Rank-three 275 Magical with Armor Power, 27% resistance and Avatar’s 60%.
    assert_eq!(
        f.step_hits_of(35, f.foe, bota_proto::Inflictor::Ability(Ab::HOOKSHOT)),
        [85]
    );
    assert!(f.world.held(f.foe), "Hookshot stun must pierce BKB");
    assert!(
        f.pos(f.hero).within(foe_pos, bota_core::rules::units(200)),
        "Clockwerk should pull to latched target"
    );
}

#[test]
fn overclocking_jetpack_toggle_and_reset_hero_teardown() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 400);
    set_cw_skills(&mut f, 18, 4, 4, 4, 3);
    grant_scepter(&mut f.world, f.hero);
    grant_shard(&mut f.world, f.hero);
    f.step(2);

    // Overclocking leaves the running cooldown alone. Its armor requires nearby cogs.
    let armor_before = f.world.stats.get(f.hero).unwrap().armor;
    f.cast(0, 0, Target::None);
    f.step(3);
    let cooldown = f.world.abilities.get(f.hero).unwrap().slots[0].cooldown;
    // KV cooldown level 4 = 18s = 540 ticks; the cast tick plus 3 stepped have run.
    assert_eq!(cooldown, 537);

    f.cast(0, 3, Target::None);
    f.step(3);
    assert!(f.has_effect(f.hero, Ef::OVERCLOCKING));
    assert_eq!(
        f.world.abilities.get(f.hero).unwrap().slots[0].cooldown,
        cooldown - 4
    );
    assert_eq!(f.world.stats.get(f.hero).unwrap().armor, armor_before);
    f.cast(0, 1, Target::None);
    f.step(7);
    assert!(f.world.stats.get(f.hero).unwrap().armor > armor_before);

    // Toggle flight off and back on during one Jetpack buff.
    f.cast(0, 4, Target::None);
    f.step(3);
    assert!(f.has_effect(f.hero, Ef::JETPACK));
    assert!(f.world.stats.get(f.hero).unwrap().flies);

    f.cast(0, 7, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, Ef::JETPACK));
    assert!(!f.world.stats.get(f.hero).unwrap().flies);
    assert!(!f.world.disarmed(f.hero));
    f.step(30);
    f.cast(0, 7, Target::None);
    f.step(2);
    assert!(f.world.stats.get(f.hero).unwrap().flies);
    assert!(f.world.disarmed(f.hero));

    // Fire a Rocket Flare then ResetHero to verify full teardown.
    f.cast(0, 2, Target::Pos(f.mid + Vec2::from_ints(5000, 0)));
    f.step(15);
    assert!(
        f.world
            .ground_wave
            .iter()
            .any(|(entity, wave)| wave.payload.ability() == Ab::ROCKET_FLARE
                && f.pos(entity) != f.pos(f.hero))
    );
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: bota_proto::Cheat::ResetHero,
        },
    );
    f.step(2);
    assert!(f.world.rattletrap.battery.is_empty());
    assert!(f.world.rattletrap.cog_rings.is_empty());
    assert!(f.world.rocket_count() == 0);
    assert!(f.world.rattletrap.hooks.is_empty());
}

#[test]
fn draft_overclocking_and_jetpack_fit_and_cast_in_eight_slots() {
    use bota_proto::{AbilitySlot, Cheat};
    let mut f = HeroTestFixture::draft(
        HeroId::SVEN,
        [Ab::RAZE_NEAR, Ab::EARTH_SPIKE, Ab::HEX],
        Ab::HOOKSHOT,
    );
    let original_hook = f.draft_slot(Ab::HOOKSHOT);
    for cheat in [
        Cheat::Levels { count: 30 },
        Cheat::MaxAbilities,
        Cheat::ToggleUpgrade { scepter: true },
        Cheat::ToggleUpgrade { scepter: false },
    ] {
        f.draft_order(Order::Cheat { cheat });
    }
    assert_eq!(f.draft_slot(Ab::HOOKSHOT), original_hook);
    assert_eq!(f.world.carried_level(f.hero, Ab::JETPACK_TOGGLE), 1);
    let view = f.world.view(Team::Radiant);
    let unit = view.unit(crate::game::wire_id(f.hero)).unwrap();
    assert_eq!(
        unit.abilities.len(),
        bota_proto::game_limits::MAX_ABILITY_SLOTS
    );
    for id in [Ab::OVERCLOCKING, Ab::JETPACK] {
        assert!(unit.abilities.iter().any(|ability| ability.id == id));
    }
    let jetpack_slot = f.draft_slot(Ab::JETPACK);
    let movement = f.world.stats.get(f.hero).unwrap().move_speed;
    let attack_speed = f.world.stats.get(f.hero).unwrap().attack_speed;
    f.draft_order(Order::Cast {
        slot: AbilitySlot(f.draft_slot(Ab::OVERCLOCKING)),
        target: Target::None,
    });
    f.draft_order(Order::Cast {
        slot: AbilitySlot(f.draft_slot(Ab::JETPACK)),
        target: Target::None,
    });
    f.step(2);
    assert!(f.world.stats.get(f.hero).unwrap().flies);
    assert_eq!(f.draft_slot(Ab::JETPACK_TOGGLE), jetpack_slot);
    f.draft_order(Order::Cast {
        slot: AbilitySlot(jetpack_slot),
        target: Target::None,
    });
    f.step(2);
    assert!(!f.world.stats.get(f.hero).unwrap().flies);
    assert!(f.has_effect(f.hero, Ef::OVERCLOCKING));
    f.step(540);
    assert!(!f.has_effect(f.hero, Ef::OVERCLOCKING));
    assert!(f.has_effect(f.hero, Ef::OVERCLOCKING_DEBUFF));
    assert!(!f.world.held(f.hero));
    // Kept weak: the Overclocking debuff's slow strength is not in the KV.
    let stats = f.world.stats.get(f.hero).unwrap();
    assert!(stats.move_speed < movement);
    assert!(stats.attack_speed < attack_speed);
}

#[test]
fn chainmail_consumption_keeps_four_armor_through_death_and_clears_on_reset() {
    use super::hero_harness::give_item;
    use bota_proto::{Cheat, ItemId, SlotId};
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 900);
    let before = f.world.stats.get(f.hero).unwrap().armor;
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::CHAINMAIL);
    f.draft_order(Order::Use {
        slot: bota_proto::ItemSlot(0),
        target: Target::Unit(crate::game::wire_id(f.hero)),
    });
    f.step(2);
    assert!(f.world.inventory.get(f.hero).unwrap().slots[0].is_none());
    let after = f.world.stats.get(f.hero).unwrap();
    assert_eq!(after.armor, before + Fixed::from_int(4));
    f.world.apply_ability_mod(
        f.hero,
        Mk::BonusArmor {
            armor: Fixed::from_int(100),
            effect: Ef::POWER_COG,
        },
        Some(f.hero),
        Ab::ARMOR_POWER,
        None,
    );
    f.world.ensure_stats(f.hero);
    let after = f.world.stats.get(f.hero).unwrap();
    // Armor 1 + 13 / 6 + 4 (Chainmail) + 100 = 107.1667 at 0.55845% each = 5984 bp.
    assert_eq!(after.physical_amp_bp, 10_000 + 5984);
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::Suicide,
        },
    );
    assert!(f.has_effect(f.hero, Ef::ARMOR_POWER_CHAINMAIL));
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    assert!(!f.has_effect(f.hero, Ef::ARMOR_POWER_CHAINMAIL));
}

#[test]
fn owner_attack_launches_cog_and_owner_walk_sinks_a_stationary_cog() {
    use crate::game::{UnitOrder, wire_id};

    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 1500);
    set_cw_skills(&mut f, 7, 0, 4, 0, 0);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.cast(0, 1, Target::None);
    f.step(7);
    let cogs = &f.world.rattletrap.cog_rings[0].cogs;
    let east = cogs[0].unit;
    let west = cogs[4].unit;
    let west_pos = f.pos(west);
    let east_hp = f.hp(east);
    let east_pos = f.pos(east);

    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(east)),
        },
    );
    f.step(18);
    assert!(f.world.alive(east));
    assert_eq!(f.hp(east), east_hp);
    assert!(f.pos(east).x > east_pos.x);
    f.order(
        0,
        Order::Move {
            target: Target::Pos(west_pos - Vec2::from_ints(120, 0)),
        },
    );
    f.step(55);
    assert!(
        f.pos(f.hero).x < west_pos.x,
        "Clockwerk walks freely past his own cog"
    );
    assert!(
        f.world.entities.contains(west) && f.world.alive(west),
        "Clockwerk temporarily sinks his own cog without destroying it"
    );
    assert!(f.pos(f.hero).x < west_pos.x);
}

#[test]
fn overclocking_rockets_are_staggered_clamped_and_get_full_bonus() {
    use bota_core::clamp_to_map;
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 1500);
    set_cw_skills(&mut f, 20, 0, 0, 4, 0);
    grant_scepter(&mut f.world, f.hero);
    let talent = bota_core::hero_talent_keys(HeroId::RATTLETRAP)
        .unwrap()
        .iter()
        .position(|key| *key == "special_bonus_unique_clockwerk_4")
        .unwrap();
    learn_slot(&mut f.world, f.hero, talent as u8);
    f.cast(0, 3, Target::None);
    let edge = clamp_to_map(Vec2::from_ints(32000, 32000));
    f.cast(0, 2, Target::Pos(edge));
    for _ in 0..40 {
        if f.world.rocket_count() != 0 {
            break;
        }
        f.step(1);
    }
    let mut rockets: Vec<_> = f
        .world
        .ground_wave
        .iter()
        .filter_map(|(_, wave)| {
            let Some(crate::game::WaveArrival::Rocket(rocket)) = wave.on_arrive else {
                return None;
            };
            Some((
                wave.launch_at,
                wave.destination.expect("rocket destination"),
                rocket,
            ))
        })
        .collect();
    rockets.sort_by_key(|&(launch, _, _)| launch);
    assert_eq!(rockets.len(), 3);
    let gap = bota_core::ticks_of_ms(150);
    assert_eq!(rockets[1].0 - rockets[0].0, gap);
    assert_eq!(rockets[2].0 - rockets[1].0, gap);
    for (_, target, rocket) in rockets {
        assert_eq!(target, clamp_to_map(target));
        assert_eq!(rocket.damage, 270);
        assert_eq!(rocket.vision_ticks, 243);
        assert_eq!(rocket.slow_ticks, 16);
        assert!(rocket.true_sight);
    }
    f.step(1);
    assert!(f.world.fow_viewers.iter().any(|viewer| {
        viewer.side == Team::Radiant && viewer.true_sight_radius == Fixed::from_int(250)
    }));
}

#[test]
fn draft_grants_cannot_reserve_more_than_eight_cast_buttons() {
    use crate::game::DraftKitError;
    use bota_proto::{DraftedKit, Pick, SlotId, Team};
    let slot = SlotId(0);
    let picks = [Pick {
        slot,
        team: Team::Radiant,
        hero: HeroId::SVEN,
    }];
    for ult in [Ab::HOOKSHOT, Ab::SKELETON_WALK] {
        let kit =
            DraftedKit::from_picks(slot, [Ab::RAZE_NEAR, Ab::FROSTBITE, Ab::DEATH_PULSE], ult);
        assert_eq!(
            crate::game::validate_drafted_kits(&picks, &[kit]),
            Err(DraftKitError::AbilitySlotBudget { slot, count: 10 })
        );
    }
}

#[test]
fn rocket_flare_requires_room_for_the_whole_overclocked_volley() {
    use crate::game::MAX_ROCKET_FLARES;

    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 400);
    f.world.wtf = true;
    grant_scepter(&mut f.world, f.hero);
    let target = Target::Pos(f.pos(f.foe));
    for _ in 0..MAX_ROCKET_FLARES - 2 {
        assert!(f.world.cast_rocket_flare(f.hero, 0, target).is_some());
    }

    assert!(f.world.cast_overclocking(f.hero));
    assert!(f.world.cast_rocket_flare(f.hero, 0, target).is_none());
    assert_eq!(f.world.rocket_count(), MAX_ROCKET_FLARES - 2);

    let rocket = f
        .world
        .ground_wave
        .iter()
        .find(|(_, wave)| wave.payload.ability() == Ab::ROCKET_FLARE)
        .expect("an in-flight rocket")
        .0;
    assert!(f.world.despawn(rocket));
    assert!(f.world.cast_rocket_flare(f.hero, 0, target).is_some());
    assert_eq!(f.world.rocket_count(), MAX_ROCKET_FLARES);
}

#[test]
fn overclocking_recovery_survives_strong_dispel() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 1500);
    grant_scepter(&mut f.world, f.hero);
    f.step(2);
    f.cast(0, 3, Target::None);
    assert!(f.has_effect(f.hero, Ef::OVERCLOCKING));
    for _ in 0..1000 {
        if f.has_effect(f.hero, Ef::OVERCLOCKING_DEBUFF) {
            break;
        }
        f.step(1);
    }
    assert!(f.has_effect(f.hero, Ef::OVERCLOCKING_DEBUFF));
    f.world.dispel(
        f.hero,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Strong,
    );
    assert!(f.has_effect(f.hero, Ef::OVERCLOCKING_DEBUFF));
}

#[test]
fn a_drafted_meepo_clone_eats_the_main_s_chainmail_once() {
    use super::hero_harness::give_item;
    use crate::game::{Command, HeroBodyRole, wire_id};
    use bota_proto::{ItemId, ItemSlot, SlotId};
    let mut f = HeroTestFixture::draft(
        HeroId::RATTLETRAP,
        [Ab::BATTERY_ASSAULT, Ab::POWER_COGS, Ab::ROCKET_FLARE],
        Ab::DIVIDED_WE_STAND,
    );
    let dws = usize::from(f.draft_slot(Ab::DIVIDED_WE_STAND));
    f.world.abilities.get_mut(f.hero).unwrap().slots[dws].level = 1;
    f.step(2);
    let clone = f
        .world
        .entities
        .iter()
        .find(|&body| {
            matches!(
                f.world.hero_body_role.get(body),
                Some(HeroBodyRole::MeepoClone { .. })
            )
        })
        .expect("a drafted clone");
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::CHAINMAIL);
    f.world.sync_mirrored_inventories();
    let eat = |f: &mut HeroTestFixture| {
        f.world.advance_checked(&[Command {
            slot: SlotId(0),
            unit: Some(wire_id(clone)),
            order: Order::Use {
                slot: ItemSlot(0),
                target: Target::Unit(wire_id(clone)),
            },
            queue: false,
            seq: 0,
        }]);
        f.step(2);
    };
    let armor = |f: &HeroTestFixture| f.world.stats.get(clone).unwrap().armor;
    let before = armor(&f);
    eat(&mut f);
    assert_eq!(armor(&f), before + Fixed::from_int(4));
    let main_slot = f.world.inventory.get(f.hero).unwrap().slots[0];
    assert!(main_slot.is_none(), "the main's real Chainmail is eaten");
    let mirror = f.world.inventory.get(clone).unwrap().slots[0];
    assert!(
        mirror.is_none(),
        "the clone's mirror loses it with the main"
    );
    eat(&mut f);
    assert_eq!(
        armor(&f),
        before + Fixed::from_int(4),
        "nothing left to eat a second time"
    );
}

#[test]
fn a_drafted_tempest_double_cannot_eat_its_copied_chainmail() {
    use super::hero_harness::give_item;
    use crate::game::{Command, wire_id};
    use bota_proto::{ItemId, ItemSlot, SlotId};
    let mut f = HeroTestFixture::draft(
        HeroId::RATTLETRAP,
        [Ab::BATTERY_ASSAULT, Ab::POWER_COGS, Ab::ROCKET_FLARE],
        Ab::TEMPEST_DOUBLE,
    );
    let double = usize::from(f.draft_slot(Ab::TEMPEST_DOUBLE));
    f.world.abilities.get_mut(f.hero).unwrap().slots[double].level = 1;
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::CHAINMAIL);
    let at = Target::Pos(f.mid + Vec2::from_ints(200, 0));
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(double as u8), at)
    );
    for _ in 0..60 {
        if !f.world.arc_warden.doubles.is_empty() {
            break;
        }
        f.step(1);
    }
    let body = f.world.arc_warden.doubles.first().expect("a double").body;
    let copied = f.world.inventory.get(body).unwrap().slots[0];
    assert!(copied.is_some_and(|stack| stack.id == ItemId::CHAINMAIL));
    let armor = f.world.stats.get(body).unwrap().armor;
    let order = Order::Use {
        slot: ItemSlot(0),
        target: Target::Unit(wire_id(body)),
    };
    let verdict = f
        .world
        .validate_order(SlotId(0), Some(wire_id(body)), &order);
    assert!(
        verdict.is_err(),
        "a copy is no Chainmail to eat: {verdict:?}"
    );
    f.world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(body)),
        order,
        queue: false,
        seq: 0,
    }]);
    f.step(2);
    assert_eq!(f.world.stats.get(body).unwrap().armor, armor);
    let kept = f.world.inventory.get(f.hero).unwrap().slots[0];
    assert!(kept.is_some_and(|stack| stack.id == ItemId::CHAINMAIL));
}

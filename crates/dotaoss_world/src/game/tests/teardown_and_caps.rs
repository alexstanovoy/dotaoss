//! Regression tests for unified unit combat teardown (`AR-3`) and hard DoS capacity caps (`S8`).

use dotaoss_core::{ModifierKind, rules};
use dotaoss_proto::{
    AbilityId, Cheat, EffectId, HeroId, Inflictor, ItemId, ItemSlot, Order, SlotId, Target, Team,
    Vec2,
};

use super::support::{HeroTestFixture, give_item, grant_shard};
use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::CastCx;
use crate::game::{
    AbilityChargeSlot, DeathCause, GyrocopterState, MAX_CALL_DOWNS, MAX_DEPTH_SHROUDS,
    MAX_DUST_ZONES, MAX_FOW_VIEWERS, MAX_GROUND_ZONES, MAX_HOMING_MISSILES, MAX_NETHERTOXIN_POOLS,
    MAX_NETHERTOXIN_SHOTS, MAX_PLASMA_RINGS, MAX_SILENCE_ORBS, MAX_SMOKE_CLOUDS, Modifier,
    SideGunnerClock, StormSurgeCooldown, wire_id,
};

/// Whether the hero, brought down by nobody, rises again.
fn reincarnates(fx: &mut HeroTestFixture) -> bool {
    let fallen = fx
        .world
        .fallen_body(fx.hero, fx.hero, None, DeathCause::Killed);
    fx.world.begin_reincarnation(&fallen, None)
}

fn issue_cheat(fx: &mut HeroTestFixture, slot: u8, cheat: Cheat) {
    fx.world.cheats = true;
    fx.cheat(slot, cheat);
}

fn give_item_slot(fx: &mut HeroTestFixture, item: ItemId) -> usize {
    give_item(&mut fx.world, fx.hero, SlotId::of::<0>(), item);
    fx.world
        .inventory
        .get(fx.hero)
        .expect("bag")
        .slots
        .iter()
        .position(|s| s.is_some_and(|st| st.id == item))
        .expect("item in bag")
}

#[test]
fn reset_hero_cleans_up_death_ward_exorcism_static_link_manta_and_armlet() {
    // 1. Witch Doctor: active Death Ward is cleaned up on ResetHero.
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 350);
    fx.world.level.insert(fx.hero, crate::game::Level(6));
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[4].level = 1; // R = Death Ward
    }
    fx.world.refresh_stats();
    fx.cast(0, 4, Target::Pos(fx.mid + Vec2::from_ints(150, 0)));
    fx.step(15);
    assert!(
        !fx.world.death_ward_attack.is_empty(),
        "Death Ward must be active before ResetHero"
    );
    issue_cheat(&mut fx, 0, Cheat::ResetHero);
    assert!(
        fx.world.death_ward_attack.is_empty(),
        "ResetHero must clean up active Death Wards"
    );

    // 2. Death Prophet: active Exorcism & spirits are cleaned up on ResetHero.
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 350);
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    fx.cast(0, 3, Target::None); // Exorcism
    fx.step(20);
    assert!(
        !fx.world.death_prophet.exorcisms.is_empty(),
        "Exorcism must be active before ResetHero"
    );
    issue_cheat(&mut fx, 0, Cheat::ResetHero);
    assert!(
        fx.world.death_prophet.exorcisms.is_empty() && fx.world.death_prophet.spirits.is_empty(),
        "ResetHero must clean up Exorcism state and spirits"
    );

    // 3. Razor: active Static Link & foe debuff are cleaned up on ResetHero.
    let mut fx = HeroTestFixture::new(HeroId::RAZOR, 350);
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    let foe_id = wire_id(fx.foe);
    fx.cast(0, 1, Target::Unit(foe_id)); // Static Link
    fx.step(40);
    assert!(
        !fx.world.razor.links.is_empty(),
        "Static Link must be active before ResetHero"
    );
    issue_cheat(&mut fx, 0, Cheat::ResetHero);
    assert!(
        fx.world.razor.links.is_empty(),
        "ResetHero must remove active Static Links"
    );
    assert!(
        !fx.has_modifier(fx.foe, |m| m.kind.effect_id()
            == EffectId::STATIC_LINK_DEBUFF),
        "ResetHero must strip Static Link debuff from the linked target"
    );

    // 4. Armlet toggle & Manta 3-tick split are cleaned up on ResetHero.
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 350);
    let armlet_slot = give_item_slot(&mut fx, ItemId::ARMLET);
    let manta_slot = give_item_slot(&mut fx, ItemId::MANTA);
    fx.order(
        0,
        Order::Use {
            slot: ItemSlot::new(armlet_slot as u8).expect("slot fits"),
            target: Target::None,
        },
    );
    fx.order(
        0,
        Order::Use {
            slot: ItemSlot::new(manta_slot as u8).expect("slot fits"),
            target: Target::None,
        },
    );
    fx.step(1);
    assert!(
        fx.has_modifier(fx.hero, |m| matches!(
            m.kind,
            ModifierKind::UnholyStrength { .. }
        )),
        "Armlet Unholy Strength must be active before ResetHero"
    );
    assert!(
        !fx.world.manta.splits.is_empty(),
        "Manta 3-tick split must be pending before ResetHero"
    );
    issue_cheat(&mut fx, 0, Cheat::ResetHero);
    assert!(
        fx.world.manta.splits.is_empty(),
        "ResetHero must cancel pending Manta splits"
    );
    assert!(
        !fx.has_modifier(fx.hero, |m| matches!(
            m.kind,
            ModifierKind::MantaPhase | ModifierKind::UnholyStrength { .. }
        )),
        "ResetHero must clear MantaPhase and UnholyStrength modifiers"
    );
    fx.step(5);
    assert!(
        fx.world.manta.illusions.is_empty(),
        "Cancelled Manta split must not spawn illusions after ResetHero"
    );
}

#[test]
fn aegis_reincarnation_terminates_death_ward_resets_armlet_and_cancels_manta_split() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 350);
    fx.world.level.insert(fx.hero, crate::game::Level(6));
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[4].level = 1; // R = Death Ward
    }
    fx.world.refresh_stats();

    let armlet_slot = give_item_slot(&mut fx, ItemId::ARMLET);
    fx.world
        .inventory
        .get_mut(fx.hero)
        .expect("bag")
        .receive(crate::game::ItemStack::granted(
            ItemId::AEGIS,
            SlotId::of::<0>(),
            fx.world.tick,
            1,
        ));
    let manta_slot = give_item_slot(&mut fx, ItemId::MANTA);

    // Toggle Armlet ON.
    fx.order(
        0,
        Order::Use {
            slot: ItemSlot::new(armlet_slot as u8).expect("slot fits"),
            target: Target::None,
        },
    );
    fx.step(1);
    assert!(
        fx.world.inventory.get(fx.hero).unwrap().slots[armlet_slot]
            .as_ref()
            .unwrap()
            .active,
        "Armlet stack.active must be true before reincarnation"
    );

    // Cast Death Ward so a ward is active while Armlet is ON.
    fx.cast(0, 4, Target::Pos(fx.mid + Vec2::from_ints(150, 0)));
    fx.step(15);
    assert!(
        !fx.world.death_ward_attack.is_empty(),
        "Death Ward must be active before reincarnation"
    );

    // Trigger Aegis reincarnation while Death Ward is actively channeling and Armlet is ON.
    assert!(reincarnates(&mut fx), "Aegis must trigger reincarnation");
    assert!(
        fx.world.death_ward_attack.is_empty(),
        "Aegis reincarnation must terminate Death Ward immediately"
    );
    assert!(
        !fx.world.inventory.get(fx.hero).unwrap().slots[armlet_slot]
            .as_ref()
            .unwrap()
            .active,
        "Aegis reincarnation must sync Armlet ItemStack.active = false"
    );
    assert!(
        !fx.has_modifier(fx.hero, |m| matches!(
            m.kind,
            ModifierKind::UnholyStrength { .. }
        )),
        "Aegis reincarnation must clear UnholyStrength"
    );

    // Advance several ticks while dead in Aegis: foe must take no Death Ward damage (HP >= before).
    let events: Vec<_> = (0..10)
        .flat_map(|_| fx.world.advance_trusted(&[]))
        .collect();
    let foe_id = wire_id(fx.foe);
    assert!(
        !events.iter().any(|event| matches!(
            event.kind(),
            dotaoss_proto::EventKind::Damaged { target, .. } if target == foe_id
        )),
        "Foe must take no Death Ward damage while WD is reincarnating"
    );

    // Separate check: Manta 3-tick split active when Aegis reincarnation triggers.
    let mut fx2 = HeroTestFixture::new(HeroId::SVEN, 350);
    fx2.world
        .inventory
        .get_mut(fx2.hero)
        .expect("bag")
        .receive(crate::game::ItemStack::granted(
            ItemId::AEGIS,
            SlotId::of::<0>(),
            fx2.world.tick,
            1,
        ));
    let manta_slot2 = give_item_slot(&mut fx2, ItemId::MANTA);
    fx2.order(
        0,
        Order::Use {
            slot: ItemSlot::new(manta_slot2 as u8).expect("slot fits"),
            target: Target::None,
        },
    );
    fx2.step(1);
    assert!(
        !fx2.world.manta.splits.is_empty(),
        "Manta split must be pending before reincarnation"
    );
    assert!(
        reincarnates(&mut fx2),
        "Aegis must trigger reincarnation during Manta split"
    );
    assert!(
        fx2.world.manta.splits.is_empty(),
        "Aegis reincarnation must cancel pending Manta split"
    );
    assert!(
        !fx2.has_modifier(fx2.hero, |m| matches!(m.kind, ModifierKind::MantaPhase)),
        "Aegis reincarnation must clear MantaPhase"
    );
    fx2.step(10);
    assert!(
        fx2.world.manta.illusions.is_empty(),
        "No Manta illusions may spawn during Aegis reincarnation"
    );
    let _ = manta_slot;
}

#[test]
fn refresh_resets_internal_cooldowns_and_charges() {
    let mut fx = HeroTestFixture::new(HeroId::AXE, 350);
    let midas_slot = give_item_slot(&mut fx, ItemId::HAND_OF_MIDAS);
    if let Some(stack) = fx
        .world
        .inventory
        .get_mut(fx.hero)
        .and_then(|bag| bag.slots[midas_slot].as_mut())
    {
        stack.charges = 0;
        stack.recharge_left = 1000;
    }

    // Seed internal cooldowns & charges across all tracked hero/item systems.
    fx.world
        .item_proc_counters
        .echo_cooldowns
        .push((fx.hero, 150));
    fx.world
        .item_proc_counters
        .spell_proc_cooldowns
        .push((fx.hero, 180, 90));
    fx.world.razor.storm_surge_cds.push(StormSurgeCooldown {
        owner: fx.hero,
        ready_tick: fx.world.tick + 90,
    });
    fx.world.gyrocopter.side_gunners.push(SideGunnerClock {
        owner: fx.hero,
        cooldown_ticks: 39,
    });
    fx.world.death_prophet.charges.push(AbilityChargeSlot {
        owner: fx.hero,
        ability: AbilityId::POUNCE,
        charges: 0,
        max_charges: 2,
        recharge_left: 300,
    });
    fx.world.death_prophet.charges.push(AbilityChargeSlot {
        owner: fx.hero,
        ability: AbilityId::SPIRIT_SIPHON,
        charges: 0,
        max_charges: 4,
        recharge_left: 400,
    });
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(
            ModifierKind::CounterHelix {
                count: 2,
                hits_taken: 2,
                ready_tick: fx.world.tick + 60,
            },
            Some(fx.hero),
            None,
            None,
        ),
    );

    issue_cheat(
        &mut fx,
        0,
        Cheat::RefreshHero {
            what: dotaoss_proto::RefreshWhat::Both,
        },
    );

    assert!(fx.world.item_proc_counters.echo_cooldowns.is_empty());
    assert!(fx.world.item_proc_counters.spell_proc_cooldowns.is_empty());
    let midas_after = fx.world.inventory.get(fx.hero).unwrap().slots[midas_slot]
        .as_ref()
        .unwrap();
    assert!(
        midas_after.charges == 2 && midas_after.recharge_left == 0,
        "RefreshHero must refill Hand of Midas charges and clear recharge_left"
    );
    assert!(
        fx.world.death_prophet.charges.is_empty(),
        "RefreshHero must prune unified ability charge debt rows back to full capacity"
    );
    assert!(fx.world.razor.storm_surge_cds.is_empty());
    assert!(fx.world.gyrocopter.side_gunners.is_empty());
    let helix_ready = fx
        .world
        .modifiers
        .get(fx.hero)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::CounterHelix { ready_tick, .. } => Some(ready_tick),
                _ => None,
            })
        })
        .unwrap();
    assert_eq!(
        helix_ready, 0,
        "RefreshHero must clear CounterHelix.ready_tick"
    );
}

#[test]
fn unlearn_all_turns_off_voodoo_restoration_and_clears_charges() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 350);
    fx.world.level.insert(fx.hero, crate::game::Level(6));
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[1].level = 1; // W = Voodoo Restoration
    }
    fx.world.refresh_stats();
    fx.cast(0, 1, Target::None);
    fx.step(2);
    assert!(
        fx.has_modifier(fx.hero, |m| matches!(
            m.kind,
            ModifierKind::VoodooRestorationAura { .. }
        )),
        "Voodoo Restoration must be toggled ON before UnlearnAll"
    );
    issue_cheat(&mut fx, 0, Cheat::UnlearnAbilities);
    assert!(
        !fx.has_modifier(fx.hero, |m| matches!(
            m.kind,
            ModifierKind::VoodooRestorationAura { .. }
        )),
        "UnlearnAll must turn off Voodoo Restoration"
    );

    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 350);
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    fx.world.death_prophet.charges.push(AbilityChargeSlot {
        owner: fx.hero,
        ability: AbilityId::SPIRIT_SIPHON,
        charges: 1,
        max_charges: 4,
        recharge_left: 500,
    });
    issue_cheat(&mut fx, 0, Cheat::UnlearnAbilities);
    assert!(
        fx.world.death_prophet.charges.is_empty(),
        "UnlearnAll must clear unlearned Death Prophet charge slots"
    );
}

#[test]
fn wtf_spam_respects_hard_capacity_caps() {
    assert_dust_and_fow_viewer_caps();
    // 2. Riki Smoke Screen clouds.
    let mut fx = HeroTestFixture::new(HeroId::RIKI, 350);
    fx.world.wtf = true;
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    for _ in 0..(MAX_SMOKE_CLOUDS + 16) {
        fx.world.cast_smoke_screen(CastCx::at_level(
            fx.hero,
            AbilityId::SMOKE_SCREEN,
            0,
            Target::Pos(fx.mid + Vec2::from_ints(100, 0)),
        ));
    }
    assert!(
        smoke_screen_count(&fx.world) <= MAX_SMOKE_CLOUDS,
        "smoke_clouds must be capped at {MAX_SMOKE_CLOUDS}"
    );

    // 3. Slark Depth Shroud clouds.
    let mut fx = HeroTestFixture::new(HeroId::SLARK, 350);
    fx.world.wtf = true;
    grant_shard(&mut fx.world, fx.hero);
    for _ in 0..(MAX_DEPTH_SHROUDS + 16) {
        fx.world.cast_depth_shroud(CastCx::at_level(
            fx.hero,
            AbilityId::DEPTH_SHROUD,
            0,
            Target::Pos(fx.mid + Vec2::from_ints(100, 0)),
        ));
    }
    assert!(
        fx.world.owned_effects.records.shrouds.len() <= MAX_DEPTH_SHROUDS,
        "shrouds must be capped at {MAX_DEPTH_SHROUDS}"
    );

    // 4. Razor Plasma Field rings.
    let mut fx = HeroTestFixture::new(HeroId::RAZOR, 350);
    fx.world.wtf = true;
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    for _ in 0..(MAX_PLASMA_RINGS + 16) {
        fx.world.cast_plasma_field(CastCx::at_level(
            fx.hero,
            AbilityId::PLASMA_FIELD,
            0,
            Target::None,
        ));
    }
    assert!(
        fx.world.owned_effects.records.plasma_rings.len() <= MAX_PLASMA_RINGS,
        "rings must be capped at {MAX_PLASMA_RINGS}"
    );

    // 5. Gyrocopter Call Downs & Homing Missiles.
    let mut fx = HeroTestFixture::new(HeroId::GYROCOPTER, 350);
    fx.world.wtf = true;
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    let foe_id = wire_id(fx.foe);
    for _ in 0..(MAX_CALL_DOWNS + 10) {
        assert!(
            fx.world
                .cast_call_down(CastCx::at_level(
                    fx.hero,
                    AbilityId::CALL_DOWN,
                    0,
                    Target::Pos(fx.mid + Vec2::from_ints(200, 0))
                ))
                .is_some()
        );
    }
    assert!(
        fx.world.owned_effects.records.call_downs.len() <= MAX_CALL_DOWNS,
        "call_downs must be capped at {MAX_CALL_DOWNS}"
    );
    for _ in 0..(MAX_HOMING_MISSILES + 10) {
        fx.world.cast_homing_missile(CastCx::at_level(
            fx.hero,
            AbilityId::HOMING_MISSILE,
            0,
            Target::Unit(foe_id),
        ));
    }
    assert!(
        fx.world.gyrocopter.missiles.len() <= MAX_HOMING_MISSILES,
        "missiles must be capped at {MAX_HOMING_MISSILES}"
    );

    assert_silence_orb_death_ward_and_seeds_caps();
}

fn assert_silence_orb_death_ward_and_seeds_caps() {
    // 6. Death Prophet Silence orbs & Witch Doctor Death Wards.
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 350);
    let center = Target::Pos(fx.mid + Vec2::from_ints(300, 0));
    for _ in 0..(MAX_SILENCE_ORBS + 10) {
        assert!(
            fx.world
                .cast_silence(CastCx::at_level(fx.hero, AbilityId::SILENCE, 0, center))
                .is_some()
        );
    }
    let silence_flights = fx
        .world
        .tracking
        .iter()
        .filter(|(_, flight)| flight.payload.inflictor() == Inflictor::Ability(AbilityId::SILENCE))
        .count();
    assert_eq!(silence_flights, MAX_SILENCE_ORBS);

    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 350);
    fx.world.wtf = true;
    grant_shard(&mut fx.world, fx.hero);
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 0, 1]);
    for _ in 0..(crate::game::MAX_TIMED_SUMMONS + 10) {
        assert!(
            fx.world
                .cast_voodoo_switcheroo(CastCx::at_level(
                    fx.hero,
                    AbilityId::VOODOO_SWITCHEROO,
                    0,
                    Target::None
                ))
                .is_some()
        );
    }
    assert!(
        fx.world.death_ward_attack.iter().count() == 1,
        "recasting Switcheroo replaces the owner's ward"
    );

    // 7. Neutral Seeds of Serenity zones (backed by generic GroundZone pool).
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 350);
    fx.world.wtf = true;
    for _ in 0..(MAX_GROUND_ZONES + 10) {
        fx.world.use_neutral_active(
            fx.hero,
            ItemId(171), // Seeds of Serenity
            Target::Pos(fx.mid + Vec2::from_ints(100, 0)),
            600,
        );
    }
    assert!(
        fx.world.owned_effects.records.ground_zones.len() <= MAX_GROUND_ZONES,
        "seeds ground zones must be capped at {MAX_GROUND_ZONES}"
    );
}

fn assert_dust_and_fow_viewer_caps() {
    // 1. Dust of Appearance & Gem of True Sight scans.
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 350);
    fx.world.wtf = true;
    let dust_slot = give_item_slot(&mut fx, ItemId::DUST_OF_APPEARANCE);
    let gem_slot = give_item_slot(&mut fx, ItemId::GEM_OF_TRUE_SIGHT);
    for _ in 0..(MAX_DUST_ZONES + 20) {
        fx.order(
            0,
            Order::Use {
                slot: ItemSlot::new(dust_slot as u8).expect("slot fits"),
                target: Target::None,
            },
        );
        fx.order(
            0,
            Order::Use {
                slot: ItemSlot::new(gem_slot as u8).expect("slot fits"),
                target: Target::Pos(fx.mid + Vec2::from_ints(100, 0)),
            },
        );
        fx.step(1);
    }
    assert!(
        fx.world.item_zones.dust_zones.len() <= MAX_DUST_ZONES,
        "dust_zones must be capped at {MAX_DUST_ZONES}"
    );
    assert!(
        fx.world.fow_viewers.len() <= MAX_FOW_VIEWERS,
        "fow_viewers must be capped at {MAX_FOW_VIEWERS}"
    );

    // 1b. Direct FowViewer spam (Gem scans / Crystal Nova / Homing Missile) hits MAX_FOW_VIEWERS
    // and evicts oldest-first.
    fx.world.fow_viewers.clear();
    for i in 0..(MAX_FOW_VIEWERS + 20) {
        let spot = fx.mid + Vec2::from_ints(i as i32, 0);
        fx.world
            .add_fow_viewer_with_truesight(Team::Radiant, spot, 300, rules::units(300), 120);
    }
    assert_eq!(
        fx.world.fow_viewers.len(),
        MAX_FOW_VIEWERS,
        "fow_viewers must be capped at {MAX_FOW_VIEWERS} under spam"
    );
    assert_eq!(
        fx.world.fow_viewers[0].at,
        fx.mid + Vec2::from_ints(20, 0),
        "fow_viewers must evict oldest-first when exceeding MAX_FOW_VIEWERS"
    );
}

#[test]
fn gyrocopter_specimen_high_hashes_side_gunners() {
    let high = GyrocopterState::high();
    assert!(
        !high.side_gunners.is_empty(),
        "GyrocopterState::high() must populate side_gunners"
    );
    let mut cleared = high.clone();
    cleared.side_gunners.clear();
    let hash_of = |s: &GyrocopterState| {
        let mut fnv = Fnv::new();
        s.state_hash(&mut fnv);
        fnv.done()
    };
    assert_ne!(
        hash_of(&high),
        hash_of(&cleared),
        "side_gunners must affect GyrocopterState StateHash"
    );
}

#[test]
fn reset_hero_cleans_up_tidehunter_even_levels_and_viper_nethertoxin() {
    // 1. Tidehunter: ResetHero clears `even_levels` so re-leveling to L2 awards Leviathan's Catch again.
    let mut fx = HeroTestFixture::new(HeroId::TIDEHUNTER, 350);
    fx.set_level_and_skills(fx.hero, 2, [1, 0, 0, 0]);
    fx.step(2);
    assert!(
        fx.world
            .tidehunter
            .even_levels
            .iter()
            .any(|m| m.hero == fx.hero && m.awarded_pairs == 1),
        "Tidehunter L2 must record even_levels pair"
    );
    let catch_count = |w: &crate::game::World, h| {
        w.modifiers
            .get(h)
            .and_then(|m| {
                m.active().find_map(|held| match held.kind {
                    ModifierKind::Counter {
                        effect: EffectId::TIDEHUNTER_LEVIATHANS_CATCH,
                        count,
                    } => Some(count),
                    _ => None,
                })
            })
            .unwrap_or(0)
    };
    assert_eq!(
        catch_count(&fx.world, fx.hero),
        1,
        "Tidehunter L2 must award Leviathan's Catch stack before ResetHero"
    );
    issue_cheat(&mut fx, 0, Cheat::ResetHero);
    assert!(
        fx.world
            .tidehunter
            .even_levels
            .iter()
            .all(|m| m.hero != fx.hero || m.awarded_pairs == 0),
        "ResetHero must reset Tidehunter even_levels awarded_pairs to 0"
    );
    assert_eq!(catch_count(&fx.world, fx.hero), 0);

    // Re-level to L2: must award Leviathan's Catch again!
    fx.set_level_and_skills(fx.hero, 2, [1, 0, 0, 0]);
    fx.step(2);
    assert_eq!(
        catch_count(&fx.world, fx.hero),
        1,
        "Re-leveling Tidehunter to L2 after ResetHero must award Leviathan's Catch again"
    );

    assert_reset_clears_nethertoxin();
}

fn assert_reset_clears_nethertoxin() {
    // 2. Viper: ResetHero clears active Nethertoxin shots and pools.
    let mut fx = HeroTestFixture::new(HeroId::VIPER, 350);
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    assert!(
        fx.world
            .cast_nethertoxin(CastCx::at_level(
                fx.hero,
                AbilityId::NETHERTOXIN,
                0,
                Target::Pos(fx.mid + Vec2::from_ints(50, 0))
            ))
            .is_some()
    );
    fx.step(5); // lands first pool
    assert!(
        fx.world
            .cast_nethertoxin(CastCx::at_level(
                fx.hero,
                AbilityId::NETHERTOXIN,
                0,
                Target::Pos(fx.mid + Vec2::from_ints(800, 0))
            ))
            .is_some()
    ); // leaves an in-flight shot
    assert!(
        !fx.world.owned_effects.records.nethertoxin_pools.is_empty()
            && !fx.world.owned_effects.records.nethertoxin_shots.is_empty(),
        "Viper must have active Nethertoxin pool and in-flight shot before ResetHero"
    );
    issue_cheat(&mut fx, 0, Cheat::ResetHero);
    assert!(
        fx.world.owned_effects.records.nethertoxin_shots.is_empty()
            && fx.world.owned_effects.records.nethertoxin_pools.is_empty(),
        "ResetHero must clear Viper Nethertoxin shots and pools"
    );
}

#[test]
fn wtf_spam_respects_viper_nethertoxin_caps() {
    let mut fx = HeroTestFixture::new(HeroId::VIPER, 350);
    fx.world.wtf = true;
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);

    // Spam in-flight Nethertoxin shots past MAX_NETHERTOXIN_SHOTS.
    for _ in 0..(MAX_NETHERTOXIN_SHOTS + 16) {
        fx.world.cast_nethertoxin(CastCx::at_level(
            fx.hero,
            AbilityId::NETHERTOXIN,
            0,
            Target::Pos(fx.mid + Vec2::from_ints(600, 0)),
        ));
    }
    assert!(
        fx.world.owned_effects.records.nethertoxin_shots.len() <= MAX_NETHERTOXIN_SHOTS,
        "Nethertoxin shots must be capped at {MAX_NETHERTOXIN_SHOTS}"
    );

    // Spam close-range Nethertoxin casts across ticks so > MAX_NETHERTOXIN_POOLS arrive and persist.
    for _ in 0..(MAX_NETHERTOXIN_POOLS + 20) {
        fx.world.cast_nethertoxin(CastCx::at_level(
            fx.hero,
            AbilityId::NETHERTOXIN,
            0,
            Target::Pos(fx.mid + Vec2::from_ints(10, 0)),
        ));
        fx.step(1);
    }
    assert!(
        fx.world.owned_effects.records.nethertoxin_pools.len() <= MAX_NETHERTOXIN_POOLS,
        "Nethertoxin pools must be capped at {MAX_NETHERTOXIN_POOLS}"
    );
}

fn assert_no_tables_hold(world: &crate::game::World, entity: crate::game::Entity, label: &str) {
    let lingering: Vec<&'static str> = world.tables_holding(entity).collect();
    assert!(
        !world.entities.contains(entity) && lingering.is_empty(),
        "{label}: despawned entity still in allocator or tables {lingering:?}"
    );
}

#[test]
fn same_tick_creep_trade_awards_both_teams_xp() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    let radiant = fx
        .world
        .spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Radiant, fx.mid);
    let dire = fx
        .world
        .spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Dire, fx.mid);
    fx.world.settle();
    for creep in [radiant, dire] {
        fx.world.health.get_mut(creep).expect("creep health").hp = dotaoss_proto::Fixed::ZERO;
    }
    let xp_before = (fx.world.seats[0].xp, fx.world.seats[1].xp);
    fx.world.bury(
        vec![(radiant, Some(dire)), (dire, Some(radiant))],
        &mut Vec::new(),
    );

    assert!(!fx.world.entities.contains(radiant));
    let xp = dotaoss_core::RANGED_CREEP.bounty_xp;
    assert_eq!(fx.world.seats[1].xp - xp_before.1, xp);
    assert_eq!(fx.world.seats[0].xp - xp_before.0, xp);
}

#[test]
fn same_tick_creep_kill_grants_the_fallen_hero_a_scroll() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    let creep = fx
        .world
        .spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Dire, fx.mid);
    fx.world.settle();
    let scrolls = |world: &crate::game::World| {
        world
            .inventory
            .get(fx.hero)
            .expect("hero bag")
            .town_portal
            .flatten()
            .map_or(0, |stack| stack.charges)
    };
    let before = scrolls(&fx.world);
    for unit in [creep, fx.hero] {
        fx.world.health.get_mut(unit).expect("health").hp = dotaoss_proto::Fixed::ZERO;
    }
    fx.world.bury(
        vec![(creep, Some(fx.hero)), (fx.hero, Some(creep))],
        &mut Vec::new(),
    );

    assert!(!fx.world.entities.contains(creep));
    assert_eq!(fx.world.seats[0].deaths, 1);
    assert_eq!(scrolls(&fx.world), before + 1);
}

#[test]
fn same_tick_neutral_trade_credits_the_despawned_summons_owner() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    // Keep the Dire enemy outside the 800u Madstone contest radius while Radiant's hero stays nearby.
    if let Some(tf) = fx.world.transform.get_mut(fx.foe) {
        tf.pos = fx.mid + Vec2::from_ints(1200, 0);
    }
    fx.world.tick = fx.world.schedule().horn;
    fx.world.init_neutral_crafting(true);
    let camp = 0;
    let neutral = fx
        .world
        .spawn_neutral(dotaoss_core::NeutralKind::Kobold, fx.mid, camp, 0);
    let summon = fx
        .world
        .spawn_unit(&dotaoss_core::MELEE_CREEP, Team::Radiant, fx.mid);
    fx.world.owner.insert(summon, SlotId::of::<0>());
    fx.world.settle();
    for unit in [summon, neutral] {
        fx.world.health.get_mut(unit).expect("health").hp = dotaoss_proto::Fixed::ZERO;
    }
    fx.world.bury(
        vec![(summon, Some(neutral)), (neutral, Some(summon))],
        &mut Vec::new(),
    );

    assert!(!fx.world.entities.contains(summon));
    assert_eq!(
        fx.world.neutral_crafting.seats[0].madstone,
        u16::from(
            dotaoss_core::camp_madstone_award(fx.world.map.camps[usize::from(camp)].kind).primary
        )
    );
    assert_eq!(fx.world.neutral_crafting.seats[1].madstone, 0);
}

fn kill_on_a_later_tick(
    fx: &mut HeroTestFixture,
    killer: crate::game::Entity,
    victim: crate::game::Entity,
) -> Vec<crate::game::Event> {
    fx.world.settle();
    assert!(fx.world.despawn(killer));
    fx.step(1);
    fx.world.push_hit(
        Some(killer),
        victim,
        99_999,
        dotaoss_proto::DamageKind::Pure,
        None,
    );
    let events = fx.world.advance_trusted(&[]);
    assert!(!fx.world.alive(victim));
    events
}

#[test]
fn earlier_despawned_creep_still_credits_its_team_xp() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    let killer = fx
        .world
        .spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Radiant, fx.mid);
    let victim = fx
        .world
        .spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Dire, fx.mid);
    let before = fx.world.seats[0].xp;
    kill_on_a_later_tick(&mut fx, killer, victim);

    assert_eq!(
        fx.world.seats[0].xp - before,
        dotaoss_core::RANGED_CREEP.bounty_xp
    );
}

#[test]
fn earlier_despawned_creep_still_denies_an_allied_creep() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    let killer = fx
        .world
        .spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Radiant, fx.mid);
    let victim = fx
        .world
        .spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Radiant, fx.mid);
    let events = kill_on_a_later_tick(&mut fx, killer, victim);

    assert!(events.iter().any(|event| matches!(
        event.kind(),
        dotaoss_proto::EventKind::Died { unit, denied: true, .. } if unit == wire_id(victim)
    )));
}

#[test]
fn earlier_despawned_creep_still_grants_a_hero_death_scroll() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    let killer = fx
        .world
        .spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Dire, fx.mid);
    let hero = fx.hero;
    let scrolls = |world: &crate::game::World| {
        world
            .inventory
            .get(hero)
            .expect("hero bag")
            .town_portal
            .flatten()
            .map_or(0, |stack| stack.charges)
    };
    let before = scrolls(&fx.world);
    kill_on_a_later_tick(&mut fx, killer, hero);

    assert_eq!(scrolls(&fx.world), before + 1);
}

#[test]
fn earlier_despawned_summon_still_credits_its_owner_for_the_camp() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    // Keep the Dire enemy outside the 800u Madstone contest radius while Radiant's hero stays nearby.
    if let Some(tf) = fx.world.transform.get_mut(fx.foe) {
        tf.pos = fx.mid + Vec2::from_ints(1200, 0);
    }
    fx.world.tick = fx.world.schedule().horn;
    fx.world.init_neutral_crafting(true);
    let camp = 0;
    let neutral = fx
        .world
        .spawn_neutral(dotaoss_core::NeutralKind::Kobold, fx.mid, camp, 0);
    let killer = fx
        .world
        .spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Radiant, fx.mid);
    fx.world.owner.insert(killer, SlotId::of::<0>());
    kill_on_a_later_tick(&mut fx, killer, neutral);

    assert_eq!(
        fx.world.neutral_crafting.seats[0].madstone,
        u16::from(
            dotaoss_core::camp_madstone_award(fx.world.map.camps[usize::from(camp)].kind).primary
        )
    );
}

#[test]
fn a_reused_slot_forgets_the_previous_killers_attribution() {
    let mut world = crate::game::World::new(&crate::KITS);
    let killer = world.spawn_unit(&dotaoss_core::RANGED_CREEP, Team::Dire, Vec2::ZERO);
    assert!(world.despawn(killer));
    assert_eq!(
        world
            .entities
            .death_attribution(killer)
            .expect("retired killer")
            .team,
        Some(Team::Dire)
    );

    let replacement = world.spawn();
    assert_eq!(replacement.index(), killer.index());
    assert_ne!(replacement, killer);
    assert!(world.entities.death_attribution(killer).is_none());
    assert!(world.entities.death_attribution(replacement).is_none());
}

#[test]
fn lane_ai_treats_a_hero_attacking_a_despawned_creep_as_idle() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    let target = fx
        .world
        .spawn_unit(&dotaoss_core::MELEE_CREEP, Team::Radiant, fx.mid);
    fx.world.set_order(
        fx.foe,
        crate::game::UnitOrder::Attack {
            target,
            last_seen: fx.mid,
        },
    );
    assert_eq!(fx.world.threat_priority(fx.hero, fx.foe), 1);

    assert!(fx.world.despawn(target));
    assert_eq!(fx.world.threat_priority(fx.hero, fx.foe), 2);
}

#[test]
fn despawn_paths_clear_every_world_table_across_chain_and_remnant_reset() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    let chain_ent = fx.world.spawn();
    fx.world
        .visibility
        .insert(chain_ent, crate::game::Visibility::default());
    fx.world.chain.insert(
        chain_ent,
        crate::game::Chain {
            source: fx.hero,
            inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::ARC_LIGHTNING),
            at: fx.mid,
            struck: vec![fx.foe],
            leaps_left: 3,
            damage: 85,
            keep_pct: 100,
            radius: dotaoss_proto::Fixed::from_int(500),
            delay: 8,
            wait: 4,
            life: crate::game::ChainLife::default(),
            damage_kind: dotaoss_proto::DamageKind::Magical,
            origin: crate::game::CastOrigin::Primary,
            static_field_pct: 100,
        },
    );
    issue_cheat(&mut fx, 0, Cheat::ResetHero);
    assert_no_tables_hold(&fx.world, chain_ent, "chain on ResetHero");

    let mut ember = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 400);
    ember.world.level.insert(ember.hero, crate::game::Level(6));
    ember.world.abilities.get_mut(ember.hero).unwrap().slots[5].level = 1;
    ember.world.refresh_stats();
    ember.step(1);
    ember.cast(0, 5, Target::Pos(ember.mid + Vec2::from_ints(150, 0)));
    ember.step(15);
    assert_eq!(ember.world.ember_spirit.remnants.len(), 1);
    let rem_id = ember.world.ember_spirit.remnants[0].id;
    ember
        .world
        .visibility
        .insert(rem_id, crate::game::Visibility::default());
    issue_cheat(&mut ember, 0, Cheat::ResetHero);
    assert_no_tables_hold(&ember.world, rem_id, "Fire Remnant on ResetHero");
}

#[test]
fn missile_give_up_clears_every_world_table() {
    let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
    let dead_target = fx.world.spawn();
    fx.world.despawn(dead_target);
    let missile = fx.world.spawn();
    fx.world.transform.insert(
        missile,
        crate::game::Transform {
            pos: fx.mid,
            facing: Default::default(),
        },
    );
    fx.world.team.insert(missile, Team::Radiant);
    fx.world
        .visibility
        .insert(missile, crate::game::Visibility::default());
    fx.world.projectile.insert(
        missile,
        crate::game::Projectile {
            speed: dotaoss_proto::Fixed::from_int(900),
            source: Some(fx.hero),
            inflictor: None,
            model: None,
            target: dead_target,
            damage: dotaoss_core::Damage::whole(50),
            kind: dotaoss_proto::DamageKind::Physical,
            share: crate::game::AttackShare::NOMINAL,
            launch_tier: 0,
            can_miss_uphill: false,
            pierces: false,
            pierced: Vec::new(),
            pierce_share: crate::game::AttackShare::NOMINAL,
            effect: crate::game::HitEffect::None,
            vendetta: None,
            striker: None,
            laid: Default::default(),
            proc: None,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
            no_lifesteal: false,
            chaos_strike: false,
            tidebringer: None,
            launch_wait: false,
            crit_item: None,
        },
    );
    fx.step(1);
    assert_no_tables_hold(&fx.world, missile, "missile give_up");
}

#[test]
fn timed_summon_eviction_and_remove_hero_leave_zero_table_rows() {
    let mut fx = HeroTestFixture::new(HeroId::SHADOW_SHAMAN, 600);
    let first = fx.world.spawn_timed_summon(
        fx.hero,
        AbilityId::MASS_SERPENT_WARD,
        &dotaoss_core::MELEE_CREEP,
        fx.mid,
        600,
        Some(2),
        1,
    );
    let _second = fx.world.spawn_timed_summon(
        fx.hero,
        AbilityId::MASS_SERPENT_WARD,
        &dotaoss_core::MELEE_CREEP,
        fx.mid + Vec2::from_ints(60, 0),
        600,
        Some(2),
        1,
    );
    assert_no_tables_hold(&fx.world, first, "evicted timed summon");

    let mid = fx.mid;
    issue_cheat(
        &mut fx,
        0,
        Cheat::CreateHero {
            hero: HeroId::AXE,
            enemy: true,
            at: mid,
        },
    );
    let created = fx
        .world
        .seats
        .last()
        .expect("created seat")
        .unit
        .expect("created hero");
    fx.world.advance_trusted(&[crate::game::Command::cheat(
        SlotId::of::<0>(),
        Some(wire_id(created)),
        Cheat::RemoveHero,
        0,
    )
    .into()]);
    assert_no_tables_hold(&fx.world, created, "removed created hero");
}

#[test]
fn raw_entity_slot_release_is_confined_to_world_teardown_across_entire_crate() {
    let crates_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory");
    let mut roots: Vec<(String, std::path::PathBuf)> = vec![
        (
            "dotaoss_sim".to_owned(),
            crates_root.join("dotaoss_sim/src"),
        ),
        (
            "dotaoss_world".to_owned(),
            crates_root.join("dotaoss_world/src"),
        ),
    ];
    let mut kit_crates: Vec<std::path::PathBuf> = std::fs::read_dir(crates_root.join("kits"))
        .expect("crates/kits")
        .map(|entry| entry.expect("kit dir").path())
        .filter(|path| path.is_dir())
        .collect();
    kit_crates.sort();
    for kit_crate in kit_crates {
        let name = kit_crate
            .file_name()
            .expect("kit name")
            .to_string_lossy()
            .into_owned();
        roots.push((format!("kits/{name}"), kit_crate.join("src")));
    }

    for (crate_label, src_dir) in roots {
        let mut stack = vec![src_dir.clone()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("read_dir") {
                let path = entry.expect("dir entry").path();
                let rel = path.strip_prefix(&src_dir).unwrap();
                if rel.components().any(|c| c.as_os_str() == "tests") {
                    continue;
                }
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
                    continue;
                }
                let src = std::fs::read_to_string(&path).expect("read source");
                let is_entity_slot =
                    crate_label == "dotaoss_sim" && rel == std::path::Path::new("engine/entity.rs");
                if !is_entity_slot {
                    assert!(
                        !src.contains(".entities.free("),
                        "raw .entities.free() forbidden in {crate_label}/src/{}",
                        rel.display()
                    );
                    if src.contains("free_after_teardown(") {
                        assert!(
                            crate_label == "dotaoss_sim"
                                && rel == std::path::Path::new("game/world.rs"),
                            "free_after_teardown allowed only in dotaoss_sim/src/game/world.rs, found in {crate_label}/src/{}",
                            rel.display()
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn timed_summon_cap_never_evicts_opposing_team_summon() {
    let mut fx = HeroTestFixture::new(HeroId::SHADOW_SHAMAN, 600);
    let rad_ward = fx.world.spawn_timed_summon(
        fx.hero,
        AbilityId::MASS_SERPENT_WARD,
        &dotaoss_core::MELEE_CREEP,
        fx.mid - Vec2::from_ints(200, 0),
        1_200,
        Some(2),
        0,
    );
    assert!(fx.world.alive(rad_ward));

    for i in 0..crate::game::MAX_TIMED_SUMMONS {
        fx.world.spawn_timed_summon(
            fx.foe,
            AbilityId::MASS_SERPENT_WARD,
            &dotaoss_core::MELEE_CREEP,
            fx.mid + Vec2::from_ints(200 + (i as i32 % 16) * 20, (i as i32 / 16) * 20),
            1_200,
            Some(2),
            0,
        );
    }

    assert!(
        fx.world.timed_summons.len() <= crate::game::MAX_TIMED_SUMMONS,
        "timed_summons must stay within MAX_TIMED_SUMMONS"
    );
    assert!(
        fx.world.alive(rad_ward),
        "spawning enemy summons at global cap must never evict Radiant's summon"
    );
}

fn smoke_screen_count(world: &crate::game::World) -> usize {
    world
        .owned_effects
        .records
        .ground_zones
        .iter()
        .filter(|zone| zone.ability == AbilityId::SMOKE_SCREEN)
        .count()
}

#[test]
fn smoke_clouds_survive_spell_loss_and_leave_on_caster_despawn() {
    use crate::game::TeardownReason;
    let mut fx = HeroTestFixture::new(HeroId::RIKI, 350);
    let aim = Target::Pos(fx.mid);
    assert!(
        fx.world
            .cast_smoke_screen(CastCx::at_level(fx.hero, AbilityId::SMOKE_SCREEN, 0, aim))
            .is_some()
    );
    assert!(
        fx.world
            .cast_smoke_screen(CastCx::at_level(fx.foe, AbilityId::SMOKE_SCREEN, 0, aim))
            .is_some()
    );
    fx.world
        .teardown_unit_combat_state(fx.hero, TeardownReason::SpellLost(AbilityId::PHASE_SHIFT));
    assert_eq!(smoke_screen_count(&fx.world), 2);
    fx.world
        .teardown_unit_combat_state(fx.hero, TeardownReason::SpellLost(AbilityId::SMOKE_SCREEN));
    assert_eq!(smoke_screen_count(&fx.world), 2);
    assert!(fx.world.despawn(fx.hero));
    assert_eq!(smoke_screen_count(&fx.world), 1);
    assert!(fx.world.despawn(fx.foe));
    assert!(smoke_screen_count(&fx.world) == 0);
}

#[test]
fn spell_loss_ends_searing_swoop_flight_and_leaves_its_trail() {
    let mut fx = HeroTestFixture::new(HeroId::RUBICK, 900);
    let hero = fx.hero;
    let ability = dotaoss_core::NeutralAbility::SearingSwoop.id();
    fx.world.register_owned_record(crate::game::SearingSwoop {
        caster: hero,
        ability,
        team: Team::Radiant,
        flying: true,
        fires: vec![crate::game::SwoopFire {
            at: fx.mid,
            until: fx.world.tick + 120,
            zone_id: 0,
        }],
        ..Specimen::high()
    });
    assert!(fx.world.is_searing_swooping(hero));
    fx.world
        .teardown_unit_combat_state(hero, crate::game::TeardownReason::SpellLost(ability));
    assert!(!fx.world.is_searing_swooping(hero));
    assert_eq!(fx.world.owned_effects.records.searing_swoops.len(), 1);
}

#[test]
fn wraith_delay_expiry_can_finish_a_map_two_match_at_the_death_limit() {
    let mut fx = HeroTestFixture::new(HeroId::WRAITH_KING, 500);
    fx.world.map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    fx.world.rules = dotaoss_core::solo_mid_rules(fx.world.map);
    fx.world.rule_overrides.death_limit = Some(1);
    fx.world.bury_wraith_expired(fx.hero, Some(fx.foe), 0);
    assert_eq!(fx.world.seats[0].deaths, 1);
    assert_eq!(fx.world.winner, Some(Team::Dire));
}

#[test]
fn despawning_a_tricks_host_leaves_rikis_channel_going_without_it() {
    let mut fx = HeroTestFixture::new(HeroId::RIKI, 700);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::LION, (100, 0));
    fx.world.refresh_stats();
    fx.world.riki.tricks.push(crate::game::TricksChannel {
        caster: fx.hero,
        ally: Some(ally),
        ..Specimen::high()
    });
    super::support::put_on(
        &mut fx.world,
        fx.hero,
        ModifierKind::TricksOfTheTradePhase,
        100,
    );
    assert!(fx.world.despawn(ally));
    assert_eq!(fx.world.riki.tricks.len(), 1);
    assert_eq!(fx.world.riki.tricks[0].ally, None);
    assert!(fx.world.wears(fx.hero, ModifierKind::TricksOfTheTradePhase));
}

#[test]
fn viper_boost_survives_body_detachment_and_is_removed_at_despawn() {
    let mut fx = HeroTestFixture::new(HeroId::VIPER, 600);
    fx.world.viper.sync_boosts(&[fx.hero], 120);
    fx.world.detach_body(fx.hero);
    assert_eq!(fx.world.viper.boost_ticks(fx.hero), 1);
    assert!(fx.world.despawn(fx.hero));
    assert!(fx.world.viper.is_idle());
}

#[test]
fn despawn_clears_concoction_and_releases_infest_passengers() {
    let mut fx = HeroTestFixture::new(HeroId::ALCHEMIST, 700);
    assert!(
        fx.world
            .cast_unstable_concoction(CastCx::at_level(
                fx.hero,
                AbilityId::UNSTABLE_CONCOCTION,
                0,
                Target::None
            ))
            .is_some()
    );
    let parasite = fx.spawn_seated(2, Team::Radiant, HeroId::LIFE_STEALER, (120, 0));
    let host = super::support::spawn_creep(
        &mut fx.world,
        Team::Radiant,
        fx.mid + Vec2::from_ints(170, 0),
    );
    fx.world.refresh_stats();
    assert!(
        fx.world
            .cast_infest(CastCx::at_level(
                parasite,
                AbilityId::INFEST,
                0,
                Target::Unit(wire_id(host))
            ))
            .is_some()
    );
    assert!(fx.world.is_infesting(parasite));
    assert!(fx.world.despawn(host));
    assert!(!fx.world.is_infesting(parasite));
    assert!(fx.world.life_stealer.is_idle());
    assert!(fx.world.despawn(fx.hero));
    assert!(fx.world.alchemist.is_idle());
}

#[test]
fn despawning_a_tricks_creep_host_leaves_rikis_channel_going_without_it() {
    let mut fx = HeroTestFixture::new(HeroId::RIKI, 700);
    let creep = super::support::spawn_creep(
        &mut fx.world,
        Team::Radiant,
        fx.mid + Vec2::from_ints(100, 0),
    );
    fx.world.refresh_stats();
    fx.world.riki.tricks.push(crate::game::TricksChannel {
        caster: fx.hero,
        ally: Some(creep),
        ..Specimen::high()
    });
    super::support::put_on(
        &mut fx.world,
        fx.hero,
        ModifierKind::TricksOfTheTradePhase,
        100,
    );
    assert!(fx.world.despawn(creep));
    assert_eq!(fx.world.riki.tricks.len(), 1);
    assert_eq!(fx.world.riki.tricks[0].ally, None);
    assert!(fx.world.wears(fx.hero, ModifierKind::TricksOfTheTradePhase));
}

#[test]
fn killing_a_siphoned_creep_clears_the_link_and_resyncs_the_buff_at_death() {
    let mut fx = HeroTestFixture::new(HeroId::DEATH_PROPHET, 300);
    fx.set_level_and_skills(fx.hero, 7, [0, 0, 4, 0]);
    give_item_slot(&mut fx, dotaoss_core::SCEPTER_ITEM);
    let creep =
        super::support::spawn_creep(&mut fx.world, Team::Dire, fx.mid + Vec2::from_ints(150, 0));
    fx.world.refresh_stats();
    assert!(
        fx.world
            .cast_spirit_siphon(CastCx::at_level(
                fx.hero,
                AbilityId::SPIRIT_SIPHON,
                3,
                Target::Unit(wire_id(fx.foe))
            ))
            .is_some()
    );
    assert!(
        fx.world
            .cast_spirit_siphon(CastCx::at_level(
                fx.hero,
                AbilityId::SPIRIT_SIPHON,
                3,
                Target::Unit(wire_id(creep))
            ))
            .is_some()
    );
    assert!(fx.world.death_prophet.has_siphon(fx.hero, creep));
    assert!(fx.world.death_prophet.has_siphon(fx.hero, fx.foe));

    // Lay a marker modifier after SPIRIT_SIPHON so resyncing (strip + re-apply) moves SPIRIT_SIPHON
    // past the marker in DP's modifier row.
    super::support::put_on(
        &mut fx.world,
        fx.hero,
        ModifierKind::state(EffectId::HASTENED, dotaoss_core::ModFlags::NONE),
        100,
    );
    let order_before: Vec<_> = fx
        .world
        .modifiers
        .get(fx.hero)
        .expect("DP has modifiers")
        .active()
        .filter(|h| matches!(h.effect_id(), EffectId::SPIRIT_SIPHON | EffectId::HASTENED))
        .map(|h| h.effect_id())
        .collect();
    assert_eq!(
        order_before,
        vec![EffectId::SPIRIT_SIPHON, EffectId::HASTENED]
    );

    // Kill the siphoned creep inside the tick's Damage phase (which runs after Effects).
    fx.world.push_hit(
        Some(fx.hero),
        creep,
        10_000,
        dotaoss_proto::DamageKind::Pure,
        None,
    );
    let _ = fx.world.step();
    assert!(
        !fx.world.death_prophet.has_siphon(fx.hero, creep),
        "killing a siphoned creep must clear its siphon link immediately at death"
    );
    assert!(fx.world.death_prophet.has_siphon(fx.hero, fx.foe));
    let order_after: Vec<_> = fx
        .world
        .modifiers
        .get(fx.hero)
        .expect("DP has modifiers")
        .active()
        .filter(|h| matches!(h.effect_id(), EffectId::SPIRIT_SIPHON | EffectId::HASTENED))
        .map(|h| h.effect_id())
        .collect();
    assert_eq!(
        order_after,
        vec![EffectId::HASTENED, EffectId::SPIRIT_SIPHON],
        "sync_siphon_buff must run at creep death, stripping and re-applying SPIRIT_SIPHON"
    );
}

#[test]
fn demo_swap_tinker_keeps_warp_grenade_stats_active_on_enemy() {
    let mut fx = HeroTestFixture::new(HeroId::TINKER, 400);
    fx.world.cheats = true;
    // Use a ranged enemy hero not in the same stats hero gate as Tinker so attack_range cut is clear.
    let foe = fx.spawn_seated(2, Team::Dire, HeroId::SHADOW_FIEND, (250, 0));
    fx.world.settle();
    fx.world.put_modifier(
        foe,
        crate::game::Modifier::from_delta(
            ModifierKind::state(EffectId::TINKER_WARP_GRENADE, dotaoss_core::ModFlags::NONE),
            Some(fx.hero),
            Some(dotaoss_proto::Inflictor::Ability(AbilityId::WARP_GRENADE)),
            Some(90),
        ),
    );
    fx.world.refresh_stats();

    let mut unswapped = fx.world.clone();
    let mut swapped = fx.world.clone();
    swapped.cheat(
        SlotId::of::<0>(),
        None,
        dotaoss_proto::Cheat::DemoChangeHero { hero: HeroId::AXE },
        &mut Vec::new(),
    );
    assert_eq!(swapped.seats[0].hero, HeroId::AXE, "demo swap took effect");
    // Force full stats recomputation on the enemy in both worlds.
    unswapped.modifiers.mark_changed(foe);
    swapped.modifiers.mark_changed(foe);
    unswapped.refresh_stats();
    swapped.refresh_stats();

    assert_eq!(
        swapped.stats.get(foe),
        unswapped.stats.get(foe),
        "enemy affected by Tinker Warp Grenade must keep its stat debuff after Tinker demo-swaps away"
    );
}

/// Fills `unit` with as many untimed modifiers as one may hold, so that it takes on no more.
fn fill_with_modifiers(world: &mut crate::game::World, unit: crate::game::Entity) {
    for _ in 0..rules::MAX_MODIFIERS_PER_UNIT {
        let source = world.spawn();
        world.put_modifier(
            unit,
            Modifier::new(
                ModifierKind::BonusArmor {
                    armor: dotaoss_proto::Fixed::ZERO,
                    effect: EffectId::FORTIFIED,
                },
                Some(source),
                None,
                None,
            ),
        );
    }
    assert_eq!(
        world.modifiers.get(unit).expect("modifiers").len(),
        rules::MAX_MODIFIERS_PER_UNIT
    );
}

#[test]
fn a_unit_with_no_room_for_a_fireballs_burn_does_not_step_into_it_every_tick() {
    let mut fx = HeroTestFixture::new(HeroId::DRAGON_KNIGHT, 350);
    grant_shard(&mut fx.world, fx.hero);
    fx.world.refresh_stats();
    fill_with_modifiers(&mut fx.world, fx.foe);
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    let (at, whole) = (fx.pos(fx.foe), fx.hp(fx.foe));
    fx.cast_hero_projected(AbilityId::FIREBALL, Target::Pos(at));
    fx.step(60);
    assert!(
        !fx.world.owned_effects.records.ground_zones.is_empty(),
        "the fire burns where the unit stands"
    );
    assert!(!fx.has_effect(fx.foe, EffectId::FIREBALL_BURN));
    assert_eq!(fx.hp(fx.foe), whole);
}

#[test]
fn pits_of_malice_root_nobody_they_have_no_room_to_remember() {
    use crate::game::{MAX_PIT_ROOTS, PitRoot};

    let mut fx = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 350);
    fx.set_level_and_skills(fx.hero, 7, [1, 4, 1, 1]);
    let root = PitRoot {
        owner: fx.hero,
        target: fx.hero,
        until: fx.world.tick + 10_000,
    };
    fx.world.underlord.pit_roots = vec![root; MAX_PIT_ROOTS];
    let at = fx.pos(fx.foe);
    fx.cast_hero_projected(AbilityId::PIT_OF_MALICE, Target::Pos(at));
    fx.step(60);
    assert!(!fx.world.underlord.pits.is_empty(), "the pit is open");
    assert_eq!(fx.world.underlord.pit_roots.len(), MAX_PIT_ROOTS);
    assert!(!fx.has_effect(fx.foe, EffectId::PIT_OF_MALICE_ROOT));

    fx.world.underlord.pit_roots.clear();
    fx.step(2);
    assert_eq!(fx.world.underlord.pit_roots.len(), 1);
    assert!(fx.has_effect(fx.foe, EffectId::PIT_OF_MALICE_ROOT));
}

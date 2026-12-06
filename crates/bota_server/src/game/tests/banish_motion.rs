//! Regression tests for AR-4: unified `out_of_world` banish state, Cyclone dispellability +
//! wire `ForcedView` height arc, breakable `PounceLeash`, and forced-motion interruption for
//! `Pounce` and `CrystalCloneHop`.

use bota_core::{ModifierKind, item_def, rules};
use bota_proto::{
    AbilityId, Angle, EffectId, Fixed, ForcedPhase, HeroId, Inflictor, ItemId, Order, SlotId,
    Target, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_shard};
use crate::game::{ItemStack, Modifier, UnitOrder, wire_id};

fn give_item(fx: &mut HeroTestFixture, unit: crate::game::Entity, item: ItemId) -> usize {
    let slot_id = fx.world.owner.get(unit).copied().unwrap_or(SlotId(0));
    let def = item_def(item).expect("item registered");
    let stack = ItemStack::granted(item, slot_id, fx.world.tick, def.charges);
    let bag = fx.world.inventory.get_mut(unit).expect("inventory");
    let slot = bag
        .slots
        .iter()
        .take(rules::INVENTORY_SLOTS)
        .position(Option::is_none)
        .expect("free inventory slot");
    bag.slots[slot] = Some(stack);
    fx.world.ensure_stats(unit);
    slot
}

#[test]
fn manta_phase_sets_out_of_world_hides_from_enemies_and_breaks_taunt() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 150);
    fx.world.all_vision = false;
    let (hero, foe) = (fx.hero, fx.foe);
    let slot = give_item(&mut fx, hero, ItemId::MANTA);
    fx.world.mana.get_mut(hero).expect("mana").mana = Fixed::from_int(500);
    fx.world.refresh_stats();
    fx.world.refresh_sight();

    assert!(
        fx.world.can_see_of(foe, hero),
        "enemy sees hero before Manta split"
    );

    // Hero taunts foe, then activates Manta Style.
    fx.world.apply_taunt(
        hero,
        foe,
        Inflictor::Ability(AbilityId::BERSERKERS_CALL),
        EffectId::BERSERKERS_CALL,
        90,
    );
    assert!(fx.world.taunted(foe), "foe is taunted before Manta");

    let mut events = Vec::new();
    assert!(fx.world.use_item(hero, slot, Target::None, &mut events));
    fx.world.refresh_sight();

    let st = fx.world.stats.get(hero).expect("stats");
    assert!(fx.world.is_out_of_world(hero));
    assert!(
        st.out_of_world && st.invulnerable && st.hides && st.true_sight_immune && st.phased,
        "MantaPhase must set full out_of_world banish flags"
    );
    assert!(
        !fx.world.can_see_of(foe, hero),
        "hero must be hidden from enemies during Manta 3-tick split"
    );
    assert!(
        fx.world.is_spell_blocked(hero, true),
        "banished hero must be untargetable during Manta split"
    );
    assert!(
        !fx.world.taunted(foe),
        "Manta banish must immediately break active taunt"
    );

    fx.step(1);
    assert!(
        !fx.has_modifier(foe, |m| matches!(m.kind, ModifierKind::Taunted { .. })),
        "Taunted modifier must be cleaned up when taunter enters MantaPhase"
    );
}

#[test]
fn tricks_of_the_trade_sets_out_of_world_breaks_taunt_and_completes_channel() {
    let mut fx = HeroTestFixture::new(HeroId::RIKI, 150);
    fx.set_level_and_skills(fx.hero, 7, [1, 1, 4, 1]);
    fx.world.mana.get_mut(fx.hero).expect("mana").mana = Fixed::from_int(500);
    fx.world.refresh_stats();

    fx.world.apply_taunt(
        fx.hero,
        fx.foe,
        Inflictor::Ability(AbilityId::BERSERKERS_CALL),
        EffectId::BERSERKERS_CALL,
        90,
    );
    assert!(fx.world.taunted(fx.foe));

    let hp_before = fx.hp(fx.foe);
    fx.cast(0, 2, Target::Pos(fx.mid));
    fx.step(10);

    assert!(
        fx.wears(fx.hero, ModifierKind::TricksOfTheTradePhase),
        "Riki must remain in TricksOfTheTradePhase during channel"
    );
    assert!(
        fx.world.is_out_of_world(fx.hero),
        "TricksOfTheTradePhase must set out_of_world"
    );
    assert!(
        !fx.has_modifier(fx.foe, |m| matches!(m.kind, ModifierKind::Taunted { .. })),
        "TricksOfTheTradePhase must clear Taunted on foe"
    );

    // Let the channel run to completion and verify attacks landed.
    fx.step(60);
    assert!(
        !fx.wears(fx.hero, ModifierKind::TricksOfTheTradePhase),
        "TricksOfTheTradePhase ends cleanly after channel completes"
    );
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Riki's Tricks channel must NOT be cancelled by run_action and must damage foe"
    );
}

#[test]
fn cyclone_projects_forced_view_height_and_is_dispellable_by_enemy_nullifier() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 300);
    let (hero, foe) = (fx.hero, fx.foe);
    let nullifier_id = bota_core::ITEMS
        .iter()
        .find(|d| d.key == "item_nullifier")
        .expect("item_nullifier")
        .id;
    let nullifier_slot = give_item(&mut fx, hero, nullifier_id);
    let euls_slot = give_item(&mut fx, foe, ItemId::CYCLONE);
    fx.world.mana.get_mut(hero).expect("mana").mana = Fixed::from_int(1000);
    fx.world.mana.get_mut(foe).expect("mana").mana = Fixed::from_int(1000);
    fx.world.refresh_stats();

    // Foe self-casts Eul's Scepter (2.5s = 75 ticks).
    let mut events = Vec::new();
    assert!(fx.world.use_item(foe, euls_slot, Target::None, &mut events));
    fx.step(5);

    assert!(fx.world.is_cycloned(foe));
    assert!(fx.world.stats.get(foe).expect("stats").invulnerable);
    assert!(
        fx.world.is_spell_blocked(foe, false),
        "normal non-dispelling spells must still be blocked by Cyclone invulnerability"
    );

    // Wire projection must expose non-zero Airborne ForcedView height while Cycloned.
    let view = fx.world.view_full();
    let foe_view = view
        .units
        .iter()
        .find(|u| u.id == wire_id(foe))
        .expect("foe in snapshot");
    let forced = foe_view
        .forced
        .expect("Cycloned unit must project ForcedView");
    assert_eq!(forced.phase, ForcedPhase::Airborne);
    assert!(
        forced.height > Fixed::ZERO,
        "Cyclone ForcedView height must be positive (got {:?})",
        forced.height
    );

    // New enemy Nullifier cast must NOT acquire an already-airborne self-Cyclone (7.42a);
    // an already-launched Nullifier missile or existing Nullify still strips Cyclone.
    assert!(!fx.world.use_item(
        hero,
        nullifier_slot,
        Target::Unit(wire_id(foe)),
        &mut events
    ));
    assert_in_flight_nullifier_and_wind_waker_dispel(&mut fx, hero, foe, nullifier_slot, euls_slot);
}

fn assert_in_flight_nullifier_and_wind_waker_dispel(
    fx: &mut HeroTestFixture,
    hero: crate::game::Entity,
    foe: crate::game::Entity,
    nullifier_slot: usize,
    euls_slot: usize,
) {
    let mut events = Vec::new();
    fx.step(75);
    assert!(!fx.world.is_cycloned(foe));
    super::support::clear_item_cooldown(&mut fx.world, foe, euls_slot);
    assert!(fx.world.use_item(
        hero,
        nullifier_slot,
        Target::Unit(wire_id(foe)),
        &mut events
    ));
    fx.step(1);
    assert!(fx.world.use_item(foe, euls_slot, Target::None, &mut events));
    assert!(fx.world.is_cycloned(foe));
    fx.step(15);
    assert!(!fx.world.is_cycloned(foe));
    assert!(!fx.world.stats.get(foe).expect("stats").invulnerable);
    let after_view = fx.world.view_full();
    let after_foe = after_view
        .units
        .iter()
        .find(|u| u.id == wire_id(foe))
        .expect("foe");
    assert!(after_foe.forced.is_none());

    let ww_slot = give_item(fx, foe, ItemId::WIND_WAKER);
    super::support::clear_item_cooldown(&mut fx.world, foe, ww_slot);
    fx.world.mana.get_mut(foe).expect("mana").mana = Fixed::from_int(500);
    assert!(fx.world.use_item(foe, ww_slot, Target::None, &mut events));
    assert!(fx.world.is_cycloned(foe));
    assert!(fx.world.dispel_enemy(foe));
    assert!(!fx.world.is_cycloned(foe));
    assert!(!fx.world.stats.get(foe).expect("stats").invulnerable);
}

#[test]
fn slark_pounce_leash_clamps_normal_walk_but_breaks_on_cross_map_displacement() {
    let mut fx = HeroTestFixture::new(HeroId::SLARK, 200);
    fx.set_level_and_skills(fx.hero, 7, [1, 4, 1, 0]);
    fx.world.transform.get_mut(fx.hero).expect("t").facing = Angle::default();
    let anchor = fx.world.pos(fx.foe).expect("foe pos");
    let leash = crate::game::SlarkState::pounce_leash_mod(anchor);
    fx.world
        .apply_ability_mod(fx.foe, leash, Some(fx.hero), AbilityId::POUNCE, Some(120));
    fx.world.ensure_stats(fx.foe);

    // Normal walking away from the anchor must clamp at leash_radius (400u) and keep the leash.
    let walk_dest = anchor + Vec2::from_ints(1500, 0);
    fx.order(
        1,
        Order::Move {
            target: Target::Pos(walk_dest),
        },
    );
    fx.step(45);
    let clamped_pos = fx.world.pos(fx.foe).expect("pos");
    assert!(
        clamped_pos.within(anchor, rules::units(rules::POUNCE_LEASH_RADIUS + 2)),
        "normal walk must stay clamped at leash_radius (anchor={anchor:?}, pos={clamped_pos:?})"
    );
    assert!(
        fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::PounceLeash { .. }
        )),
        "normal walk at perimeter must keep PounceLeash active"
    );

    // Cross-map displacement (e.g., finishing an already-channeling TP to fountain 7,000u away)
    // must BREAK the leash cleanly instead of rubber-banding the hero back across the map!
    let fountain_pos = Vec2::from_ints(2000, 2000);
    fx.world.set_order(fx.foe, UnitOrder::Stand);
    fx.world.transform.get_mut(fx.foe).expect("t").pos = fountain_pos;
    fx.step(1);

    assert!(
        !fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::PounceLeash { .. }
        )),
        "displacing beyond leash_radius + 100u must break PounceLeash cleanly"
    );
    let final_pos = fx.world.pos(fx.foe).expect("pos");
    assert!(
        final_pos.within(fountain_pos, Fixed::from_int(50)),
        "hero must stay at fountain destination without rubber-banding (got {final_pos:?})"
    );
}

#[test]
fn stun_and_meat_hook_interrupt_pounce_leap_and_crystal_clone_hop() {
    // 1. Stun interrupts Slark Pounce leap and clears ForcedView.
    let mut fx = HeroTestFixture::new(HeroId::SLARK, 1500);
    fx.set_level_and_skills(fx.hero, 7, [1, 4, 1, 0]);
    fx.world.transform.get_mut(fx.hero).expect("t").facing = Angle::default();
    assert!(fx.world.cast_pounce(fx.hero, 3).is_some());
    fx.step(2);
    assert!(
        fx.has_modifier(fx.hero, |m| matches!(m.kind, ModifierKind::Pounce { .. })),
        "Slark is mid-Pounce"
    );
    let pounce_view = fx.world.view_full();
    let slark_forced = pounce_view
        .units
        .iter()
        .find(|u| u.id == wire_id(fx.hero))
        .and_then(|u| u.forced)
        .expect("Pounce must project ForcedView");
    assert_eq!(slark_forced.ability, AbilityId::POUNCE);
    assert_eq!(slark_forced.phase, ForcedPhase::Airborne);
    assert!(slark_forced.height > Fixed::ZERO);

    let pos_at_stun = fx.world.pos(fx.hero).expect("pos");
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Stunned, Some(fx.foe), None, Some(30)),
    );
    fx.step(5);
    assert!(
        !fx.has_modifier(fx.hero, |m| matches!(m.kind, ModifierKind::Pounce { .. })),
        "Stun must interrupt Slark Pounce leap"
    );
    assert_eq!(
        fx.world.pos(fx.hero).expect("pos"),
        pos_at_stun,
        "stunned Slark must stop moving immediately"
    );

    // 2. Stun interrupts Crystal Maiden CrystalCloneHop and clears ForcedView.
    let mut cm_fx = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 1500);
    cm_fx.set_level_and_skills(cm_fx.hero, 12, [4, 4, 1, 2]);
    grant_shard(&mut cm_fx.world, cm_fx.hero);
    let aim = cm_fx.mid + Vec2::from_ints(500, 0);
    assert!(cm_fx.world.cast_crystal_clone(cm_fx.hero, Target::Pos(aim)));
    cm_fx.step(1);
    assert!(
        !cm_fx.world.crystal_maiden.clone_hops.is_empty(),
        "CM is mid-CrystalCloneHop"
    );
    let cm_view = cm_fx.world.view_full();
    let cm_forced = cm_view
        .units
        .iter()
        .find(|u| u.id == wire_id(cm_fx.hero))
        .and_then(|u| u.forced)
        .expect("CrystalCloneHop must project ForcedView");
    assert_eq!(cm_forced.ability, AbilityId::CRYSTAL_CLONE);
    assert_eq!(cm_forced.phase, ForcedPhase::Airborne);
    assert!(cm_forced.height > Fixed::ZERO);

    let cm_pos_at_stun = cm_fx.world.pos(cm_fx.hero).expect("pos");
    cm_fx.world.put_modifier(
        cm_fx.hero,
        Modifier::new(ModifierKind::Stunned, Some(cm_fx.foe), None, Some(30)),
    );
    cm_fx.step(5);
    assert!(
        cm_fx.world.crystal_maiden.clone_hops.is_empty(),
        "Stun must interrupt CrystalCloneHop"
    );
    let cm_after = cm_fx.world.pos(cm_fx.hero).expect("pos");
    // Hull separation from the statue at `cm_fx.mid` may ease CM out to ~48u,
    // well short of the 275u hop destination.
    assert!(
        cm_after.x - cm_pos_at_stun.x < Fixed::from_int(30),
        "stunned CM must stop sliding immediately (at_stun={cm_pos_at_stun:?}, after={cm_after:?})"
    );

    // 3. Meat Hook interrupts Slark Pounce leap and pulls Slark toward Pudge.
    let mut hook_fx = HeroTestFixture::new(HeroId::SLARK, 400);
    hook_fx.set_level_and_skills(hook_fx.hero, 7, [1, 4, 1, 0]);
    hook_fx.set_level_and_skills(hook_fx.foe, 7, [4, 1, 1, 1]);
    hook_fx.world.mana.get_mut(hook_fx.foe).expect("mana").mana = Fixed::from_int(500);
    hook_fx.world.refresh_stats();
    // Face Slark perpendicular (north) while Pudge hooks west straight at Slark.
    hook_fx
        .world
        .transform
        .get_mut(hook_fx.hero)
        .expect("t")
        .facing = Angle { brads: 16384 };
    hook_fx.cast(1, 0, Target::Pos(hook_fx.mid));
    hook_fx.step(9); // wait Pudge hook cast point (0.3s = 9 ticks)
    assert!(hook_fx.world.cast_pounce(hook_fx.hero, 3).is_some());
    hook_fx.step(12);
    assert!(
        !hook_fx.has_modifier(hook_fx.hero, |m| matches!(
            m.kind,
            ModifierKind::Pounce { .. }
        )),
        "Meat Hook must interrupt active Pounce leap"
    );
}

fn test_push(
    source: crate::game::Entity,
    from: Vec2,
    inflictor: Inflictor,
    kind: crate::game::PushKind,
    phase: crate::game::PushPhase,
    aim_dx: i32,
) -> crate::game::Push {
    crate::game::Push {
        source,
        inflictor,
        team: bota_proto::Team::Dire,
        aim: from + Vec2::from_ints(aim_dx, 0),
        speed: Fixed::from_int(1200),
        clear: from,
        effect: None,
        kind,
        phase,
    }
}

#[test]
fn forced_motion_priority_arbitrates_displacement_and_keeps_channels() {
    use crate::game::{Push, PushKind, PushPhase};

    let mut fx = HeroTestFixture::new(HeroId::BANE, 400);
    let (hero, foe) = (fx.hero, fx.foe);
    fx.set_level_and_skills(hero, 6, [1, 1, 1, 1, 1]);
    let from = fx.pos(hero);
    let med = test_push(
        foe,
        from,
        Inflictor::Item(ItemId::FORCE_STAFF),
        PushKind::Displace,
        PushPhase::Ground,
        600,
    );
    let low = test_push(
        foe,
        from,
        Inflictor::Ability(AbilityId::DEAFENING_BLAST),
        PushKind::Carry,
        PushPhase::Ground,
        -300,
    );
    assert!(fx.world.start_forced_motion(hero, med));
    assert!(!fx.world.start_forced_motion(hero, low));
    let med2 = Push {
        aim: from + Vec2::from_ints(-600, 0),
        ..med
    };
    assert!(fx.world.start_forced_motion(hero, med2));
    assert_eq!(fx.world.push.get(hero).expect("push").aim, med2.aim);
    let arc = PushPhase::Arc {
        from,
        started: fx.world.tick,
        duration: 10,
        height: 250,
        tree_radius: 0,
        landing: None,
    };
    let high = test_push(
        foe,
        from,
        Inflictor::Ability(AbilityId::MARCI_DISPOSE),
        PushKind::Carry,
        arc,
        300,
    );
    assert!(fx.world.start_forced_motion(hero, high));
    assert_eq!(
        fx.world.push.get(hero).expect("push").inflictor,
        Inflictor::Ability(AbilityId::MARCI_DISPOSE)
    );
    fx.world.push.remove(hero);

    fx.cast_hero_projected(AbilityId::FIENDS_GRIP, Target::Unit(wire_id(foe)));
    fx.step(12);
    assert!(fx.world.is_channelling(hero));
    assert!(fx.world.start_forced_motion(hero, med));
    fx.step(2);
    assert!(fx.world.is_channelling(hero));
}

#[test]
fn silence_interrupts_relocate_delay_but_not_fiends_grip_channel() {
    let silence = ModifierKind::StatMod {
        effect: EffectId::SILENCED,
        stackable: false,
        delta: bota_core::StatDelta::ZERO,
        flags: bota_core::ModFlags::SILENCED,
    };

    let mut bane = HeroTestFixture::new(HeroId::BANE, 400);
    bane.set_level_and_skills(bane.hero, 6, [1, 1, 1, 1, 1]);
    bane.cast_hero_projected(AbilityId::FIENDS_GRIP, Target::Unit(wire_id(bane.foe)));
    bane.step(12);
    assert!(bane.world.is_channelling(bane.hero));
    bane.world.put_modifier(
        bane.hero,
        Modifier::new(silence, Some(bane.foe), None, Some(60)),
    );
    bane.step(4);
    assert!(
        !bane.world.is_channelling(bane.hero),
        "Dota 7.42a: silence interrupts Fiend's Grip channel"
    );

    let mut io = HeroTestFixture::new(HeroId::WISP, 1500);
    io.set_level_and_skills(io.hero, 6, [0, 0, 0, 0, 0, 1, 0, 1]);
    let origin = io.pos(io.hero);
    let dest = origin + Vec2::from_ints(1200, 0);
    io.cast_hero_projected(AbilityId::WISP_RELOCATE, Target::Pos(dest));
    io.step(5);
    assert!(!io.world.wisp.relocates.is_empty());
    // Dota 7.42a: silence does not cancel the countdown immediately, but blocks teleport completion
    // if still active when the delay finishes.
    io.world.put_modifier(
        io.hero,
        Modifier::new(silence, Some(io.foe), None, Some(150)),
    );
    io.step(2);
    assert!(!io.world.wisp.relocates.is_empty());
    io.step(115);
    assert!(io.world.wisp.relocates.is_empty());
    assert_eq!(io.pos(io.hero), origin);
}

#[test]
fn replacing_active_ability_channel_via_use_item_runs_generic_finish_channel() {
    let mut bane = HeroTestFixture::new(HeroId::BANE, 400);
    bane.set_level_and_skills(bane.hero, 6, [1, 1, 1, 1, 1]);
    let hammer =
        crate::game::ItemStack::bought(ItemId::METEOR_HAMMER, SlotId(0), bane.world.tick).unwrap();
    bane.world
        .inventory
        .get_mut(bane.hero)
        .unwrap()
        .receive(hammer);
    bane.world.fill_pools(bane.hero);
    bane.cast_hero_projected(AbilityId::FIENDS_GRIP, Target::Unit(wire_id(bane.foe)));
    bane.step(12);
    assert!(bane.world.is_channelling(bane.hero));
    assert!(bane.has_effect(bane.foe, EffectId::BANE_FIENDS_GRIP));

    let aim = bane.mid;
    assert!(
        bane.world
            .use_item(bane.hero, 0, Target::Pos(aim), &mut Vec::new())
    );
    assert!(bane.world.is_channelling(bane.hero));
    assert!(
        bane.world.bane.grips.is_empty(),
        "replacing Fiend's Grip with a channeled item must finish the prior channel cleanly"
    );
    assert!(!bane.has_effect(bane.foe, EffectId::BANE_FIENDS_GRIP));
}

#[test]
fn astral_banish_preserves_gem_sight_and_radiance_aura() {
    let mut od = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 250);
    od.world.all_vision = false;
    let od_hero = od.hero;
    od.set_level_and_skills(od_hero, 6, [1, 4, 1, 1]);
    give_item(&mut od, od_hero, ItemId::GEM_OF_TRUE_SIGHT);
    give_item(
        &mut od,
        od_hero,
        bota_core::item_by_key("item_radiance").expect("item_radiance"),
    );
    od.world.put_modifier(
        od.foe,
        Modifier::new(
            ModifierKind::RuneInvisibility,
            Some(od.foe),
            None,
            Some(300),
        ),
    );
    for held in &mut od.world.modifiers.get_mut(od.foe).expect("mods").0 {
        if held.kind == ModifierKind::RuneInvisibility {
            held.ticks_left = Some(300 - bota_core::INVISIBILITY_FADE_TICKS);
        }
    }
    od.world.settle();
    let foe_hp = od.hp(od.foe);
    assert!(od.world.begin_ability(
        od_hero,
        bota_proto::AbilitySlot(1),
        Target::Unit(wire_id(od_hero))
    ));
    od.step(35);
    assert!(od.world.is_out_of_world(od_hero));
    assert!(!od.world.action_allows_teleport(od_hero));
    assert!(od.world.can_see(bota_proto::Team::Radiant, od.foe));
    assert!(od.hp(od.foe) < foe_hp);
}

#[test]
fn grappling_claw_tree_rejection_spends_nothing() {
    use crate::game::{PushKind, PushPhase};

    let mut fx = HeroTestFixture::new(HeroId::KEZ, 600);
    fx.set_level_and_skills(fx.hero, 7, [1, 4, 4, 1]);
    let tree_pos = fx.mid + Vec2::from_ints(0, 350);
    fx.world.trees.plant(tree_pos, fx.world.tick + 600);
    fx.world.lay_passability();
    fx.step(1);
    let arc = PushPhase::Arc {
        from: fx.pos(fx.hero),
        started: fx.world.tick,
        duration: 20,
        height: 250,
        tree_radius: 0,
        landing: None,
    };
    let high = test_push(
        fx.foe,
        fx.pos(fx.hero),
        Inflictor::Ability(AbilityId::MARCI_DISPOSE),
        PushKind::Carry,
        arc,
        300,
    );
    assert!(fx.world.start_forced_motion(fx.hero, high));
    let mana_before = fx.world.mana.get(fx.hero).expect("mana").mana;
    let slot = fx.projected_slot(AbilityId::GRAPPLING_CLAW);
    assert!(
        !fx.world.begin_ability(fx.hero, slot, Target::Pos(tree_pos)),
        "tree Grappling Claw rejected by higher-priority motion must return false"
    );
    assert_eq!(fx.world.mana.get(fx.hero).expect("mana").mana, mana_before);
    assert_eq!(
        fx.world.abilities.get(fx.hero).expect("book").slots[1].cooldown,
        0
    );
}

#[test]
fn grappling_claw_waits_for_a_standing_tree_before_pulling() {
    for fell_during_flight in [false, true] {
        let mut fx = HeroTestFixture::new(HeroId::KEZ, 600);
        fx.set_level_and_skills(fx.hero, 7, [1, 4, 4, 1]);
        let tree_pos = fx.mid + Vec2::from_ints(0, 350);
        fx.world.trees.plant(tree_pos, fx.world.tick + 600);
        fx.world.lay_passability();
        fx.step(1);
        let tree = fx.world.trees.nearest(tree_pos, Fixed::ZERO).expect("tree");
        let slot = fx.projected_slot(AbilityId::GRAPPLING_CLAW);
        assert!(fx.world.begin_ability(fx.hero, slot, Target::Pos(tree_pos)));
        assert!(!fx.world.push.contains(fx.hero), "the claw is still flying");
        if fell_during_flight {
            fx.world.fell_tree(tree, fx.foe);
            fx.world.trees.plant(tree_pos, fx.world.tick + 600);
        }
        for _ in 0..5 {
            fx.world.tick_ground_waves();
        }
        assert_eq!(fx.world.push.contains(fx.hero), !fell_during_flight);
    }
}

#[test]
fn grappling_claw_unit_pull_is_arbitrated_and_cancels_on_banish() {
    use crate::game::{PushKind, PushPhase};

    let mut fx = HeroTestFixture::new(HeroId::KEZ, 600);
    fx.set_level_and_skills(fx.hero, 7, [1, 4, 4, 1]);
    fx.step(1);
    let slot = fx.projected_slot(AbilityId::GRAPPLING_CLAW);
    assert!(
        fx.world
            .begin_ability(fx.hero, slot, Target::Unit(wire_id(fx.foe)))
    );
    for _ in 0..10 {
        if fx.world.push.contains(fx.hero) {
            break;
        }
        fx.step(1);
    }
    assert!(!fx.world.kez.grapples.is_empty() && fx.world.push.contains(fx.hero));
    let force = test_push(
        fx.foe,
        fx.pos(fx.hero),
        Inflictor::Item(ItemId::FORCE_STAFF),
        PushKind::Displace,
        PushPhase::Ground,
        -600,
    );
    assert!(fx.world.start_forced_motion(fx.hero, force));
    assert!(
        fx.world.kez.grapples.is_empty(),
        "Force Staff arbitration must cancel active unit Grappling Claw pull"
    );

    fx.world.push.remove(fx.hero);
    fx.world.abilities.get_mut(fx.hero).expect("book").slots[1].cooldown = 0;
    assert!(
        fx.world
            .begin_ability(fx.hero, slot, Target::Unit(wire_id(fx.foe)))
    );
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(ModifierKind::MantaPhase, Some(fx.foe), None, Some(20)),
    );
    fx.step(2);
    assert!(
        fx.world.kez.grapples.is_empty() && !fx.world.push.contains(fx.hero),
        "banishing Grappling Claw target must cancel the pull immediately"
    );
}

fn setup_blocked_kez_grapple() -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::KEZ, 550);
    fx.set_level_and_skills(fx.hero, 7, [1, 4, 4, 1]);
    let origin = fx.pos(fx.hero);
    let mut grid = bota_core::CellGrid::open();
    for x in (origin.x.to_int() + 140..=origin.x.to_int() + 400).step_by(32) {
        for y in (origin.y.to_int() - 256..=origin.y.to_int() + 256).step_by(32) {
            if let Some((cx, cy)) = bota_core::CellGrid::cell_of(Vec2::from_ints(x, y)) {
                grid.close_cell(cx, cy);
            }
        }
    }
    fx.world.clearance = crate::game::Clearance::from_cells(grid.clone());
    fx.world.tree_clearance = crate::game::Clearance::from_cells(grid);
    assert!(fx.world.landing_clear(fx.hero, fx.pos(fx.hero)));
    assert!(fx.world.landing_clear(fx.foe, fx.pos(fx.foe)));

    let slot = fx.projected_slot(AbilityId::GRAPPLING_CLAW);
    assert!(
        fx.world
            .begin_ability(fx.hero, slot, Target::Unit(wire_id(fx.foe)))
    );
    for _ in 0..8 {
        fx.step(1);
        if !fx.world.landing_clear(fx.hero, fx.pos(fx.hero)) {
            break;
        }
    }
    assert!(
        !fx.world.landing_clear(fx.hero, fx.pos(fx.hero)),
        "Kez must be mid-pull over blocked terrain"
    );
    fx
}

#[test]
fn grappling_claw_cancel_over_blocked_terrain_lands_kez_safely() {
    let mut fx = setup_blocked_kez_grapple();
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(ModifierKind::MantaPhase, Some(fx.foe), None, Some(20)),
    );
    fx.step(2);
    assert!(fx.world.kez.grapples.is_empty() && !fx.world.push.contains(fx.hero));
    assert!(
        fx.world.landing_clear(fx.hero, fx.pos(fx.hero)),
        "cancelling Grappling Claw over blocked terrain must land Kez on valid ground"
    );
}

#[test]
fn grappling_claw_direct_cancel_and_replacement_over_blocked_terrain_land_safely() {
    use crate::game::{PushKind, PushPhase};

    let mut fx = setup_blocked_kez_grapple();
    fx.world.cancel_displaced_motion(fx.hero);
    fx.step(1);
    assert!(fx.world.item_wave_c.grapple_pulls.is_empty());
    assert!(!fx.world.push.contains(fx.hero));
    assert!(
        fx.world.landing_clear(fx.hero, fx.pos(fx.hero)),
        "direct cancel_displaced_motion over blocked cells must not strand Kez"
    );

    let mut fx2 = setup_blocked_kez_grapple();
    let blocked_pos = fx2.pos(fx2.hero);
    let replacement = test_push(
        fx2.foe,
        blocked_pos,
        Inflictor::Item(ItemId::FORCE_STAFF),
        PushKind::Displace,
        PushPhase::Ground,
        0,
    );
    assert!(fx2.world.start_forced_motion(fx2.hero, replacement));
    let installed = fx2.world.push.get(fx2.hero).copied().expect("installed");
    assert!(
        fx2.world.landing_clear(fx2.hero, installed.clear),
        "replacement forced motion must preserve prior clear-ground fallback"
    );
    fx2.step(2);
    assert!(
        fx2.world.landing_clear(fx2.hero, fx2.pos(fx2.hero)),
        "replacement forced motion finishing over blocked cells must land Kez clearly"
    );
}

#[test]
fn allied_scepter_supernova_on_mid_pull_kez_clears_grapple_and_lands_safely() {
    let mut fx = setup_blocked_kez_grapple();
    let phoenix = fx.spawn_seated(2, bota_proto::Team::Radiant, HeroId::PHOENIX, (-200, 0));
    fx.set_level_and_skills(phoenix, 6, []);
    let nova_idx = fx
        .world
        .abilities
        .get(phoenix)
        .and_then(|b| b.slots.iter().position(|s| s.id == AbilityId::SUPERNOVA))
        .expect("Supernova slot");
    fx.world.abilities.get_mut(phoenix).expect("book").slots[nova_idx].level = 1;
    super::hero_harness::grant_scepter(&mut fx.world, phoenix);
    fx.world.mana.get_mut(phoenix).expect("mana").mana = Fixed::from_int(500);
    fx.world.refresh_stats();

    let nova_slot = bota_proto::AbilitySlot(nova_idx as u8);
    assert!(
        fx.world
            .begin_ability(phoenix, nova_slot, Target::Unit(wire_id(fx.hero))),
        "Scepter Phoenix must cast Supernova on mid-pull allied Kez"
    );
    assert!(fx.world.is_supernova_passenger(fx.hero));
    assert!(
        fx.world.item_wave_c.grapple_pulls.is_empty() && fx.world.kez.grapples.is_empty(),
        "Supernova passenger handoff must immediately clear active Grappling Claw state"
    );
    fx.step(1);
    assert!(fx.world.is_supernova_passenger(fx.hero));
    assert!(fx.world.item_wave_c.grapple_pulls.is_empty() && fx.world.kez.grapples.is_empty());
    fx.step(200);
    assert!(!fx.world.is_supernova_passenger(fx.hero));
    assert!(
        fx.world.landing_clear(fx.hero, fx.pos(fx.hero)),
        "Kez must land on clear ground after Supernova finishes"
    );
}

#[test]
fn free_pathing_fallback_never_writes_blocked_fountain_point() {
    use bota_core::{ModFlags, StatDelta};

    let mut fx = HeroTestFixture::new(HeroId::WINTER_WYVERN, 600);
    let mut blocked = bota_core::CellGrid::open();
    for cy in 0..rules::GRID_CELLS {
        for cx in 0..rules::GRID_CELLS {
            blocked.close_cell(cx, cy);
        }
    }
    fx.world.clearance = crate::game::Clearance::from_cells(blocked.clone());
    fx.world.tree_clearance = crate::game::Clearance::from_cells(blocked);
    let start = fx.pos(fx.hero);
    fx.world.set_order(fx.hero, UnitOrder::Stand);
    let home = bota_core::fountain_landing_aim(fx.world.map, bota_proto::Team::Radiant);
    assert!(!fx.world.landing_clear(fx.hero, home));

    fx.world.put_modifier(
        fx.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::ARCTIC_BURN_FLIGHT,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::FLIES,
            },
            Some(fx.hero),
            None,
            Some(30),
        ),
    );
    fx.world.refresh_stats();
    fx.step(1);
    fx.world
        .remove_modifiers_where(fx.hero, crate::game::RemovalReason::Expired, |m| {
            m.kind.effect_id() == EffectId::ARCTIC_BURN_FLIGHT
        });
    fx.step(1);
    assert_ne!(
        fx.pos(fx.hero),
        home,
        "free-pathing fallback must never write a blocked fountain coordinate"
    );
    assert_eq!(
        fx.pos(fx.hero),
        start,
        "when every landing candidate is blocked, unit keeps its position with pending settlement"
    );
}

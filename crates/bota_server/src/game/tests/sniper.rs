//! End-to-end tests for Hero #8: Sniper (`npc_dota_hero_sniper`, Dota 7.42).

use bota_core::{ModifierKind, Talent, rules};
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, Order, SlotId, Target, Team, Vec2,
};

use crate::game::tests::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, grant_talent, stats_of,
};
use crate::game::{Command, Entity, Event, Modifier, TrackingPayload, TrackingProjectile, wire_id};

const SLOT_Q: u8 = 0;
const SLOT_E: u8 = 2;
const SLOT_D: u8 = 3;
const SLOT_R: u8 = 4;

/// Steps `ticks` and returns every event they told.
fn step_events(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Both seats stand still for one tick, so that neither unit walks back once its knockback ends.
fn stand_still(f: &mut HeroTestFixture, seats: [u8; 2]) -> Vec<Event> {
    let orders: Vec<Command> = seats
        .into_iter()
        .map(|slot| Command {
            slot: SlotId(slot),
            unit: None,
            order: Order::Move {
                target: Target::None,
            },
            queue: false,
            seq: 0,
        })
        .collect();
    f.world.advance_trusted(&orders)
}

/// The health `target` lost to each blow among `events`, in the order they fell.
fn blows_on(events: &[Event], target: Entity) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target: hit,
                amount,
                ..
            } if hit == wire_id(target) => Some(amount),
            _ => None,
        })
        .collect()
}

fn set_sniper_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    f.set_level_and_skills(f.hero, hero_level, [q, w, e, 0, r]);
}

#[test]
fn shrapnel_requires_cast_range_at_release() {
    use super::hero_harness::HeroTestFixture;
    use bota_proto::{AbilityId, AbilitySlot, HeroId, Target, Vec2};

    let mut f = HeroTestFixture::new(HeroId::SNIPER, 1600);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    let slot = book
        .slots
        .iter()
        .position(|held| held.id == AbilityId::SHRAPNEL)
        .unwrap();
    book.slots[slot].level = 1;
    let slot = AbilitySlot(slot as u8);
    let mana = f.world.mana.get(f.hero).unwrap().mana;
    let aim = |distance| Target::Pos(f.mid + Vec2::from_ints(distance, 0));
    assert!(!f.world.begin_ability(f.hero, slot, aim(4000)));
    assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
    assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
    assert!(f.world.begin_ability(f.hero, slot, aim(300)));
}

#[test]
fn concussive_grenade_requires_cast_range_at_release() {
    use super::hero_harness::HeroTestFixture;
    use bota_proto::{AbilityId, AbilitySlot, HeroId, Target, Vec2};

    let mut f = HeroTestFixture::new(HeroId::SNIPER, 1600);
    super::hero_harness::purchase_shard(&mut f.world, f.hero);
    f.step(1);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    let slot = book
        .slots
        .iter()
        .position(|held| held.id == AbilityId::CONCUSSIVE_GRENADE)
        .unwrap();
    assert_eq!(book.slots[slot].level, 1);
    let slot = AbilitySlot(slot as u8);
    let mana = f.world.mana.get(f.hero).unwrap().mana;
    let aim = |distance| Target::Pos(f.mid + Vec2::from_ints(distance, 0));
    assert!(!f.world.begin_ability(f.hero, slot, aim(4000)));
    assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
    assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
    assert!(f.world.begin_ability(f.hero, slot, aim(300)));
}

#[test]
fn shrapnel_delay_dot_slow_vision_non_stacking_and_charges() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 600);
    f.world.all_vision = false;
    set_sniper_skills(&mut f, 7, 4, 0, 0, 0);
    let foe_pos = f.mid + Vec2::from_ints(1500, 0);
    f.world.transform.get_mut(f.foe).expect("t").pos = foe_pos;
    // Night-time so Sniper's 1400 night vision does not see the foe at 1500 distance.
    f.world.clock_shift.day = 5 * 60 * rules::TICKS_PER_SECOND;
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(!f.world.shows(Team::Radiant, f.foe));

    let hp_before = f.hp(f.foe);
    let ms_before = stats_of(&f.world, f.foe).move_speed;
    f.cast(0, SLOT_Q, Target::Pos(foe_pos));
    f.step(20);
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::SHRAPNEL),
        Some(2)
    );
    assert_eq!(f.hp(f.foe), hp_before);
    assert!(!f.world.shows(Team::Radiant, f.foe));

    // After 1.2s delay (36 ticks from cast completion): vision, slow, and first DoT tick land.
    let events: Vec<_> = (0..35).flat_map(|_| f.world.step()).collect();
    assert!(f.world.shows(Team::Radiant, f.foe));
    // Rank-four Shrapnel deals 75 Magical per pulse through 27% resistance.
    assert_eq!(blows_on(&events, f.foe), [55]);
    assert!(stats_of(&f.world, f.foe).move_speed < ms_before);
    assert!(f.has_modifier(f.foe, |m| m.kind.effect_id() == EffectId::SHRAPNEL_SLOW));

    // Overlapping second Shrapnel on the same spot does NOT double-damage per second.
    f.cast(0, SLOT_Q, Target::Pos(foe_pos));
    f.step(50);
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::SHRAPNEL),
        Some(1)
    );
    assert_eq!(f.step_hits(30, f.foe), [55]);

    // Third cast empties charges; L25 talent cuts charge restore from 35s to 5s (150 ticks).
    grant_talent(&mut f.world, f.hero, Talent::ShrapnelChargeRestore);
    f.cast(0, SLOT_Q, Target::Pos(foe_pos));
    f.step(12);
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::SHRAPNEL),
        Some(0)
    );
    f.step(155);
    assert!(
        f.world
            .remaining_charges(f.hero, AbilityId::SHRAPNEL)
            .unwrap_or(0)
            >= 1
    );
}

#[test]
fn shrapnel_l20_talent_boosts_damage_and_respects_spell_immunity() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 1200);
    set_sniper_skills(&mut f, 20, 4, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, Talent::ShrapnelDamage);
    let foe_pos = f.world.pos(f.foe).expect("pos");
    f.cast(0, SLOT_Q, Target::Pos(foe_pos));
    f.step(55);
    let lost = (f.max_hp(f.foe) - f.hp(f.foe)).to_int();
    assert!(
        lost >= 68,
        "expected L20 boosted shrapnel tick >= 68, got {lost}"
    );

    // Under 7.33+ Debuff Immunity: Magical damage passes through with +60% MR (reduced),
    // while the slow debuff is suppressed.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(120)),
    );
    f.world.refresh_stats();
    let hp_immune = f.hp(f.foe);
    f.step(60);
    let lost_immune = (hp_immune - f.hp(f.foe)).to_int();
    assert!(
        lost_immune < lost,
        "Debuff Immunity reduces Shrapnel magical damage via +60% MR: immune={lost_immune}, normal={lost}"
    );
}

#[test]
fn headshot_and_take_aim_guaranteed_proc_knockback_break_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 400);
    set_sniper_skills(&mut f, 25, 0, 4, 4, 0);
    assert_eq!(
        stats_of(&f.world, f.hero).attack_range,
        Fixed::from_int(950)
    );
    grant_talent(&mut f.world, f.hero, Talent::TakeAimRange);
    assert_eq!(
        stats_of(&f.world, f.hero).attack_range,
        Fixed::from_int(1000)
    );

    grant_talent(&mut f.world, f.hero, Talent::TakeAimAttackSpeed);
    grant_talent(&mut f.world, f.hero, Talent::TakeAimDuration);
    grant_talent(&mut f.world, f.hero, Talent::HeadshotDamage);
    grant_talent(&mut f.world, f.hero, Talent::HeadshotKnockback);
    let as_before = stats_of(&f.world, f.hero).attack_speed;
    let ms_before = stats_of(&f.world, f.hero).move_speed;
    let vis_before = stats_of(&f.world, f.hero).vision;
    f.cast(0, SLOT_E, Target::None);
    f.step(1);
    let s_active = stats_of(&f.world, f.hero);
    assert_eq!(s_active.attack_range, Fixed::from_int(1300));
    assert_eq!(s_active.vision, vis_before + Fixed::from_int(1250));
    // `slow` 65 would leave 99.75 of Sniper's 285, but no unit goes slower than 100.
    assert_eq!(s_active.move_speed, Fixed::from_int(100));
    assert_eq!(ms_before, Fixed::from_int(285));
    assert_eq!(s_active.attack_speed, as_before + Fixed::from_int(45));

    // Attack foe during Take Aim -> guaranteed Headshot proc + knockback + slow.
    // Root foe so auto-acquire walking does not cancel out the knockback delta.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Rooted, None, None, Some(30)),
    );
    let foe_x_before = f.world.pos(f.foe).expect("pos").x;
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(12);
    assert!(f.has_modifier(f.foe, |m| m.kind.effect_id() == EffectId::HEADSHOT_SLOW));
    let foe_x_after = f.world.pos(f.foe).expect("pos").x;
    // The knockback grows with proximity up to the 50 + 50 (talent) maximum.
    assert!(
        foe_x_after > foe_x_before && foe_x_after <= foe_x_before + Fixed::from_int(100),
        "headshot knockback"
    );

    // Break disables passive Take Aim range (active buff's +300 stays).
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(150)),
    );
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.hero).attack_range,
        Fixed::from_int(550 + 300)
    );
}

#[test]
fn keen_scope_scales_attack_damage_with_distance_and_hero_level() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 200);
    set_sniper_skills(&mut f, 20, 0, 0, 4, 0);
    let close_bonus = f.world.keen_scope_bonus(f.hero, f.foe);
    f.world.transform.get_mut(f.foe).expect("t").pos = f.mid + Vec2::from_ints(900, 0);
    let far_bonus = f.world.keen_scope_bonus(f.hero, f.foe);
    assert_eq!(close_bonus, 5);
    assert_eq!(far_bonus, 22);

    // Percentage scaling: adding Divine Rapier (+350 damage) increases Keen Scope bonus proportionally.
    super::hero_harness::give_item(&mut f.world, f.hero, SlotId(0), bota_proto::ItemId::RAPIER);
    f.world.refresh_stats();
    let far_with_rapier = f.world.keen_scope_bonus(f.hero, f.foe);
    assert!(
        far_with_rapier >= far_bonus + 75,
        "Keen Scope must scale as % of Sniper's attack damage (without={far_bonus}, with_rapier={far_with_rapier})"
    );

    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(f.world.keen_scope_bonus(f.hero, f.foe), 0);
}

#[test]
fn assassinate_windup_reveal_scepter_stun_linkens_and_kill_refresh() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 1800);
    f.world.all_vision = false;
    set_sniper_skills(&mut f, 18, 0, 0, 0, 3);
    grant_talent(&mut f.world, f.hero, Talent::AssassinateDamage);
    f.world.add_fow_viewer(Team::Radiant, f.pos(f.foe), 200, 5);
    f.world.refresh_sight();
    f.cast(0, SLOT_R, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.has_modifier(f.foe, |m| m.kind.effect_id()
        == EffectId::ASSASSINATE_TARGET));
    // Move foe out to 2400 (beyond 1800 vision): crosshair keeps foe revealed.
    f.world.transform.get_mut(f.foe).expect("t").pos = f.mid + Vec2::from_ints(2400, 0);
    f.step(2);
    assert!(f.world.shows(Team::Radiant, f.foe));

    let hp_before = f.hp(f.foe);
    let events: Vec<_> = (0..100).flat_map(|_| f.world.step()).collect();
    assert!(!f.has_modifier(f.foe, |m| m.kind.effect_id()
        == EffectId::ASSASSINATE_TARGET));
    assert!(hp_before - f.hp(f.foe) > Fixed::from_int(500));
    // Rank-three 500 Magical plus the 150 talent through 27% resistance.
    let magical = events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                kind: bota_proto::DamageKind::Magical,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::ASSASSINATE)),
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(magical, [475]);

    // Scepter: 0.5s cast point (15 ticks) + 1.2s stun (36 ticks).
    grant_scepter(&mut f.world, f.hero);
    f.world.abilities.get_mut(f.hero).expect("b").slots[usize::from(SLOT_R)].cooldown = 0;
    f.world.transform.get_mut(f.foe).expect("t").pos = f.mid + Vec2::from_ints(800, 0);
    f.world.health.get_mut(f.foe).expect("h").hp = Fixed::from_int(2000);
    f.world.add_fow_viewer(Team::Radiant, f.pos(f.foe), 200, 5);
    f.world.refresh_sight();
    f.cast(0, SLOT_R, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(f.world.held(f.foe), "Scepter Assassinate stuns target");

    // Kill refresh: low-HP foe killed by Assassinate resets cooldown to 0.
    f.step(350);
    f.world.health.get_mut(f.foe).expect("h").hp = Fixed::from_int(150);
    f.world.add_fow_viewer(Team::Radiant, f.pos(f.foe), 200, 5);
    f.world.refresh_sight();
    f.cast(0, SLOT_R, Target::Unit(wire_id(f.foe)));
    f.step(35);
    assert!(!f.world.alive(f.foe));
    assert_eq!(
        f.world.abilities.get(f.hero).expect("b").slots[usize::from(SLOT_R)].cooldown,
        0
    );

    // Linken's Sphere blocks Assassinate on impact (place outside 950 acquisition range).
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (1500, 0));
    give_spell_block(&mut f.world, foe2);
    f.world.add_fow_viewer(Team::Radiant, f.pos(foe2), 200, 5);
    f.world.refresh_sight();
    let hp2 = f.hp(foe2);
    f.cast(0, SLOT_R, Target::Unit(wire_id(foe2)));
    f.step(45);
    assert_eq!(f.hp(foe2), hp2);
}

#[test]
fn assassinate_mark_cleared_on_caster_death_or_interrupt_during_windup() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 1200);
    f.world.all_vision = false;
    set_sniper_skills(&mut f, 6, 0, 0, 0, 1);

    // (i) Stun/interrupt Sniper during Assassinate windup clears mark and fog reveal.
    f.world.add_fow_viewer(Team::Radiant, f.pos(f.foe), 200, 5);
    f.world.refresh_sight();
    f.cast(0, SLOT_R, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.has_modifier(f.foe, |m| m.kind.effect_id()
        == EffectId::ASSASSINATE_TARGET));
    f.world.transform.get_mut(f.foe).expect("t").pos = f.mid + Vec2::from_ints(2400, 0);
    f.step(1);
    assert!(f.world.shows(Team::Radiant, f.foe));
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, None, None, Some(15)),
    );
    f.step(2);
    assert!(!f.has_modifier(f.foe, |m| m.kind.effect_id()
        == EffectId::ASSASSINATE_TARGET));
    assert!(!f.world.shows(Team::Radiant, f.foe));

    // (ii) Sniper dying during Assassinate windup clears mark and fog reveal (no permanent leak).
    f.step(20);
    f.world.transform.get_mut(f.foe).expect("t").pos = f.mid + Vec2::from_ints(1200, 0);
    f.world.add_fow_viewer(Team::Radiant, f.pos(f.foe), 200, 5);
    f.world.refresh_sight();
    f.cast(0, SLOT_R, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(f.has_modifier(f.foe, |m| m.kind.effect_id()
        == EffectId::ASSASSINATE_TARGET));
    f.world.transform.get_mut(f.foe).expect("t").pos = f.mid + Vec2::from_ints(2400, 0);
    f.step(1);
    assert!(f.world.shows(Team::Radiant, f.foe));
    f.world.kill_by_hp_removal(f.foe, f.hero);
    assert!(!f.world.alive(f.hero), "Sniper died during windup");
    assert!(f.world.alive(f.foe), "target survived");
    f.step(1);
    assert!(!f.has_modifier(f.foe, |m| m.kind.effect_id()
        == EffectId::ASSASSINATE_TARGET));
    assert!(!f.world.shows(Team::Radiant, f.foe));
}

#[test]
fn assassinate_cooldown_resets_to_zero_on_kill_at_all_levels() {
    // 7.42a: killing an enemy hero with Assassinate resets its cooldown to 0 at every level.
    for lvl in [1u8, 2, 3] {
        let mut f = HeroTestFixture::new(HeroId::SNIPER, 1200);
        set_sniper_skills(&mut f, 18, 0, 0, 0, lvl);
        grant_scepter(&mut f.world, f.hero);
        f.world.health.get_mut(f.foe).expect("h").hp = Fixed::from_int(150);
        f.cast(0, SLOT_R, Target::Unit(wire_id(f.foe)));
        f.step(35);
        assert!(!f.world.alive(f.foe), "L{lvl} Assassinate killed target");
        let cd = f.world.abilities.get(f.hero).expect("b").slots[usize::from(SLOT_R)].cooldown;
        assert_eq!(
            cd, 0,
            "7.42a: L{lvl} Assassinate kill must reset cooldown to 0 (got {cd})"
        );
    }
}

#[test]
fn headshot_and_assassinate_physical_damage_use_attack_category() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 400);
    set_sniper_skills(&mut f, 18, 0, 4, 4, 3);

    // Take Aim guarantees Headshot proc; verify Headshot queues Attack-category Physical Hit.
    f.cast(0, SLOT_E, Target::None);
    f.step(1);
    f.world.hits.clear();
    f.world.on_attack_landed_headshot(f.hero, f.foe);
    let hs_hits: Vec<_> = f
        .world
        .hits
        .iter()
        .filter(|h| h.inflictor == Some(Inflictor::Ability(AbilityId::HEADSHOT)))
        .collect();
    assert_eq!(hs_hits.len(), 1, "expected 1 Headshot hit");
    assert_eq!(hs_hits[0].kind, DamageKind::Physical);
    assert!(hs_hits[0].attack, "Headshot must be Attack-category");
    assert!(!hs_hits[0].spell, "Headshot must not be Spell-category");

    // Verify Assassinate queues Physical Attack-category Hit + Magical Spell-category Hit.
    f.world.hits.clear();
    let last_pos = f.world.pos(f.foe).expect("pos");
    let proj = TrackingProjectile {
        owner: f.hero,
        target: f.foe,
        last_pos,
        speed: rules::ASSASSINATE_SPEED,
        disjointable: true,
        payload: TrackingPayload::Assassinate {
            bonus_damage: 500,
            attack_damage: 120,
            stun_ticks: 1,
            damage_amp_bp: rules::NOMINAL_BP,
            physical_amp_bp: rules::NOMINAL_BP,
            source_team: Team::Radiant,
        },
    };
    f.world.assassinate_impact(f.hero, proj);
    let phys = f
        .world
        .hits
        .iter()
        .find(|h| {
            h.inflictor == Some(Inflictor::Ability(AbilityId::ASSASSINATE))
                && h.kind == DamageKind::Physical
        })
        .expect("Assassinate Physical hit");
    assert!(phys.attack, "Assassinate Physical must be Attack-category");
    assert!(
        !phys.spell,
        "Assassinate Physical must not be Spell-category"
    );
    assert!(phys.pierces, "Assassinate Physical must pierce");

    let mag = f
        .world
        .hits
        .iter()
        .find(|h| {
            h.inflictor == Some(Inflictor::Ability(AbilityId::ASSASSINATE))
                && h.kind == DamageKind::Magical
        })
        .expect("Assassinate Magical hit");
    assert!(
        !mag.attack,
        "Assassinate Magical must not be Attack-category"
    );
    assert!(mag.spell, "Assassinate Magical must be Spell-category");
}

#[test]
fn concussive_grenade_shard_damages_disarms_slows_and_self_knocks_back() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 200);
    set_sniper_skills(&mut f, 10, 0, 0, 0, 0);
    assert_eq!(
        f.world.abilities.get(f.hero).expect("b").slots[usize::from(SLOT_D)].level,
        0,
        "Concussive Grenade locked without Shard"
    );
    grant_shard(&mut f.world, f.hero);
    assert_eq!(
        f.world.abilities.get(f.hero).expect("b").slots[usize::from(SLOT_D)].level,
        1
    );

    let impact_point = f.mid + Vec2::from_ints(100, 0);
    let sniper_x0 = f.world.pos(f.hero).expect("p").x;
    let foe_x0 = f.world.pos(f.foe).expect("p").x;

    f.cast(0, SLOT_D, Target::Pos(impact_point));
    let mut thrown = step_events(&mut f, 8);
    thrown.extend(stand_still(&mut f, [0, 1]));
    thrown.extend(step_events(&mut f, 12));
    // 200 magical, 27% of it resisted by Pudge.
    assert_eq!(blows_on(&thrown, f.foe), vec![146]);
    assert!(f.has_modifier(f.foe, |m| {
        m.kind.effect_id() == EffectId::CONCUSSIVE_GRENADE_SLOW
    }));
    assert!(f.world.disarmed(f.foe));
    // `knockback_distance` 475 away from the impact point, and 475 for Sniper himself.
    assert_eq!(
        f.world.pos(f.foe).expect("p").x,
        foe_x0 + Fixed::from_int(475)
    );
    assert_eq!(
        f.world.pos(f.hero).expect("p").x,
        sniper_x0 - Fixed::from_int(475)
    );
    assert_eq!(blows_on(&thrown, f.hero), Vec::<i32>::new());
    assert!(!f.world.disarmed(f.hero));
}

#[test]
fn concussive_grenade_travels_at_2500_speed_with_375_fow_vision() {
    assert_eq!(rules::CONCUSSIVE_GRENADE_SPEED, 2500);
    assert_eq!(rules::CONCUSSIVE_GRENADE_FOW_RADIUS, 375);

    let mut f = HeroTestFixture::new(HeroId::SNIPER, 500);
    set_sniper_skills(&mut f, 12, 1, 1, 1, 1);
    grant_shard(&mut f.world, f.hero);

    let target = f.world.pos(f.foe).expect("foe pos");
    f.cast(0, SLOT_D, Target::Pos(target));
    // 0.1s cast point (3t) + 500u at 2500 u/s (6t) = 9t (at old 1200 u/s it took 16t).
    f.step(5);
    assert!(
        f.world
            .fow_viewers
            .iter()
            .any(|v| v.radius == rules::CONCUSSIVE_GRENADE_FOW_RADIUS),
        "Concussive Grenade must provide 375u FoW vision in flight"
    );
    f.step(6);
    assert!(
        f.has_modifier(f.foe, |m| {
            m.kind.effect_id() == EffectId::CONCUSSIVE_GRENADE_SLOW
        }),
        "Concussive Grenade must land within 11 ticks at 2500 u/s over 500u"
    );
}

#[test]
fn refresher_restores_ability_charges_and_keeps_shared_item_cooldowns() {
    use super::hero_harness::give_item_key;
    use bota_proto::ItemId;
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 400);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1]);
    let at = f.pos(f.foe);
    for _ in 0..bota_core::rules::SHRAPNEL_CHARGES {
        assert!(f.world.cast_shrapnel(f.hero, 0, Target::Pos(at)).is_some());
    }
    assert!(f.world.cast_shrapnel(f.hero, 0, Target::Pos(at)).is_none());
    give_item_key(&mut f.world, f.hero, 0, "item_refresher");
    f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(1000);
    f.world.seats[0]
        .item_clocks
        .push((ItemId::TOWN_PORTAL_SCROLL, 100));

    assert!(f.world.begin_item(f.hero, 0, Target::None));
    for _ in 0..bota_core::rules::SHRAPNEL_CHARGES {
        assert!(f.world.cast_shrapnel(f.hero, 0, Target::Pos(at)).is_some());
    }
    assert!(f.world.owes_wait(f.hero, ItemId::TOWN_PORTAL_SCROLL));
}

#[test]
fn headshot_bonus_damage_does_not_add_extra_fury_swipes_stack() {
    let mut ad = HeroTestFixture::draft(
        HeroId::SNIPER,
        [
            AbilityId::HEADSHOT,
            AbilityId::FURY_SWIPES,
            AbilityId::TAKE_AIM,
        ],
        AbilityId::ASSASSINATE,
    );
    ad.world.transform.get_mut(ad.foe).unwrap().pos = ad.mid + Vec2::from_ints(300, 0);
    ad.order(
        0,
        Order::Cheat {
            cheat: bota_proto::Cheat::Levels { count: 10 },
        },
    );
    for id in [
        AbilityId::HEADSHOT,
        AbilityId::FURY_SWIPES,
        AbilityId::TAKE_AIM,
    ] {
        let slot = ad.projected_slot(id);
        ad.order(0, Order::Learn { slot });
    }
    ad.cast_hero_projected(AbilityId::TAKE_AIM, Target::None);
    ad.step(2);
    ad.world
        .perform_instant_attack(crate::game::InstantAttackSpec::with_procs(ad.hero, ad.foe));
    ad.step(2);
    let stacks = ad
        .world
        .modifiers
        .get(ad.foe)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Stacks {
                    effect: EffectId::FURY_SWIPES,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        })
        .unwrap_or(0);
    assert_eq!(
        stacks, 1,
        "a single Take Aim + Headshot attack must add exactly 1 Fury Swipes stack, not 2"
    );
}

#[test]
fn assassinate_lands_its_attack_at_each_ranks_item_potency() {
    for (rank, bonus) in [(1, 20), (2, 35), (3, 50)] {
        let mut f = HeroTestFixture::new(HeroId::SNIPER, 600);
        set_sniper_skills(&mut f, 18, 1, 1, 1, rank);
        let last_pos = f.world.pos(f.foe).expect("pos");
        let proj = TrackingProjectile {
            owner: f.hero,
            target: f.foe,
            last_pos,
            speed: rules::ASSASSINATE_SPEED,
            disjointable: true,
            payload: TrackingPayload::Assassinate {
                bonus_damage: 500,
                attack_damage: 120,
                stun_ticks: 1,
                damage_amp_bp: rules::NOMINAL_BP,
                physical_amp_bp: rules::NOMINAL_BP,
                source_team: Team::Radiant,
            },
        };
        f.world.hits.clear();
        f.world.assassinate_impact(f.hero, proj);
        let attack = f
            .world
            .hits
            .iter()
            .find(|h| h.attack && h.inflictor == Some(Inflictor::Ability(AbilityId::ASSASSINATE)))
            .expect("Assassinate's attack");
        assert_eq!(
            attack.laid.potency,
            bota_core::ItemPotency::from_percent(100 + bonus),
            "rank {rank}"
        );
    }
}

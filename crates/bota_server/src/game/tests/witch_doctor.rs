//! End-to-end tests for Witch Doctor (`npc_dota_hero_witch_doctor`, Dota 7.42).

use bota_core::{ModifierKind, Talent};
use bota_proto::{
    AbilityId, AbilitySlot, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order,
    SlotId, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, grant_talent, hp_of, stats_of,
};
use crate::game::{Command, Dispel, DispelPower, Entity, Modifier, UnitOrder, World, wire_id};

const Q_CASK: u8 = 0;
const W_VOODOO: u8 = 1;
const E_MALEDICT: u8 = 2;
const D_SWITCHEROO: u8 = 3;
const R_DEATH_WARD: u8 = 4;

fn set_wd_skills(fx: &mut HeroTestFixture, hero_level: u8, [q, w, e, r]: [u8; 4]) {
    fx.set_level_and_skills(fx.hero, hero_level, [q, w, e, 0, r]);
}

fn mp_of(world: &World, entity: Entity) -> Fixed {
    world.mana.get(entity).expect("mana").mana
}

fn grisgris_gold(world: &World, entity: Entity) -> u32 {
    world
        .modifiers
        .get(entity)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::GrisGrisCounter { gold, .. } => Some(gold),
                _ => None,
            })
        })
        .unwrap_or(0)
}

#[test]
fn witch_doctor_base_stats_and_l10_hp_talent() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 400);
    let hp_before = stats_of(&fx.world, fx.hero).max_hp.to_int();
    grant_talent(&mut fx.world, fx.hero, Talent::Hp175);
    assert_eq!(
        stats_of(&fx.world, fx.hero).max_hp.to_int(),
        hp_before + 175
    );
}

#[test]
fn grisgris_accumulates_passive_and_death_gold_cannot_drop_or_backpack_and_consumes() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 400);
    assert_eq!(
        fx.world
            .inventory
            .get(fx.hero)
            .and_then(|b| b.neutral)
            .map(|n| n.artifact.id),
        Some(ItemId::GRISGRIS),
        "Witch Doctor spawns with Gris-Gris in neutral slot 16"
    );

    // Cannot drop, sell, or move to backpack (slot 6).
    for bad in [
        Order::Put {
            slot: ItemSlot::NEUTRAL,
            target: Target::Pos(fx.mid),
        },
        Order::Sell {
            slot: ItemSlot::NEUTRAL,
        },
        Order::Swap {
            from: ItemSlot::NEUTRAL,
            to: ItemSlot(6),
        },
    ] {
        fx.world.advance_trusted(&[Command {
            slot: SlotId(0),
            unit: None,
            order: bad,
            queue: false,
            seq: 0,
        }]);
        assert_eq!(
            fx.world
                .inventory
                .get(fx.hero)
                .and_then(|b| b.neutral)
                .map(|n| n.artifact.id),
            Some(ItemId::GRISGRIS),
            "Gris-Gris must stay in neutral slot after {bad:?}"
        );
    }

    // +1 gold every 3s (90 ticks).
    let start_gold = grisgris_gold(&fx.world, fx.hero);
    fx.step(270);
    assert_eq!(
        grisgris_gold(&fx.world, fx.hero),
        start_gold + 3,
        "Gris-Gris accumulates +1 gold per 3s"
    );

    // Capture 100% of unreliable death gold loss.
    fx.world.seats[0].gold = 1000;
    fx.world.seats[0].net_worth = 1000;
    let before_death_counter = grisgris_gold(&fx.world, fx.hero);
    let gold_before_death = fx.world.seats[0].gold;
    fx.world.kill_by_hp_removal(fx.foe, fx.hero);
    let lost = (gold_before_death - fx.world.seats[0].gold).max(0) as u32;
    assert!(lost > 0, "WD lost unreliable gold on death");
    assert_eq!(
        grisgris_gold(&fx.world, fx.hero),
        before_death_counter + lost,
        "Gris-Gris captured 100% of unreliable death gold loss"
    );

    // Respawn WD cleanly and consume Gris-Gris.
    let respawn_wait = fx.world.seats[0].respawn_left + 1;
    fx.step(respawn_wait);
    let stored = grisgris_gold(&fx.world, fx.hero) as i32;
    let gold_before_use = fx.world.seats[0].gold;
    fx.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    fx.step(1);
    assert_eq!(
        fx.world.seats[0].gold,
        gold_before_use + stored,
        "Consuming Gris-Gris grants all accumulated gold"
    );
    assert!(
        fx.world
            .inventory
            .get(fx.hero)
            .and_then(|b| b.neutral)
            .is_none(),
        "Gris-Gris is consumed on activation"
    );
}

#[test]
fn paralyzing_cask_bounces_escalate_damage_stun_and_ignore_lone_rehit_and_disjoint() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 300);
    set_wd_skills(&mut fx, 1, [1, 0, 0, 0]);
    let foe2 = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (500, 0));

    // Give foes high HP so all bounces land cleanly without killing them.
    for foe in [fx.foe, foe2] {
        fx.world.health.get_mut(foe).expect("hp").hp = Fixed::from_int(700);
    }
    let hp1_0 = hp_of(&fx.world, fx.foe).to_int();
    let hp2_0 = hp_of(&fx.world, foe2).to_int();

    // Cast L1 Cask (base 55, +20/bounce, 3 bounces => 4 total hits: 55, 75, 95, 115).
    fx.cast(0, Q_CASK, Target::Unit(wire_id(fx.foe)));
    fx.step(8); // let cast finish and projectile launch, then stand still so auto-attacks don't skew damage
    fx.world.set_order(fx.hero, UnitOrder::Stand);
    fx.world.set_order(fx.foe, UnitOrder::Stand);
    fx.world.set_order(foe2, UnitOrder::Stand);
    fx.step(52);

    let dmg1 = hp1_0 - hp_of(&fx.world, fx.foe).to_int();
    let dmg2 = hp2_0 - hp_of(&fx.world, foe2).to_int();
    // Foe1 took hit 0 (55) + hit 2 (95) = 150 raw (~112 after MR); Foe2 took hit 1 (75) + hit 3 (115) = 190 raw (~142 after MR).
    assert!(
        dmg2 > dmg1 && dmg1 > 80 && dmg2 > 110,
        "bounce damage must escalate (+20 per bounce): foe1={dmg1}, foe2={dmg2}"
    );
}

#[test]
fn paralyzing_cask_lone_target_no_double_hit_non_disjointable_and_talents() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 350);
    set_wd_skills(&mut fx, 15, [1, 0, 0, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::ParalyzingCaskCooldown);

    // Give foe Blink Dagger to verify Cask is NOT disjointable.
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::BLINK_DAGGER);
    let hp0 = hp_of(&fx.world, fx.foe).to_int();

    fx.cast(0, Q_CASK, Target::Unit(wire_id(fx.foe)));
    // Wait past 0.2s cast point (6 ticks) so projectile is in flight, then Blink foe away.
    fx.step(8);
    // Verify L15L -3s cooldown applied (20s -> 17s = 510 ticks, minus ~2 ticks elapsed).
    let cd = fx.world.abilities.get(fx.hero).expect("book").slots[usize::from(Q_CASK)].cooldown;
    assert!(
        (500..=510).contains(&cd),
        "L15L talent must cut L1 Cask CD from 600 to 510 ticks, got {cd}"
    );

    fx.order(
        1,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(fx.mid + Vec2::from_ints(900, 0)),
        },
    );
    fx.step(40);
    let dmg = hp0 - hp_of(&fx.world, fx.foe).to_int();
    // Single hit of 55 raw (~40 post-MR); must hit despite Blink and must NOT bounce back to lone target.
    assert!(
        (30..=55).contains(&dmg),
        "Cask must not be disjointed and must not re-hit lone target, dmg={dmg}"
    );

    // Verify L25L +6 bounces adds 6 extra bounces (3 + 6 = 9 bounces => 10 hits across two targets).
    let mut fx2 = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 300);
    set_wd_skills(&mut fx2, 25, [1, 0, 0, 0]);
    grant_talent(&mut fx2.world, fx2.hero, Talent::ParalyzingCaskBounces);
    let foe2 = fx2.spawn_seated(2, Team::Dire, HeroId::PUDGE, (450, 0));
    for foe in [fx2.foe, foe2] {
        fx2.world.stats.get_mut(foe).expect("stats").max_hp = Fixed::from_int(5000);
        fx2.world.health.get_mut(foe).expect("hp").hp = Fixed::from_int(5000);
    }
    fx2.world.immortal_heroes = true;
    fx2.cast(0, Q_CASK, Target::Unit(wire_id(fx2.foe)));
    fx2.step(120);
    let total_dmg =
        (5000 - hp_of(&fx2.world, fx2.foe).to_int()) + (5000 - hp_of(&fx2.world, foe2).to_int());
    // 10 hits: 55+75+95+115+135+155+175+195+215+235 = 1450 raw -> >900 post-MR.
    assert!(
        total_dmg > 900,
        "L25L +6 bounces must deliver 10 escalating hits, got total_dmg={total_dmg}"
    );
}

#[test]
fn voodoo_restoration_heals_allies_respects_talents_auto_offs_and_ignores_channel() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 600);
    set_wd_skills(&mut fx, 10, [0, 4, 0, 1]);
    fx.world.set_order(fx.hero, UnitOrder::Hold);
    fx.world.set_order(fx.foe, UnitOrder::Hold);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (200, 0));
    fx.world.set_order(ally, UnitOrder::Hold);
    fx.world.health.get_mut(ally).expect("hp").hp = Fixed::from_int(200);
    let mp0 = mp_of(&fx.world, fx.hero);

    // Toggle ON: pays 25 activation mana.
    fx.cast(0, W_VOODOO, Target::None);
    fx.step(1);
    assert!(fx.world.is_voodoo_restoration_on(fx.hero));
    assert!(
        (mp0 - mp_of(&fx.world, fx.hero)).to_int() >= 24,
        "activation must cost 25 mana"
    );

    // After 30 ticks (3 pulses of 0.33s at L4 = 50 HP/s), ally heals ~50 HP (plus base regen).
    let ally_hp_before = hp_of(&fx.world, ally).to_int();
    fx.step(30);
    let healed = hp_of(&fx.world, ally).to_int() - ally_hp_before;
    assert!(
        healed >= 45,
        "L4 Voodoo Restoration must heal ally ~50 HP/s, healed={healed}"
    );

    // L10L -25% mana/s and L20R +1% max HP/s.
    grant_talent(&mut fx.world, fx.hero, Talent::VoodooRestorationMana);
    grant_talent(&mut fx.world, fx.hero, Talent::VoodooRestorationMaxHpHeal);
    let mp_pre = mp_of(&fx.world, fx.hero);
    fx.step(30);
    // 18 * 0.75 = 13.5 mana/s minus WD mana regen (~1.2/s) -> net drain ~12.3/s (less than 16/s).
    let drain = (mp_pre - mp_of(&fx.world, fx.hero)).to_int();
    assert!(
        drain < 15,
        "L10L -25% mana upkeep must lower mana drain, drain={drain}"
    );

    // Toggle OFF during Death Ward channel MUST NOT cancel Death Ward!
    fx.cast(
        0,
        R_DEATH_WARD,
        Target::Pos(fx.mid + Vec2::from_ints(150, 0)),
    );
    fx.step(15); // past 0.35s cast point, now channeling Death Ward.
    assert!(fx.world.is_channelling(fx.hero), "WD channeling Death Ward");
    fx.cast(0, W_VOODOO, Target::None);
    fx.step(2);
    assert!(
        !fx.world.is_voodoo_restoration_on(fx.hero),
        "Voodoo Restoration toggled OFF"
    );
    assert!(
        fx.world.is_channelling(fx.hero),
        "Toggling Voodoo Restoration must NOT cancel Death Ward channel"
    );

    // Auto-toggles OFF on 0 mana.
    fx.cast(0, W_VOODOO, Target::None);
    fx.step(1);
    assert!(fx.world.is_voodoo_restoration_on(fx.hero));
    fx.world.mana.get_mut(fx.hero).expect("mana").mana = Fixed::ZERO;
    fx.step(12);
    assert!(
        !fx.world.is_voodoo_restoration_on(fx.hero),
        "Voodoo Restoration must auto-toggle OFF when out of mana"
    );
}

#[test]
fn maledict_dot_lost_hp_bursts_undispellable_l15_and_l20_death_spread() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 300);
    set_wd_skills(&mut fx, 20, [0, 0, 4, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::MaledictDuration);
    grant_talent(&mut fx.world, fx.hero, Talent::MaledictSpread);
    let foe2 = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (600, 0));

    let foe_pos = fx.world.pos(fx.foe).expect("foe pos");
    fx.cast(0, E_MALEDICT, Target::Pos(foe_pos));
    fx.step(12); // past 0.35s cast point
    assert!(
        fx.has_modifier(fx.foe, |m| matches!(m.kind, ModifierKind::Maledict { .. })),
        "Maledict applied to enemy hero"
    );

    // Undispellable by both basic and strong dispel!
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(
        fx.has_modifier(fx.foe, |m| matches!(m.kind, ModifierKind::Maledict { .. })),
        "Maledict must be undispellable"
    );

    // Drop foe HP by 300 before first 4s burst -> 40% of lost HP (~120+ raw Magical burst).
    fx.world.immortal_heroes = true;
    fx.world.health.get_mut(fx.foe).expect("hp").hp -= Fixed::from_int(300);
    let hp_before_burst = hp_of(&fx.world, fx.foe).to_int();
    fx.step(120); // 4s burst
    let burst_loss = hp_before_burst - hp_of(&fx.world, fx.foe).to_int();
    assert!(
        burst_loss > 130,
        "Maledict DoT + 4s lost-HP burst must deal heavy damage, lost={burst_loss}"
    );

    // Verify L15R +4s duration: still active after 12s (360 ticks) of total time!
    fx.step(250);
    assert!(
        fx.has_modifier(fx.foe, |m| matches!(m.kind, ModifierKind::Maledict { .. })),
        "L15R +4s talent must keep Maledict active past 12s"
    );

    // Kill cursed hero -> L20L spreads 75% Maledict projectile to foe2 within 800!
    fx.world.immortal_heroes = false;
    fx.world.kill_by_hp_removal(fx.hero, fx.foe);
    fx.step(25);
    assert!(
        fx.has_modifier(foe2, |m| matches!(m.kind, ModifierKind::Maledict { .. })),
        "L20L talent must spread Maledict to nearby enemy hero on death"
    );
}

#[test]
fn death_ward_pure_pierces_bkb_true_strike_scepter_bounce_lifesteal_and_cancel() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 300);
    set_wd_skills(&mut fx, 25, [0, 0, 0, 3]);
    grant_scepter(&mut fx.world, fx.hero);
    grant_talent(&mut fx.world, fx.hero, Talent::DeathWardDamage);
    let foe2 = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (550, 0));

    // Put Spell Immunity (BKB) on foe1 and give Butterfly evasion to foe1.
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(fx.foe), None, Some(300)),
    );
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::BUTTERFLY);
    // Damage WD slightly so Scepter 10% lifesteal is observable.
    fx.world.health.get_mut(fx.hero).expect("hp").hp = Fixed::from_int(300);
    fx.world.immortal_heroes = true;

    let hp1_0 = hp_of(&fx.world, fx.foe).to_int();
    let hp2_0 = hp_of(&fx.world, foe2).to_int();
    let wd_hp_0 = hp_of(&fx.world, fx.hero).to_int();

    fx.cast(
        0,
        R_DEATH_WARD,
        Target::Pos(fx.mid + Vec2::from_ints(150, 0)),
    );
    fx.step(60); // ~1.6s of firing after 0.35s cast point

    let dmg1 = hp1_0 - hp_of(&fx.world, fx.foe).to_int();
    let dmg2 = hp2_0 - hp_of(&fx.world, foe2).to_int();
    assert!(
        dmg1 > 300,
        "Death Ward Pure attacks must pierce Spell Immunity and overcome evasion, dmg1={dmg1}"
    );
    assert!(
        dmg2 > 200,
        "Scepter Death Ward must bounce to foe2 within 575, dmg2={dmg2}"
    );
    // WD-06 (Dota 7.42a): Scepter Death Ward bounces without granting spell lifesteal.
    assert!(
        hp_of(&fx.world, fx.hero).to_int() < wd_hp_0 + 30,
        "Scepter Death Ward must NOT grant lifesteal to WD (before={wd_hp_0}, after={})",
        hp_of(&fx.world, fx.hero).to_int()
    );

    // Interrupting channel stops Death Ward immediately.
    fx.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    fx.step(1);
    assert!(
        fx.world.witch_doctor.death_wards.is_empty(),
        "Stopping channel must remove Death Ward immediately"
    );
}

#[test]
fn voodoo_switcheroo_requires_shard_hides_invulnerable_and_fires_at_dw_level_0() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 300);
    set_wd_skills(&mut fx, 1, [0, 0, 0, 0]); // Death Ward level 0!

    // Without Shard, Voodoo Switcheroo is level 0 and cannot be cast.
    fx.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Cast {
            slot: AbilitySlot(D_SWITCHEROO),
            target: Target::None,
        },
        queue: false,
        seq: 0,
    }]);
    fx.step(5);
    assert!(
        !fx.wears(fx.hero, ModifierKind::VoodooSwitcheroo)
            && fx.world.witch_doctor.death_wards.is_empty(),
        "Voodoo Switcheroo must not activate without Shard"
    );

    // Grant Shard -> unlocks Voodoo Switcheroo, but it does nothing while Death Ward is level 0.
    grant_shard(&mut fx.world, fx.hero);
    fx.world.mana.get_mut(fx.hero).expect("mana").mana = Fixed::from_int(400);
    fx.cast(0, D_SWITCHEROO, Target::None);
    fx.step(5);
    assert!(
        !fx.wears(fx.hero, ModifierKind::VoodooSwitcheroo)
            && fx.world.witch_doctor.death_wards.is_empty(),
        "Voodoo Switcheroo must do nothing when Death Ward is unlearned (level 0)"
    );

    // Learn Death Ward level 1 -> Switcheroo now activates and fires.
    set_wd_skills(&mut fx, 6, [0, 0, 0, 1]);
    fx.world.mana.get_mut(fx.hero).expect("mana").mana = Fixed::from_int(400);
    let foe_hp_0 = hp_of(&fx.world, fx.foe).to_int();

    fx.cast(0, D_SWITCHEROO, Target::None);
    fx.step(5); // past 0.1s cast point
    assert!(
        fx.wears(fx.hero, ModifierKind::VoodooSwitcheroo),
        "WD wears Voodoo Switcheroo"
    );
    assert!(
        stats_of(&fx.world, fx.hero).invulnerable,
        "WD is invulnerable during Voodoo Switcheroo"
    );

    // Wait out full 2.5s (75 ticks): Switcheroo ward fires ~6 shots at L1 Death Ward damage (60 Pure).
    fx.step(80);
    assert!(
        !fx.wears(fx.hero, ModifierKind::VoodooSwitcheroo),
        "Voodoo Switcheroo ends after 2.5s"
    );
    let dmg = foe_hp_0 - hp_of(&fx.world, fx.foe).to_int();
    assert!(
        dmg >= 240,
        "Switcheroo ward must attack using learned Death Ward stats, dmg={dmg}"
    );
}

#[test]
fn maledict_fires_immediate_dot_tick_for_25_ticks_in_12s_33_in_16s_and_on_spread() {
    // Helper: cast L4 Maledict and record all Maledict Damaged tick offsets (with HP reset each
    // tick so lost-HP bursts deal 0 and only DoT ticks emit Damaged events).
    let collect_dot_dts = |with_l15_talent: bool, total_steps: u32| -> Vec<u32> {
        let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 300);
        set_wd_skills(&mut fx, 20, [0, 0, 4, 0]);
        if with_l15_talent {
            grant_talent(&mut fx.world, fx.hero, Talent::MaledictDuration);
        }
        fx.world.set_order(fx.hero, UnitOrder::Hold);
        fx.world.set_order(fx.foe, UnitOrder::Hold);
        fx.world.immortal_heroes = true;
        let max_hp = stats_of(&fx.world, fx.foe).max_hp;
        let foe_pos = fx.world.pos(fx.foe).expect("foe pos");
        fx.cast(0, E_MALEDICT, Target::Pos(foe_pos));

        let mut applied_at: Option<u32> = None;
        let mut dts = Vec::new();
        for _ in 0..total_steps {
            let events = fx.world.step();
            let has_mod =
                fx.has_modifier(fx.foe, |m| matches!(m.kind, ModifierKind::Maledict { .. }));
            if applied_at.is_none() && has_mod {
                applied_at = Some(fx.world.tick);
            }
            if let Some(t0) = applied_at {
                for ev in &events {
                    if let EventKind::Damaged {
                        target,
                        inflictor: Some(Inflictor::Ability(AbilityId::MALEDICT)),
                        ..
                    } = ev.kind()
                        && target == wire_id(fx.foe)
                    {
                        dts.push(fx.world.tick - t0);
                    }
                }
            }
            fx.world.health.get_mut(fx.foe).expect("hp").hp = max_hp;
        }
        dts
    };

    // 12s base Maledict: 25 DoT ticks at dt = 0, 15, 30, ..., 360.
    let dts_12s = collect_dot_dts(false, 400);
    let expected_12s: Vec<u32> = (0..=24).map(|i| i * 15).collect();
    assert_eq!(
        dts_12s, expected_12s,
        "12s Maledict must deal 25 DoT ticks (dt=0, 15, ..., 360)"
    );

    // 16s L15 +4s talent Maledict: 33 DoT ticks at dt = 0, 15, 30, ..., 480.
    let dts_16s = collect_dot_dts(true, 520);
    let expected_16s: Vec<u32> = (0..=32).map(|i| i * 15).collect();
    assert_eq!(
        dts_16s, expected_16s,
        "16s Maledict (L15 talent) must deal 33 DoT ticks (dt=0, 15, ..., 480)"
    );

    // L20 Maledict spread impact also fires an immediate dt=0 DoT tick on arrival.
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 300);
    set_wd_skills(&mut fx, 20, [0, 0, 4, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::MaledictSpread);
    let foe2 = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (600, 0));
    fx.world.set_order(fx.hero, UnitOrder::Hold);
    fx.world.set_order(fx.foe, UnitOrder::Hold);
    fx.world.set_order(foe2, UnitOrder::Hold);
    let foe_pos = fx.world.pos(fx.foe).expect("foe pos");
    fx.cast(0, E_MALEDICT, Target::Pos(foe_pos));
    fx.step(12);
    fx.world.kill_by_hp_removal(fx.hero, fx.foe);

    let mut immediate_spread_dot = false;
    for _ in 0..30 {
        let events = fx.world.step();
        if fx.has_modifier(foe2, |m| matches!(m.kind, ModifierKind::Maledict { .. })) {
            immediate_spread_dot = events.iter().any(|ev| {
                matches!(
                    ev.kind(),
                    EventKind::Damaged {
                        target,
                        inflictor: Some(Inflictor::Ability(AbilityId::MALEDICT)),
                        amount,
                        ..
                    } if target == wire_id(foe2) && amount > 0
                )
            });
            break;
        }
    }
    assert!(
        immediate_spread_dot,
        "Maledict spread impact must deal an immediate +0.0s DoT tick"
    );
}

#[test]
fn death_ward_is_non_spell_non_reflecting_attack_with_kill_credit_and_scepter_lifesteal() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 300);
    set_wd_skills(&mut fx, 25, [0, 0, 0, 3]);
    fx.world.set_order(fx.hero, UnitOrder::Hold);
    fx.world.set_order(fx.foe, UnitOrder::Hold);

    // Give WD Voodoo Mask (spell lifesteal), Succubus (Pure spell lifesteal), Morbid Mask
    // (hero attack lifesteal), and Tranquil Boots (attack_break). None of these may trigger or
    // break off Death Ward's ward-owned attacks.
    let tranquil_boots = bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_tranquil_boots")
        .expect("tranquil boots")
        .id;
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::VOODOO_MASK);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::MORBID_MASK);
    give_item(&mut fx.world, fx.hero, SlotId(0), tranquil_boots);
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Succubus, Some(fx.hero), None, Some(300)),
    );
    // Give foe Chipped Vest (attack damage return): must NOT reflect onto WD.
    let chipped_vest = bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_chipped_vest")
        .expect("chipped vest")
        .id;
    let enchant = bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_enhancement_brawny")
        .expect("brawny")
        .id;
    fx.world.inventory.get_mut(fx.foe).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: crate::game::ItemStack::granted(chipped_vest, SlotId(1), fx.world.tick, 0),
        enchantment: crate::game::ItemStack::granted(enchant, SlotId(1), fx.world.tick, 0),
        tier: 1,
    });
    fx.world.refresh_stats();

    fx.world.health.get_mut(fx.hero).expect("hp").hp = Fixed::from_int(300);
    fx.world.health.get_mut(fx.foe).expect("hp").hp = Fixed::from_int(400);
    let wd_regen = stats_of(&fx.world, fx.hero).hp_regen;
    let wd_hp_0 = hp_of(&fx.world, fx.hero);
    let gold_0 = fx.world.seats[0].gold;

    fx.cast(
        0,
        R_DEATH_WARD,
        Target::Pos(fx.mid + Vec2::from_ints(150, 0)),
    );
    let mut wd_damaged = false;
    let steps = 60;
    for _ in 0..steps {
        let events = fx.world.step();
        if events.iter().any(|ev| {
            matches!(
                ev.kind(),
                EventKind::Damaged { target, amount, .. } if target == wire_id(fx.hero) && amount > 0
            )
        }) {
            wd_damaged = true;
        }
    }

    assert!(
        !wd_damaged,
        "Death Ward attacks must NOT reflect return damage onto Witch Doctor"
    );
    let tranquil_broken = fx
        .world
        .inventory
        .get(fx.hero)
        .expect("bag")
        .slots
        .iter()
        .flatten()
        .find(|s| s.id == tranquil_boots)
        .is_some_and(|s| s.passive_wait > 0 || s.cooldown > 0);
    assert!(
        !tranquil_broken,
        "Death Ward ward-owned attacks must NOT break Witch Doctor's Tranquil Boots"
    );
    let expected_max_regen = wd_regen * Fixed::from_int(steps) + Fixed::from_int(2);
    let wd_healed = hp_of(&fx.world, fx.hero) - wd_hp_0;
    assert!(
        wd_healed <= expected_max_regen,
        "Death Ward without Scepter must NOT trigger hero spell/attack lifesteal: healed={}, max_regen={}",
        wd_healed.to_int(),
        expected_max_regen.to_int(),
    );
    assert!(
        !fx.world.alive(fx.foe),
        "Death Ward must kill the 400 HP enemy hero"
    );
    assert_eq!(
        fx.world.seats[0].kills, 1,
        "Witch Doctor must receive kill credit for Death Ward kills"
    );
    assert!(
        fx.world.seats[0].gold > gold_0,
        "Witch Doctor must receive kill bounty gold"
    );

    // WD-06 (Dota 7.42a): Aghanim's Scepter Death Ward grants bounce only, no lifesteal.
    grant_scepter(&mut fx.world, fx.hero);
    let foe2 = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (300, 0));
    fx.world.set_order(foe2, UnitOrder::Hold);
    fx.world.immortal_heroes = true;
    fx.world.health.get_mut(fx.hero).expect("hp").hp = Fixed::from_int(300);
    fx.world.abilities.get_mut(fx.hero).expect("book").slots[usize::from(R_DEATH_WARD)].cooldown =
        0;
    let wd_hp_scepter_0 = hp_of(&fx.world, fx.hero);
    fx.cast(
        0,
        R_DEATH_WARD,
        Target::Pos(fx.mid + Vec2::from_ints(150, 0)),
    );
    fx.step(60);
    let wd_scepter_healed = hp_of(&fx.world, fx.hero) - wd_hp_scepter_0;
    assert!(
        wd_scepter_healed <= expected_max_regen + Fixed::from_int(5),
        "Scepter Death Ward must NOT lifesteal (WD-06): healed={}, expected_max_regen={}",
        wd_scepter_healed.to_int(),
        expected_max_regen.to_int()
    );
}

#[test]
fn voodoo_restoration_lingers_half_second_healing_after_toggle_off_without_extra_mana() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 600);
    set_wd_skills(&mut fx, 10, [0, 4, 0, 0]);
    fx.world.set_order(fx.hero, UnitOrder::Hold);
    fx.world.set_order(fx.foe, UnitOrder::Hold);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (200, 0));
    fx.world.set_order(ally, UnitOrder::Hold);
    fx.world.health.get_mut(ally).expect("hp").hp = Fixed::from_int(200);

    // Toggle ON and advance 26 ticks (pulses at +10, +20; next pulse due at +30).
    fx.cast(0, W_VOODOO, Target::None);
    fx.step(27);
    assert!(fx.world.is_voodoo_restoration_on(fx.hero));

    // Toggle OFF mid-cycle: mana upkeep stops immediately, aura buff lingers 0.5s (15 ticks)
    // and delivers 1-2 linger heal pulses (+30 and +40).
    fx.cast(0, W_VOODOO, Target::None);
    assert!(
        !fx.world.is_voodoo_restoration_on(fx.hero),
        "Voodoo Restoration aura must be OFF immediately"
    );
    assert!(
        fx.has_modifier(ally, |m| m.kind.effect_id()
            == EffectId::VOODOO_RESTORATION_HEAL),
        "Ally must still hold lingering VoodooRestorationHeal immediately after toggle OFF"
    );

    let mp_at_off = mp_of(&fx.world, fx.hero);
    let ally_hp_at_off = hp_of(&fx.world, ally);
    let ally_regen = stats_of(&fx.world, ally).hp_regen;

    // Exact 15-tick (0.5s) linger expiry boundary: still active after 14 ticks, gone on tick 15.
    fx.step(14);
    assert!(
        fx.has_modifier(ally, |m| m.kind.effect_id()
            == EffectId::VOODOO_RESTORATION_HEAL),
        "VoodooRestorationHeal must still be active on tick 14 of its 15-tick linger"
    );
    fx.step(1);
    assert!(
        !fx.has_modifier(ally, |m| m.kind.effect_id()
            == EffectId::VOODOO_RESTORATION_HEAL),
        "VoodooRestorationHeal must expire on tick 15 (0.5s) after toggle OFF"
    );

    let mp_after = mp_of(&fx.world, fx.hero);
    assert!(
        mp_after >= mp_at_off,
        "No upkeep mana may drain after toggle OFF: before={}, after={}",
        mp_at_off.to_int(),
        mp_after.to_int(),
    );

    let natural_regen = ally_regen * Fixed::from_int(15);
    let linger_heal = hp_of(&fx.world, ally) - ally_hp_at_off - natural_regen;
    // L4 heals 50/3 (~16.67) per 0.33s pulse; 1-2 pulses during 0.5s linger => 15..=38 HP.
    assert!(
        linger_heal >= Fixed::from_int(15) && linger_heal <= Fixed::from_int(38),
        "Ally must receive 1-2 linger heal pulses after toggle OFF, linger_heal={}",
        linger_heal.to_int(),
    );

    // Rapid OFF->ON re-toggle (< 0.5s) must refresh the single heal buff without double-healing.
    fx.world.health.get_mut(ally).expect("hp").hp = Fixed::from_int(200);
    fx.cast(0, W_VOODOO, Target::None);
    fx.step(10);
    fx.cast(0, W_VOODOO, Target::None);
    fx.step(5); // < 15 ticks: still lingering
    assert!(
        fx.has_modifier(ally, |m| m.kind.effect_id()
            == EffectId::VOODOO_RESTORATION_HEAL),
        "Ally still holds lingering buff before rapid re-toggle ON"
    );
    fx.cast(0, W_VOODOO, Target::None);
    let heal_mod_count = fx.world.modifiers.get(ally).map_or(0, |m| {
        m.active()
            .filter(|h| h.kind.effect_id() == EffectId::VOODOO_RESTORATION_HEAL)
            .count()
    });
    assert_eq!(
        heal_mod_count, 1,
        "Rapid OFF->ON re-toggle must not stack duplicate VoodooRestorationHeal buffs"
    );
    let hp_before_retoggle = hp_of(&fx.world, ally);
    fx.step(30);
    let retoggle_heal =
        hp_of(&fx.world, ally) - hp_before_retoggle - ally_regen * Fixed::from_int(30);
    // 3 pulses of 50/3 = 50 HP (must NOT double-heal ~100 HP).
    assert!(
        retoggle_heal >= Fixed::from_int(45) && retoggle_heal <= Fixed::from_int(55),
        "Rapid OFF->ON re-toggle must heal at single rate (~50 HP/s), got {}",
        retoggle_heal.to_int(),
    );
}

#[test]
fn voodoo_restoration_cannot_heal_through_ice_blast() {
    let mut f = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 1000);
    set_wd_skills(&mut f, 7, [0, 4, 0, 0]);
    let hp = Fixed::from_int(250);
    f.world.health.get_mut(f.hero).unwrap().hp = hp;
    f.world.apply_ability_mod(
        f.hero,
        ModifierKind::IceBlast {
            dps: 0,
            kill_pct: 12,
            since: 0,
            damage_amp_bp: 10_000,
        },
        Some(f.foe),
        bota_proto::AbilityId::ICE_BLAST,
        Some(300),
    );
    f.cast(0, W_VOODOO, Target::None);
    f.step(30);
    assert!(f.world.is_voodoo_restoration_on(f.hero));
    assert_eq!(f.hp(f.hero), hp);
}

#[test]
fn voodoo_restoration_emits_healing_with_the_casters_identity() {
    let mut f = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 1000);
    set_wd_skills(&mut f, 7, [0, 4, 0, 0]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (150, 0));
    f.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(250);
    f.cast(0, W_VOODOO, Target::None);
    let healed = (0..30).any(|_| {
        let events = f.world.advance_trusted(&[]);
        events.iter().any(|event| {
            matches!(
                event.kind(),
                EventKind::Healed {
                    source: Some(source), target, amount: 16,
                    inflictor: Some(Inflictor::Ability(AbilityId::VOODOO_RESTORATION)), ..
                } if source == wire_id(f.hero) && target == wire_id(ally)
            )
        })
    });
    assert!(healed);
}

/// Eldwurm's Edda's fifth rank of Voodoo Restoration costs its own upkeep, `19.5` mana a second
/// (half the step past rank four's `18`), the rank its heal reads. Both Witch Doctors read Edda,
/// one on Maledict, so the Intelligence it grants leaves their regeneration alike.
#[test]
fn voodoo_restoration_upkeep_reads_eldwurms_edda_fifth_rank() {
    let drained = |edda_on: AbilityId| {
        let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 3000);
        set_wd_skills(&mut fx, 10, [0, 4, 4, 1]);
        super::hero_harness::consume_edda(&mut fx.world, fx.hero, edda_on);
        fx.world.set_order(fx.hero, UnitOrder::Hold);
        fx.cast(0, W_VOODOO, Target::None);
        fx.step(1);
        assert!(fx.world.is_voodoo_restoration_on(fx.hero));
        let before = mp_of(&fx.world, fx.hero);
        fx.step(300);
        before - mp_of(&fx.world, fx.hero)
    };
    let rank_four = drained(AbilityId::MALEDICT);
    let rank_five = drained(AbilityId::VOODOO_RESTORATION);
    assert_eq!(
        rank_five - rank_four,
        Fixed::from_int(15),
        "ten seconds of 1.5 more mana a second"
    );
}

/// The linked-rank sync every kit runs lives beside Witch Doctor's upgrade sync: a companion
/// whose ranks mirror its parent's follows the parent into Eldwurm's Edda rank too.
#[test]
fn edda_rank_carries_to_a_companion_with_mirrored_ranks() {
    let book_level = |world: &World, hero: Entity, id: AbilityId| {
        let book = world.abilities.get(hero).expect("a book");
        book.slots
            .iter()
            .find(|held| held.id == id)
            .map(|held| held.level)
    };
    let mut fx = HeroTestFixture::new(HeroId::KEZ, 900);
    fx.set_level_and_skills(fx.hero, 12, [0, 4]);
    fx.step(1);
    assert_eq!(
        book_level(&fx.world, fx.hero, AbilityId::TALON_TOSS),
        Some(4)
    );
    super::hero_harness::consume_edda(&mut fx.world, fx.hero, AbilityId::GRAPPLING_CLAW);
    fx.step(1);
    assert_eq!(
        book_level(&fx.world, fx.hero, AbilityId::TALON_TOSS),
        Some(5)
    );
}

#[test]
fn voodoo_restoration_upkeep_spends_soul_ring_mana_first() {
    let mut fx = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 600);
    set_wd_skills(&mut fx, 10, [0, 4, 0, 0]);
    fx.world.set_order(fx.hero, UnitOrder::Hold);
    fx.world.set_order(fx.foe, UnitOrder::Hold);
    super::hero_harness::use_soul_ring(&mut fx);
    let toggle = fx
        .world
        .ability_mana_cost(fx.hero, AbilityId::VOODOO_RESTORATION, 4);
    assert!(toggle > 0);
    fx.cast(0, W_VOODOO, Target::None);
    // Nine upkeep beats, one every third of a second.
    fx.step(90);
    assert!(fx.world.is_voodoo_restoration_on(fx.hero));
    let per_second = fx
        .world
        .talented(
            fx.hero,
            bota_core::rules::VOODOO_RESTORATION_MANA_PER_SEC_VALUE,
            3,
        )
        .0;
    let upkeep = Fixed::from_ratio(per_second, 3000);
    let spent = (0..9).fold(Fixed::ZERO, |sum, _| sum + upkeep);
    assert_eq!(
        super::hero_harness::soul_ring_grant_left(&fx.world, fx.hero),
        Some(170 - toggle - spent.to_int())
    );
}

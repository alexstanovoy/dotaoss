//! End-to-end tests for Viper (`npc_dota_hero_viper`) at Dota 7.42 numbers.

use bota_core::{ModifierKind, Talent, rules};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, Fixed, HeroId, Inflictor, Order, Target, Team,
    Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, grant_talent, stats_of,
};
use crate::game::{Hit, Modifier, Place, wire_id};

/// Helper: sets Viper's Q(0), W(1), E(2), R(4) levels (slot 3 is Scepter-granted Nose Dive).
fn set_viper_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    f.set_level_and_skills(f.hero, hero_level, [q, w, e, 0]);
    if let Some(book) = f.world.abilities.get_mut(f.hero)
        && let Some(slot) = book.slots.get_mut(4)
    {
        slot.level = r;
    }
    f.world.refresh_stats();
    if let Some(s) = f.world.stats.get(f.hero).copied() {
        if let Some(hp) = f.world.health.get_mut(f.hero) {
            hp.hp = s.max_hp;
        }
        if let Some(mp) = f.world.mana.get_mut(f.hero) {
            mp.mana = s.max_mana;
        }
    }
}

#[test]
fn viper_base_stats_and_talents_match_742() {
    let f = HeroTestFixture::new(HeroId::VIPER, 400);
    let s = stats_of(&f.world, f.hero);
    assert_eq!(s.attributes.strength, Fixed::from_int(21));
    assert_eq!(s.attributes.agility, Fixed::from_int(21));
    assert_eq!(s.attributes.intelligence, Fixed::from_int(17));
    assert_eq!(s.damage, 48);
    assert_eq!(s.damage_spread, 2);
    assert_eq!(s.attack_range, Fixed::from_int(575));
    assert_eq!(s.attack_time, 1700);
    assert_eq!(s.move_speed, Fixed::from_int(275));
    assert_eq!(s.vision, Fixed::from_int(800));
    assert_eq!(bota_core::VIPER.day_vision, 1800);
    assert_eq!(bota_core::VIPER.night_vision, 800);
    let book = f.world.abilities.get(f.hero).expect("book");
    assert_eq!(book.slots.len(), 5);
    assert_eq!(book.slots[0].id, AbilityId::POISON_ATTACK);
    assert_eq!(book.slots[1].id, AbilityId::NETHERTOXIN);
    assert_eq!(book.slots[2].id, AbilityId::CORROSIVE_SKIN);
    assert_eq!(book.slots[3].id, AbilityId::NOSE_DIVE);
    assert_eq!(book.slots[4].id, AbilityId::VIPER_STRIKE);
    assert_eq!(book.slots[3].level, 0, "Nose Dive locked without Scepter");
}

#[test]
fn poison_attack_autocast_stacking_dot_slow_mr_and_shard() {
    let mut f = HeroTestFixture::new(HeroId::VIPER, 400);
    set_viper_skills(&mut f, 15, 4, 0, 0, 0);
    // Disable enemy auto-attack movement so we observe clean slow & MR changes.
    f.world.immortal_heroes = true;
    let base_ms = stats_of(&f.world, f.foe).move_speed;
    let base_mr = stats_of(&f.world, f.foe).magic_resist_bp;
    let base_armor = stats_of(&f.world, f.foe).armor;

    // Toggle autocast on Poison Attack (slot 0) via Order::ToggleAuto.
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(0),
        },
    );
    assert!(f.world.ability_auto_cast(f.hero, AbilityId::POISON_ATTACK));

    // Order Viper to attack foe; let several attacks land.
    let mana_before = f.world.mana.get(f.hero).expect("mana").mana.to_int();
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(60);
    let mana_after = f.world.mana.get(f.hero).expect("mana").mana.to_int();
    assert!(
        mana_after < mana_before,
        "autocast Poison Attack spends mana"
    );

    let stacks = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::ViperPoisonAttack { stacks, .. } => Some(stacks),
                _ => None,
            })
        })
        .expect("Poison Attack debuff applied");
    assert!((1..=6).contains(&stacks));
    assert!(stats_of(&f.world, f.foe).move_speed < base_ms);
    assert!(stats_of(&f.world, f.foe).magic_resist_bp < base_mr);

    // Grant Aghanim's Shard + L15 +15% talent and stack up to 8 stacks with armor shred.
    grant_shard(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, Talent::PoisonAttackPct);
    f.step(300);
    let shard_stacks = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::ViperPoisonAttack { stacks, .. } => Some(stacks),
                _ => None,
            })
        })
        .expect("Poison Attack debuff with Shard");
    assert_eq!(shard_stacks, 8, "Shard raises Poison Attack cap to 8");
    assert!(
        stats_of(&f.world, f.foe).armor <= base_armor - Fixed::from_int(8),
        "Shard shreds -1 armor per stack"
    );

    // Shard enables Poison Attack on enemy buildings (40% building damage).
    let tower = f.world.spawn_building(
        bota_core::tower_def(1),
        Team::Dire,
        f.mid + Vec2::from_ints(0, 400),
        Place::Tower { lane: 1, tier: 1 },
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    if let Some(m) = f.world.mana.get_mut(f.hero) {
        m.mana = Fixed::from_int(500);
    }
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(tower)),
        },
    );
    f.step(60);
    assert!(
        f.has_modifier(tower, |m| matches!(
            m.kind,
            ModifierKind::ViperPoisonAttack { .. }
        )),
        "Shard Poison Attack affects buildings"
    );
}

#[test]
fn nethertoxin_ramping_dot_attack_slow_and_l25_expanding_radius() {
    let mut f = HeroTestFixture::new(HeroId::VIPER, 480);
    set_viper_skills(&mut f, 25, 0, 4, 0, 0);
    grant_talent(&mut f.world, f.hero, Talent::NethertoxinDps);
    grant_talent(&mut f.world, f.hero, Talent::NethertoxinRadius);
    f.world.immortal_heroes = true;

    let base_as = stats_of(&f.world, f.foe).attack_speed;
    // Keep foe stationary at 480u so it does not walk into the initial 400u pool.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Rooted, None, None, Some(120)),
    );
    // Cast Nethertoxin at mid (480 units from foe; base radius 400 does NOT reach foe initially).
    f.cast(0, 1, Target::Pos(f.mid));
    f.step(10); // cast point (6 ticks) + projectile arrives at mid
    assert!(
        !f.has_modifier(f.foe, |m| matches!(
            m.kind,
            ModifierKind::ViperNethertoxin { .. }
        )),
        "foe at 480 is outside initial 400 radius"
    );

    // After 2.5s (75 ticks), L25 talent (+25 every 0.5s) expands radius past 480 -> hits foe!
    let hp_before = f.hp(f.foe);
    f.step(90);
    assert!(
        f.has_modifier(f.foe, |m| matches!(
            m.kind,
            ModifierKind::ViperNethertoxin { .. }
        )),
        "L25 expanding Nethertoxin reaches foe at 480"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).attack_speed,
        base_as - Fixed::from_int(60),
        "Level 4 Nethertoxin slows attack speed by 60"
    );
    f.step(60);
    assert!(f.hp(f.foe) < hp_before, "Nethertoxin deals ramping DoT");
}

#[test]
fn corrosive_skin_passive_mr_retaliation_break_and_scepter() {
    let mut f = HeroTestFixture::new(HeroId::VIPER, 300);
    set_viper_skills(&mut f, 10, 0, 4, 4, 0);
    grant_talent(&mut f.world, f.hero, Talent::CorrosiveSkinDps);

    // Passive +25% multiplicative Magic Resistance at level 4.
    let mr_with_cs = stats_of(&f.world, f.hero).magic_resist_bp;
    // Break disables Corrosive Skin's passive MR.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    let mr_broken = stats_of(&f.world, f.hero).magic_resist_bp;
    assert!(
        mr_with_cs > mr_broken,
        "Corrosive Skin grants Magic Resistance when unbroken"
    );
    f.world
        .take_modifier(f.hero, ModifierKind::Broken, Some(f.foe));
    f.world.refresh_stats();

    // Enemy damages Viper within 1200 -> receives CorrosiveSkinSlow with 1.0s Magical DoT.
    let foe_as_before = stats_of(&f.world, f.foe).attack_speed;
    let foe_hp_before = f.hp(f.foe);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        50,
        DamageKind::Magical,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert!(f.has_modifier(f.foe, |m| matches!(
        m.kind,
        ModifierKind::CorrosiveSkinSlow { .. }
    )));
    assert_eq!(
        stats_of(&f.world, f.foe).attack_speed,
        foe_as_before - Fixed::from_int(36)
    );
    f.step(35);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Corrosive Skin ticks Magical DoT"
    );

    // Scepter: 4x AS slow within 500 radius, and standing in Nethertoxin boosts MR up to +50%.
    grant_scepter(&mut f.world, f.hero);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        50,
        DamageKind::Magical,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert_eq!(
        stats_of(&f.world, f.foe).attack_speed,
        foe_as_before - Fixed::from_int(36 * 4),
        "Scepter applies 4x Corrosive Skin AS slow within 500 radius"
    );

    // Cast Nethertoxin on self -> Scepter ramps Corrosive Skin MR higher over 4.0s.
    f.cast(0, 1, Target::Pos(f.mid));
    f.step(130);
    let mr_boosted = stats_of(&f.world, f.hero).magic_resist_bp;
    assert!(
        mr_boosted > mr_with_cs,
        "Scepter standing in Nethertoxin boosts Corrosive Skin MR"
    );
}

#[test]
fn viper_strike_pierces_immunity_breaks_decays_slow_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::VIPER, 400);
    set_viper_skills(&mut f, 25, 0, 0, 0, 3);
    grant_talent(&mut f.world, f.hero, Talent::ViperStrikeDuration);
    grant_talent(&mut f.world, f.hero, Talent::ViperStrikeDps);
    grant_talent(&mut f.world, f.hero, Talent::ViperStrikeCost);
    f.world.immortal_heroes = true;

    // L25 talent halves Viper Strike mana cost (200 -> 100) and cooldown (30s -> 15s).
    assert_eq!(
        f.world
            .ability_mana_cost(f.hero, AbilityId::VIPER_STRIKE, 3),
        100
    );
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::VIPER_STRIKE, 3),
        15 * rules::TICKS_PER_SECOND
    );

    // Target is Debuff Immune: Viper Strike still pierces!
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();

    let hp_before = f.hp(f.foe);
    let ms_before = stats_of(&f.world, f.foe).move_speed;
    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(20); // cast point + 1500 u/s projectile travel over 400 units

    assert!(
        f.has_modifier(f.foe, |m| matches!(
            m.kind,
            ModifierKind::ViperStrike { .. }
        )),
        "Viper Strike pierces Debuff Immunity"
    );
    assert!(f.world.broken(f.foe), "Viper Strike applies Break");
    let ms_early = stats_of(&f.world, f.foe).move_speed;
    assert!(ms_early < ms_before, "Viper Strike slows movement speed");

    // Undispellable: basic dispel leaves Viper Strike intact.
    assert!(
        !bota_core::effect_def(EffectId::VIPER_STRIKE_SLOW)
            .expect("def")
            .dispellable
    );

    // Slow decays over time and DoT ticks every 1.0s.
    f.step(120);
    let ms_late = stats_of(&f.world, f.foe).move_speed;
    assert!(ms_late > ms_early, "Viper Strike slow decays over duration");
    assert!(f.hp(f.foe) < hp_before, "Viper Strike deals Magical DoT");
}

#[test]
fn viper_strike_blocked_by_spell_block_on_impact() {
    let mut f = HeroTestFixture::new(HeroId::VIPER, 400);
    set_viper_skills(&mut f, 6, 0, 0, 0, 1);
    give_spell_block(&mut f.world, f.foe);
    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(
        !f.has_modifier(f.foe, |m| matches!(
            m.kind,
            ModifierKind::ViperStrike { .. }
        )),
        "Spell Block absorbs Viper Strike on impact"
    );
}

#[test]
fn nose_dive_scepter_dive_spawns_nethertoxin_and_corrosive_skin_through_break() {
    let mut f = HeroTestFixture::new(HeroId::VIPER, 500);
    set_viper_skills(&mut f, 12, 0, 3, 4, 0);
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[3].level,
        1,
        "Scepter unlocks Nose Dive"
    );

    // Break Viper to verify Nose Dive still applies Corrosive Skin on landing.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats();

    let dest = f.mid + Vec2::from_ints(450, 0);
    f.cast(0, 3, Target::Pos(dest));
    f.step(5); // cast point (3 ticks) -> in flight
    assert!(
        f.wears(f.hero, ModifierKind::ViperNoseDive),
        "Viper wears Nose Dive modifier while diving"
    );

    f.step(30); // lands at dest (450 / 700s ~= 20 ticks)
    assert!(!f.wears(f.hero, ModifierKind::ViperNoseDive));
    assert!(
        f.world
            .pos(f.hero)
            .is_some_and(|p| p.within(dest, Fixed::from_int(48))),
        "Viper lands at Nose Dive destination"
    );
    assert!(
        !f.world.viper.pools.is_empty(),
        "Nose Dive releases a Nethertoxin pool on landing"
    );
    assert!(
        f.has_modifier(f.foe, |m| matches!(
            m.kind,
            ModifierKind::CorrosiveSkinSlow { .. }
        )),
        "Nose Dive splashes Corrosive Skin even while Viper is Broken"
    );
}

#[test]
fn predator_innate_scales_with_missing_hp_level_talent_and_respects_break() {
    let mut f = HeroTestFixture::new(HeroId::VIPER, 400);
    set_viper_skills(&mut f, 20, 0, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, Talent::PredatorDamage);
    f.world.immortal_heroes = true;

    // Lower foe to 50% HP so Predator deals substantial missing-HP damage.
    let half = f.max_hp(f.foe) / Fixed::from_int(2);
    f.world.health.get_mut(f.foe).expect("hp").hp = half;

    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    let mut saw_predator = false;
    for _ in 0..30 {
        let events = f.world.step();
        for ev in events {
            if let crate::game::Event::Fact {
                kind:
                    bota_proto::EventKind::Damaged {
                        inflictor: Some(Inflictor::Ability(AbilityId::PREDATOR)),
                        amount,
                        ..
                    },
                ..
            } = ev
                && amount > 0
            {
                saw_predator = true;
            }
        }
    }
    assert!(
        saw_predator,
        "Predator innate deals separate Physical damage instance on missing HP"
    );

    // Predator Physical damage pierces Debuff Immunity (BKB).
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(120)),
    );
    f.world.refresh_stats();
    let mut saw_bkb_predator = false;
    for _ in 0..45 {
        let events = f.world.step();
        for ev in events {
            if let crate::game::Event::Fact {
                kind:
                    bota_proto::EventKind::Damaged {
                        inflictor: Some(Inflictor::Ability(AbilityId::PREDATOR)),
                        amount,
                        ..
                    },
                ..
            } = ev
                && amount > 0
            {
                saw_bkb_predator = true;
            }
        }
    }
    assert!(
        saw_bkb_predator,
        "Predator Physical damage pierces Debuff Immunity (BKB)"
    );
    f.world
        .take_modifier(f.foe, ModifierKind::SpellImmunity, None);
    f.world.refresh_stats();

    // While Broken, Predator does not proc.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats();
    let mut saw_broken_predator = false;
    for _ in 0..45 {
        let events = f.world.step();
        for ev in events {
            if let crate::game::Event::Fact {
                kind:
                    bota_proto::EventKind::Damaged {
                        inflictor: Some(Inflictor::Ability(AbilityId::PREDATOR)),
                        ..
                    },
                ..
            } = ev
            {
                saw_broken_predator = true;
            }
        }
    }
    assert!(
        !saw_broken_predator,
        "Break disables Predator innate damage"
    );
}

#[test]
fn viper_strike_tick_count_5_in_6s_and_6_in_7s_with_talent() {
    let count_ticks = |with_talent: bool| -> u32 {
        let mut f = HeroTestFixture::new(HeroId::VIPER, 400);
        set_viper_skills(&mut f, 10, 0, 0, 0, 1);
        if with_talent {
            grant_talent(&mut f.world, f.hero, Talent::ViperStrikeDuration);
        }
        f.world.immortal_heroes = true;
        f.cast(0, 4, Target::Unit(wire_id(f.foe)));
        let mut beats = 0;
        for _ in 0..260 {
            for ev in f.world.step() {
                if let crate::game::Event::Fact {
                    kind:
                        bota_proto::EventKind::Damaged {
                            inflictor: Some(Inflictor::Ability(AbilityId::VIPER_STRIKE)),
                            amount,
                            ..
                        },
                    ..
                } = ev
                    && amount > 0
                {
                    beats += 1;
                }
            }
        }
        beats
    };
    assert_eq!(count_ticks(false), 5, "6.0s Viper Strike deals 5 DoT ticks");
    assert_eq!(
        count_ticks(true),
        6,
        "7.0s Viper Strike with L10 +1s talent deals 6 DoT ticks"
    );
}

#[test]
fn viper_state_hash_determinism_and_fog_privacy() {
    use crate::engine::Specimen;
    let mut f = HeroTestFixture::new(HeroId::VIPER, 400);
    set_viper_skills(&mut f, 6, 0, 1, 0, 1);
    let h0 = f.world.hash();
    assert_eq!(f.world.viper, crate::game::ViperState::default());

    let mut cloned = f.world.clone();
    cloned.viper = crate::game::ViperState::high();
    assert_ne!(
        h0,
        cloned.hash(),
        "non-empty ViperState changes world state hash"
    );

    // Deterministic replay: two identical worlds casting Nethertoxin match bit-for-bit.
    let mut w1 = f.world.clone();
    let mut w2 = f.world.clone();
    let dest = f.mid + Vec2::from_ints(300, 0);
    for w in [&mut w1, &mut w2] {
        super::hero_harness::cast_for(w, 0, 1, Target::Pos(dest));
        super::hero_harness::step_ticks(w, 60);
    }
    assert_eq!(w1.hash(), w2.hash());

    // Fog-of-war privacy: hidden Viper casting Nethertoxin far away does not leak to Dire view.
    let mut fog = HeroTestFixture::new(HeroId::VIPER, 3000);
    fog.world.all_vision = false;
    set_viper_skills(&mut fog, 6, 0, 1, 0, 0);
    fog.world.refresh_sight();
    assert!(!fog.world.shows(Team::Dire, fog.hero));
    fog.cast(0, 1, Target::Pos(fog.mid));
    fog.step(15);
    let dire_view = fog.world.view(Team::Dire);
    assert!(
        dire_view
            .units
            .iter()
            .all(|u| u.hero != Some(HeroId::VIPER)),
        "hidden Viper must not leak into enemy fog-of-war view"
    );
}

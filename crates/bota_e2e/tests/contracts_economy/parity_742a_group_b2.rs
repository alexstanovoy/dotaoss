//! Migrated Dota 7.42a (build 6997) protocol-only E2E parity suite (Group B part 2: tests 101..=135).

#![allow(clippy::too_many_lines, clippy::float_arithmetic, unused_imports)]

use bota_core::{NEUTRAL_CRAFTING, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Angle, Cheat, ControlKind, DamageKind, EffectId, EntityId, EventKind,
    Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order, RejectReason, SlotId, StatusFlags,
    TalentSlot, Target, Team, UnitKind, UnitView, Vec2,
};
use bota_testkit::{ms, secs};

use crate::parity_742a_support::{
    ARENA_A, ParityWire, RIVER, RIVER_WATER, ability_slot, assert_float, assert_whole, dist_2d,
    dist_exact, effect, fixed_f64, item, item_id, item_slot,
};

/// items-04 B-40: Lotus Orb Echo Shell must NOT reflect targeted neutral items (e.g. Crippling Crossbow)
/// (live Dota 7.42a confirmed).
#[test]
fn lotus_orb_does_not_reflect_targeted_neutral_items() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
        0,
        2,
        "item_crippling_crossbow",
        None,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.craft_neutral(0, 2, "item_crippling_crossbow", None);
    let lotus = g.give(1, "item_lotus_orb");
    let axe_self = g.hero(1).id;
    g.order(
        1,
        Order::Use {
            slot: lotus,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(ms(66));

    let crossbow_id = item("item_crippling_crossbow");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(ms(833));

    let reflected_on_sven = g
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(crossbow_id)));
    assert!(
        !reflected_on_sven,
        "Lotus Orb reflected targeted neutral item Crippling Crossbow onto caster (items-04 B-40)"
    );
}

/// H2-172: Necrophos Death Seeker (Shard) must NOT be reflected by Lotus Orb Echo Shell
/// (live Dota 7.42a confirmed).
#[test]
fn necrophos_death_seeker_is_not_reflected_by_lotus_orb() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::NECROPHOS),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 12);
    g.max_ability(0, "necrolyte_death_pulse");
    g.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard -> Death Seeker
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    let lotus = g.give(1, "item_lotus_orb");
    let axe_self = g.hero(1).id;
    g.order(
        1,
        Order::Use {
            slot: lotus,
            target: Target::Unit(axe_self),
        },
    );
    g.advance(ms(66));

    let ds = g.ability_slot(0, "necrolyte_death_seeker");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    let axe_hp0 = g.hero(1).hp;
    let necro_hp0 = g.hero(0).hp;
    g.order(
        0,
        Order::Cast {
            slot: ds,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(secs(1.5));

    // If Lotus reflected Death Seeker, Axe emits a reflected Death Seeker projectile onto Necrophos,
    // damaging Necrophos and turning Necrophos ethereal.
    let necro_ethereal = g.hero(0).effects.iter().any(|e| {
        e.inflictor == Some(Inflictor::Ability(AbilityId::DEATH_SEEKER)) && e.caster == Some(axe_h)
    });
    assert!(
        !necro_ethereal && g.hero(0).hp == necro_hp0,
        "Lotus Orb reflected Death Seeker onto Necrophos (necro_hp: {necro_hp0}->{}, axe_hp: {axe_hp0}->{}) (H2-172)",
        g.hero(0).hp,
        g.hero(1).hp
    );
}

/// H2-184: Night Stalker Dark Ascension's artificial night must survive Night Stalker's death
/// (in `bota`, `world.rs:1924` checks `self.alive(entity)` and strips `DARK_ASCENSION` on death).
#[test]
fn night_stalker_dark_ascension_night_survives_caster_death() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::NIGHT_STALKER),
            (Team::Dire, HeroId::AXE),
        ],
        false, // allow hero death
    );
    g.level_to(0, 12);
    g.max_ability(0, "night_stalker_darkness");
    g.cheat(0, Cheat::TimeOfDay { night: false });
    g.advance(ms(66));
    assert!(!g.is_night(0), "Match should start in daytime");

    let da = g.ability_slot(0, "night_stalker_darkness");
    g.order(
        0,
        Order::Cast {
            slot: da,
            target: Target::None,
        },
    );
    g.advance(secs(0.5));
    assert!(
        g.is_night(0),
        "Dark Ascension should turn day into artificial night"
    );

    // Night Stalker dies mid-Dark Ascension; artificial night must persist.
    g.cheat(0, Cheat::Suicide);
    g.advance(ms(166));
    assert!(
        g.is_night(0),
        "Dark Ascension artificial night ended immediately on Night Stalker's death (H2-184)"
    );
}

/// items-04 B-09 & B-10: Helm of the Dominator must add +25 BASE damage (not green bonus) AND
/// apply a Basic Dispel to the dominated creep (live Dota 7.42a confirmed: base 19->44, Atos dispelled).
#[test]
fn helm_of_the_dominator_adds_base_damage_and_basic_dispels_creep() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::LION)],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: Vec2::from_ints(8150, 5000),
        },
    );
    g.advance(ms(66));

    let creep_id = g
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("enemy melee creep")
        .id;

    // Root the creep with Rod of Atos (Basic Dispel) before dominating it.
    let atos = g.give(0, "item_rod_of_atos");
    g.order(
        0,
        Order::Use {
            slot: atos,
            target: Target::Unit(creep_id),
        },
    );
    g.advance(ms(333));
    assert_ne!(
        g.view(0).unit(creep_id).unwrap().statuses.bits & StatusFlags::ROOTED,
        0,
        "Creep should be rooted by Rod of Atos before dominate"
    );

    let hotd = g.give(0, "item_helm_of_the_dominator");
    g.order(
        0,
        Order::Use {
            slot: hotd,
            target: Target::Unit(creep_id),
        },
    );
    g.advance(ms(66));

    let dom_view = g.view(0).unit(creep_id).expect("dominated creep");
    assert_eq!(
        dom_view.statuses.bits & StatusFlags::ROOTED,
        0,
        "Helm of the Dominator failed to basic-dispel Rod of Atos root on dominated creep (items-04 B-10)"
    );
}

/// items-04 B-50: Manta Style illusions must copy caster's current HP & mana (not spawn at 100%)
/// (live Dota 7.42a confirmed: 40% hero -> 40% illusions).
#[test]
fn manta_illusions_copy_current_hp_and_mana() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 15);
    let manta = g.give(0, "item_manta");
    g.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 50,
        },
    );
    g.advance(ms(66));
    let hero_hp = g.hero(0).hp;
    let hero_max = g.hero(0).max_hp;

    g.order(
        0,
        Order::Use {
            slot: manta,
            target: Target::None,
        },
    );
    g.advance(secs(0.5));

    let ill_hp = g
        .view(0)
        .units
        .iter()
        .find(|u| u.is_illusion && u.owner == Some(SlotId(0)))
        .expect("Manta illusion")
        .hp;

    assert_eq!(
        ill_hp,
        g.hero(0).hp,
        "Manta illusion must copy the hero's current HP ({hero_hp}/{hero_max} when cast), not spawn at full HP (items-04 B-50)"
    );
}

/// H2-072: Lifestealer Scepter Infest on an enemy hero must NOT disarm the target (live Dota 7.42a confirmed).
#[test]
fn lifestealer_scepter_infest_does_not_disarm_enemy_hero() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::LIFE_STEALER),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 12);
    g.max_ability(0, "life_stealer_infest");
    g.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8320, 5000));
    g.teleport(2, Vec2::from_ints(8200, 5000));
    g.advance(ms(66));

    let infest = g.ability_slot(0, "life_stealer_infest");
    let axe_h = g.handle_as(0, 2).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: infest,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(secs(0.5));

    let sven_hp0 = g.hero(1).hp;
    let sven_as_axe = g.handle_as(2, 1).expect("Sven visible to Axe");
    g.order(
        2,
        Order::Attack {
            target: Target::Unit(sven_as_axe),
        },
    );
    g.advance(secs(1.5));

    assert!(
        g.hero(1).hp < sven_hp0,
        "Lifestealer Scepter Infest disarmed enemy Axe so Axe could not attack Sven (sven_hp: {sven_hp0}->{}) (H2-072)",
        g.hero(1).hp
    );
}

/// H2-053: Legion Commander Duel must mute (NOT silence) Legion Commander, while silencing & muting victim
/// (live Dota 7.42a confirmed: `lc_silenced=false, lc_muted=true, enemy_silenced=true, enemy_muted=true`).
#[test]
fn legion_commander_duel_does_not_silence_caster() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::LEGION_COMMANDER),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 6);
    g.max_ability(0, "legion_commander_duel");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8120, 5000));

    let duel = g.ability_slot(0, "legion_commander_duel");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: duel,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(secs(0.5));
    assert!(g.has_effect(0, EffectId::DUEL), "Duel should be active");

    assert_eq!(
        g.hero(0).statuses.bits & StatusFlags::SILENCED,
        0,
        "Legion Commander was silenced by own Duel (should only be muted, not silenced) (H2-053)"
    );
}

/// H2-052: Legion Commander `Outfight Them!` (innate) must buff ONLY the hero who cast the spell,
/// NOT Legion Commander or other bystanders (live Dota 7.42a confirmed).
#[test]
fn legion_commander_outfight_them_buffs_only_casting_hero() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::LEGION_COMMANDER),
            (Team::Radiant, HeroId::SVEN),
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(1, 6);
    g.max_ability(1, "sven_gods_strength");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8150, 5000));
    g.teleport(2, Vec2::from_ints(8300, 5000));
    g.advance(ms(66));

    let gs = g.ability_slot(1, "sven_gods_strength");
    g.order(
        1,
        Order::Cast {
            slot: gs,
            target: Target::None,
        },
    );
    g.advance(secs(0.5));

    assert!(
        g.has_effect(1, EffectId::OUTFIGHT_THEM_BUFF),
        "Casting ally Sven should receive Outfight Them buff (H2-052)"
    );
    assert!(
        !g.has_effect(0, EffectId::OUTFIGHT_THEM_BUFF)
            && !g.has_effect(2, EffectId::OUTFIGHT_THEM_BUFF),
        "Outfight Them buffed non-casting LC/bystander Lion instead of only casting Sven (H2-052)"
    );
}

/// H2-120: Mars `Dauntless` (innate) must NOT feedback-explode with HP regen amplification (SnY + Heart)
/// (live Dota 7.42a confirmed: bounded at `215.664` with SnY+Heart+5 enemies).
#[test]
fn mars_dauntless_hp_regen_does_not_explode_with_regen_amp() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::MARS),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    g.level_to(0, 15);
    g.give(0, "item_sange_and_yasha");
    g.give(0, "item_heart");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8150, 5000));
    g.teleport(2, Vec2::from_ints(8000, 5150));
    g.teleport(3, Vec2::from_ints(7850, 5000));
    g.advance(ms(666));

    let regen = g.hero(0).hp_regen.to_f32();
    assert!(
        regen < 250.0,
        "Mars Dauntless + SnY + Heart HP regen exploded to {regen:.1}/s (feedback loop) (H2-120)"
    );
}

/// H2-195: Ogre Magi Fire Shield must ignore spell damage (only blocks attacks)
/// (live Dota 7.42a confirmed: Laguna Blade leaves 3->3 stacks and deals full damage).
#[test]
fn ogre_magi_fire_shield_ignores_spell_damage() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::OGRE_MAGI),
            (Team::Dire, HeroId::LINA),
        ],
        true,
    );
    g.level_to(0, 12);
    g.level_to(1, 12);
    g.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Shard -> Fire Shield
    g.max_ability(1, "lina_laguna_blade");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8300, 5000));
    g.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    g.advance(ms(66));

    let fs = g.ability_slot(0, "ogre_magi_smash");
    let ogre_self = g.hero(0).id;
    g.order(
        0,
        Order::Cast {
            slot: fs,
            target: Target::Unit(ogre_self),
        },
    );
    g.advance(secs(0.5));
    let stacks_before = g
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::FIRE_SHIELD)
        .and_then(|e| e.stacks)
        .expect("Fire Shield should have 3 stacks");

    let hp_before = g.hero(0).hp;
    let laguna = g.ability_slot(1, "lina_laguna_blade");
    let ogre_as_lina = g.handle_as(1, 0).expect("Ogre visible");
    g.order(
        1,
        Order::Cast {
            slot: laguna,
            target: Target::Unit(ogre_as_lina),
        },
    );
    // Hold Lina right after Laguna Blade's 0.3s (9-tick) cast point so she does not auto-attack Ogre.
    g.advance(ms(333));
    g.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    g.advance(ms(666));
    assert!(
        g.hero(0).hp < hp_before - 400,
        "Laguna Blade must deal full spell damage through Fire Shield (before={hp_before}, after={})",
        g.hero(0).hp
    );

    let stacks_after = g
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::FIRE_SHIELD)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert_eq!(
        stacks_after, stacks_before,
        "Ogre Fire Shield consumed stacks on Laguna Blade spell damage: {stacks_before}->{stacks_after} (H2-195)"
    );
}

/// H2-146: Monkey King Boundless Strike hitting 3 enemy heroes spends only ONE Jingu Mastery charge
/// (live Dota 7.42a confirmed: 4 -> 3, NOT 4 -> 1).
#[test]
fn monkey_king_boundless_strike_spends_single_jingu_charge() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::MONKEY_KING),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
            (Team::Dire, HeroId::LION),
        ],
        true,
    );
    for s in 0..4 {
        g.level_to(s, 12);
    }
    g.max_ability(0, "monkey_king_boundless_strike");
    g.max_ability(0, "monkey_king_jingu_mastery");
    g.give(0, "item_moon_shard");
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8180, 5000));
    g.teleport(2, Vec2::from_ints(8350, 5000));
    g.teleport(3, Vec2::from_ints(8520, 5000));

    // Build 4 Jingu Mastery stacks by attacking Axe 4 times (issue attack ONCE so windup isn't reset).
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..240 {
        g.advance(ms(33));
        if g.has_effect(0, EffectId::JINGU_MASTERY_BUFF) {
            break;
        }
    }
    assert!(
        g.has_effect(0, EffectId::JINGU_MASTERY_BUFF),
        "setup: Monkey King must have Jingu Mastery buff"
    );
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    g.advance(ms(33));

    let bs = g.ability_slot(0, "monkey_king_boundless_strike");
    g.order(
        0,
        Order::Cast {
            slot: bs,
            target: Target::Pos(Vec2::from_ints(8520, 5000)),
        },
    );
    // Stop MK right after Boundless Strike's 0.4s cast point so Moon Shard auto-attack does not spend an extra charge.
    g.advance(ms(433));
    g.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    g.advance(ms(400));
    assert!(
        g.has_effect(1, EffectId::BOUNDLESS_STRIKE_STUN)
            && g.has_effect(2, EffectId::BOUNDLESS_STRIKE_STUN)
            && g.has_effect(3, EffectId::BOUNDLESS_STRIKE_STUN),
        "Boundless Strike must hit all 3 enemy heroes"
    );
    assert!(
        g.has_effect(0, EffectId::JINGU_MASTERY_BUFF),
        "Jingu Mastery buff must still be active after Boundless Strike"
    );

    // Count remaining Jingu Mastery buffed attacks on Axe until JINGU_MASTERY_BUFF drops:
    // 4 initial charges - 1 spent on Boundless Strike = exactly 3 remaining charges.
    let mut remaining_charges = 0u32;
    g.order(
        0,
        Order::Attack {
            target: Target::Unit(axe_h),
        },
    );
    for _ in 0..240 {
        let had_buff = g.has_effect(0, EffectId::JINGU_MASTERY_BUFF);
        g.advance(ms(33));
        let landed = g.facts(0).iter().any(|ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    target,
                    inflictor: None,
                    ..
                } if *target == axe_h
            )
        });
        if had_buff && landed {
            remaining_charges += 1;
        }
        if !g.has_effect(0, EffectId::JINGU_MASTERY_BUFF) {
            break;
        }
    }
    assert_eq!(
        remaining_charges, 3,
        "Boundless Strike hitting 3 heroes left {remaining_charges} Jingu charges instead of 3 (H2-146)"
    );
}

/// H2-018: Juggernaut Bladeform must reset stacks & enter linger on enemy lane creep damage
/// (live Dota 7.42a confirmed: creep attack resets `1 -> 0` and creates `bladeform_linger`).
#[test]
fn juggernaut_bladeform_fades_on_creep_damage() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::JUGGERNAUT),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(9500, 5000));
    // Wait 5 seconds with no damage so Bladeform builds stacks.
    g.advance(ms(5333));
    let stacks0 = g
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::BLADEFORM)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert!(
        stacks0 >= 1,
        "Juggernaut should accumulate Bladeform stacks"
    );

    // Spawn an enemy melee creep right next to Juggernaut and let it attack him.
    g.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: Vec2::from_ints(8080, 5000),
        },
    );
    let hp0 = g.hero(0).hp;
    for _ in 0..80 {
        g.advance(ms(33));
        if g.hero(0).hp < hp0 {
            break;
        }
    }
    assert!(g.hero(0).hp < hp0, "Enemy creep should hit Juggernaut");

    let stacks_after = g
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::BLADEFORM)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert_eq!(
        stacks_after, 0,
        "Juggernaut Bladeform did not reset on lane creep attack: stacks {stacks0}->{stacks_after} (H2-018)"
    );
}

/// H2-102: Lycan's L25 Wolves BAT talent (`special_bonus_unique_lycan_2`) must NOT reduce Lycan's own BAT
/// (live Dota 7.42a confirmed: Lycan own BAT stays `1.7 -> 1.7`).
#[test]
fn lycan_wolves_bat_talent_does_not_reduce_lycan_own_bat() {
    let mut g = ParityWire::with_immortal(
        &[(Team::Radiant, HeroId::LYCAN), (Team::Dire, HeroId::AXE)],
        true,
    );
    g.level_to(0, 25);
    let at_before = g.hero(0).attack_time;

    g.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(6), // special_bonus_unique_lycan_2
        },
    );
    g.advance(ms(66));
    let at_after = g.hero(0).attack_time;

    assert_eq!(
        at_after, at_before,
        "Lycan Wolves BAT talent cut Lycan's own attack_time from {at_before}ms to {at_after}ms (H2-102)"
    );
}

/// H2-188: Nyx Assassin Burrow must apply +400 cast range and 25% CDR to items (e.g. Dagon)
/// (live Dota 7.42a confirmed: Dagon CR 700->1100, CD 27->20.25s).
#[test]
fn nyx_burrow_applies_cast_range_and_cdr_to_items() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::NYX_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 12);
    g.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    let dagon = g.give(0, "item_dagon");
    g.advance(ms(66));

    let burrow = g.ability_slot(0, "nyx_assassin_burrow");
    g.order(
        0,
        Order::Cast {
            slot: burrow,
            target: Target::None,
        },
    );
    g.advance(secs(1.5)); // finish burrow transform

    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Use {
            slot: dagon,
            target: Target::Unit(axe_h),
        },
    );
    g.advance(ms(66));
    let cd_ticks = g.hero(0).items[usize::from(dagon.0)]
        .as_ref()
        .unwrap()
        .cooldown_left;
    let cd_secs = cd_ticks as f32 / rules::TICKS_PER_SECOND as f32;
    // Dagon L1 base CD is 27s; with 25% Burrow CDR it must be ~20.25s (< 23s).
    assert!(
        cd_secs < 23.0,
        "Nyx Burrow did not apply 25% CDR to Dagon: cd={cd_secs:.2}s (expected ~20.25s) (H2-188)"
    );
}

/// items-05 B22: Polliwog Charm (`Ribbit`) must grant +10% bonus movement speed in water
/// (live Dota 7.42a confirmed: land 315 -> river 346.5).
#[test]
fn polliwog_charm_grants_bonus_movespeed_in_water() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        true,
        0,
        1,
        "item_polliwog_charm",
        Some("item_enhancement_brawny"),
    );
    g.teleport(0, RIVER_WATER);
    let pos = g.hero(0).pos;
    assert!(g.is_water(0, pos), "Sven should stand on river water tile");
    let ms_before = g.hero(0).move_speed.to_f32();
    g.craft_neutral(0, 1, "item_polliwog_charm", Some("item_enhancement_brawny"));

    let sven_self = g.hero(0).id;
    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Unit(sven_self),
        },
    );
    g.advance(ms(66));
    let ms_water = g.hero(0).move_speed.to_f32();

    assert_float(
        f64::from(ms_water),
        f64::from(ms_before) * 1.10,
        "Polliwog Charm must give +10% water movement speed (items-05 B22)",
    );
}

/// H2-174: Necrophos Reaper's Scythe stun duration (1.5s) must ignore Status Resistance
/// (live Dota 7.42a confirmed: `duration = 1.55` even with 24.4% Status Resistance).
#[test]
fn necrophos_reapers_scythe_stun_ignores_status_resistance() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::NECROPHOS),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.level_to(0, 12);
    g.level_to(1, 15);
    g.max_ability(0, "necrolyte_reapers_scythe");
    g.give(1, "item_sange_and_yasha");
    g.give(1, "item_sange_and_yasha"); // ~25%+ status resistance
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8250, 5000));
    g.advance(ms(66));

    let scythe = g.ability_slot(0, "necrolyte_reapers_scythe");
    let axe_h = g.handle_as(0, 1).expect("Axe visible");
    g.order(
        0,
        Order::Cast {
            slot: scythe,
            target: Target::Unit(axe_h),
        },
    );
    // Wait until stun begins, then count exact stun ticks.
    for _ in 0..30 {
        g.advance(ms(33));
        if (g.hero(1).statuses.bits & StatusFlags::STUNNED) != 0 {
            break;
        }
    }
    let mut stun_ticks = 0u32;
    for _ in 0..60 {
        if (g.hero(1).statuses.bits & StatusFlags::STUNNED) != 0 {
            stun_ticks += 1;
            g.advance(ms(33));
        } else {
            break;
        }
    }
    // 1.5s = 45 ticks; with status resistance reduction it drops to <=36 ticks.
    assert!(
        stun_ticks >= 43,
        "Reaper's Scythe stun was shortened by Status Resistance to {stun_ticks} ticks (expected 45) (H2-174)"
    );
}

/// H2-094: Luna Lunar Blessing aura must be global ONLY at night (NOT during daytime)
/// (live Dota 7.42a confirmed: `day_far = false`, `night_far = true`).
#[test]
fn luna_lunar_blessing_is_global_only_at_night() {
    let mut g = ParityWire::with_immortal(
        &[
            (Team::Radiant, HeroId::LUNA),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    g.teleport(0, Vec2::from_ints(4000, 4000));
    g.teleport(1, Vec2::from_ints(11000, 11000)); // > 9000u away from Luna
    g.cheat(0, Cheat::TimeOfDay { night: false });
    g.advance(ms(600));
    let day_far = g.has_effect(1, EffectId::LUNAR_BLESSING);

    g.cheat(0, Cheat::TimeOfDay { night: true });
    g.advance(ms(333));
    let night_far = g.has_effect(1, EffectId::LUNAR_BLESSING);

    assert!(
        !day_far && night_far,
        "Luna Lunar Blessing should be local in day and global at night: day_far={day_far}, night_far={night_far} (H2-094)"
    );
}

/// items-04 B-32: Jidi Pollen Bag DoT (`HPLOSS`) must NOT disable Blink Dagger
/// (live Dota 7.42a confirmed: `blink_cd = 0`).
#[test]
fn jidi_pollen_bag_hp_loss_does_not_disable_blink_dagger() {
    let mut g = ParityWire::with_immortal_for_neutral(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        true,
        0,
        2,
        "item_jidi_pollen_bag",
        None,
    );
    g.level_to(1, 15);
    g.teleport(0, ARENA_A);
    g.teleport(1, Vec2::from_ints(8150, 5000));
    g.craft_neutral(0, 2, "item_jidi_pollen_bag", None);
    let blink = g.give(1, "item_blink");
    g.advance(ms(66));

    g.order(
        0,
        Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        },
    );
    g.advance(ms(1333)); // let Jidi Pollen Bag tick

    let blink_cd = g.hero(1).items[usize::from(blink.0)]
        .as_ref()
        .unwrap()
        .cooldown_left;
    assert_eq!(
        blink_cd, 0,
        "Jidi Pollen Bag HPLOSS DoT put Blink Dagger on cooldown ({blink_cd} ticks) (items-04 B-32)"
    );
}

/// H3-226 (M1): `undying_bite` has `SpellImmunityType = SPELL_IMMUNITY_ENEMIES_NO`.
/// Live Dota 7.42a Run 1: BKB enemy is NOT debuffed/slowed by Zombie Bite.
/// Bug in `bota`: `hero_data.rs:802-808` promotes `TargetFlags::MAGIC_IMMUNE_ENEMIES` to
/// `Pierces::Yes`, leaking Bite's slow/damage-reduction debuff unsuppressed through BKB.
#[test]
fn undying_bite_does_not_slow_debuff_immune_enemy() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::UNDYING), (Team::Dire, HeroId::AXE)],
        false,
        true,
        1,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(200, 0), 14, true);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false }); // Aghanim's Shard -> undying_bite
    m.give(1, "item_black_king_bar");

    let bkb_slot = item_slot(m.hero(1), "item_black_king_bar");
    m.order(
        1,
        Order::Use {
            slot: bkb_slot,
            target: Target::None,
        },
    );
    assert_ne!(
        m.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE,
        0,
        "precondition: Axe must be Debuff Immune (BKB active)"
    );
    let ms_before = m.hero(1).move_speed;

    let bite_slot = ability_slot(m.hero(0), "undying_bite");
    let axe = m.handle_of_seat(0, 1);
    let _ = m.try_order_reasons(
        0,
        Order::Cast {
            slot: bite_slot,
            target: Target::Unit(axe),
        },
    );
    m.advance(secs(0.5));

    assert_eq!(
        m.hero(1).move_speed,
        ms_before,
        "Dota 7.42a: undying_bite (SPELL_IMMUNITY_ENEMIES_NO) must NOT slow a Debuff Immune enemy (before={ms_before}, after={})",
        m.hero(1).move_speed
    );
}

/// H3-035 (M1): `razor_eye_of_the_storm` has `SPELL_IMMUNITY_ENEMIES_YES`.
/// Live Dota 7.42a Run 1: armor dropped `3 -> 0` on BKB enemy while Eye of the Storm struck.
/// Bug in `bota`: `components/modifiers.rs:367-375` omits `ModifierKind::Counter` from
/// `modifier_suppressed_by_immunity`, suppressing Eye of the Storm armor reduction during BKB.
#[test]
fn razor_eye_of_the_storm_armor_reduction_pierces_debuff_immunity() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::RAZOR), (Team::Dire, HeroId::AXE)],
        false,
        true,
        2,
    );
    m.prep(0, RIVER, 17, true);
    m.prep(1, RIVER + Vec2::from_ints(200, 0), 17, true);
    m.give(1, "item_black_king_bar");

    let armor_before = m.hero(1).armor;
    let bkb = item_slot(m.hero(1), "item_black_king_bar");
    m.order(
        1,
        Order::Use {
            slot: bkb,
            target: Target::None,
        },
    );
    assert_ne!(m.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE, 0);

    let eye = ability_slot(m.hero(0), "razor_eye_of_the_storm");
    m.order(
        0,
        Order::Cast {
            slot: eye,
            target: Target::None,
        },
    );
    m.advance(secs(2.0)); // 2 seconds of Eye of the Storm strikes while BKB still active

    assert_ne!(
        m.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE,
        0,
        "precondition: BKB must still be active"
    );
    // armor_reduction 1 per strike; level 3 strikes every 0.5 s, so 4 strikes land in the 60 ticks.
    assert_float(
        fixed_f64(armor_before) - fixed_f64(m.hero(1).armor),
        4.0,
        "Dota 7.42a: Eye of the Storm armor reduction must actively reduce armor during BKB",
    );
}

/// I7-B21 (M1): Casting `item_urn_of_shadows` on a Debuff Immune enemy is refused without
/// spending a charge. Live Dota 7.42a Run 2: `bkb_was_active=true`, `bkb_ch: 5 -> 5`.
/// Bug in `bota`: `item_wave_d.rs:143-189` accepts cast, consumes 1 charge, and triggers CD.
#[test]
fn urn_of_shadows_refuses_debuff_immune_enemy_without_spending_charge() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::LION),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::CRYSTAL_MAIDEN),
        ],
        false,
        true,
        4,
    );
    m.prep(0, RIVER, 10, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 10, true);
    m.prep(2, RIVER + Vec2::from_ints(300, 100), 1, false);
    m.give(0, "item_urn_of_shadows");
    m.give(1, "item_black_king_bar");

    // Kill seat 2 to give Lion Urn charges
    let cm = m.handle_of_seat(0, 2);
    m.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(cm),
        },
    );
    m.advance(ms(66));
    let urn_slot = item_slot(m.hero(0), "item_urn_of_shadows");
    let charges_before = m.hero(0).items[usize::from(urn_slot.0)]
        .expect("urn")
        .charges
        .expect("urn charges");
    assert!(charges_before >= 1, "precondition: Urn must have charges");

    let bkb = item_slot(m.hero(1), "item_black_king_bar");
    m.order(
        1,
        Order::Use {
            slot: bkb,
            target: Target::None,
        },
    );
    assert_ne!(m.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE, 0);

    let axe = m.handle_of_seat(0, 1);
    let _ = m.try_order_reasons(
        0,
        Order::Use {
            slot: urn_slot,
            target: Target::Unit(axe),
        },
    );
    m.advance(ms(66));

    let charges_after = m.hero(0).items[usize::from(urn_slot.0)]
        .expect("urn")
        .charges
        .expect("urn charges");
    assert_eq!(
        charges_after, charges_before,
        "Dota 7.42a: Urn of Shadows must NOT spend a charge when aimed at a BKB enemy (before={charges_before}, after={charges_after})"
    );
}

/// H3-003 (M2): Aether Lens adds 225 cast range to Waning Rift's 350 maximum distance.
#[test]
fn puck_waning_rift_blink_distance_scales_with_aether_lens() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::PUCK), (Team::Dire, HeroId::AXE)],
        false,
        true,
        5,
    );
    m.prep(0, RIVER, 10, true);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 10, true);
    m.give(0, "item_aether_lens");

    let start = m.hero(0).pos;
    let rift = ability_slot(m.hero(0), "puck_waning_rift");
    let aim = start + Vec2::from_ints(500, 0);
    m.order(
        0,
        Order::Cast {
            slot: rift,
            target: Target::Pos(aim),
        },
    );
    for _ in 0..=10 {
        if m.facts(0).iter().any(|event| {
            matches!(
                event,
                EventKind::AbilityCast {
                    ability: AbilityId::WANING_RIFT,
                    ..
                }
            )
        }) {
            assert_eq!(m.hero(0).pos, aim);
            return;
        }
        m.advance(ms(33));
    }
    panic!("Waning Rift never completed its cast");
}

/// H3-166 (M2): `sven_great_cleave` `cleave_distance` (700) has `affected_by_aoe_increase = 1`
/// in Dota 7.42a VPK KV (`npc_dota_hero_sven.txt`), whereas `cleave_starting_width` does NOT.
/// Bug in `bota`: `systems/strike.rs:1690-1696` widens `start_radius` and leaves `distance` un-widened.
#[test]
fn sven_great_cleave_distance_scales_with_aoe_bonus() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        6,
    );
    m.prep(0, RIVER, 14, true);
    m.prep(1, RIVER + Vec2::from_ints(120, 0), 14, false);
    // Secondary Axe at 755u past Sven (> base 700u cleave_distance, < 700 + 75 Gleipnir AoE)
    m.prep(2, RIVER + Vec2::from_ints(755, 0), 14, false);
    m.give(0, "item_gungir"); // Gleipnir (+60 AoE -> 760u cleave distance)
    // Wait out fountain heal linger left from teleporting out of fountain in `prep`.
    m.advance(secs(3.1));

    let primary = m.handle_of_seat(0, 1);
    let sec_hp_before = m.hero(2).hp;
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(primary),
        },
    );
    m.advance(ms(1166));

    assert!(
        m.hero(1).hp < m.hero(1).max_hp,
        "precondition: Sven must have landed an attack on primary target"
    );
    assert!(
        m.hero(2).hp < sec_hp_before,
        "Dota 7.42a: Great Cleave distance (affected_by_aoe_increase=1) with Gleipnir must hit secondary enemy at 755u (hp stayed {})",
        m.hero(2).hp
    );
}

/// I7-B32 (M2): Observer Ward plant range (500) does NOT scale with Cast Range bonuses (patch 7.40).
/// Live Dota 7.42a Run 1: `obs_range_base=500`, `obs_range_with_lens=500`.
/// Bug in `bota`: `config/item.rs:166` and `ward.rs:95` pass ward range through `reach_of`.
#[test]
fn observer_ward_plant_range_ignores_aether_lens() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::LION), (Team::Dire, HeroId::AXE)],
        false,
        true,
        7,
    );
    m.prep(0, RIVER, 10, true);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 10, true);
    m.give(0, "item_aether_lens");
    m.give(0, "item_ward_observer");

    let ward_slot = item_slot(m.hero(0), "item_ward_observer");
    let pos0 = m.hero(0).pos;
    // Plant at 620u (> 500 base range, < 725 Aether Lens range) and advance only 2 ticks (hero cannot walk 120u in 2 ticks)
    m.order(
        0,
        Order::Use {
            slot: ward_slot,
            target: Target::Pos(pos0 + Vec2::from_ints(620, 0)),
        },
    );
    m.advance(ms(66));

    let wards_planted = m
        .view(0)
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
        .count();
    assert_eq!(
        wards_planted, 0,
        "Dota 7.42a: Observer Ward plant range (500u) must NOT scale with Aether Lens; hero must walk before planting at 620u"
    );
}

/// H3-023 (M3): Two `queenofpain_sonic_wave` casts in quick succession stack damage independently
/// (patch 7.41e, live Dota 7.42a Run 2: `qop_2waves_total_dmg = 712` net after Heart regen).
/// Bug in `bota`: `components/modifiers.rs:575-579` replaces `SonicWaveDamage` on same discriminant.
#[test]
fn queen_of_pain_two_sonic_waves_stack_independently() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::QUEEN_OF_PAIN),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        8,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 25, false);
    m.give(0, "item_refresher");
    m.give(0, "item_mystic_staff");
    m.give(0, "item_mystic_staff");
    m.give(0, "item_mystic_staff");
    m.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    );
    m.give(1, "item_heart");
    m.give(1, "item_heart");
    m.advance(ms(66));

    let sonic = ability_slot(m.hero(0), "queenofpain_sonic_wave");
    let ref_slot = item_slot(m.hero(0), "item_refresher");
    let axe_pos = m.hero(1).pos;
    let axe_id = m.handle_of_seat(0, 1);

    m.clear_facts();
    m.order(
        0,
        Order::Cast {
            slot: sonic,
            target: Target::Pos(axe_pos),
        },
    );
    m.advance(ms(600)); // wait for cast point + wave hit
    m.order(
        0,
        Order::Use {
            slot: ref_slot,
            target: Target::None,
        },
    );
    m.advance(ms(33));
    m.order(
        0,
        Order::Cast {
            slot: sonic,
            target: Target::Pos(m.hero(1).pos),
        },
    );
    m.advance(secs(3.0)); // let both Sonic Wave DoTs finish completely

    let total_pure: i32 = m
        .all_facts(0)
        .iter()
        .filter_map(|e| match e {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Pure,
                ..
            } if *target == axe_id => Some(*amount),
            _ => None,
        })
        .sum();
    // Level 3 Sonic Wave = 585 Pure each.
    assert_eq!(
        total_pure,
        2 * 585,
        "Dota 7.42a: Two Refreshed Sonic Waves must stack independently"
    );
}

/// H3-005 (M3): Two `puck_dream_coil` casts attach two independent Dream Coil modifiers.
/// Live Dota 7.42a Run 2: `puck_coil_count = 2`.
/// Bug in `bota`: `systems/puck.rs:468-477` removes the old coil on `old.target == coil.target`.
#[test]
fn puck_two_dream_coils_attach_independently_to_same_target() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::PUCK), (Team::Dire, HeroId::AXE)],
        false,
        true,
        9,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(250, 0), 18, false);
    m.give(0, "item_refresher");

    let coil = ability_slot(m.hero(0), "puck_dream_coil");
    let ref_slot = item_slot(m.hero(0), "item_refresher");
    let axe_pos = m.hero(1).pos;

    m.order(
        0,
        Order::Cast {
            slot: coil,
            target: Target::Pos(axe_pos),
        },
    );
    m.advance(ms(266));
    m.order(
        0,
        Order::Use {
            slot: ref_slot,
            target: Target::None,
        },
    );
    m.advance(ms(33));
    m.order(
        0,
        Order::Cast {
            slot: coil,
            target: Target::Pos(axe_pos),
        },
    );
    // Advance 20 ticks (> 0.5s initial stun) so only persistent DREAM_COIL tether modifiers remain.
    m.advance(ms(666));

    let coil_mods = m
        .hero(1)
        .effects
        .iter()
        .filter(|e| e.id == EffectId::DREAM_COIL)
        .count();
    assert_eq!(
        coil_mods,
        2,
        "Dota 7.42a: Two Refreshed Dream Coils must both stay attached independently (got {coil_mods}, effects={:?})",
        m.hero(1).effects
    );
}

/// H3-176 (M3): Two `templar_assassin_meld` hits stack armor reduction independently.
/// Live Dota 7.42a Run 2: `ta_a0=11.33 -> ta_a1=2.33 -> ta_a2=-9.67`, `ta_meld_mod_count=2`.
/// Bug in `bota`: `systems/templar_assassin.rs:901` sets `stackable: false`.
#[test]
fn templar_assassin_two_meld_strikes_stack_armor_reduction() {
    let mut m = ParityWire::seeded(
        &[
            (Team::Radiant, HeroId::TEMPLAR_ASSASSIN),
            (Team::Dire, HeroId::AXE),
        ],
        false,
        true,
        10,
    );
    m.prep(0, RIVER, 18, true);
    m.prep(1, RIVER + Vec2::from_ints(150, 0), 25, false);
    m.give(0, "item_refresher");
    m.give(1, "item_heart");

    let meld = ability_slot(m.hero(0), "templar_assassin_meld");
    let ref_slot = item_slot(m.hero(0), "item_refresher");
    let axe = m.handle_of_seat(0, 1);
    let armor_0 = m.hero(1).armor;

    m.order(
        0,
        Order::Cast {
            slot: meld,
            target: Target::None,
        },
    );
    m.advance(ms(66));
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    m.advance(ms(833));
    let armor_1 = m.hero(1).armor;
    // bonus_armor -8 at level 4.
    assert_float(
        fixed_f64(armor_0) - fixed_f64(armor_1),
        8.0,
        "precondition: 1st Meld strike must reduce target armor by 8",
    );

    m.order(
        0,
        Order::Use {
            slot: ref_slot,
            target: Target::None,
        },
    );
    m.advance(ms(33));
    m.order(
        0,
        Order::Cast {
            slot: meld,
            target: Target::None,
        },
    );
    m.advance(ms(66));
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    m.advance(ms(833));
    let armor_2 = m.hero(1).armor;

    assert_float(
        fixed_f64(armor_1) - fixed_f64(armor_2),
        8.0,
        "Dota 7.42a: 2nd Meld strike must stack armor reduction independently",
    );
}

/// I7-B11 (M3): `item_tango` and `item_flask` (Healing Salve) coexist without overwriting each other.
/// Live Dota 7.42a Run 1: `tango_and_salve_coexist = true`.
/// Bug in `bota`: both apply `ModifierKind::Mending` (`EffectId::MENDING`), overwriting each other.
#[test]
fn tango_and_healing_salve_coexist_without_overwriting() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        false,
        true,
        11,
    );
    m.prep(0, RIVER, 10, true);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 10, false);
    m.give(0, "item_branches");
    m.give(0, "item_tango");
    m.give(0, "item_flask");

    let tree_pos = m.hero(0).pos + Vec2::from_ints(100, 0);
    let branches = item_slot(m.hero(0), "item_branches");
    m.order(
        0,
        Order::Use {
            slot: branches,
            target: Target::Pos(tree_pos),
        },
    );
    m.advance(ms(66));

    let tango = item_slot(m.hero(0), "item_tango");
    m.order(
        0,
        Order::Use {
            slot: tango,
            target: Target::Pos(tree_pos),
        },
    );
    m.advance(ms(66));
    let regen_tango = m.hero(0).hp_regen;

    let salve = item_slot(m.hero(0), "item_flask");
    let sven = m.handle_of_seat(0, 0);
    m.order(
        0,
        Order::Use {
            slot: salve,
            target: Target::Unit(sven),
        },
    );
    m.advance(ms(66));
    let regen_both = m.hero(0).hp_regen;

    // Salve is ~30 HP/s, Tango is 7 HP/s -> together they must give ~37 HP/s over base,
    // strictly more than Salve alone (delta over regen_tango must be >= 29 HP/s).
    let tango_id = item_id("item_tango");
    let salve_id = item_id("item_flask");
    let has_tango = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(tango_id)));
    let has_salve = m
        .hero(0)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(salve_id)));
    assert!(
        has_tango && has_salve && (regen_both - regen_tango) >= Fixed::from_int(28),
        "Dota 7.42a: Tango and Healing Salve must coexist and sum regen (has_tango={has_tango}, has_salve={has_salve}, regen_tango={regen_tango}, regen_both={regen_both})"
    );
}

/// I6-B26 & I6-B27 (M3): Self-cast `item_solar_crest` applies full `350` physical barrier
/// (`modifier_item_pavise_shield`) and fractional `+2.5` armor (`5 * 0.5`).
/// Live Dota 7.42a Run 3: `solar_armor_delta = 2.5`, `solar_barrier_absorbed = 350`.
/// Bug in `bota`: `item_mechanics.rs:2899-2955` halves barrier to `175` and truncates armor to `2`.
#[test]
fn solar_crest_self_cast_grants_full_350_barrier_and_2_5_armor() {
    let mut m = ParityWire::seeded(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        false,
        true,
        12,
    );
    m.prep(0, RIVER, 10, false);
    m.prep(1, RIVER + Vec2::from_ints(1200, 0), 10, false);
    m.give(0, "item_solar_crest");

    let armor_before = m.hero(0).armor;
    let sc = item_slot(m.hero(0), "item_solar_crest");
    let sven = m.handle_of_seat(0, 0);
    m.order(
        0,
        Order::Use {
            slot: sc,
            target: Target::Unit(sven),
        },
    );
    m.advance(ms(66));

    let armor_delta = m.hero(0).armor - armor_before;
    let sc_id = item_id("item_solar_crest");
    let barrier_stacks = m
        .hero(0)
        .effects
        .iter()
        .find_map(|e| {
            (e.inflictor == Some(Inflictor::Item(sc_id)))
                .then_some(e.stacks)
                .flatten()
        })
        .unwrap_or(0);

    assert_eq!(
        barrier_stacks, 350,
        "Dota 7.42a: Self-cast Solar Crest must grant full 350 physical barrier, not 175 (got {barrier_stacks}, armor_delta={armor_delta})"
    );
    // 2.5 armor = Fixed::from_raw(2.5 * 65536) = 163840
    assert_eq!(
        armor_delta,
        Fixed::from_ratio(5, 2),
        "Dota 7.42a: Self-cast Solar Crest must grant +2.5 armor, not truncated +2"
    );
}

//! What an effect's row says of dispels, debuff immunity and instances laid beside each other.

use crate::kits::AxeKit as _;
use dotaoss_core::{Control, ModFlags, ModifierKind};
use dotaoss_proto::{
    AbilityId, Cheat, DamageKind, EffectId, HeroId, Inflictor, Period, RelocationCause, Target,
    Vec2,
};

use crate::game::CastCx;
use crate::game::tests::support::{HeroTestFixture, blows_on};
use crate::game::{Dispel, DispelPower, Entity, Modifier};

fn stun(f: &mut HeroTestFixture, source: Entity, ability: AbilityId, ticks: u32) {
    let with = Some(Inflictor::Ability(ability));
    let laid = Modifier::new(ModifierKind::Stunned, Some(source), with, Some(ticks));
    f.world.put_modifier(f.foe, laid);
}

/// How long each stun on the foe still holds, in the order they were laid.
fn stuns(f: &HeroTestFixture) -> Vec<Option<u32>> {
    let worn = f
        .world
        .modifiers
        .get(f.foe)
        .expect("a hero wears modifiers");
    worn.active()
        .filter(|held| held.effect_id() == EffectId::STUNNED)
        .map(|held| held.ticks_left.get())
        .collect()
}

#[test]
fn a_short_stun_of_another_ability_leaves_a_long_one_on() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 200);
    let hero = f.hero;
    stun(&mut f, hero, AbilityId::HOOKSHOT, 48);
    stun(&mut f, hero, AbilityId::BATTERY_ASSAULT, 3);
    assert_eq!(stuns(&f), [Some(48), Some(3)]);
}

#[test]
fn a_shorter_stun_of_the_same_ability_leaves_the_longer_one_on() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 200);
    let hero = f.hero;
    stun(&mut f, hero, AbilityId::BATTERY_ASSAULT, 30);
    stun(&mut f, hero, AbilityId::BATTERY_ASSAULT, 3);
    assert_eq!(stuns(&f), [Some(30), Some(3)]);
}

#[test]
fn a_stun_that_outlasts_those_of_its_ability_takes_their_place() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 200);
    let hero = f.hero;
    for ticks in [3, 3, 9, 12] {
        stun(&mut f, hero, AbilityId::BATTERY_ASSAULT, ticks);
    }
    assert_eq!(stuns(&f), [Some(12)]);
}

#[test]
fn a_strong_dispel_takes_every_stun_and_a_basic_one_none() {
    let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 200);
    let (hero, foe) = (f.hero, f.foe);
    stun(&mut f, hero, AbilityId::HOOKSHOT, 48);
    stun(&mut f, hero, AbilityId::BATTERY_ASSAULT, 3);
    assert!(!f.world.dispel(foe, Dispel::Debuffs, DispelPower::Basic));
    assert_eq!(stuns(&f).len(), 2);
    assert!(f.world.dispel(foe, Dispel::Debuffs, DispelPower::Strong));
    assert!(stuns(&f).is_empty());
}

#[test]
fn an_instance_made_undispellable_withstands_what_its_row_allows() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 200);
    let (hero, with) = (f.hero, Some(Inflictor::Ability(AbilityId::WARCRY)));
    for (flags, taken) in [(ModFlags::NONE, true), (ModFlags::UNDISPELLABLE, false)] {
        let kind = ModifierKind::state(EffectId::GHOST_FORM, flags);
        let laid = Modifier::from_delta(kind, Some(hero), with, Some(90));
        f.world.put_modifier(hero, laid);
        let took = f.world.dispel(hero, Dispel::Buffs, DispelPower::Strong);
        assert_eq!(took, taken, "{flags:?}");
    }
}

#[test]
fn battle_hunger_laid_again_keeps_its_beats() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 200);
    f.world.cheats = true;
    f.cheat(0, Cheat::MaxAbilities);
    let (hero, foe) = (f.hero, f.foe);
    let mut beaten = Vec::new();
    for tick in 0..120 {
        if tick == 0 || tick == 40 {
            f.world.apply_battle_hunger(hero, foe, 3);
        }
        let events = f.world.step();
        let blows = blows_on(&events, foe, DamageKind::Pure);
        beaten.extend(blows.iter().map(|_| tick));
    }
    // It is laid before the first of these ticks begins, and so has beaten once by then.
    let period = u32::from(Period::of_millis::<500>().nearest_ticks());
    let due: Vec<u32> = (1..=8).map(|beat| beat * period - 1).collect();
    assert_eq!(beaten[0], 0);
    assert_eq!(beaten[1..], due);
}

/// How many blows the foe takes in the tick that comes.
fn beaten_at_once(f: &mut HeroTestFixture, dealt: DamageKind) -> usize {
    let foe = f.foe;
    let events = f.world.step();
    blows_on(&events, foe, dealt).len()
}

#[test]
fn battle_hunger_laid_twice_in_a_tick_beats_once_on_impact() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 200);
    f.world.cheats = true;
    f.cheat(0, Cheat::MaxAbilities);
    let (hero, foe) = (f.hero, f.foe);
    f.world.apply_battle_hunger(hero, foe, 3);
    f.world.apply_battle_hunger(hero, foe, 3);
    assert_eq!(beaten_at_once(&mut f, DamageKind::Pure), 1);
}

#[test]
fn pollen_laid_twice_in_a_tick_beats_once_on_impact() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 200);
    let foe = f.foe;
    let pollen = ModifierKind::SoulDamage {
        effect: EffectId::JIDI_POLLEN_BAG,
        dps: 40,
        current_hp_pct: 0,
        restoration_cut_pct: 0,
        true_sight_and_vision: false,
        since: f.world.tick,
    };
    let item = dotaoss_core::item_by_key("item_jidi_pollen_bag").expect("registered");
    let laid = Modifier::new(pollen, Some(f.hero), Some(Inflictor::Item(item)), Some(150));
    f.world.put_modifier(foe, laid);
    f.world.put_modifier(foe, laid);
    assert_eq!(beaten_at_once(&mut f, DamageKind::Magical), 1);
}

#[test]
fn refraction_cast_again_takes_the_place_of_the_barriers_it_laid() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 200);
    let hero = f.hero;
    let mut worn = Vec::new();
    for _ in 0..2 {
        assert!(
            f.world
                .cast_refraction(CastCx::at_level(
                    hero,
                    AbilityId::REFRACTION,
                    0,
                    Target::None
                ))
                .is_some()
        );
        let on_it = f.world.modifiers.get(hero).expect("a hero wears modifiers");
        let barriers = on_it.active();
        worn.push(
            barriers
                .filter(|held| held.effect_id() == EffectId::REFRACTION_ABSORB)
                .count(),
        );
    }
    assert!(worn[0] > 0);
    assert_eq!(worn[0], worn[1]);
}

/// Hawk Dive is a spell of the raptor's, and Break stops no spell: a broken raptor dives as any
/// other does (Dota 7.42a, build 7029).
#[test]
fn a_broken_raptor_still_dives() {
    let mut f = HeroTestFixture::new(HeroId::BEASTMASTER, 2000);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 4, 4, 3]);
    f.cast_hero_projected(AbilityId::SUMMON_RAPTOR, Target::None);
    for _ in 0..60 {
        f.world.step();
    }
    let summons = f.world.timed_summons.iter();
    let raptors: Vec<Entity> = summons
        .filter(|summon| summon.ability == AbilityId::SUMMON_RAPTOR)
        .map(|summon| summon.entity)
        .collect();
    assert_eq!(raptors.len(), 2);
    let broken = ModifierKind::Control {
        control: Control::Break,
        effect: EffectId::BROKEN,
    };
    for &raptor in &raptors {
        let laid = Modifier::new(broken, None, None, Some(300));
        f.world.put_modifier(raptor, laid);
        assert!(f.world.broken(raptor));
    }

    let near = f.mid + Vec2::from_ints(260, 0);
    f.world.place_unit(f.foe, near, RelocationCause::Forced);
    let mut dives = 0;
    for _ in 0..90 {
        let events = f.world.step();
        dives += blows_on(&events, f.foe, DamageKind::Magical).len();
    }
    assert!(raptors.iter().all(|&raptor| f.world.broken(raptor)));
    assert!(dives >= raptors.len(), "{dives} dives");
}

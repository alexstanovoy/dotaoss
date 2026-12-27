//! Internal Spell Steal bookkeeping, carrier index, kit-tick gate, and despawn invariants.
//! Behavioral hero tests live in `crates/dotaoss_scenarios/tests/heroes_o_s/rubick.rs`.

use crate::kits::RubickStealKit as _;
use dotaoss_core::{ModFlags, ModifierKind, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, SlotId, Target, Team, Vec2};

use super::support::{HeroTestFixture, grant_scepter};
use crate::game::{Entity, SlotProvenance, World, wire_id};

const FADE_BOLT: u8 = 1;
const SPELL_STEAL: u8 = 3;
const PUCK_ORB: u8 = 0;

fn rubick(enemy_offset: i32) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::RUBICK, enemy_offset);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3, 1, 1, 1]);
    f.world.step();
    f
}

fn shown_id(world: &World, unit: Entity, slot: usize) -> Ab {
    world
        .view(Team::Radiant)
        .unit(wire_id(unit))
        .expect("own unit")
        .abilities
        .get(slot)
        .map_or(Ab::EMPTY, |ability| ability.id)
}

fn book_entry(world: &World, unit: Entity, id: Ab) -> Option<usize> {
    let book = world.abilities.get(unit)?;
    book.slots.iter().position(|held| held.id == id)
}

fn ready(world: &mut World, unit: Entity) {
    if let Some(book) = world.abilities.get_mut(unit) {
        for held in &mut book.slots {
            held.cooldown = 0;
        }
    }
    let max = world.stats.get(unit).expect("stats").max_mana;
    world.mana.get_mut(unit).expect("mana").mana = max;
}

fn donor(f: &mut HeroTestFixture, slot: u8, hero: HeroId, x: i32, rank: u8) -> Entity {
    let unit = f.spawn_seated(slot, Team::Dire, hero, (x, 0));
    f.set_level_and_skills(unit, 18, [rank; 8]);
    f.step(1);
    unit
}

fn cast(world: &mut World, unit: Entity, entry: u8, target: Target) {
    ready(world, unit);
    assert!(world.begin_ability(unit, crate::game::BookSlot::new(entry), target));
}

fn steal(f: &mut HeroTestFixture, from: Entity) {
    cast(
        &mut f.world,
        f.hero,
        SPELL_STEAL,
        Target::Unit(wire_id(from)),
    );
    f.step(45);
    assert!(
        f.world.rubick.flights.is_empty(),
        "the stolen spell arrived"
    );
}

fn stolen(world: &World, unit: Entity) -> Vec<Ab> {
    let book = world.abilities.get(unit).expect("book");
    (0..book.slots.len())
        .filter(|&at| matches!(book.provenance(at), SlotProvenance::Stolen { .. }))
        .map(|at| book.slots[at].id)
        .collect()
}

fn rubick_with_orb() -> (HeroTestFixture, Entity) {
    let mut f = rubick(2500);
    let puck = donor(&mut f, 2, HeroId::PUCK, 600, 3);
    cast(
        &mut f.world,
        puck,
        PUCK_ORB,
        Target::Pos(f.mid + Vec2::from_ints(1600, 0)),
    );
    f.step(5);
    steal(&mut f, puck);
    (f, puck)
}

fn stolen_set(world: &World, unit: Entity) -> Vec<Ab> {
    let mut held = stolen(world, unit);
    held.sort_unstable_by_key(|id| id.0);
    held
}

fn sorted<const N: usize>(mut ids: [Ab; N]) -> [Ab; N] {
    ids.sort_unstable_by_key(|id| id.0);
    ids
}

fn stolen_companion_of(world: &World, unit: Entity, id: Ab) -> Option<Ab> {
    let book = world.abilities.get(unit)?;
    let at = book_entry(world, unit, id)?;
    match book.provenance(at) {
        SlotProvenance::Stolen { companion_of, .. } => companion_of,
        _ => None,
    }
}

#[test]
fn stolen_spells_last_the_steal_duration_and_leave_no_carrier_rows() {
    let (mut f, puck) = rubick_with_orb();
    let book = f.world.abilities.get(f.hero).unwrap();
    let orb = book_entry(&f.world, f.hero, Ab::ILLUSORY_ORB).unwrap();
    let SlotProvenance::Stolen {
        grant_id,
        expires_at,
        ..
    } = book.provenance(orb)
    else {
        panic!("a stolen orb");
    };
    assert_eq!(grant_id, 1, "the match's first grant");
    let held = expires_at - f.world.tick;
    let lasts = 300 * rules::TICKS_PER_SECOND;
    assert!(held <= lasts && held + 45 > lasts, "{held} ticks left");
    f.world.tick = expires_at - 2;
    f.step(1);
    assert_eq!(stolen(&f.world, f.hero).len(), 2);
    f.step(2);
    assert!(stolen(&f.world, f.hero).is_empty());
    assert_eq!(shown_id(&f.world, f.hero, 3), Ab::EMPTY);
    f.world.assert_carrier_index();
    f.world.despawn(puck);
    f.world.step();
    assert!(f.world.rubick.sources.is_empty());
}

#[test]
fn no_cast_is_remembered_where_nobody_holds_spell_steal() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    f.set_level_and_skills(f.hero, 10, [4, 4, 4, 2]);
    cast(&mut f.world, f.hero, 0, Target::None);
    f.step(30);
    assert!(f.world.rubick.is_idle());
}

#[test]
fn rubick_kit_ticks_skip_only_as_pure_no_ops() {
    super::super::kit_ticks::with_kit_gate_checks(|| {
        let (mut f, puck) = rubick_with_orb();
        cast(&mut f.world, f.hero, FADE_BOLT, Target::Unit(wire_id(puck)));
        f.step(60);
        let mut axe = HeroTestFixture::new(HeroId::AXE, 300);
        axe.step(30);
        assert!(axe.world.rubick.is_idle());
    });
}

#[test]
fn a_stolen_spell_brings_none_of_its_draft_bundle() {
    for (spell, bundled) in [
        (Ab::RAPTOR_DANCE, Ab::RAVENS_VEIL),
        (Ab::ECHO_SLASH, Ab::FALCON_RUSH),
        (Ab::RAZE_NEAR, Ab::RAZE_MID),
    ] {
        let mut f = rubick(2500);
        assert!(f.world.grant_stolen_spell(f.hero, spell, 1, [0; 3]));
        assert_eq!(
            stolen(&f.world, f.hero),
            [spell],
            "{bundled:?} stays behind"
        );
    }
}

#[test]
fn a_stolen_spell_brings_every_companion_action() {
    for (spell, companions) in [
        (Ab::TREE_DANCE, [Ab::PRIMAL_SPRING, Ab::PRIMAL_SPRING_EARLY]),
        (Ab::ANCESTRAL_SPIRIT, [Ab::MOVE_SPIRIT, Ab::RETURN_SPIRIT]),
    ] {
        let mut f = rubick(2500);
        assert!(f.world.grant_stolen_spell(f.hero, spell, 1, [0; 3]));
        let mut want = vec![spell];
        want.extend(companions);
        assert_eq!(stolen(&f.world, f.hero), want);
    }
}

#[test]
fn two_steals_on_one_tick_take_two_grant_ids() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::FIRE_REMNANT, 1, [0; 3])
    );
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::EARTH_SPIKE, 1, [0; 3])
    );
    let book = f.world.abilities.get(f.hero).unwrap();
    let grant = |id| match book.provenance(book_entry(&f.world, f.hero, id).unwrap()) {
        SlotProvenance::Stolen { grant_id, .. } => grant_id,
        _ => panic!("stolen"),
    };
    assert_ne!(grant(Ab::FIRE_REMNANT), grant(Ab::EARTH_SPIKE));
}

#[test]
fn kit_structural_spells_are_never_stealable() {
    for id in [
        Ab::SPELL_STEAL,
        Ab::TEMPEST_DOUBLE,
        Ab::DIVIDED_WE_STAND,
        Ab::FLING_RELEASE,
        Ab::MORPH,
        Ab::MORPH_REPLICATE,
        Ab::QUAS,
        Ab::WEX,
        Ab::EXORT,
        Ab::INVOKE,
        Ab::SWITCH_DISCIPLINE,
        Ab::SPIRIT_BEAR,
    ] {
        assert!(!dotaoss_core::ability_def(id).unwrap().stealable, "{id:?}");
    }
    assert!(dotaoss_core::ability_def(Ab::SUN_STRIKE).unwrap().stealable);
}

#[test]
fn two_stolen_spells_share_one_companion_reality() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::SHADOW_STEP, 1, [0; 3])
    );
    f.step(1);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::HAUNT, 1, [0; 3]));
    let held = stolen_set(&f.world, f.hero);
    assert_eq!(held, sorted([Ab::HAUNT, Ab::REALITY, Ab::SHADOW_STEP]));
    let owner = stolen_companion_of(&f.world, f.hero, Ab::REALITY);
    assert_eq!(owner, Some(Ab::HAUNT), "the first stolen spell's");
}

#[test]
fn a_shared_companion_outlives_the_grant_that_held_it() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::SHADOW_STEP, 1, [0; 3])
    );
    let steal = book_entry(&f.world, f.hero, Ab::SPELL_STEAL).unwrap();
    f.world.abilities.get_mut(f.hero).unwrap().slots[steal].level = 1;
    f.step(1);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::HAUNT, 1, [0; 3]));
    let reality = book_entry(&f.world, f.hero, Ab::REALITY).unwrap();
    f.world.abilities.get_mut(f.hero).unwrap().slots[reality].cooldown = 900;
    let book = f.world.abilities.get(f.hero).unwrap();
    let haunt = book.provenance(book_entry(&f.world, f.hero, Ab::HAUNT).unwrap());
    let SlotProvenance::Stolen { expires_at, .. } = haunt else {
        panic!("a stolen Haunt");
    };
    f.world.tick = expires_at - 1;
    f.step(1);
    let held = stolen_set(&f.world, f.hero);
    assert_eq!(held, sorted([Ab::REALITY, Ab::SHADOW_STEP]));
    let owner = stolen_companion_of(&f.world, f.hero, Ab::REALITY);
    assert_eq!(owner, Some(Ab::SHADOW_STEP));
    let reality = book_entry(&f.world, f.hero, Ab::REALITY).unwrap();
    let cooldown = f.world.abilities.get(f.hero).unwrap().slots[reality].cooldown;
    assert!(cooldown > 800, "Reality keeps its cooldown: {cooldown}");
}

#[test]
fn reset_hero_clears_rubick_kill_stacks() {
    let mut f = rubick(2500);
    f.world.cheats = true;
    let kills = |holder| crate::game::CuriosityKills { holder, stacks: 3 };
    let gone = super::support::spawn_creep(&mut f.world, Team::Radiant, f.mid);
    f.world.rubick.kills = vec![kills(f.hero), kills(gone)];
    f.world.despawn(gone);
    f.step(1);
    assert_eq!(
        f.world.rubick.kills,
        [kills(f.hero)],
        "a vanished holder's go"
    );
    let reset = dotaoss_proto::Cheat::ResetHero;
    f.world
        .cheat(SlotId::of::<0>(), Some(f.hero), reset, &mut Vec::new());
    assert!(f.world.rubick.kills.is_empty());
    assert!(
        f.world
            .rubick
            .sources
            .iter()
            .all(|source| source.caster != f.hero)
    );
}

#[test]
fn a_replaced_steal_takes_its_timerless_modifiers_with_it() {
    let mut f = rubick(2500);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::WARCRY, 1, [0; 3]));
    let laid = |effect| ModifierKind::state(effect, ModFlags::NONE);
    let (kit, timed) = (Ef::WARCRY, Ef::BATTLE_HUNGER);
    f.world
        .apply_ability_mod(f.hero, laid(kit), Some(f.hero), Ab::WARCRY, None);
    f.world
        .apply_ability_mod(f.hero, laid(timed), Some(f.hero), Ab::WARCRY, Some(300));
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::EARTH_SPIKE, 1, [0; 3])
    );
    assert!(
        !f.has_effect(f.hero, kit),
        "the kit modifier left with Warcry"
    );
    assert!(
        f.has_effect(f.hero, timed),
        "a timed one runs out on its own"
    );
}

#[test]
fn ad_sync_does_not_inject_permanent_extras_from_stolen_spells() {
    let mut f = rubick(2500);
    f.world.drafted_kits.enabled = true;
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::WUKONGS_COMMAND, 3, [0; 3])
    );
    f.step(2);
    assert!(book_entry(&f.world, f.hero, Ab::MISCHIEF).is_none());
    assert!(book_entry(&f.world, f.hero, Ab::UNTRANSFORM).is_none());
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::MAGIC_MISSILE, 4, [0; 3])
    );
    f.step(2);
    assert!(book_entry(&f.world, f.hero, Ab::WUKONGS_COMMAND).is_none());
    assert!(book_entry(&f.world, f.hero, Ab::MISCHIEF).is_none());
    assert!(book_entry(&f.world, f.hero, Ab::UNTRANSFORM).is_none());
}

/// Live Dota 7.42a (build 7029): a stolen Nothl Projection whose time is up while it is out leaves
/// its thief, and not the soul, which calls itself home with it. The thief stays bound till then.
#[test]
fn a_stolen_nothl_projection_that_runs_out_leaves_the_soul_its_way_home() {
    let mut f = rubick(6000);
    let hero = f.hero;
    assert!(
        f.world
            .grant_stolen_spell(hero, Ab::NOTHL_PROJECTION, 3, [0; 3])
    );
    let entry = book_entry(&f.world, hero, Ab::NOTHL_PROJECTION).expect("stolen");
    let to = f.pos(hero) + Vec2::from_ints(0, 200);
    let entry = u8::try_from(entry).expect("a book entry fits in a byte");
    cast(&mut f.world, hero, entry, Target::Pos(to));
    f.step(60);
    let soul = f.world.dazzle.projections[0].soul;
    let source = f
        .world
        .abilities
        .get(hero)
        .expect("book")
        .provenance(usize::from(entry));
    let SlotProvenance::Stolen { expires_at, .. } = source else {
        panic!("a stolen spell, not {source:?}");
    };

    f.world.tick = expires_at - 1;
    f.step(5);
    assert_eq!(book_entry(&f.world, hero, Ab::NOTHL_PROJECTION), None);
    assert!(f.has_effect(hero, Ef::NOTHL_PROJECTION_BODY));

    let end = book_entry(&f.world, soul, Ab::NOTHL_PROJECTION_END).expect("the way home");
    let end = u8::try_from(end).expect("a book entry fits in a byte");
    cast(&mut f.world, soul, end, Target::None);
    f.step(20);
    assert!(f.world.dazzle.projections.is_empty());
    assert!(!f.has_effect(hero, Ef::NOTHL_PROJECTION_BODY));
}

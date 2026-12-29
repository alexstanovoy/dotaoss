//! Morphling (`npc_dota_hero_morphling`) internal kit-gate, form-cap, and synthetic talent tests.
//!
//! Gameplay tests live in `crates/dotaoss_scenarios/tests/heroes_k_o/morphling.rs`.

use dotaoss_core::ModifierKind;
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, Order, Target, Team,
};

use super::support::HeroTestFixture;
use crate::game::{AbilityState, CastCx, Entity, MAX_BOOK_ENTRIES, SlotProvenance, wire_id};

const WAVEFORM: u8 = 0;
const ADAPTIVE_STRIKE: u8 = 1;
const MORPH: u8 = 5;

fn morphling(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::MORPHLING, enemy_offset);
    fx.set_level_and_skills(fx.hero, 18, []);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    for held in &mut book.slots {
        if let Some(def) = dotaoss_core::ability_def(held.id)
            && !def.innate
            && !dotaoss_core::ABILITIES[usize::from(held.id.0)].every_unit
        {
            held.level = def.max_level;
        }
    }
    fx.world.refresh_stats();
    fx
}

fn press(fx: &mut HeroTestFixture, hud: u8, target: Target) {
    fx.order(
        0,
        Order::Cast {
            slot: AbilitySlot::new(hud).expect("slot fits"),
            target,
        },
    );
}

fn sven(fx: &mut HeroTestFixture) -> Entity {
    let sven = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (500, 200));
    fx.set_level_and_skills(sven, 12, [4, 3, 2, 1]);
    sven
}

fn morph_into(fx: &mut HeroTestFixture, target: Entity) {
    let at = fx.pos(target);
    super::support::face_toward(&mut fx.world, fx.hero, at);
    press(fx, MORPH, Target::Unit(wire_id(target)));
    fx.step(10);
}

#[test]
fn every_running_morphling_spell_ticks_under_the_kit_gate_oracle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut fx = morphling(600);
        let to = fx.pos(fx.foe);
        press(&mut fx, WAVEFORM, Target::Pos(to));
        fx.step(30);
        let foe = Target::Unit(wire_id(fx.foe));
        press(&mut fx, ADAPTIVE_STRIKE, foe);
        fx.step(40);
        let target = sven(&mut fx);
        morph_into(&mut fx, target);
        fx.step(30 * 26);
        assert!(fx.world.morphling.is_idle());
        fx.world.assert_carrier_index();
    });
}

#[test]
fn the_process_procs_talent_makes_waveform_attack_what_it_passes() {
    static KEYS: [&str; 8] = [
        "special_bonus_unique_morphling_4",
        "special_bonus_magic_resistance_15",
        "special_bonus_attack_range_75",
        "special_bonus_unique_morphling_1",
        "special_bonus_agility_15",
        "special_bonus_unique_morphling_7",
        "special_bonus_strength_35",
        "special_bonus_unique_morphling_waveform_cooldown",
    ];
    let mut plain = morphling(400);
    let mut talented = morphling(400);
    let book = talented.world.abilities.get_mut(talented.hero).unwrap();
    book.talent_keys = Some(&KEYS);
    book.talents = book
        .talents
        .with(dotaoss_proto::TalentSlot::of::<0>())
        .expect("valid talent slot");
    let lost = |fx: &mut HeroTestFixture| {
        let disarm = ModifierKind::Disarmed;
        fx.world
            .apply_ability_mod(fx.hero, disarm, None, Ab::STORM_BOLT, None);
        let hp0 = fx.hp(fx.foe);
        let to = fx.pos(fx.foe) + dotaoss_proto::Vec2::from_ints(300, 0);
        press(fx, WAVEFORM, Target::Pos(to));
        fx.step(30);
        hp0 - fx.hp(fx.foe)
    };
    assert!(
        lost(&mut talented) > lost(&mut plain),
        "the talent adds an attack"
    );
}

#[test]
fn a_morph_past_the_form_cap_changes_nothing() {
    let mut fx = morphling(2000);
    let target = sven(&mut fx);
    fx.step(1);
    let form = crate::game::MorphForm {
        owner: fx.foe,
        target_hero: HeroId::SVEN,
        expires_at: u32::MAX,
        worn: false,
        own_hud: [None; MAX_ABILITY_SLOTS],
        form_hud: [None; MAX_ABILITY_SLOTS],
        primary_attribute: None,
        projectile_speed: None,
        attack_range: Fixed::ZERO,
        move_speed: Fixed::ZERO,
    };
    fx.world.morphling.forms = vec![form; crate::game::MAX_MORPHLINGS];
    let book = fx.world.abilities.get(fx.hero).unwrap().clone();
    let aim = Target::Unit(wire_id(target));
    assert!(
        fx.world
            .cast_morph(CastCx::at_level(fx.hero, Ab::MORPH, 0, aim))
            .is_none()
    );
    assert_eq!(fx.world.abilities.get(fx.hero), Some(&book));
    assert!(!fx.has_effect(fx.hero, Ef::MORPH));
}

/// Whether the Morphling wears what Axe wears from birth.
fn one_man_army(fx: &HeroTestFixture) -> bool {
    let on_it = fx.world.modifiers.get(fx.hero);
    on_it.is_some_and(|on_it| {
        on_it
            .active()
            .any(|held| matches!(held.kind, ModifierKind::OneManArmy { .. }))
    })
}

fn morph_into_axe(fx: &mut HeroTestFixture) {
    let axe = fx.spawn_seated(2, Team::Dire, HeroId::AXE, (500, 200));
    let aim = Target::Unit(wire_id(axe));
    let cast = CastCx::at_level(fx.hero, Ab::MORPH, 0, aim);
    assert!(fx.world.cast_morph(cast).is_some());
}

#[test]
fn a_form_wears_what_its_hero_wears_from_birth_as_long_as_it_lasts() {
    let mut fx = morphling(2000);
    morph_into_axe(&mut fx);
    assert!(one_man_army(&fx));
    fx.step(30 * 26);
    assert!(fx.world.morphling.is_idle());
    assert!(!one_man_army(&fx));
}

#[test]
fn a_form_without_room_for_the_innate_wears_nothing_of_it() {
    let mut fx = morphling(2000);
    assert!(fx.world.edit_ability_book(fx.hero, |book| {
        for id in (0..dotaoss_core::ABILITY_COUNT as u16).map(Ab) {
            if book.slots.len() == MAX_BOOK_ENTRIES {
                break;
            }
            if id != Ab::ONE_MAN_ARMY {
                let unlearned = AbilityState {
                    id,
                    level: 0,
                    cooldown: 0,
                    auto_cast: false,
                };
                book.push_entry(unlearned, SlotProvenance::NativeFixed);
            }
        }
        book.slots.len() == MAX_BOOK_ENTRIES
    }));
    morph_into_axe(&mut fx);
    assert_eq!(fx.world.carried_level(fx.hero, Ab::ONE_MAN_ARMY), 0);
    assert!(!one_man_army(&fx));
}

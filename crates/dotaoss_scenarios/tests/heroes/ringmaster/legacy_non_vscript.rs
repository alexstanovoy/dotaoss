//! Genuinely non-VScript-oracle-replayable legacy tests for Ringmaster:
//! - Ability bar slot cap (`MAX_ABILITY_SLOTS`), queued Wheel across Shard unlock (`order_queued`),
//!   Spotlight illusion-burn entity scan, and ResetHero souvenir teardown.

use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, HeroId, MAX_ABILITY_SLOTS, Order, Target,
};
use dotaoss_testkit::{DurationExt, Seat};

use dotaoss_scenarios::helpers::{HOME, arena, home_at, home_dx, passive_arena, pt};

fn rm() -> Seat {
    Seat::rad(HeroId::RINGMASTER).at(HOME)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

#[test]
fn ringmaster_bar_stays_within_max_ability_slots() {
    let (s, [rm, _]) = arena([rm(), pudge(500)]);
    let v = s.view(rm);
    assert!(
        v.abilities.len() <= MAX_ABILITY_SLOTS,
        "len={}",
        v.abilities.len()
    );
}

#[test]
fn queued_wheel_of_wonder_keeps_identity_when_shard_opens_spotlight() {
    let (mut s, [rm, _]) = arena([rm().level(18).learn(Ab::WHEEL_OF_WONDER, 3), pudge(400)]);
    let wheel_slot = s
        .view(rm)
        .abilities
        .iter()
        .position(|a| a.id == Ab::WHEEL_OF_WONDER)
        .expect("Wheel slot") as u8;
    s.hero(rm).move_to(home_at(0, 120));
    s.hero(rm).order_queued(Order::Cast {
        slot: AbilitySlot::new(wheel_slot).expect("slot"),
        target: Target::Pos(home_dx(700)),
    });
    assert!(!s.view(rm).queue().is_empty());
    s.hero(rm).shard();
    s.advance(50.ms());
    assert_eq!(
        s.view(rm).abilities[usize::from(wheel_slot)].id,
        Ab::SPOTLIGHT
    );
    s.wait_until(2.s(), "queued Wheel casts (not Spotlight)", |s| {
        s.view(rm).ability_cooldown_remaining(Ab::WHEEL_OF_WONDER) > 0.ms()
    });
    assert_eq!(s.view(rm).ability_cooldown_remaining(Ab::SPOTLIGHT), 0.ms());
}

#[test]
fn spotlight_shard_burns_enemy_manta_illusions_below_half_hp() {
    let (mut s, [rm, foe]) = arena([
        rm().level(10).shard(),
        pudge(400).level(15).item("item_manta").no_auto_attack(),
    ]);
    let illu = s.spawn_manta_illusions(foe)[0];
    let hp0 = s.unit_view(illu).hp;
    let pos = s.unit_view(illu).pos;
    // Offset onto the 450u orbit ring (center-hole bug is pinned by RED `spotlight_shard_illuminates_target_at_cast_center`).
    s.hero(rm)
        .cast_on(Ab::SPOTLIGHT, pos - pt(420, 150))
        .until_cast();
    s.wait_until(2.s(), "Spotlight debuffs and burns enemy illusion", |s| {
        s.try_unit_view(illu)
            .is_some_and(|u| u.has_effect(Ef::RINGMASTER_SPOTLIGHT_DEBUFF) && u.hp < hp0)
    });
}

#[test]
fn dark_carnival_souvenirs_reset_hero_teardown() {
    let (mut s, [rm, foe]) = passive_arena([rm().level(6), pudge(500)]);
    s.hero(foe).suicide();
    s.wait_death(foe);
    s.advance(100.ms());
    s.expect_effect(rm, Ef::RINGMASTER_SOUVENIR_CHARGES);
    s.hero(rm).reset_hero();
    s.advance(100.ms());
    s.expect_no_effect(rm, Ef::RINGMASTER_SOUVENIR_CHARGES);
}

/// Live Dota 7029: Break leaves Dark Carnival Souvenirs alone: a broken Ringmaster earns one for a
/// death beside him.
#[test]
fn dark_carnival_souvenirs_are_earned_while_broken() {
    let (mut s, [rm, foe]) = passive_arena([rm().level(6), pudge(500)]);
    s.break_passives(rm, 5.s());
    s.advance(100.ms());
    s.hero(foe).suicide();
    s.wait_death(foe);
    s.advance(100.ms());
    s.expect_effect(rm, Ef::RINGMASTER_SOUVENIR_CHARGES);
}

//! Nyx Assassin (`npc_dota_hero_nyx_assassin`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, SlotId,
    TalentSlot, Target, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, give_item_key, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, Event, Modifier, World, wire_id};

/// Steps `ticks` ticks and returns every event they told.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Every health loss `target` suffered in `events`, as `(inflictor, amount)`.
fn losses_of(events: &[Event], target: Entity) -> Vec<(Option<Inflictor>, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: on,
                amount,
                inflictor,
                ..
            } if on == wire_id(target) => Some((inflictor, amount)),
            _ => None,
        })
        .collect()
}

/// Float rounding of a Q16.16 result is the only slack: 1e-3.
#[track_caller]
fn assert_fixed(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual - expected).abs() <= Fixed::from_ratio(1, 1000),
        "{what}: {actual:?} != {expected:?}"
    );
}

fn nyx_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::NYX_ASSASSIN, enemy_offset)
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn set_nyx_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::NYX_IMPALE => q,
                    AbilityId::MIND_FLARE => w,
                    AbilityId::SPIKED_CARAPACE => e,
                    AbilityId::VENDETTA => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn scarab_metabolism_ooc_regen_ms_combat_break_l25r_and_break() {
    let mut f = nyx_arena(500);
    set_nyx_skills(&mut f, 10, 1, 0, 0, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::NYX_SCARAB_METABOLISM),
        "Scarab Metabolism must be active out of combat"
    );
    let hp_regen_active = stats_of(&f.world, f.hero).hp_regen;
    let ms_active = stats_of(&f.world, f.hero).move_speed.to_int();
    // `health_regen_pct` 0.35 of max health a second (oracle run F4: 3.57 of 1020 at level 10).
    let scarab_regen = stats_of(&f.world, f.hero)
        .max_hp
        .mul_ratio(35, 10_000 * rules::TICKS_PER_SECOND as i32);

    // Taking enemy damage breaks Scarab Metabolism for 3.0s.
    f.world.push_hit(
        Some(f.foe),
        f.hero,
        50,
        DamageKind::Magical,
        Some(Inflictor::Ability(AbilityId::NYX_IMPALE)),
    );
    f.step(2);
    assert!(
        !f.has_effect(f.hero, EffectId::NYX_SCARAB_METABOLISM),
        "Taking enemy damage must pause Scarab Metabolism"
    );
    let hp_regen_paused = stats_of(&f.world, f.hero).hp_regen;
    assert_fixed(
        hp_regen_active - hp_regen_paused,
        scarab_regen,
        "Scarab regen",
    );
    // `bonus_movement_speed` 5 plus 1 a hero level, at level 10.
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed.to_int(),
        ms_active - 15
    );

    // After 3.0s (90 ticks) out of combat, Scarab Metabolism resumes.
    f.step(92);
    assert!(
        f.has_effect(f.hero, EffectId::NYX_SCARAB_METABOLISM),
        "Scarab Metabolism must resume after 3.0s out of combat"
    );

    // L25R (slot 7): never breaks on damage and doubles bonuses!
    grant_talent(&mut f.world, f.hero, 7);
    f.world.push_hit(
        Some(f.foe),
        f.hero,
        50,
        DamageKind::Magical,
        Some(Inflictor::Ability(AbilityId::NYX_IMPALE)),
    );
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::NYX_SCARAB_METABOLISM),
        "L25R Scarab Metabolism must not break on damage"
    );
    assert_fixed(
        stats_of(&f.world, f.hero).hp_regen,
        hp_regen_paused + scarab_regen * Fixed::from_int(2),
        "L25R must double Scarab Metabolism regen",
    );
}

#[test]
fn impale_linear_damage_stun_bkb_and_talents() {
    let mut f = nyx_arena(400);
    set_nyx_skills(&mut f, 20, 4, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, 4); // L20L: +140 Impale damage (280 -> 420)
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let foe_pos = f.world.pos(f.foe).unwrap();
    f.cast(0, 0, Target::Pos(foe_pos));
    let events = run(&mut f, 20);

    assert!(
        f.has_effect(f.foe, EffectId::NYX_IMPALE),
        "Impale must stun enemy"
    );
    // 420 magical through Pudge's 27 % resistance: 306.6, reported 307.
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(AbilityId::NYX_IMPALE)), 307)],
        "L20L Impale (420 raw)"
    );

    // 7.42 BKB: Impale still deals Magical damage through BKB without stunning.
    f.step(80);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(25)),
    );
    f.world.refresh_stats();
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::Pos(foe_pos));
    let events = run(&mut f, 20);
    // 420 through 27 % and BKB's 60 % (29.2 % lands): 122.64, reported 123.
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(AbilityId::NYX_IMPALE)), 123)],
        "Impale Magical damage must hit BKB'd enemy in 7.42"
    );
    assert!(
        f.has_effect(f.foe, EffectId::NYX_IMPALE),
        "Impale's stun must attach during debuff immunity"
    );
    assert!(!f.world.held(f.foe), "BKB suppresses the stun");
    f.step(6);
    assert!(
        f.world.held(f.foe),
        "The remaining stun activates when BKB expires"
    );
}

#[test]
fn mind_flare_max_mana_damage_burn_linkens_lotus_and_l15l_cooldown() {
    let mut f = nyx_arena(400);
    set_nyx_skills(&mut f, 15, 0, 4, 0, 0);
    grant_talent(&mut f.world, f.hero, 2); // L15L: -2s Mind Flare CD (6.5s -> 4.5s = 135 ticks)
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::MIND_FLARE);
    let mp_before = f.world.mana.get(f.foe).unwrap().mana;
    let max_mp = stats_of(&f.world, f.foe).max_mana;
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    let events = run(&mut f, 15);

    // Held for W0: L4 Mind Flare deals 35% of Pudge's 267 max mana (93.45) through his 27%
    // magic resistance, the fractional 68.2.
    assert_eq!(
        losses_of(&events, f.foe).len(),
        1,
        "Mind Flare must deal Magical damage"
    );
    assert_eq!(max_mp, Fixed::from_int(267));
    assert!(
        f.world.mana.get(f.foe).unwrap().mana < mp_before,
        "Mind Flare must burn target mana"
    );
    let cd = f.world.abilities.get(f.hero).unwrap().slots[usize::from(w_slot)].cooldown;
    // 4.5s = 135 ticks from the end of the 0.4s (12 tick) cast point, 3 ticks before the run ends.
    assert_eq!(cd, 135 - 3);

    // Linken's Sphere blocks Mind Flare cleanly.
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(w_slot)].cooldown = 0;
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    let events = run(&mut f, 15);
    assert_eq!(
        losses_of(&events, f.foe),
        [],
        "Linken's Sphere must block Mind Flare"
    );
}

#[test]
fn spiked_carapace_negates_reflects_first_hit_per_hero_stuns_and_keeps_vendetta() {
    let mut f = nyx_arena(400);
    set_nyx_skills(&mut f, 18, 0, 0, 4, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // Activate Vendetta, then cast Spiked Carapace: Vendetta must NOT break!
    let r_slot = slot_of(&f.world, f.hero, AbilityId::VENDETTA);
    let e_slot = slot_of(&f.world, f.hero, AbilityId::SPIKED_CARAPACE);
    f.cast(0, r_slot, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::NYX_VENDETTA));

    f.cast(0, e_slot, Target::None);
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::NYX_VENDETTA),
        "Spiked Carapace must NOT break Vendetta invisibility"
    );
    assert!(f.has_effect(f.hero, EffectId::NYX_SPIKED_CARAPACE));

    // First hit from enemy hero is negated, reflected at 140%, and stuns attacker.
    f.world.push_hit(
        Some(f.foe),
        f.hero,
        200,
        DamageKind::Pure,
        Some(Inflictor::Ability(AbilityId::NYX_IMPALE)),
    );
    let events = run(&mut f, 2);
    assert_eq!(
        losses_of(&events, f.hero),
        [],
        "Spiked Carapace must negate first damage instance"
    );
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(AbilityId::SPIKED_CARAPACE)), 280)],
        "Spiked Carapace must reflect 140% of the 200 Pure back to the attacker"
    );
    assert!(
        f.has_effect(f.foe, EffectId::STUNNED),
        "Spiked Carapace must stun the attacker"
    );

    // Second hit from the SAME hero during the same Carapace is NOT negated.
    f.world.push_hit(
        Some(f.foe),
        f.hero,
        100,
        DamageKind::Pure,
        Some(Inflictor::Ability(AbilityId::NYX_IMPALE)),
    );
    let events = run(&mut f, 2);
    assert_eq!(
        losses_of(&events, f.hero),
        [(Some(Inflictor::Ability(AbilityId::NYX_IMPALE)), 100)],
        "Second hit from same hero must not be blocked by Spiked Carapace"
    );
}

#[test]
fn burrow_scepter_unburrow_invis_dmg_red_range_cdr_carapace_aoe_and_teardown() {
    let mut f = nyx_arena(250);
    set_nyx_skills(&mut f, 18, 4, 4, 4, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let reach_before = f.world.reach_of(
        f.hero,
        f.world
            .ability_cast_range(f.hero, AbilityId::NYX_IMPALE, 4, false),
    );
    let cd_before = f.world.ability_cooldown(f.hero, AbilityId::NYX_IMPALE, 4);

    let burrow_slot = slot_of(&f.world, f.hero, AbilityId::BURROW);
    let unburrow_slot = slot_of(&f.world, f.hero, AbilityId::UNBURROW);
    f.cast(0, burrow_slot, Target::None);
    f.step(50); // 1.5s cast point = 45 ticks

    assert!(
        f.has_effect(f.hero, EffectId::NYX_BURROW),
        "Nyx must be Burrowed"
    );
    assert!(
        stats_of(&f.world, f.hero).hides,
        "Burrow must grant invisibility"
    );
    assert_eq!(
        f.world.reach_of(
            f.hero,
            f.world
                .ability_cast_range(f.hero, AbilityId::NYX_IMPALE, 4, false),
        ),
        reach_before + 400,
        "Burrow must grant +400 global cast range (Impale and items)"
    );
    assert_eq!(stats_of(&f.world, f.hero).cast_range_bonus, 400);
    // cooldown_reduction 25 off Impale's 11s (330 ticks).
    assert_eq!(cd_before, 330);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::NYX_IMPALE, 4),
        247
    );

    // Spiked Carapace while Burrowed immediately stuns nearby enemies in 350 radius!
    let e_slot = slot_of(&f.world, f.hero, AbilityId::SPIKED_CARAPACE);
    f.cast(0, e_slot, Target::None);
    f.step(2);
    assert!(
        f.has_effect(f.foe, EffectId::STUNNED),
        "Burrowed Spiked Carapace must immediately AoE stun enemies within 350u"
    );

    // Unburrow removes Burrow cleanly.
    f.cast(0, unburrow_slot, Target::None);
    f.step(2);
    assert!(!f.has_effect(f.hero, EffectId::NYX_BURROW));

    // ResetHero clears Burrow cleanly too.
    f.world.cheats = true;
    f.cast(0, burrow_slot, Target::None);
    f.step(50);
    assert!(f.has_effect(f.hero, EffectId::NYX_BURROW));
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert!(!f.has_effect(f.hero, EffectId::NYX_BURROW));
}

#[test]
fn vendetta_invis_pure_damage_break_shard_free_pathing_and_cast_break() {
    let mut f = nyx_arena(150);
    set_nyx_skills(&mut f, 18, 1, 0, 0, 3);
    grant_shard(&mut f.world, f.hero);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::VENDETTA);

    f.cast(0, r_slot, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::NYX_VENDETTA));
    assert!(
        f.has_effect(f.hero, EffectId::NYX_VENDETTA_FAST),
        "Shard Vendetta must apply free-pathing speed buff"
    );
    assert!(stats_of(&f.world, f.hero).hides);

    // Attacking out of Vendetta breaks invis, deals 500 Pure bonus damage, and applies Break!
    f.world.set_order(
        f.hero,
        crate::game::UnitOrder::Attack {
            target: f.foe,
            last_seen: f.world.pos(f.foe).unwrap(),
        },
    );
    let events = run(&mut f, 25);
    assert!(
        !f.has_effect(f.hero, EffectId::NYX_VENDETTA),
        "Attacking must break Vendetta"
    );
    assert_eq!(
        losses_of(&events, f.foe)
            .into_iter()
            .filter(|(inflictor, _)| *inflictor == Some(Inflictor::Ability(AbilityId::VENDETTA)))
            .collect::<Vec<_>>(),
        [(Some(Inflictor::Ability(AbilityId::VENDETTA)), 500)],
        "L3 Vendetta attack must deal 500 Pure bonus damage"
    );
    assert!(
        f.has_effect(f.foe, EffectId::NYX_VENDETTA_BREAK),
        "Vendetta attack must apply 4s Break debuff"
    );

    // Casting a normal ability (Impale) breaks Vendetta.
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(r_slot)].cooldown = 0;
    f.cast(0, r_slot, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::NYX_VENDETTA));
    let aim = Vec2 {
        x: f.world.pos(f.hero).unwrap().x + Fixed::from_int(300),
        y: f.world.pos(f.hero).unwrap().y,
    };
    f.cast(0, 0, Target::Pos(aim));
    f.step(12);
    assert!(
        !f.has_effect(f.hero, EffectId::NYX_VENDETTA),
        "Casting Impale must break Vendetta invisibility"
    );
}

#[test]
fn scarab_metabolism_dynamic_ms_updates_on_level_up_and_l25r() {
    let mut f = nyx_arena(500);
    set_nyx_skills(&mut f, 1, 1, 0, 0, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();
    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::NYX_SCARAB_METABOLISM));
    // Base MS 310 + (5 + 1) = 316 at L1.
    let ms_l1 = stats_of(&f.world, f.hero).move_speed.to_int();
    assert_eq!(
        ms_l1, 316,
        "L1 Scarab Metabolism MS should be 310 + 6 = 316"
    );

    // Leveling up to L10 updates MS dynamically to 310 + (5 + 10) = 325!
    set_nyx_skills(&mut f, 10, 1, 0, 0, 0);
    f.step(1);
    let ms_l10 = stats_of(&f.world, f.hero).move_speed.to_int();
    assert_eq!(
        ms_l10, 325,
        "L10 Scarab Metabolism MS should dynamically update to 325"
    );

    // Learning L25R doubles the bonus to 2 * (5 + 10) = +30 -> 340!
    grant_talent(&mut f.world, f.hero, 7);
    f.step(1);
    let ms_l25r = stats_of(&f.world, f.hero).move_speed.to_int();
    assert_eq!(
        ms_l25r, 340,
        "L25R Scarab Metabolism MS should dynamically double to 340"
    );

    // Enemy lane creep damage breaks Scarab Metabolism.
    let mut f2 = nyx_arena(600);
    set_nyx_skills(&mut f2, 5, 1, 0, 0, 0);
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f2.world.refresh_stats();
    f2.step(2);
    assert!(f2.has_effect(f2.hero, EffectId::NYX_SCARAB_METABOLISM));
    let hero_pos = f2.world.pos(f2.hero).unwrap();
    let creep = super::hero_harness::spawn_creep(&mut f2.world, bota_proto::Team::Dire, hero_pos);
    f2.world
        .push_hit(Some(creep), f2.hero, 20, DamageKind::Physical, None);
    f2.step(2);
    assert!(
        !f2.has_effect(f2.hero, EffectId::NYX_SCARAB_METABOLISM),
        "enemy lane creep damage breaks Scarab Metabolism"
    );
}

#[test]
fn spiked_carapace_preserves_barrier_and_reflects() {
    let mut f = nyx_arena(400);
    set_nyx_skills(&mut f, 18, 0, 0, 4, 0);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    give_item_key(&mut f.world, f.hero, 0, "item_infused_raindrop");
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::Barrier {
                effect: EffectId::RUNE_SHIELD,
                dispel: bota_core::Dispel::Basic,
                kind: bota_core::BarrierKind::All,
                remaining: 300,
            },
            Some(f.hero),
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();

    grant_scepter(&mut f.world, f.hero);
    let burrow_slot = slot_of(&f.world, f.hero, AbilityId::BURROW);
    f.cast(0, burrow_slot, Target::None);
    f.step(50);
    assert!(f.world.is_burrowed(f.hero));
    let e_slot = slot_of(&f.world, f.hero, AbilityId::SPIKED_CARAPACE);
    f.cast(0, e_slot, Target::None);
    f.step(2);

    let golem = f.world.spawn_timed_summon(
        f.foe,
        AbilityId::CHAOTIC_OFFERING,
        &bota_core::heroes::warlock::WARLOCK_GOLEM_UNITS[0],
        f.mid + Vec2::from_ints(800, 0),
        300,
        None,
        1,
    );
    f.world.refresh_stats();
    let nyx = stats_of(&f.world, f.hero);
    let drops_before = f.world.inventory.get(f.hero).unwrap().slots[0]
        .unwrap()
        .charges;
    assert_eq!(nyx.damage_taken_bp, 6000);
    assert_carapace_reflects(&mut f, golem, DamageKind::Magical);
    let foe = f.foe;
    assert_carapace_reflects(&mut f, foe, DamageKind::Physical);
    assert_carapace_preserved_barriers(&mut f, drops_before);
}

fn assert_carapace_reflects(f: &mut HeroTestFixture, attacker: Entity, kind: DamageKind) {
    let nyx = stats_of(&f.world, f.hero);
    let source = stats_of(&f.world, attacker);
    let expected = bota_core::Damage::whole(200)
        .mitigate(kind, nyx.armor, nyx.magic_resist_bp)
        .percent(60)
        .percent(140)
        .mitigate(kind, source.armor, source.magic_resist_bp)
        .ceil();
    f.world.push_hit(Some(attacker), f.hero, 200, kind, None);
    let actual = (0..2)
        .flat_map(|_| f.world.step())
        .find_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::SPIKED_CARAPACE)),
                ..
            } if target == wire_id(attacker) => Some(amount),
            _ => None,
        });
    assert_eq!(actual, Some(expected));
    assert!(f.has_effect(attacker, EffectId::STUNNED));
}

fn assert_carapace_preserved_barriers(f: &mut HeroTestFixture, drops_before: u8) {
    // Barrier must remain intact at 300!
    let remaining_barrier = f
        .world
        .modifiers
        .get(f.hero)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Barrier { remaining, .. } => Some(remaining),
                _ => None,
            })
        })
        .unwrap_or(0);
    assert_eq!(
        remaining_barrier, 300,
        "Spiked Carapace must intercept BEFORE barriers are consumed"
    );
    assert_eq!(
        f.world.inventory.get(f.hero).unwrap().slots[0]
            .unwrap()
            .charges,
        drops_before
    );

    let creep = spawn_creep(
        &mut f.world,
        bota_proto::Team::Dire,
        f.mid + Vec2::from_ints(900, 0),
    );
    f.world
        .push_hit(Some(creep), f.hero, 50, DamageKind::Pure, None);
    f.step(2);
    assert!(!f.has_effect(creep, EffectId::STUNNED));
    assert!(f.has_modifier(f.hero, |held| matches!(
        held.kind,
        ModifierKind::Barrier { remaining: 270, .. }
    )));
}

#[test]
fn casting_dagon_ends_vendetta_and_its_breaking_attack() {
    let mut f = nyx_arena(150);
    set_nyx_skills(&mut f, 18, 0, 0, 0, 3);
    grant_shard(&mut f.world, f.hero);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::DAGON);
    let vendetta = slot_of(&f.world, f.hero, AbilityId::VENDETTA);
    f.cast(0, vendetta, Target::None);
    assert!(f.has_effect(f.hero, EffectId::NYX_VENDETTA));
    assert!(f.has_effect(f.hero, EffectId::NYX_VENDETTA_FAST));

    let mut events = f.world.advance_trusted(&[crate::game::Command {
        slot: SlotId(0),
        unit: None,
        order: bota_proto::Order::Use {
            slot: bota_proto::ItemSlot(0),
            target: Target::Unit(wire_id(f.foe)),
        },
        queue: false,
        seq: 0,
    }]);
    events.extend(run(&mut f, 2));
    // Rank-one Dagon deals 400 Magical through Pudge's 27% resistance.
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Item(ItemId::DAGON)), 292)]
    );
    assert!(!f.has_effect(f.hero, EffectId::NYX_VENDETTA));
    assert!(!f.has_effect(f.hero, EffectId::NYX_VENDETTA_FAST));
    assert!(!stats_of(&f.world, f.hero).hides);

    let hp = f.hp(f.foe);
    f.order(
        0,
        bota_proto::Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(20);
    assert!(f.hp(f.foe) < hp, "The follow-up attack must land");
    assert!(!f.has_effect(f.foe, EffectId::NYX_VENDETTA_BREAK));
}

#[test]
fn vendetta_reduces_only_the_breaking_swing_attack_point() {
    for empowered in [false, true] {
        let mut f = nyx_arena(150);
        set_nyx_skills(&mut f, 18, 0, 0, 0, 3);
        f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
        f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
        if empowered {
            let vendetta = slot_of(&f.world, f.hero, AbilityId::VENDETTA);
            f.cast(0, vendetta, Target::None);
            f.step(2);
            assert!(f.has_effect(f.hero, EffectId::NYX_VENDETTA));
        }
        f.world.transform.get_mut(f.hero).unwrap().facing = bota_proto::Angle::default();
        f.world.set_order(
            f.hero,
            crate::game::UnitOrder::Attack {
                target: f.foe,
                last_seen: f.pos(f.foe),
            },
        );
        f.step(1);
        assert!(matches!(
            f.world.action.get(f.hero).unwrap().state,
            crate::game::ActionState::Attack {
                phase: crate::game::ActionPhase::Before { progress: 0 },
                ..
            }
        ));

        let stats = stats_of(&f.world, f.hero);
        let point = if empowered {
            stats.attack_point * 30 / 100
        } else {
            stats.attack_point
        };
        let expected = bota_core::beats(point).div_ceil(bota_core::attack_gain(stats.attack_speed));
        let launch = (1..=expected).find(|_| {
            f.world.step().iter().any(|event| matches!(
            event,
            crate::game::Event::AttackLaunched { attacker, .. } if *attacker == wire_id(f.hero)
        ))
        });
        assert_eq!(launch, Some(expected));
        assert_eq!(f.has_effect(f.foe, EffectId::NYX_VENDETTA_BREAK), empowered);
    }
}

#[test]
fn vendetta_ranged_ad_procs_on_impact_not_launch() {
    let mut f = HeroTestFixture::new(HeroId::SNIPER, 500);
    f.set_level_and_skills(f.hero, 18, [0, 0, 0, 0]);
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    // Give Sniper Vendetta in slot 3 (Ability Draft cross-hero ranged test).
    {
        let book = f.world.abilities.get_mut(f.hero).expect("book");
        book.slots[3].id = AbilityId::VENDETTA;
        book.slots[3].level = 3;
    }
    f.world.refresh_stats();
    let max_mp = stats_of(&f.world, f.hero).max_mana;
    if let Some(mp) = f.world.mana.get_mut(f.hero) {
        mp.mana = max_mp;
    }
    f.cast(0, 3, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::NYX_VENDETTA));

    // Launch ranged attack at foe 500u away: projectile is in flight on launch tick,
    // so Vendetta must NOT deal Pure damage or apply Break before impact!
    let foe_hp_before = f.hp(f.foe);
    f.world.set_order(
        f.hero,
        crate::game::UnitOrder::Attack {
            target: f.foe,
            last_seen: f.world.pos(f.foe).unwrap(),
        },
    );
    // Step until Vendetta breaks (attack launched).
    for _ in 0..20 {
        f.step(1);
        if !f.has_effect(f.hero, EffectId::NYX_VENDETTA) {
            break;
        }
    }
    assert!(
        !f.has_effect(f.hero, EffectId::NYX_VENDETTA),
        "Ranged attack launch must consume Vendetta invisibility"
    );
    // Immediately at launch, projectile has NOT landed yet -> no Break yet!
    assert!(
        !f.has_effect(f.foe, EffectId::NYX_VENDETTA_BREAK),
        "Ranged Vendetta must NOT apply Break at launch before projectile lands"
    );
    assert_eq!(
        f.hp(f.foe),
        foe_hp_before,
        "Launch leaves the target's health unchanged"
    );

    // After projectile travels and lands, Pure damage + Break apply!
    let pure = (0..15)
        .flat_map(|_| f.world.step())
        .find_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                kind: DamageKind::Pure,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::VENDETTA)),
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        });
    assert_eq!(pure, Some(500));
    assert!(
        f.has_effect(f.foe, EffectId::NYX_VENDETTA_BREAK),
        "Ranged Vendetta must apply 4s Break on projectile impact"
    );
}

#[test]
fn nyx_scarab_burrow_l25_is_3x_and_vendetta_shard_is_200_pct_ms() {
    // H2-189: L25 Scarab Metabolism (2x) + Burrow (3x) must be 3x regen, NOT 6x.
    let mut f = nyx_arena(500);
    set_nyx_skills(&mut f, 25, 1, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.step(2);
    let burrow_slot = slot_of(&f.world, f.hero, AbilityId::BURROW);
    f.cast(0, burrow_slot, Target::None);
    f.step(50);
    assert!(f.has_effect(f.hero, EffectId::NYX_BURROW));
    let regen_burrow = stats_of(&f.world, f.hero).hp_regen;

    // Learn L25R Scarab Metabolism talent (slot 7): Burrow regen must stay 3x (not double to 6x).
    grant_talent(&mut f.world, f.hero, 7);
    f.step(1);
    let regen_burrow_l25 = stats_of(&f.world, f.hero).hp_regen;
    assert_eq!(
        regen_burrow_l25, regen_burrow,
        "Scarab Metabolism L25 + Burrow must remain 3x regen, not 6x (H2-189)"
    );

    // H2-190: Vendetta Shard grants +200% MS (not +200 flat), keeping 550 MS even under a -40% slow.
    let mut f2 = nyx_arena(500);
    set_nyx_skills(&mut f2, 18, 0, 0, 0, 3);
    grant_shard(&mut f2.world, f2.hero);
    let r_slot = slot_of(&f2.world, f2.hero, AbilityId::VENDETTA);
    f2.cast(0, r_slot, Target::None);
    f2.world.put_modifier(
        f2.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SLOWED,
                stackable: false,
                delta: bota_core::StatDelta {
                    move_speed_pct: -40,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            },
            Some(f2.foe),
            None,
            Some(120),
        ),
    );
    f2.step(2);
    assert_eq!(
        stats_of(&f2.world, f2.hero).move_speed.to_int(),
        550,
        "Vendetta Shard (+200% MS) must hold 550 MS under a -40% slow (H2-190)"
    );
}

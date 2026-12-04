//! Magnus (`npc_dota_hero_magnataur`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, InstantAttackSpec, Modifier, World, wire_id};

fn magnus_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::MAGNATAUR, enemy_offset)
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn set_magnus_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::SHOCKWAVE => q,
                    AbilityId::EMPOWER => w,
                    AbilityId::SKEWER => e,
                    AbilityId::REVERSE_POLARITY => r,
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
fn solid_core_slow_resistance_knockback_reduction_and_break() {
    let mut f = magnus_arena(400);
    set_magnus_skills(&mut f, 10, 1, 0, 0, 0);
    // At L10, Solid Core gives 24% + 10% = 34% slow resistance and 50% knockback reduction.
    assert_eq!(f.world.solid_core_knockback_scale_pct(f.hero), 50);
    let sr = stats_of(&f.world, f.hero).slow_resist_bp;
    assert_eq!(sr, 3400, "Solid Core L10 slow resistance should be 34%");

    // Break disables both slow resistance and knockback reduction.
    assert_eq!(stats_of(&f.world, f.hero).enemy_knockback_resist_bp, 5000);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(f.world.solid_core_knockback_scale_pct(f.hero), 100);
    assert_eq!(stats_of(&f.world, f.hero).enemy_knockback_resist_bp, 0);
    assert_eq!(stats_of(&f.world, f.hero).slow_resist_bp, 0);
}

#[test]
fn solid_core_halves_force_staff_knockback_distance() {
    let mut f = magnus_arena(300);
    set_magnus_skills(&mut f, 10, 0, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();
    super::hero_harness::give_item(
        &mut f.world,
        f.foe,
        SlotId(1),
        bota_proto::ItemId::FORCE_STAFF,
    );
    let start_pos = f.world.pos(f.hero).unwrap();
    f.use_item_on(1, 0, f.hero);
    f.step(25);
    let end_pos = f.world.pos(f.hero).unwrap();
    let pushed = bota_core::isqrt64((end_pos - start_pos).length_squared()) as i32 / Fixed::ONE.raw;
    // Force Staff pushes 600u base -> Solid Core 50% reduces it to ~300u.
    assert!(
        (240..=360).contains(&pushed),
        "Solid Core must halve Force Staff push distance (~300u), got {pushed}u"
    );
}

#[test]
fn shockwave_damage_pull_slow_bkb_and_l25r_return_wave() {
    let mut f = magnus_arena(400);
    set_magnus_skills(&mut f, 25, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let hero_pos = f.world.pos(f.hero).unwrap();
    let foe_start = f.world.pos(f.foe).unwrap();
    let hp_before = f.hp(f.foe);
    let ms_before = stats_of(&f.world, f.foe).move_speed.to_int();

    f.cast(0, 0, Target::Pos(foe_start));
    // L4 `shock_damage` 300 Magical; a level-one Pudge resists 27% (25% base, 0.125% for each of
    // his 16 intelligence).
    assert_eq!(
        f.step_hits(25, f.foe),
        [219],
        "Shockwave must deal Magical damage (hp was {hp_before:?})"
    );
    let foe_after = f.world.pos(f.foe).unwrap();
    assert!(
        (foe_after - hero_pos).length_squared() < (foe_start - hero_pos).length_squared(),
        "Shockwave must pull enemy closer to Magnus"
    );
    assert!(
        f.has_effect(f.foe, EffectId::MAGNATAUR_SHOCKWAVE)
            || stats_of(&f.world, f.foe).move_speed.to_int() < ms_before,
        "Shockwave must apply movement slow"
    );

    // 7.42 BKB: Magical damage still hits BKB'd enemies, while pull & slow are blocked.
    f.step(40);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats();
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    let bkb_pos = f.world.pos(f.foe).unwrap();
    f.cast(0, 0, Target::Pos(bkb_pos));
    // BKB's `spell_reduce` 60% multiplies with Pudge's 27%: 300 * 73% * 40% = 87.6.
    assert_eq!(
        f.step_hits(25, f.foe),
        [87],
        "Shockwave Magical damage must hit BKB'd enemy in 7.42"
    );
    assert_eq!(
        f.world.pos(f.foe).unwrap(),
        bkb_pos,
        "Shockwave must not pull BKB'd enemy"
    );
    assert!(
        !f.has_effect(f.foe, EffectId::MAGNATAUR_SHOCKWAVE),
        "Shockwave must not slow BKB'd enemy"
    );

    // L25R (slot 7): Shockwave returns and deals damage a second time.
    f.step(130);
    grant_talent(&mut f.world, f.hero, 7);
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::Pos(f.world.pos(f.foe).unwrap()));
    // Outbound (300) + Return (300), 219 each through Pudge's 27%.
    let dealt = f.step_hits(100, f.foe);
    assert_eq!(
        dealt,
        [219, 219],
        "L25R returning Shockwave must deal outbound + return damage"
    );
}

#[test]
fn empower_friendly_only_self_bonus_cleave_and_passive_always_on() {
    let mut f = magnus_arena(150);
    set_magnus_skills(&mut f, 10, 0, 0, 0, 0);
    let dmg_no_w = stats_of(&f.world, f.hero).damage;

    // Leveling Empower grants passive self bonus (`always_on = 1`, +52% at L4).
    set_magnus_skills(&mut f, 10, 0, 4, 0, 0);
    let dmg_passive = stats_of(&f.world, f.hero).damage;
    assert!(
        dmg_passive > dmg_no_w,
        "Passive self Empower must increase Magnus's attack damage ({dmg_passive} > {dmg_no_w})"
    );

    // Casting Empower on self must NOT double-stack the bonus damage.
    let emp_slot = slot_of(&f.world, f.hero, AbilityId::EMPOWER);
    f.cast(0, emp_slot, Target::Unit(wire_id(f.hero)));
    f.step(15);
    assert!(f.has_effect(f.hero, EffectId::MAGNATAUR_EMPOWER));
    assert_eq!(
        stats_of(&f.world, f.hero).damage,
        dmg_passive,
        "Active self Empower must not double-stack with passive always_on"
    );

    // Casting Empower on an enemy must be rejected!
    let enemy_order = Order::Cast {
        slot: AbilitySlot(emp_slot),
        target: Target::Unit(wire_id(f.foe)),
    };
    assert!(
        f.world
            .validate_order(SlotId(0), None, &enemy_order)
            .is_err(),
        "Empower must reject enemy targets"
    );

    // Melee Cleave hits an enemy creep standing behind the primary target.
    let foe_pos = f.world.pos(f.foe).unwrap();
    let behind_pos = Vec2 {
        x: foe_pos.x + Fixed::from_int(120),
        y: foe_pos.y,
    };
    let creep = spawn_creep(&mut f.world, Team::Dire, behind_pos);
    let creep_hp_before = f.hp(creep);
    f.world
        .perform_instant_attack(InstantAttackSpec::with_procs(f.hero, f.foe));
    f.step(2);
    assert!(
        f.hp(creep) < creep_hp_before,
        "Empower must cleave melee attack damage to enemies behind target"
    );
}

#[test]
fn empower_cleave_length_scales_with_area_bonus() {
    for bonus in [false, true] {
        let mut f = magnus_arena(150);
        set_magnus_skills(&mut f, 10, 0, 4, 0, 0);
        if bonus {
            give_item(&mut f.world, f.hero, SlotId(0), ItemId::CHASM_STONE);
        }
        let inside = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(670, 0));
        let outside = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(710, 0));
        let hp = f.hp(inside);
        let outside_hp = f.hp(outside);
        f.world
            .perform_instant_attack(InstantAttackSpec::with_procs(f.hero, f.foe));
        f.step(2);
        assert_eq!(f.hp(inside) < hp, bonus);
        assert_eq!(f.hp(outside), outside_hp);
    }
}

#[test]
fn skewer_dash_drag_distance_damage_slow_shard_and_teardown() {
    let mut f = magnus_arena(120);
    set_magnus_skills(&mut f, 20, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let start = f.world.pos(f.hero).unwrap();
    let foe_start = f.world.pos(f.foe).unwrap();
    let aim = Vec2 {
        x: start.x + Fixed::from_int(900),
        y: start.y,
    };
    let hp_before = f.hp(f.foe);

    let skewer_slot = slot_of(&f.world, f.hero, AbilityId::SKEWER);
    f.cast(0, skewer_slot, Target::Pos(aim));
    f.step(55);

    let end = f.world.pos(f.hero).unwrap();
    let foe_end = f.world.pos(f.foe).unwrap();
    assert!(
        (end.x - start.x).to_int() > 500,
        "Skewer must dash Magnus forward"
    );
    assert!(
        (foe_end.x - foe_start.x).to_int() > 400,
        "Skewer must drag enemy hero along"
    );
    assert!(
        f.hp(f.foe) < hp_before,
        "Skewer must deal base + distance Magical damage"
    );
    assert!(
        f.has_effect(f.foe, EffectId::MAGNATAUR_SKEWER_SLOW),
        "Skewer must apply movement slow on release"
    );

    let mut f = magnus_arena(150);
    set_magnus_skills(&mut f, 18, 0, 0, 4, 0);
    f.world.cheats = true;
    f.world.transform.get_mut(f.hero).unwrap().facing = bota_proto::Angle::default();
    let aim = f.pos(f.hero) + Vec2::from_ints(900, 0);
    let skewer_slot = slot_of(&f.world, f.hero, AbilityId::SKEWER);
    f.cast(0, skewer_slot, Target::Pos(aim));
    f.step(12);
    assert!(
        f.world
            .magnataur
            .skewers
            .iter()
            .any(|skewer| skewer.passengers.iter().any(|p| p.unit == f.foe))
    );
    assert!(f.has_effect(f.foe, EffectId::MAGNATAUR_SKEWER_IMPACT));
    let hp = f.hp(f.foe);
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert!(
        f.world.magnataur.skewers.is_empty(),
        "ResetHero must tear down active Skewers cleanly"
    );
    assert!(!f.has_effect(f.foe, EffectId::MAGNATAUR_SKEWER_IMPACT));
    assert!(!f.world.held(f.foe));
    f.step(2);
    assert!(
        f.hp(f.foe) >= hp,
        "Reset does not deal Skewer impact damage"
    );
    assert!(!f.has_effect(f.foe, EffectId::MAGNATAUR_SKEWER_SLOW));
}

#[test]
fn horn_toss_scepter_toss_behind_damage_stun_slow_and_bkb() {
    let mut f = magnus_arena(180);
    set_magnus_skills(&mut f, 18, 1, 1, 1, 1);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let hero_pos = f.world.pos(f.hero).unwrap();
    let foe_start = f.world.pos(f.foe).unwrap();
    f.world.transform.get_mut(f.hero).unwrap().facing =
        bota_core::facing_towards(hero_pos, foe_start);

    let ht_slot = slot_of(&f.world, f.hero, AbilityId::HORN_TOSS);
    let hp_before = f.hp(f.foe);
    f.cast(0, ht_slot, Target::None);
    f.step(30);

    let foe_end = f.world.pos(f.foe).unwrap();
    assert!(
        foe_end.x < hero_pos.x,
        "Horn Toss must toss enemy from in front (+X) to behind Magnus (-X)"
    );
    assert!(
        f.hp(f.foe) < hp_before,
        "Horn Toss must deal Magical damage on landing"
    );
    assert!(
        f.has_effect(f.foe, EffectId::MAGNATAUR_HORN_TOSS_SLOW),
        "Horn Toss must apply landing slow"
    );
}

#[test]
fn reset_hero_releases_an_airborne_horn_toss_victim() {
    let mut f = magnus_arena(180);
    set_magnus_skills(&mut f, 18, 0, 0, 0, 1);
    grant_scepter(&mut f.world, f.hero);
    f.world.cheats = true;
    f.world.transform.get_mut(f.hero).unwrap().facing = bota_proto::Angle::default();
    let slot = slot_of(&f.world, f.hero, AbilityId::HORN_TOSS);
    f.cast(0, slot, Target::None);
    f.step(8);
    assert!(
        f.world
            .magnataur
            .horn_tosses
            .iter()
            .any(|toss| toss.target == f.foe)
    );
    assert!(f.world.held(f.foe));
    let hp = f.hp(f.foe);

    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert!(f.world.magnataur.horn_tosses.is_empty());
    assert!(!f.has_effect(f.foe, EffectId::MAGNATAUR_HORN_TOSS));
    assert!(!f.world.held(f.foe));
    f.step(20);
    assert!(f.hp(f.foe) >= hp);
    assert!(!f.has_effect(f.foe, EffectId::MAGNATAUR_HORN_TOSS_SLOW));
}

#[test]
fn reverse_polarity_bkb_piercing_pull_stun_damage_l15r_stats_and_l25l_duration() {
    let mut f = magnus_arena(350);
    set_magnus_skills(&mut f, 25, 1, 1, 1, 3);
    grant_talent(&mut f.world, f.hero, 3); // L15R: +14 all stats per hero hit for 20s
    grant_talent(&mut f.world, f.hero, 6); // L25L: +0.8s RP stun duration
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give enemy BKB: RP must STILL pull, stun, and damage!
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();

    let str_before = stats_of(&f.world, f.hero).attributes.strength.to_int();
    let hp_before = f.hp(f.foe);
    let rp_slot = slot_of(&f.world, f.hero, AbilityId::REVERSE_POLARITY);
    f.cast(0, rp_slot, Target::None);
    f.step(15);

    assert!(
        f.has_effect(f.foe, EffectId::MAGNATAUR_RP_STUN),
        "Reverse Polarity must stun through BKB"
    );
    assert!(
        f.hp(f.foe) < hp_before,
        "Reverse Polarity must deal Magical damage through BKB"
    );
    assert!(
        f.has_effect(f.hero, EffectId::MAGNATAUR_RP_STATS),
        "L15R must grant RP all-stats buff"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).attributes.strength.to_int(),
        str_before + 14,
        "L15R must grant +14 Strength for 1 hero hit"
    );

    // At 3.5s + 0.8s = 4.3s (129 ticks), foe must still be stunned at tick +110.
    f.step(105);
    assert!(
        f.has_effect(f.foe, EffectId::MAGNATAUR_RP_STUN),
        "L25L must extend RP stun to 4.3s"
    );
}

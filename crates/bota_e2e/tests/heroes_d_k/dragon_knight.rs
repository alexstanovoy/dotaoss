//! Black-box causal end-to-end tests for Dragon Knight (`npc_dota_hero_dragon_knight`, Dota 7.42a).

use bota_proto::{
    AbilityId, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId, SlotId, StatusFlags,
    TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn dragon_knight_spawn_stats_and_dragon_blood_innate() {
    let (mut s, [dk, sd]) = TestServer::arena_duel(HeroId::DRAGON_KNIGHT, HeroId::SHADOW_DEMON);
    let v1 = s.view(dk);
    assert_eq!(v1.attributes.strength, Fixed::from_int(21));
    assert_eq!(v1.attributes.agility, Fixed::from_int(14));
    assert_eq!(v1.attributes.intelligence, Fixed::from_int(18));
    assert!((v1.armor.to_f32() - (14.0 / 6.0 + 2.5)).abs() < 1e-2);
    assert_eq!(v1.ability_level(AbilityId::DRAGON_BLOOD), Some(1));

    // Level 10 increases Dragon Blood to 2.0 + 0.5 * 10 = 7.0 armor.
    s.hero(dk).level(10);
    let v10 = s.view(dk);
    let agi10 = v10.attributes.agility.to_f32();
    assert!((v10.armor.to_f32() - (agi10 / 6.0 + 7.0)).abs() < 1e-2);
    let armor10 = v10.armor;

    // Break disables Dragon Blood (-7.0 armor).
    s.hero(sd)
        .level(6)
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .cast_on(AbilityId::DEMONIC_PURGE, dk)
        .until_cast();
    s.wait_for_status(dk, StatusFlags::BROKEN, secs(2.0));
    assert_eq!(armor10 - s.view(dk).armor, Fixed::from_int(7));
}

#[test]
fn breathe_fire_cone_damage_attack_damage_reduction_and_talent() {
    let (mut s, [dk, foe, bkb_foe]) =
        TestServer::arena_vs_two(HeroId::DRAGON_KNIGHT, HeroId::PUDGE, HeroId::SVEN);
    s.hero(dk).level(7).skills(&[(AbilityId::BREATHE_FIRE, 4)]);
    s.hero(foe).at(arena_east(300));
    s.hero(bkb_foe).at(arena_offset(0, 2000));
    let dmg_before = s.view(foe).attack_damage;
    let mark = s.checkpoint();

    s.hero(dk)
        .cast_on(AbilityId::BREATHE_FIRE, arena_east(300))
        .until_damage_on(foe);
    assert!(s.ability_damage_since(dk, mark, AbilityId::BREATHE_FIRE, foe) > 0);
    assert!(s.view(foe).has_effect(EffectId::BREATHE_FIRE_REDUCTION));
    assert!(s.view(foe).attack_damage < dmg_before);

    // L20L (+180 Breathe Fire damage) hits Debuff-Immune enemy for Magical damage without debuffing attack damage.
    s.hero(dk).level(20).talent(TalentSlot(4)).refresh();
    s.hero(bkb_foe).at(arena_east(200)).spell_immune(secs(6.0));
    let bkb_dmg_before = s.view(bkb_foe).attack_damage;
    let mark2 = s.checkpoint();
    s.hero(dk)
        .cast_on(AbilityId::BREATHE_FIRE, arena_east(200))
        .until_damage_on(bkb_foe);
    assert!(s.ability_damage_since(dk, mark2, AbilityId::BREATHE_FIRE, bkb_foe) > 0);
    assert_eq!(s.view(bkb_foe).attack_damage, bkb_dmg_before);
}

#[test]
fn dragon_tail_melee_and_elder_dragon_form_projectile_bkb_and_linkens() {
    let (mut s, [dk, foe, bkb_side, far_foe, bkb_ranged]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DRAGON_KNIGHT).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(140)),
            SeatSpec::dire(HeroId::SVEN).at(arena_offset(140, 80)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(450)),
            SeatSpec::dire(HeroId::LION).at(arena_offset(400, -150)),
        ])
        .build();
    s.hero(dk).level(18).skills(&[
        (AbilityId::BREATHE_FIRE, 4),
        (AbilityId::DRAGON_TAIL, 4),
        (AbilityId::WYRMS_WRATH, 4),
        (AbilityId::ELDER_DRAGON_FORM, 1),
    ]);
    s.hero(bkb_side).spell_immune(secs(8.0));
    let mark = s.checkpoint();

    // Melee AoE Dragon Tail stuns primary foe and damages BKB secondary foe without stunning it.
    s.hero(dk)
        .cast_on(AbilityId::DRAGON_TAIL, foe)
        .until_damage_on(foe);
    assert!(s.ability_damage_since(dk, mark, AbilityId::DRAGON_TAIL, foe) > 0);
    assert!(s.view(foe).is_stunned());
    assert!(s.ability_damage_since(dk, mark, AbilityId::DRAGON_TAIL, bkb_side) > 0);
    assert!(!s.view(bkb_side).is_stunned());

    // Linken's Sphere blocks melee Dragon Tail.
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(4.0));
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(dk).refresh();
    let mark_l = s.checkpoint();
    s.hero(dk).cast_on(AbilityId::DRAGON_TAIL, foe).until_cast();
    s.advance(ms(200));
    assert_eq!(
        s.ability_damage_since(dk, mark_l, AbilityId::DRAGON_TAIL, foe),
        0
    );
    assert!(!s.view(foe).is_stunned());

    // Elder Dragon Form extends Dragon Tail to 500 ranged projectile & damages BKB enemy without stun.
    s.hero(dk)
        .cast(AbilityId::ELDER_DRAGON_FORM)
        .until_cast()
        .refresh();
    let mark_far = s.checkpoint();
    s.hero(dk)
        .cast_on(AbilityId::DRAGON_TAIL, far_foe)
        .until_hit();
    assert!(s.ability_damage_since(dk, mark_far, AbilityId::DRAGON_TAIL, far_foe) > 0);
    assert!(s.view(far_foe).is_stunned());

    s.hero(bkb_ranged).spell_immune(secs(8.0));
    s.hero(dk).refresh();
    let mark_bkb = s.checkpoint();
    s.hero(dk)
        .cast_on(AbilityId::DRAGON_TAIL, bkb_ranged)
        .until_hit();
    assert!(s.ability_damage_since(dk, mark_bkb, AbilityId::DRAGON_TAIL, bkb_ranged) > 0);
    assert!(!s.view(bkb_ranged).is_stunned());
}

#[test]
fn wyrms_wrath_bonus_aoe_and_magical_attack_damage_and_l25_talent() {
    let (mut s, [dk, foe, side]) =
        TestServer::arena_vs_two(HeroId::DRAGON_KNIGHT, HeroId::PUDGE, HeroId::SVEN);
    s.hero(dk)
        .level(25)
        .skills(&[(AbilityId::DRAGON_TAIL, 4), (AbilityId::WYRMS_WRATH, 4)]);
    s.hero(foe).at(arena_east(140)).disarm_self(secs(10.0));
    // Place side hero at 210u from foe: outside L4 Wyrm's Wrath Dragon Tail AoE (50+100+24*2=198u),
    // inside L25L +50% Wyrm's Wrath talent AoE (50+150+24*2=248u).
    s.hero(side)
        .at(arena_offset(140, 215))
        .disarm_self(secs(10.0));
    let mark1 = s.checkpoint();
    s.hero(dk).cast_on(AbilityId::DRAGON_TAIL, foe).until_hit();
    assert_eq!(
        s.ability_damage_since(dk, mark1, AbilityId::DRAGON_TAIL, side),
        0,
        "without L25 talent, 215u must be outside Wyrm's Wrath +100 AoE"
    );

    s.hero(dk).talent(TalentSlot(6)).refresh();
    let mark2 = s.checkpoint();
    s.hero(dk).cast_on(AbilityId::DRAGON_TAIL, foe).until_hit();
    assert!(
        s.ability_damage_since(dk, mark2, AbilityId::DRAGON_TAIL, side) > 0,
        "L25L +50% Wyrm's Wrath talent must widen AoE from +100 to +150"
    );

    // Attacking deals Wyrm's Wrath bonus Magical damage.
    let mark3 = s.checkpoint();
    s.hero(dk).attack(foe).until_hit();
    assert!(
        s.events_for(dk)
            .since(mark3)
            .damaged(foe)
            .kind(bota_proto::DamageKind::Magical)
            .any(),
        "Wyrm's Wrath attack must deal bonus Magical damage"
    );
}

#[test]
fn fireball_shard_unlock_order_cast_ground_zone_lingering_burn_and_zone_cap() {
    let (mut s, [dk, foe]) = TestServer::arena_duel(HeroId::DRAGON_KNIGHT, HeroId::PUDGE);
    s.hero(foe).at(arena_east(350)).disarm_self(secs(20.0));
    assert!(!s.view(dk).ability_bar().contains(&AbilityId::FIREBALL));

    s.hero(dk).shard();
    assert_eq!(s.view(dk).ability_level(AbilityId::FIREBALL), Some(1));
    assert!(s.view(dk).ability_bar().contains(&AbilityId::FIREBALL));

    let mark = s.checkpoint();
    s.hero(dk)
        .cast_on(AbilityId::FIREBALL, arena_east(350))
        .until_effect(foe, EffectId::FIREBALL_BURN);
    s.advance(secs(0.8));
    assert!(s.ability_damage_since(dk, mark, AbilityId::FIREBALL, foe) > 0);

    // Move enemy outside zone; burn lingers for 2.0s then expires.
    s.hero(foe).at(arena_east(1200));
    let mark_out = s.checkpoint();
    s.advance(secs(1.1));
    assert!(s.ability_damage_since(dk, mark_out, AbilityId::FIREBALL, foe) > 0);
    s.wait_for_effect_end(foe, EffectId::FIREBALL_BURN, secs(2.0));

    // Per-owner cap of 4 active Fireball ground zones.
    for x in [100, 150, 200, 250, 300] {
        s.hero(dk)
            .refresh()
            .cast_on(AbilityId::FIREBALL, arena_east(x))
            .until_cast();
    }
    let count = s
        .view_of(dk)
        .ground_zones
        .iter()
        .filter(|z| z.ability == AbilityId::FIREBALL)
        .count();
    assert_eq!(count, 4, "Fireball caps at 4 active ground zones per owner");
}

#[test]
fn elder_dragon_form_levels_corrosive_on_buildings_splash_frost_and_scepter_black_dragon() {
    let (mut s, [dk, foe, foe2]) =
        TestServer::arena_vs_two(HeroId::DRAGON_KNIGHT, HeroId::PUDGE, HeroId::SVEN);
    s.hero(dk)
        .level(18)
        .skills(&[(AbilityId::ELDER_DRAGON_FORM, 3)])
        .scepter();
    s.hero(foe).at(arena_east(450)).disarm_self(secs(15.0));
    s.hero(foe2)
        .at(arena_offset(450, 200))
        .disarm_self(secs(15.0));
    let armor_melee = s.view(dk).armor;
    let ms_melee = s.view(dk).move_speed;
    let range_melee = s.view(dk).attack_range;

    s.hero(dk).cast(AbilityId::ELDER_DRAGON_FORM).until_cast();
    assert!(s.view(dk).has_effect(EffectId::ELDER_DRAGON_FORM));
    assert_eq!(s.view(dk).attack_range, range_melee + Fixed::from_int(350));
    assert_eq!(s.view(dk).move_speed, ms_melee + Fixed::from_int(40));
    assert!(s.view(dk).armor > armor_melee);
    assert!(s.view(dk).has_status(StatusFlags::FLYING_MOVEMENT));

    // Splash damages foe2 and applies Corrosive Breath + Frost Breath to both targets.
    let mark = s.checkpoint();
    s.hero(dk).attack(foe).until_hit();
    s.hero(dk).stop();
    assert!(s.events_for(dk).since(mark).damaged(foe2).any());
    assert!(s.view(foe).has_effect(EffectId::CORROSIVE_BREATH_DOT));
    assert!(s.view(foe).has_effect(EffectId::FROST_BREATH_SLOW));
    assert!(s.view(foe2).has_effect(EffectId::CORROSIVE_BREATH_DOT));
    assert!(s.view(foe2).has_effect(EffectId::FROST_BREATH_SLOW));

    // Corrosive Breath DoT ticks over 1s.
    let mark_dot = s.checkpoint();
    s.advance(secs(1.15));
    assert!(
        s.events_for(dk)
            .since(mark_dot)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ELDER_DRAGON_FORM))
            .any()
    );

    // Attacking an enemy tower applies Corrosive Breath DoT without Frost Breath slow.
    let tower = s
        .view_of(dk)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| (u.pos - ARENA_WEST).length_squared())
        .expect("Dire tower")
        .clone();
    s.hero(dk).at(tower.pos - Vec2::from_ints(350, 0));
    let tower_h = s.unit_handle(dk, tower.id);
    s.hero(dk).attack(tower_h).until_hit();
    s.hero(dk).stop();
    assert!(
        s.unit_view(tower_h)
            .has_effect(EffectId::CORROSIVE_BREATH_DOT)
    );
    assert!(!s.unit_view(tower_h).has_effect(EffectId::FROST_BREATH_SLOW));
}

#[test]
fn dragon_knight_abilities_work_on_non_dk_body_in_ability_draft() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::BREATHE_FIRE,
                AbilityId::DRAGON_TAIL,
                AbilityId::WYRMS_WRATH,
            ],
            AbilityId::ELDER_DRAGON_FORM,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s, [lion, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::BREATHE_FIRE, 4)
                .learn(AbilityId::DRAGON_TAIL, 4)
                .learn(AbilityId::WYRMS_WRATH, 4)
                .learn(AbilityId::ELDER_DRAGON_FORM, 3),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(450)),
        ])
        .build();

    s.hero(lion).shard();
    assert_eq!(s.view(lion).ability_level(AbilityId::FIREBALL), Some(1));

    s.hero(lion).cast(AbilityId::ELDER_DRAGON_FORM).until_cast();
    assert!(s.view(lion).has_effect(EffectId::ELDER_DRAGON_FORM));
    let mark = s.checkpoint();
    s.hero(lion)
        .cast_on(AbilityId::DRAGON_TAIL, foe)
        .until_hit();
    assert!(s.ability_damage_since(lion, mark, AbilityId::DRAGON_TAIL, foe) > 0);
    assert!(s.view(foe).is_stunned());
}

#[test]
fn dragon_tail_has_base_splash_without_wyrms_wrath() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dk, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DRAGON_KNIGHT)
                .at(ARENA_WEST + Vec2::from_ints(-105, 0))
                .learn(AbilityId::DRAGON_TAIL, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .item("item_phase_boots"),
        ])
        .build();
    s.hold_and_disarm_all(&[dk, axe, sven], secs(15.0));

    s.hero(sven).use_item("item_phase_boots").until_cast();
    s.hero(sven).at(ARENA_WEST + Vec2::from_ints(0, 40)).hold();
    assert!(
        s.view(axe)
            .pos
            .within(s.view(sven).pos, bota_proto::Fixed::from_int(50))
    );

    let mark = s.checkpoint();
    s.hero(dk).cast_on(AbilityId::DRAGON_TAIL, axe).until_cast();
    s.advance(secs(1.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::DRAGON_TAIL))
        .assert_any();
    s.events_for(sven)
        .since(mark)
        .damaged(sven)
        .by(Inflictor::Ability(AbilityId::DRAGON_TAIL))
        .assert_any();
}

#[test]
fn dragon_knight_elder_dragon_form_increases_breathe_fire_cast_range_by_350() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;

    let (mut s, [dk, _axe]) = TestServer::arena_duel_at(HeroId::DRAGON_KNIGHT, HeroId::AXE, 1200);
    s.hero(dk).level(18).skills(&[
        (AbilityId::BREATHE_FIRE, 4),
        (AbilityId::ELDER_DRAGON_FORM, 3),
    ]);
    assert_eq!(
        s.view(dk).ability(AbilityId::BREATHE_FIRE).range,
        Some(1000)
    );
    s.hero(dk).cast(AbilityId::ELDER_DRAGON_FORM).until_cast();
    assert!(s.view(dk).has_effect(EffectId::ELDER_DRAGON_FORM));
    assert_eq!(
        s.view(dk).ability(AbilityId::BREATHE_FIRE).range,
        Some(1350)
    );
}

#[test]
fn dragon_knight_elder_dragon_splash_does_not_apply_wyrms_wrath_to_secondary_targets() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [dk, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DRAGON_KNIGHT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::WYRMS_WRATH, 4)
                .learn(AbilityId::ELDER_DRAGON_FORM, 2),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(450)),
        ])
        .build();
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(300));
    s.hero(sven)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(450));
    s.hero(dk).cast(AbilityId::ELDER_DRAGON_FORM).until_cast();
    let mark = s.checkpoint();
    s.hero(dk).attack(axe).until_hit();
    s.hero(dk).stop();
    s.advance(ms(200));
    assert!(s.ability_damage_since(dk, mark, AbilityId::WYRMS_WRATH, axe) > 0);
    assert_eq!(
        s.ability_damage_since(dk, mark, AbilityId::WYRMS_WRATH, sven),
        0
    );
}

/// M7 / heroes-01 H01-183: Dragon Knight's Elder Dragon Form must increase Fireball cast range by +350 (600 -> 950).
#[test]
fn dragon_knight_elder_dragon_form_extends_fireball_cast_range_by_350() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [dk, _axe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .max_abilities()
            .shard(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    assert_eq!(
        s.view(dk).ability_range(AbilityId::FIREBALL),
        600,
        "Fireball cast range in human form"
    );
    s.hero(dk).cast(AbilityId::ELDER_DRAGON_FORM).until_cast();
    assert_eq!(
        s.view(dk).ability_range(AbilityId::FIREBALL),
        950,
        "Dota 7.42a: Elder Dragon Form must increase Fireball cast range by +350 (600 -> 950)"
    );
}

/// M8 / heroes-01 H01-180: Dragon Knight's Breathe Fire must reduce TOTAL attack damage (including bonus
/// damage such as Divine Rapier), not just base attack damage.
#[test]
fn dragon_knight_breathe_fire_reduces_total_attack_damage_including_bonus() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [dk, axe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT).level(13).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(13)
            .max_abilities()
            .item(ItemId::RAPIER),
    ])
    .passive()
    .build();

    let atk_before = s.view(axe).attack_damage;
    assert!(
        atk_before >= 300,
        "setup: Axe with Divine Rapier must have >=300 attack damage, got {atk_before}"
    );
    let pos = s.view(axe).pos;
    s.hero(dk)
        .cast_on(AbilityId::BREATHE_FIRE, pos)
        .until_damage_on(axe);
    let atk_after = s.view(axe).attack_damage;
    let reduction = atk_before - atk_after;
    // Lv4 Breathe Fire is -30% total damage -> ~100 reduction on ~343 total (vs ~30 if base-only).
    assert!(
        reduction >= 80,
        "Dota 7.42a: Breathe Fire must reduce TOTAL attack damage including Rapier; before={atk_before}, after={atk_after}, reduction={reduction}"
    );
}

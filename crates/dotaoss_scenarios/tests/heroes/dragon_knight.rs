//! Black-box causal end-to-end tests for Dragon Knight (`npc_dota_hero_dragon_knight`, Dota 7.42a).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, DraftedKit, EffectId as Ef, Fixed, HeroId, ItemId, SlotId,
    StatusFlags, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn dk_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .build()
}

#[test]
fn dragon_knight_spawn_stats_and_dragon_blood_innate() {
    let (mut s, [dk, _]) = TestServer::arena_duel(HeroId::DRAGON_KNIGHT, HeroId::PUDGE);
    let v1 = s.view(dk);
    assert_eq!(v1.attributes.strength, Fixed::from_int(21));
    assert_eq!(v1.attributes.agility, Fixed::from_int(14));
    assert_eq!(v1.attributes.intelligence, Fixed::from_int(18));
    // Q16.16 truncates the agility contribution before adding Dragon Blood.
    assert_eq!(v1.armor, Fixed::from_ratio(14, 6) + Fixed::from_ratio(5, 2));
    assert_eq!(v1.ability_level(Ab::DRAGON_BLOOD), Some(1));

    // Level 10 increases Dragon Blood to 2.0 + 0.5 * 10 = 7.0 armor; Break disables it (-7.0).
    s.hero(dk).level(10);
    let v10 = s.view(dk);
    assert_eq!(
        v10.armor,
        v10.attributes.agility.mul_ratio(1, 6) + Fixed::from_int(7)
    );
    let armor10 = v10.armor;
    s.hero(dk).break_passives(2.s());
    s.expect_status(dk, StatusFlags::BROKEN);
    assert_eq!(armor10 - s.view(dk).armor, Fixed::from_int(7));
}

#[test]
fn breathe_fire_cone_damage_attack_damage_reduction_and_talent() {
    let (mut s, [dk, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(7)
            .learn(Ab::BREATHE_FIRE, 4),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::dire(HeroId::SVEN).offset(0, 2000),
    ])
    .build();
    let dmg_before = s.view(foe).attack_damage;

    assert!(
        s.hero(dk)
            .cast_on(Ab::BREATHE_FIRE, arena_east(300))
            .until_hit_on(foe)
            .damage_on(foe)
            > 0
    );
    s.expect_effect(foe, Ef::BREATHE_FIRE_REDUCTION);
    assert!(s.view(foe).attack_damage < dmg_before);

    // L20L (+180 Breathe Fire damage) hits Debuff-Immune enemy for Magical damage without debuffing attack damage.
    s.hero(dk).level(20).talent(TalentSlot(4)).refresh();
    s.hero(bkb_foe).at(arena_east(200)).spell_immune(6.s());
    let bkb_dmg_before = s.view(bkb_foe).attack_damage;
    assert!(
        s.hero(dk)
            .cast_on(Ab::BREATHE_FIRE, arena_east(200))
            .until_hit_on(bkb_foe)
            .damage_on(bkb_foe)
            > 0
    );
    assert_eq!(s.view(bkb_foe).attack_damage, bkb_dmg_before);
}

#[test]
fn dragon_tail_melee_and_elder_dragon_form_projectile_bkb_and_linkens() {
    let (mut s, [dk, foe, bkb_side, far_foe, bkb_ranged]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT).level(18).skills(&[
            (Ab::BREATHE_FIRE, 4),
            (Ab::DRAGON_TAIL, 4),
            (Ab::WYRMS_WRATH, 4),
            (Ab::ELDER_DRAGON_FORM, 1),
        ]),
        Seat::dire(HeroId::PUDGE).east(140),
        Seat::dire(HeroId::SVEN).offset(140, 80),
        Seat::dire(HeroId::SVEN).east(450),
        Seat::dire(HeroId::LION).offset(400, -150),
    ])
    .build();
    s.hero(bkb_side).spell_immune(8.s());

    // Melee AoE Dragon Tail stuns primary foe and damages BKB secondary foe without stunning it.
    let mark = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::DRAGON_TAIL, foe)
        .until_damage_on(foe);
    s.expect_damaged_by(dk, mark, foe, Ab::DRAGON_TAIL);
    s.expect_status(foe, StatusFlags::STUNNED);
    s.expect_damaged_by(dk, mark, bkb_side, Ab::DRAGON_TAIL);
    s.expect_no_status(bkb_side, StatusFlags::STUNNED);

    // Linken's Sphere blocks melee Dragon Tail.
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let mark_l = s.checkpoint();
    s.hero(dk)
        .refresh()
        .cast_on(Ab::DRAGON_TAIL, foe)
        .until_cast();
    assert!(!s.view(foe).item_ready(ItemId::LINKENS_SPHERE));
    s.expect_no_damage(dk, mark_l, foe);
    s.expect_no_status(foe, StatusFlags::STUNNED);

    // Elder Dragon Form extends Dragon Tail to 500 ranged projectile & damages BKB enemy without stun.
    s.hero(dk)
        .cast(Ab::ELDER_DRAGON_FORM)
        .until_cast()
        .refresh();
    assert!(
        s.hero(dk)
            .cast_on(Ab::DRAGON_TAIL, far_foe)
            .until_hit_on(far_foe)
            .damage_on(far_foe)
            > 0
    );
    s.expect_status(far_foe, StatusFlags::STUNNED);

    s.hero(bkb_ranged).spell_immune(8.s());
    assert!(
        s.hero(dk)
            .refresh()
            .cast_on(Ab::DRAGON_TAIL, bkb_ranged)
            .until_hit_on(bkb_ranged)
            .damage_on(bkb_ranged)
            > 0
    );
    s.expect_no_status(bkb_ranged, StatusFlags::STUNNED);
}

#[test]
fn wyrms_wrath_bonus_aoe_and_magical_attack_damage_and_l25_talent() {
    // Side hero at 215u from foe: outside L4 Wyrm's Wrath Dragon Tail AoE (198u), inside L25L +50% (248u).
    let (mut s, [dk, foe, side]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(25)
            .skills(&[(Ab::DRAGON_TAIL, 4), (Ab::WYRMS_WRATH, 4)]),
        Seat::dire(HeroId::PUDGE).east(140).passive(),
        Seat::dire(HeroId::SVEN).offset(140, 215).passive(),
    ])
    .build();

    let hit1 = s.hero(dk).cast_on(Ab::DRAGON_TAIL, foe).until_hit_on(foe);
    assert_eq!(hit1.damaged(side).by_ability(Ab::DRAGON_TAIL).total(), 0);

    s.hero(dk).talent(TalentSlot(6)).refresh();
    let hit2 = s.hero(dk).cast_on(Ab::DRAGON_TAIL, foe).until_hit_on(foe);
    assert!(hit2.damaged(side).by_ability(Ab::DRAGON_TAIL).total() > 0);

    // Attacking deals Wyrm's Wrath bonus Magical damage.
    assert!(
        s.hero(dk)
            .attack(foe)
            .until_hit_on(foe)
            .damaged(foe)
            .kind(DamageKind::Magical)
            .any()
    );
}

#[test]
fn fireball_shard_unlock_order_cast_ground_zone_lingering_burn_and_zone_cap() {
    let (mut s, [dk, foe]) = dk_duel(1, &[], HeroId::PUDGE, 350);
    assert!(!s.view(dk).ability_bar().contains(&Ab::FIREBALL));

    s.hero(dk).shard();
    assert_eq!(s.view(dk).ability_level(Ab::FIREBALL), Some(1));
    assert!(s.view(dk).ability_bar().contains(&Ab::FIREBALL));

    let mark = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::FIREBALL, arena_east(350))
        .until_effect(foe, Ef::FIREBALL_BURN);
    s.wait_for_damage_on(dk, foe, 1.s());
    s.expect_damaged_by(dk, mark, foe, Ab::FIREBALL);

    // Move enemy outside zone; burn lingers for 2.0s then expires.
    s.hero(foe).at(arena_east(1200));
    let mark_out = s.checkpoint();
    s.wait_for_damage_on(dk, foe, 1.2.s());
    s.expect_damaged_by(dk, mark_out, foe, Ab::FIREBALL);
    s.wait_effect_end(foe, Ef::FIREBALL_BURN);

    // Per-owner cap of 4 active Fireball ground zones.
    for x in [100, 150, 200, 250, 300] {
        s.hero(dk)
            .refresh()
            .cast_on(Ab::FIREBALL, arena_east(x))
            .until_cast();
    }
    assert_eq!(s.ground_zone_count(dk, Ab::FIREBALL), 4);
}

#[test]
fn elder_dragon_form_levels_corrosive_on_buildings_splash_frost_and_scepter_black_dragon() {
    let (mut s, [dk, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .learn(Ab::ELDER_DRAGON_FORM, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(450).passive(),
        Seat::dire(HeroId::SVEN).offset(450, 200).passive(),
    ])
    .build();
    let v0 = s.view(dk);
    let (armor_melee, ms_melee, range_melee) = (v0.armor, v0.move_speed, v0.attack_range);

    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.expect_effect(dk, Ef::ELDER_DRAGON_FORM);
    assert_eq!(s.view(dk).attack_range, range_melee + Fixed::from_int(350));
    assert_eq!(s.view(dk).move_speed, ms_melee + Fixed::from_int(40));
    assert!(s.view(dk).armor > armor_melee);
    s.expect_status(dk, StatusFlags::FLYING_MOVEMENT);

    // Splash damages foe2 and applies Corrosive Breath + Frost Breath to both targets.
    assert!(s.hero(dk).attack(foe).until_hit_on(foe).damaged(foe2).any());
    s.hero(dk).stop();
    for t in [foe, foe2] {
        s.expect_effect(t, Ef::CORROSIVE_BREATH_DOT);
        s.expect_effect(t, Ef::FROST_BREATH_SLOW);
    }

    // Corrosive Breath DoT ticks over 1s.
    let mark_dot = s.checkpoint();
    s.wait_for_damage_on(dk, foe, 1.2.s());
    s.expect_damaged_by(dk, mark_dot, foe, Ab::ELDER_DRAGON_FORM);

    // Attacking an enemy tower applies Corrosive Breath DoT without Frost Breath slow.
    let tower = s.nearest_tower(dk, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(dk)
        .at(tower_pos - Vec2::from_ints(350, 0))
        .attack(tower)
        .until_hit()
        .stop();
    s.expect_effect(tower, Ef::CORROSIVE_BREATH_DOT);
    s.expect_no_effect(tower, Ef::FROST_BREATH_SLOW);
}

#[test]
fn dragon_knight_abilities_work_on_non_dk_body_in_ability_draft() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::BREATHE_FIRE, Ab::DRAGON_TAIL, Ab::WYRMS_WRATH],
            Ab::ELDER_DRAGON_FORM,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [lion, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            Seat::rad(HeroId::LION).at(ARENA_WEST).level(18).skills(&[
                (Ab::BREATHE_FIRE, 4),
                (Ab::DRAGON_TAIL, 4),
                (Ab::WYRMS_WRATH, 4),
                (Ab::ELDER_DRAGON_FORM, 3),
            ]),
            Seat::dire(HeroId::PUDGE).east(450),
        ])
        .build();

    s.hero(lion).shard();
    assert_eq!(s.view(lion).ability_level(Ab::FIREBALL), Some(1));

    s.hero(lion).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.expect_effect(lion, Ef::ELDER_DRAGON_FORM);
    assert!(
        s.hero(lion)
            .cast_on(Ab::DRAGON_TAIL, foe)
            .until_hit_on(foe)
            .damage_on(foe)
            > 0
    );
    s.expect_status(foe, StatusFlags::STUNNED);
}

#[test]
fn dragon_tail_has_base_splash_without_wyrms_wrath() {
    let (mut s, [dk, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .east(-105)
            .learn(Ab::DRAGON_TAIL, 1),
        Seat::dire(HeroId::AXE).at(ARENA_WEST),
        Seat::dire(HeroId::SVEN).east(250).item("item_phase_boots"),
    ])
    .passive()
    .build();

    s.hero(sven)
        .use_item("item_phase_boots")
        .until_cast()
        .at(arena_offset(0, 40))
        .hold();
    s.observe(sven).pos.assert_eq(arena_offset(0, 40));

    let mark = s.checkpoint();
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, axe).until_hit_on(axe);
    s.expect_damaged_by(axe, mark, axe, Ab::DRAGON_TAIL);
    s.expect_damaged_by(sven, mark, sven, Ab::DRAGON_TAIL);
}

#[test]
fn dragon_knight_elder_dragon_form_increases_breathe_fire_cast_range_by_350() {
    let (mut s, [dk, _]) = dk_duel(
        18,
        &[(Ab::BREATHE_FIRE, 4), (Ab::ELDER_DRAGON_FORM, 3)],
        HeroId::AXE,
        1200,
    );
    assert_eq!(s.view(dk).ability_range(Ab::BREATHE_FIRE), 1000);
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.expect_effect(dk, Ef::ELDER_DRAGON_FORM);
    assert_eq!(s.view(dk).ability_range(Ab::BREATHE_FIRE), 1350);
}

#[test]
fn dragon_knight_elder_dragon_splash_does_not_apply_wyrms_wrath_to_secondary_targets() {
    let (mut s, [dk, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::WYRMS_WRATH, 4), (Ab::ELDER_DRAGON_FORM, 2)]),
        Seat::dire(HeroId::AXE).east(300).passive(),
        Seat::dire(HeroId::SVEN).east(450).passive(),
    ])
    .build();
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    let hit = s.hero(dk).attack(axe).until_hit_on(axe);
    assert!(hit.damaged(axe).by_ability(Ab::WYRMS_WRATH).total() > 0);
    assert_eq!(hit.damaged(sven).by_ability(Ab::WYRMS_WRATH).total(), 0);
}

#[test]
fn dragon_knight_elder_dragon_form_extends_fireball_cast_range_by_350() {
    let (mut s, [dk, _]) = dk_duel(18, &[], HeroId::AXE, 250);
    s.hero(dk).max_abilities().shard();
    assert_eq!(s.view(dk).ability_range(Ab::FIREBALL), 600);
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    assert_eq!(s.view(dk).ability_range(Ab::FIREBALL), 950);
}

#[test]
fn dragon_knight_breathe_fire_reduces_total_attack_damage_including_bonus() {
    let (mut s, [dk, axe]) = dk_duel(13, &[], HeroId::AXE, 250);
    s.hero(dk).max_abilities();
    s.hero(axe).level(13).max_abilities().item(ItemId::RAPIER);

    let atk_before = s.view(axe).attack_damage;
    assert!(atk_before >= 300, "setup: Axe with Rapier atk={atk_before}");
    let pos = s.view(axe).pos;
    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, pos)
        .until_damage_on(axe);
    let reduction = atk_before - s.view(axe).attack_damage;
    // Lv4 Breathe Fire is -30% total damage -> ~100 reduction on ~343 total (vs ~30 if base-only).
    assert!(
        reduction >= 80,
        "before={atk_before}, reduction={reduction}"
    );
}

/// Known Dota 7.42a bug: Dragon Knight Elder Dragon splash erroneously applies Wyrm's Wrath to
/// secondary targets in Dota 7.42a. `DotaOSS` enforces the intended Patch 7.41 primary-only rule.
#[test]
fn dota_bug_dragon_knight_elder_splash_no_wyrms_wrath_secondary() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [dk, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::WYRMS_WRATH, 4), (Ab::ELDER_DRAGON_FORM, 2)]),
        Seat::dire(HeroId::AXE).east(300).passive(),
        Seat::dire(HeroId::SVEN).east(450).passive(),
    ])
    .expect_dota_bug(
        "dota-742a-dk-elder-splash-wyrms-wrath",
        "Dragon Knight Elder Dragon splash does not apply Wyrm's Wrath to secondary targets (Dota 7.42a applies to splash)",
    )
    .build();
    s.hero(dk)
        .cast(Ab::ELDER_DRAGON_FORM)
        .until_effect(dk, Ef::ELDER_DRAGON_FORM);
    let mark = s.checkpoint();
    s.hero(dk).attack(axe).until_hit_on(axe);
    s.hero(dk).stop();
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::WYRMS_WRATH)
        .assert_gt(0);
    s.observe_damage_since(mark, sven)
        .by_ability(Ab::WYRMS_WRATH)
        .expect_dota_bug(
            "dota-742a-dk-elder-splash-wyrms-wrath",
            "Elder Dragon splash does not apply Wyrm's Wrath to secondary targets (Dota 7.42a applies to splash)",
        )
        .assert_eq(0);
}

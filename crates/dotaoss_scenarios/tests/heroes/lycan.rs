//! Lycan (`npc_dota_hero_lycan`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_core::DOTA_ID;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, ItemId, TalentSlot,
    Team, UnitKind, Vec2,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_offset};

use dotaoss_scenarios::helpers::{dire, rad};

#[test]
fn lycan_pack_hunter_order_exact_damage_heal_duration_and_basic_dispel() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).held(),
        Seat::dire(HeroId::PUDGE).east(120).passive(),
    ])
    .build();
    assert_eq!(
        (s.view(lycan).move_speed, s.view(lycan).attack_damage_min),
        (Fixed::from_int(305), 52)
    );

    // Wound Lycan so Pack Hunter healing is observable.
    s.hero(foe).damage_on(lycan, 300, DamageKind::Pure);
    for _ in 0..2 {
        let log = s.measure(lycan, |s| {
            s.hero(lycan).attack(foe).until_hit().hold();
        });
        let base_dmg = log
            .damaged(foe)
            .by_attack()
            .kind(DamageKind::Physical)
            .amounts()[0];
        let pack_dmg = log
            .damaged(foe)
            .by_ability(Ab::PACK_HUNTER)
            .kind(DamageKind::Physical)
            .amounts()[0];
        assert!(
            pack_dmg >= 1
                && pack_dmg <= dotaoss_core::Damage::whole(base_dmg).percent(5).ceil() + 1
        );
        assert!(log.heals().on(lycan).by(Ab::PACK_HUNTER).total() >= 1);
        assert_eq!(s.view(foe).effect_count(Ef::PACK_HUNTER_MARKED), 1);
        // On the 30 Hz tick grid the duration is exact.
        assert_eq!(
            s.view(foe).effect_duration(Ef::PACK_HUNTER_MARKED).unwrap(),
            6.s(),
            "Pack Hunter mark duration 6.0s"
        );
    }

    // Basic dispel (BKB) clears Pack Hunter mark; Break prevents applying new marks.
    s.activate_bkb(foe);
    s.expect_no_effect(foe, Ef::PACK_HUNTER_MARKED);
    s.break_passives(lycan, 4.s());
    s.hero(lycan).hold().attack(foe).until_hit().hold();
    s.expect_no_effect(foe, Ef::PACK_HUNTER_MARKED);
}

#[test]
fn lycan_summon_wolves_replacement_hightail_invisibility_and_talents() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        rad(HeroId::LYCAN, 25, &[(Ab::SUMMON_WOLVES, 4)]),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolves = s.wait_summons(lycan, Ab::SUMMON_WOLVES, 2);
    assert_eq!(wolves.len(), 2);

    let w0 = s.unit_view(wolves[0]);
    assert_eq!(
        (
            w0.max_hp,
            w0.attack_damage_min,
            w0.attack_range,
            w0.magic_resist_bp()
        ),
        (475, 52, Fixed::from_int(90), 6000)
    );
    assert_eq!(w0.ability_level(Ab::LYCAN_WOLF_CRIPPLE), Some(1));
    assert!(w0.has_effect(Ef::LYCAN_WOLF_INVIS));

    // Attacking breaks wolf invisibility; step wolf out of melee auto-attack range so it fades back in 2.0s.
    s.unit(wolves[0])
        .attack(foe)
        .until_hit()
        .at(ARENA_WEST)
        .hold();
    s.expect_no_effect(wolves[0], Ef::LYCAN_WOLF_INVIS);
    s.advance(1.8.s());
    s.expect_no_effect(wolves[0], Ef::LYCAN_WOLF_INVIS);
    s.wait_effect(wolves[0], Ef::LYCAN_WOLF_INVIS);

    // H2-102: L25L wolf BAT talent must NOT reduce Lycan's own attack_time.
    let lycan_at0 = s.view(lycan).attack_time;
    s.hero(lycan).talent(TalentSlot(6));
    assert_eq!(s.view(lycan).attack_time, lycan_at0);

    // Shard (+1 wolf) + L10L + L15R + L25L talents, recast replaces previous wolves.
    s.hero(lycan)
        .shard()
        .talent(TalentSlot(0))
        .talent(TalentSlot(3))
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_WOLVES)
        .until_cast();
    let wolves2 = s.wait_summons(lycan, Ab::SUMMON_WOLVES, 3);
    assert!(wolves2.len() == 3 && wolves.iter().all(|&w| s.try_unit_view(w).is_none()));

    let w2 = s.unit_view(wolves2[0]);
    assert_eq!(
        (
            w2.max_hp,
            w2.attack_damage_min,
            w2.attack_time,
            s.view(lycan).attack_time
        ),
        (
            475 + 375,
            52 + 14,
            dotaoss_proto::GameSpan::from_millis(675),
            lycan_at0,
        )
    );
    assert!(!w2.is_phased());
    let w2_as = w2.attack_speed;

    let wolf = wolves2[0];
    s.unit(wolf)
        .cast(Ab::LYCAN_WOLF_HIGHTAIL)
        .until_effect(wolf, Ef::LYCAN_WOLF_HIGHTAIL);
    let ht = s.unit_view(wolf);
    assert!(ht.is_phased());
    assert_eq!(
        (ht.evasion, ht.move_speed, ht.attack_speed),
        (Fixed::ONE, Fixed::from_int(550), w2_as + 20)
    );
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        ht.effect_duration(Ef::LYCAN_WOLF_HIGHTAIL).unwrap(),
        6.s(),
        "Hightail"
    );
    s.wait_effect_end(wolf, Ef::LYCAN_WOLF_HIGHTAIL);
}

#[test]
fn lycan_howl_day_radius_vs_night_global_bkb_dormant_and_talents() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        rad(HeroId::LYCAN, 10, &[(Ab::HOWL, 1)]),
        Seat::dire(HeroId::PUDGE).east(3000),
    ])
    .day()
    .passive()
    .build();

    // Daytime: 2000 radius does not reach 3000u away.
    s.hero(lycan).cast(Ab::HOWL).until_cast();
    s.expect_no_effect(foe, Ef::HOWL);

    // Nighttime: Howl is global (-4 armor at L1).
    s.time_of_day(true);
    let armor_before = s.view(foe).armor;
    s.hero(lycan)
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    s.expect_effect(foe, Ef::HOWL);
    assert_eq!(armor_before - s.view(foe).armor, Fixed::from_int(4));

    // L10R talent (-3 Howl armor -> -7 total).
    s.hero(lycan)
        .talent(TalentSlot(1))
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    assert_eq!(armor_before - s.view(foe).armor, Fixed::from_int(7));

    // BKB dispels existing Howl and suppresses new Howl armor reduction dormantly.
    s.activate_bkb(foe);
    s.hero(lycan)
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    s.expect_effect(foe, Ef::HOWL);
    assert_eq!(s.view(foe).armor, armor_before);
}

#[test]
fn lycan_feral_impulse_aura_on_lycan_and_wolves_and_break() {
    let (mut s, [lycan, _]) = TestServer::arena([
        rad(HeroId::LYCAN, 10, &[(Ab::SUMMON_WOLVES, 1)]),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();
    let (dmg_before, regen_before) = (s.view(lycan).attack_damage, s.view(lycan).hp_regen);

    s.hero(lycan)
        .learn(Ab::FERAL_IMPULSE, 1)
        .cast(Ab::SUMMON_WOLVES)
        .until_cast();
    let wolf = s.wait_summons(lycan, Ab::SUMMON_WOLVES, 1)[0];
    s.wait_effect(lycan, Ef::FERAL_IMPULSE);
    s.wait_effect(wolf, Ef::FERAL_IMPULSE);

    // Rank 1: +10% base damage and +2.0 HP/s regeneration.
    assert_eq!(
        s.view(lycan).attack_damage - dmg_before,
        dmg_before * 10 / 100
    );
    // The per-frame Q16.16 grant truncates before projection to HP/s.
    assert_eq!(
        s.view(lycan).hp_regen - regen_before,
        Fixed::from_ratio(2, 30).mul_ratio(30, 1),
        "Feral Impulse L1 adds +2 HP/s"
    );

    s.break_passives(lycan, 4.s());
    s.wait_effect_end(lycan, Ef::FERAL_IMPULSE);
}

#[test]
fn lycan_shapeshift_speed_unslowable_hp_night_vision_crit_and_talents() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        rad(
            HeroId::LYCAN,
            20,
            &[(Ab::SUMMON_WOLVES, 1), (Ab::SHAPESHIFT, 1)],
        )
        .held(),
        dire(HeroId::PUDGE, 120, 25, &[])
            .item(ItemId::DIFFUSAL_BLADE)
            .passive(),
    ])
    .night()
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf = s.wait_summons(lycan, Ab::SUMMON_WOLVES, 1)[0];
    s.unit(wolf).hold();
    let (hp_before, vision_before) = (s.view(lycan).max_hp, s.view(lycan).vision_radius.unwrap());

    s.hero(lycan).cast(Ab::SHAPESHIFT).until_cast();
    let cd_before = s.view(lycan).ability_cooldown_remaining(Ab::SHAPESHIFT);
    s.hero(lycan).hold();
    // 1.1s transform delay before Shapeshift activates.
    s.expect_no_effect(lycan, Ef::SHAPESHIFT);
    s.advance(0.9.s());
    s.expect_no_effect(lycan, Ef::SHAPESHIFT);
    s.wait_effect(lycan, Ef::SHAPESHIFT);
    s.wait_effect(wolf, Ef::SHAPESHIFT_SPEED);

    // Apply a genuine slow (Diffusal Blade): Shapeshift makes Lycan and his wolves unslowable at 550 MS.
    s.hero(foe)
        .use_item_on(ItemId::DIFFUSAL_BLADE, lycan)
        .until_completed();
    assert_eq!(
        (
            s.view(lycan).move_speed,
            s.view(lycan).max_hp - hp_before,
            s.view(lycan).vision_radius.unwrap() - vision_before,
            s.unit_view(wolf).move_speed
        ),
        (
            Fixed::from_int(550),
            225,
            Fixed::from_int(1000),
            Fixed::from_int(550)
        )
    );

    // Attack foe until a Shapeshift critical hit lands.
    let mark = s.checkpoint();
    s.hero(lycan).attack(foe);
    s.wait_until(12.s(), "Shapeshift produces a critical hit", |s| {
        s.events_for(lycan)
            .since(mark)
            .damaged(foe)
            .by_source_seat(lycan)
            .critical()
            .any()
    });
    s.hero(lycan).hold();

    // L15L talent (-15s Shapeshift cooldown).
    s.hero(lycan)
        .talent(TalentSlot(2))
        .refresh_hero(true, true)
        .cast(Ab::SHAPESHIFT)
        .until_cast();
    // Both cooldowns are sampled on cast completion.
    assert_eq!(
        cd_before.saturating_sub(s.view(lycan).ability_cooldown_remaining(Ab::SHAPESHIFT)),
        15.s(),
        "L15L -15s CD"
    );
}

#[test]
fn lycan_wolf_bite_turns_ally_into_a_pack_hunter_and_reset_ends_it() {
    let (mut s, [lycan, foe, ally]) = TestServer::arena([
        rad(HeroId::LYCAN, 12, &[(Ab::SHAPESHIFT, 1)])
            .scepter()
            .held(),
        dire(HeroId::PUDGE, 220, 20, &[]).passive(),
        Seat::rad(HeroId::SNIPER).east(120).held(),
    ])
    .build();

    // Wolf Bite only applies to allied heroes (not enemies, not self).
    for target in [foe, lycan] {
        s.hero(lycan)
            .try_cast_on(Ab::WOLF_BITE, target)
            .allow_rejected();
        s.advance(0.4.s());
        s.expect_no_effect(target, Ef::WOLF_BITE);
    }

    let ally_hp_before = s.view(ally).max_hp;
    s.hero(lycan)
        .cast_on(Ab::WOLF_BITE, ally)
        .until_effect(ally, Ef::WOLF_BITE);
    let ally_v = s.view(ally);
    assert_eq!(
        (
            ally_v.move_speed,
            ally_v.attack_range,
            ally_v.max_hp - ally_hp_before
        ),
        (Fixed::from_int(550), Fixed::from_int(150), 225)
    );

    // Wound both Lycan and Sniper; Sniper's melee Wolf Bite attack heals Sniper and marks foe.
    s.hero(foe)
        .damage_on(lycan, 300, DamageKind::Pure)
        .damage_on(ally, 300, DamageKind::Pure);
    let ally_id = s.entity_of(lycan, ally).unwrap();
    let log = s.measure(lycan, |s| {
        s.hero(ally).attack(foe).until_hit().hold();
    });
    assert!(
        !log.raw().iter().any(|e| matches!(&e.kind, EventKind::ProjectileLaunched { source, .. } if source.as_deref() == Some(&ally_id)))
    );
    assert!(log.heals().on(ally).by(Ab::PACK_HUNTER).total() >= 1);
    assert_eq!(log.heals().on(lycan).by(Ab::PACK_HUNTER).total(), 0);
    assert_eq!(
        s.view_of(lycan)
            .seat_hero(foe)
            .unwrap()
            .effect(Ef::PACK_HUNTER_MARKED)
            .and_then(|e| e.caster),
        Some(ally_id)
    );

    s.hero(lycan).reset_hero();
    s.expect_no_effect(ally, Ef::WOLF_BITE);
}

#[test]
fn lycan_dominated_creep_marks_in_range_and_uses_existing_marks_outside_it() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        rad(
            HeroId::LYCAN,
            12,
            &[(Ab::FERAL_IMPULSE, 1), (Ab::SHAPESHIFT, 1)],
        )
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .held(),
        dire(HeroId::PUDGE, 200, 20, &[]).passive(),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(lycan, Team::Dire, arena_offset(160, 120));
    s.hero(lycan)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_completed();
    s.wait_effect(creep, Ef::FERAL_IMPULSE);

    s.hero(lycan)
        .cast(Ab::SHAPESHIFT)
        .until_effect(lycan, Ef::SHAPESHIFT);
    s.wait_effect(creep, Ef::SHAPESHIFT_SPEED);
    s.unit(creep).hold();

    // Lycan places the first Pack Hunter mark on foe.
    s.hero(lycan).attack(foe).until_hit().hold();
    assert_eq!(s.view(foe).effect_count(Ef::PACK_HUNTER_MARKED), 1);

    // Move creep & foe beyond 1200u of Lycan: creep cannot add a new mark, but heals from Lycan's mark.
    let lycan_pos = s.view(lycan).pos;
    s.unit(creep)
        .at(lycan_pos + Vec2::from_ints(1220, 0))
        .hold();
    s.hero(foe)
        .at(lycan_pos + Vec2::from_ints(1300, 0))
        .hold()
        .damage_on(creep, 300, DamageKind::Pure);
    let creep_hp_hurt = s.unit_view(creep).hp;
    s.unit(creep).attack(foe).until_hit().hold();
    assert!(
        s.view(foe).effect_count(Ef::PACK_HUNTER_MARKED) == 1
            && s.unit_view(creep).hp > creep_hp_hurt
    );

    // Move creep within 1200u of Lycan: creep adds its own mark (2 total), subsequent hit refreshes (still 2).
    s.unit(creep)
        .at(lycan_pos + Vec2::from_ints(1120, 0))
        .hold();
    s.hero(foe).at(lycan_pos + Vec2::from_ints(1200, 0)).hold();
    for _ in 0..2 {
        s.unit(creep).attack(foe).until_hit().hold();
        assert_eq!(s.view(foe).effect_count(Ef::PACK_HUNTER_MARKED), 2);
    }

    // BKB dispels both marks, but new marks still attach during debuff immunity.
    s.activate_bkb(foe);
    assert_eq!(s.view(foe).effect_count(Ef::PACK_HUNTER_MARKED), 0);
    s.unit(creep).attack(foe).until_hit().hold();
    assert_eq!(s.view(foe).effect_count(Ef::PACK_HUNTER_MARKED), 1);
}

#[test]
fn lycan_shapeshift_does_not_crit_structures() {
    let (mut s, [lycan, _]) = TestServer::arena([
        rad(HeroId::LYCAN, 18, &[(Ab::SHAPESHIFT, 3)])
            .items(["item_moon_shard", "item_moon_shard"]),
        Seat::dire(HeroId::SVEN),
    ])
    .map(DOTA_ID)
    .immortal_structures(true)
    .build();
    let t1 = s.nearest_tower(lycan, Team::Dire, Vec2::from_ints(7500, 7500));
    let t1_pos = s.unit_view(t1).pos;
    s.hero(lycan).at(t1_pos + Vec2::from_ints(-180, 0));

    let max_hit = |s: &mut TestServer, dur| {
        s.measure(lycan, |s| {
            s.hero(lycan).attack(t1);
            s.advance(dur);
        })
        .damaged(t1)
        .amounts()
        .into_iter()
        .max()
        .unwrap_or(0)
    };
    let max_normal = max_hit(&mut s, 2.5.s());
    assert!(max_normal > 10);

    s.hero(lycan)
        .refresh()
        .cast(Ab::SHAPESHIFT)
        .until_effect(lycan, Ef::SHAPESHIFT);
    assert!(max_hit(&mut s, 6.s()) * 10 <= max_normal * 14);
}

#[test]
fn maledict_curses_player_controlled_lycan_wolves() {
    let (mut s, [wd, lycan]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR).level(19).max_abilities(),
        Seat::dire(HeroId::LYCAN)
            .east(250)
            .learn(Ab::SUMMON_WOLVES, 1),
    ])
    .passive()
    .build();
    s.hero(wd).root_self(10.s());
    s.hero(lycan)
        .root_self(10.s())
        .cast(Ab::SUMMON_WOLVES)
        .until_cast();
    let wolf = s.wait_spawn(wd, "Lycan wolf spawns", |u| {
        u.team == Team::Dire && u.kind == UnitKind::Summon
    });
    let wolf_pos = s.unit_view(wolf).pos;
    s.measure(wd, |s| {
        s.hero(wd).cast_on(Ab::MALEDICT, wolf_pos).until_cast();
        s.advance(1.1.s());
    })
    .damaged(wolf)
    .by_ability(Ab::MALEDICT)
    .positive()
    .assert_any();
    assert!(s.unit_view(wolf).hp > 0);
}

#[test]
fn lycan_wolf_bite_uses_rank_three_shapeshift_cooldown() {
    let (mut s, [lycan, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(18).max_abilities().scepter(),
        Seat::rad(HeroId::SVEN).east(150),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .passive()
    .build();
    assert_eq!(s.view(lycan).ability(Ab::SHAPESHIFT).level, Some(3));
    s.hero(lycan).cast_on(Ab::WOLF_BITE, sven).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(lycan).ability_cooldown_remaining(Ab::WOLF_BITE),
        85.s(),
        "rank-3 Wolf Bite CD matches 85s Shapeshift"
    );
}

/// H2-103: Lycan Pack Hunter bonus damage & heal must NOT proc through Debuff Immunity (BKB).
#[test]
fn lycan_pack_hunter_does_not_proc_through_debuff_immunity() {
    let (mut s, [lycan, axe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(15),
        dire(HeroId::AXE, 120, 15, &[]).item("item_black_king_bar"),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(lycan).attack(axe).until_hit_on(axe);
    s.hero(lycan).stop();

    s.activate_bkb(axe);
    s.hero(lycan).set_pools(40, 100);
    let log = s.measure(lycan, |s| {
        s.hero(lycan).attack(axe).until_hit_on(axe);
    });
    assert_eq!(log.heals().by(Ab::PACK_HUNTER).total(), 0);
}

#[test]
fn wolf_bite_leaves_lycan_where_he_cast_it() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [lycan, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .learn(Ab::SHAPESHIFT, 1)
            .scepter()
            .facing(arena_east(200))
            .passive(),
        Seat::rad(HeroId::SVEN).east(200).passive(),
        Seat::dire(HeroId::AXE).east(1500).passive(),
    ])
    .build();
    s.hero(lycan).cast_on(Ab::WOLF_BITE, ally).until_cast();
    s.advance(500.ms());
    s.observe(lycan).pos.assert_eq(arena_east(0));
}

/// Shapeshift stuns Lycan throughout its 1.1 s transformation.
#[test]
fn dotaoss_bug_lycan_shapeshift_transform_sets_stunned() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [lycan, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_lycan"))
            .level(18)
            .learn(ab("lycan_shapeshift"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(lycan).cast(ab("lycan_shapeshift"));
    s.advance(0.5.s());

    s.observe(lycan).stunned.assert_true();
}

/// Wolf Bite spends the cast even if there is no learned Shapeshift to give the ally.
#[test]
fn dotaoss_bug_wolf_bite_requires_a_learned_shapeshift_to_transform_its_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [lycan, ally]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .item("item_ultimate_scepter")
            .passive(),
        Seat::rad(HeroId::SVEN).east(145).level(18).passive(),
    ])
    .build();
    s.hero(lycan).cast_on(Ab::WOLF_BITE, ally).until_cast();
    s.advance(2.s());
    // Sven's base movement speed is an exact integer and he has no speed modifiers.
    s.observe(ally).move_speed.assert_eq(fixed!(325));
}

/// A level-four wolf's 0.33 s attack point and 0.64 s backswing exceed its 0.9 s
/// attack period. At 100 attack speed each subsequent hit is still 0.9 × 30 = 27 ticks apart.
#[test]
fn dotaoss_bug_level_four_wolves_attack_every_0_9_seconds() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [lycan, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(7)
            .learn(Ab::SUMMON_WOLVES, 4)
            .disarmed()
            .held(),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .east(300)
            .disarmed()
            .held(),
    ])
    .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_damage_on(pudge);
    let first = s.checkpoint();
    s.advance(4.s());
    let mut swings = Vec::new();
    for event in s
        .events_for(lycan)
        .since(first)
        .damaged(pudge)
        .by_attack()
        .iter()
    {
        if let EventKind::Damaged {
            source: Some(wolf), ..
        } = event.kind
        {
            swings.push((wolf, event.time));
        }
    }
    let wolf = swings.first().expect("a wolf hits again").0;
    let times: Vec<_> = swings
        .iter()
        .filter(|(w, _)| *w == wolf)
        .map(|(_, t)| *t)
        .collect();
    assert!(times.len() >= 3, "wolf swings: {times:?}");
    for pair in times.windows(2) {
        assert_eq!(pair[1] - pair[0], 900.ms(), "wolf swings: {times:?}");
    }
}

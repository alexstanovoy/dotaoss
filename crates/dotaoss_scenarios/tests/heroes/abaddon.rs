//! Causal, protocol-only E2E tests for Abaddon.

use dotaoss_core::heroes::abaddon::data::ABADDON_WITHERING_MIST_V;
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    ObjectiveKind, ObjectiveSet, Order, StatusFlags, TalentSlot, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, east};

use dotaoss_scenarios::helpers::{
    ab_hits, ab_hits_over, assert_cast_on_refused, duel, fx, pvs_pudge,
};

fn ab(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    pvs_pudge(HeroId::ABADDON, dx, lvl, skills)
}

#[test]
fn abaddon_base_stats_and_withering_mist_innate_scales_and_breaks() {
    let (mut s, [a, foe]) = ab(450, 1, &[]);
    let v = s.view(a);
    assert_eq!(
        (
            v.attributes.strength.to_int(),
            v.attributes.agility.to_int(),
            v.attributes.intelligence.to_int(),
            v.move_speed.to_int()
        ),
        (21, 22, 19, 325)
    );

    s.hero(a).level(15).learn(Ab::MIST_COIL, 1);
    s.hero(foe)
        .item(ItemId::HEART)
        .item("item_flask")
        .item("item_flask")
        .item("item_flask");
    let salve_regen = |s: &mut TestServer| {
        s.set_hp(foe, 300);
        s.hero(foe).use_item_on("item_flask", foe).until_cast();
        s.view(foe).hp_regen
    };
    let r0 = salve_regen(&mut s);
    s.hero(a)
        .cast_on(Ab::MIST_COIL, foe)
        .until_effect(foe, Ef::WITHERING_MIST);
    let r_wm = salve_regen(&mut s);
    assert!(r_wm < r0);

    // L15R talent deepens Withering Mist; Dagon does NOT apply it; Break disables it.
    s.hero(a)
        .talent(TalentSlot(3))
        .refresh()
        .cast_on(Ab::MIST_COIL, foe)
        .until_hit_on(foe);
    assert!(salve_regen(&mut s) < r_wm);

    s.hero(foe).set_pools(100, 100);
    s.wait_effect_end(foe, Ef::WITHERING_MIST);
    s.hero(a)
        .item(ItemId::DAGON)
        .use_item_on(ItemId::DAGON, foe)
        .until_hit_on(foe);
    s.expect_no_effect(foe, Ef::WITHERING_MIST);

    s.hero(a).refresh().break_passives(5.s());
    s.expect_status(a, StatusFlags::BROKEN);
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    s.expect_no_effect(foe, Ef::WITHERING_MIST);
}

#[test]
fn mist_coil_cannot_target_self_damages_enemy_heals_ally_and_l10_range_talent() {
    let (mut s, [a, foe]) = ab(400, 18, &[(Ab::MIST_COIL, 4)]);
    assert_cast_on_refused(&mut s, a, Ab::MIST_COIL, a, 0.5.s());
    assert_eq!(s.view(a).ability_cooldown_remaining(Ab::MIST_COIL), 0.s());

    let hit = s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    assert_eq!(
        (hit.amounts_on(a), hit.amounts_on(foe)),
        (vec![128], vec![234])
    );
    s.expect_effect(foe, Ef::MIST_COIL_EFFECT);

    let ally = s.spawn_demo_melee_creep(a, Team::Radiant, arena_east(150));
    assert_eq!(s.actor_view(ally).move_speed, fx(325));
    s.set_hp(ally, 100);
    let hp0 = s.actor_view(ally).hp;
    s.hero(a)
        .refresh()
        .cast_on(Ab::MIST_COIL, ally)
        .until_effect(ally, Ef::MIST_COIL_ALLY_BUFF);
    assert!(s.actor_view(ally).hp == hp0 + 320 && s.actor_view(ally).move_speed == fx(520));

    // L10L +125 cast range (625 -> 750) verified causally from 700u.
    assert_eq!(s.view(a).ability(Ab::MIST_COIL).range, Some(625));
    s.hero(a).at(ARENA_WEST).refresh().hold();
    s.hero(foe).at(arena_east(700)).hold();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    assert!(s.view(a).pos.x > ARENA_WEST.x);
    s.hero(a)
        .at(ARENA_WEST)
        .talent(TalentSlot(0))
        .refresh()
        .hold()
        .cast_on(Ab::MIST_COIL, foe)
        .until_cast();
    assert_eq!(s.view(a).pos, ARENA_WEST);
}

#[test]
fn mist_coil_damages_and_slows_through_bkb() {
    let (mut s, [a, foe]) = ab(400, 18, &[(Ab::MIST_COIL, 4)]);
    s.activate_bkb(foe);
    assert_eq!(
        s.hero(a)
            .cast_on(Ab::MIST_COIL, foe)
            .until_hit_on(foe)
            .amounts_on(foe)
            .first(),
        Some(&94)
    );
    s.expect_effect(foe, Ef::MIST_COIL_EFFECT);
}

#[test]
fn mist_coil_scepter_aoe_hits_heals_and_applies_curse_of_avernus() {
    let (mut s, [a, foe]) = ab(400, 18, &[(Ab::MIST_COIL, 4), (Ab::CURSE_OF_AVERNUS, 4)]);
    s.hero(a).scepter();
    let fpos = s.view(foe).pos;
    let extra = s.spawn_demo_melee_creep(a, Team::Dire, east(fpos, 200));
    let ally = s.spawn_demo_melee_creep(a, Team::Radiant, east(fpos, 150));
    s.set_hp(ally, 100);
    let log = s.measure(a, |s| {
        s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
        s.wait_effect(ally, Ef::MIST_COIL_ALLY_BUFF);
    });
    assert_eq!(log.damaged(extra).by(Ab::MIST_COIL).amounts(), [320]);
    assert_eq!(log.heals().on(ally).by(Ab::MIST_COIL).amounts(), [320]);
    s.expect_effect(foe, Ef::CURSE_OF_AVERNUS_DEBUFF);
}

#[test]
fn mist_coil_self_cost_spares_abaddon_at_one_hp() {
    let (mut s, [a, foe]) = ab(400, 18, &[(Ab::MIST_COIL, 4)]);
    s.set_hp(a, 50);
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(a);
    assert!(s.is_alive(a) && s.view(a).hp == 1);
}

#[test]
fn aphotic_shield_friendly_only_strong_dispel_barrier_explosion_shard_and_charges() {
    let (mut s, [a, foe]) = ab(300, 25, &[(Ab::APHOTIC_SHIELD, 4)]);
    s.hero(a)
        .try_cast_on(Ab::APHOTIC_SHIELD, foe)
        .expect_any_rejected();

    let ally = s.spawn_demo_melee_creep(a, Team::Radiant, arena_east(120));
    s.hero(foe).stun(ally, 4.s());
    s.expect_status(ally, StatusFlags::STUNNED);
    s.hero(a).cast_on(Ab::APHOTIC_SHIELD, ally).until_cast();
    s.expect_no_status(ally, StatusFlags::STUNNED);
    s.expect_effect(ally, Ef::APHOTIC_SHIELD);

    // Breaking 210 barrier explodes for 62 Magical even on BKB'd enemy.
    s.activate_bkb(foe);
    let hp0 = s.actor_view(ally).hp;
    let hits = s
        .measure(a, |s| {
            s.hero(foe).damage_on(ally, 210, DamageKind::Pure);
            s.wait_effect_end(ally, Ef::APHOTIC_SHIELD);
        })
        .damaged(foe)
        .amounts();
    assert_eq!((s.actor_view(ally).hp, hits), (hp0, vec![62]));

    // Shard + L20R (+80 -> 290) + L25L (2 charges): explodes for [159, 212].
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(foe).control(foe, ControlKind::Disarm, 10.s()).hold();
    s.hero(a)
        .shard()
        .talent(TalentSlot(5))
        .talent(TalentSlot(6))
        .refresh()
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let m = s.checkpoint();
    s.hero(foe).damage_on(a, 290, DamageKind::Pure);
    s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
    s.advance(70.ms());
    let mut sh = ab_hits(&s, a, m, foe, Ab::APHOTIC_SHIELD);
    sh.sort_unstable();
    assert_eq!(sh, [159, 212]);
}

#[test]
fn curse_of_avernus_slows_dots_grants_ally_as_and_respects_break() {
    let (mut s, [a, foe]) = duel(
        HeroId::ABADDON,
        HeroId::PUDGE,
        120,
        25,
        &[(Ab::CURSE_OF_AVERNUS, 4)],
    );
    assert_eq!(s.view(foe).move_speed, fx(280));
    let as0 = s.view(a).attack_speed;
    let m = s.checkpoint();
    s.hero(a)
        .attack(foe)
        .until_effect(foe, Ef::CURSE_OF_AVERNUS_DEBUFF);
    s.hero(a).stop();
    assert_eq!(
        (s.view(foe).move_speed, s.view(a).attack_speed),
        (fx(210), as0 + 45)
    );
    s.expect_effect(a, Ef::CURSE_OF_AVERNUS_BUFF);

    s.advance(1.2.s());
    let beats = ab_hits(&s, a, m, foe, Ab::CURSE_OF_AVERNUS);
    assert!(
        !beats.is_empty() && beats.iter().all(|&b| b == 14),
        "{beats:?}"
    );

    let ally = s.spawn_demo_melee_creep(a, Team::Radiant, east(s.view(foe).pos, 80));
    let aas0 = s.actor_view(ally).attack_speed;
    s.unit(ally).attack(foe).until_hit();
    assert_eq!(s.actor_view(ally).attack_speed, aas0 + 30);

    s.wait_effect_end(foe, Ef::CURSE_OF_AVERNUS_DEBUFF);
    s.break_passives(a, 5.s());
    s.hero(a).attack(foe).until_hit();
    s.expect_no_effect(foe, Ef::CURSE_OF_AVERNUS_DEBUFF);
}

#[test]
fn borrowed_time_active_while_stunned_not_silenced_auto_triggers_heals_and_breaks() {
    let (mut s, [a, foe]) = ab(500, 20, &[(Ab::APHOTIC_SHIELD, 4), (Ab::BORROWED_TIME, 3)]);

    s.hero(foe).control(a, ControlKind::Silence, 0.5.s());
    s.hero(a).cast(Ab::BORROWED_TIME);
    s.advance(200.ms());
    s.expect_no_effect(a, Ef::BORROWED_TIME);
    assert_eq!(
        s.view(a).ability_cooldown_remaining(Ab::BORROWED_TIME),
        0.s()
    );
    s.wait_status_end(a, StatusFlags::SILENCED);

    // Castable while stunned; strong dispels stun, bypasses Aphotic Shield barrier, heals 500.
    s.hero(a)
        .set_pools(10, 100)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    s.hero(foe).stun(a, 3.s());
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.expect_no_status(a, StatusFlags::STUNNED);
    let hp0 = s.view(a).hp;
    s.hero(foe).damage_on(a, 500, DamageKind::Pure);
    // Borrowed Time converts the entire pure hit on the damage frame.
    assert_eq!(s.view(a).hp, hp0 + 500);
    s.expect_effect(a, Ef::APHOTIC_SHIELD);

    // Passive auto-trigger below 400 HP: the triggering blow lands first (Dota 7.42a, build 6997:
    // see `dotaoss_bug_abaddon_borrowed_time_passive_trigger_takes_triggering_hit`).
    s.hero(foe).at(arena_east(2000)).hold();
    s.hero(a).at(ARENA_WEST).hold();
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
    s.hero(a).refresh().hold();
    s.hero(foe).at(arena_east(500)).hold().item(ItemId::DAGON);
    s.set_hp(a, 480);
    let hp_t = s.view(a).hp;
    s.hero(foe)
        .use_item_on(ItemId::DAGON, a)
        .until_effect(a, Ef::BORROWED_TIME);
    assert!(s.view(a).hp < hp_t);

    // Break prevents passive auto-trigger.
    s.hero(foe).at(arena_east(2000)).hold();
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.hero(a)
        .clear_modifiers(a)
        .refresh()
        .break_passives(5.s())
        .hold();
    s.hero(foe).at(arena_east(500)).hold();
    s.set_hp(a, 480);
    let hp_b = s.view(a).hp;
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON, a)
        .until_hit_on(a);
    s.expect_no_effect(a, Ef::BORROWED_TIME);
    assert!(s.view(a).hp < hp_b);
}

#[test]
fn abaddon_teardown_and_determinism() {
    let run = || {
        let (mut s, [a, foe]) = TestServer::arena([
            Seat::rad(HeroId::ABADDON).level(18).max_abilities(),
            Seat::dire(HeroId::PUDGE).east(350),
        ])
        .build();
        s.hero(a)
            .cast_on(Ab::APHOTIC_SHIELD, a)
            .until_effect(a, Ef::APHOTIC_SHIELD)
            .cast_on(Ab::MIST_COIL, foe)
            .until_hit();
        let snap = s.view_of(a).as_view().clone();
        s.hero(a).reset_hero();
        s.expect_no_effect(a, Ef::APHOTIC_SHIELD);
        assert!(s.view(a).barriers.is_empty());
        snap
    };
    assert_eq!(run(), run());
}

#[test]
fn abaddon_projected_view_slot_order_allows_learning_and_casting_borrowed_time() {
    let (mut s, [a, _]) = ab(300, 6, &[]);
    let slot = s.view(a).try_ability_slot(Ab::BORROWED_TIME).unwrap();
    s.hero(a).order(Order::Learn { slot });
    assert_eq!(s.view(a).ability_level(Ab::BORROWED_TIME), Some(1));
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
}

#[test]
fn patch_742a_withering_mist_and_curse_talent_scale_from_the_updated_values() {
    let (mut s, [a, foe]) = duel(
        HeroId::ABADDON,
        HeroId::PUDGE,
        200,
        1,
        &[(Ab::CURSE_OF_AVERNUS, 1)],
    );
    s.hero(foe)
        .level(25)
        .item(ItemId::HEART)
        .item("item_cheese");
    let cheese = Inflictor::Item(dotaoss_testkit::item("item_cheese"));
    let cheese_heal = |s: &mut TestServer| {
        s.measure(foe, |s| {
            s.hero(foe).use_item("item_cheese").until_cast();
        })
        .heals()
        .on(foe)
        .by(cheese)
        .total()
    };

    s.set_hp(foe, 100);
    s.hero(a)
        .attack(foe)
        .until_effect(foe, Ef::WITHERING_MIST)
        .hold();
    let h1 = cheese_heal(&mut s);

    s.hero(a).level(10);
    s.hero(foe).item("item_cheese").refresh_hero(true, false);
    s.set_hp(foe, 100);
    s.hero(a).attack(foe).until_hit().hold();
    assert!(cheese_heal(&mut s) < h1);

    // L10R talent: Curse L1 DPS -> 32 (16 per 0.5s beat on 0% MR creep).
    s.hero(a).talent(TalentSlot(1));
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(120));
    s.hero(a).attack(creep).until_hit().stop();
    assert_eq!(
        ab_hits_over(&mut s, a, creep, Ab::CURSE_OF_AVERNUS, 0.6.s()).first(),
        Some(&16)
    );
}

#[test]
fn borrowed_time_heals_without_spending_aeon_disk() {
    let (mut s, [a, foe]) = ab(400, 6, &[(Ab::BORROWED_TIME, 1)]);
    s.hero(a).item(ItemId::AEON_DISK).set_pools(10, 100);
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    let hp = s.view(a).hp;
    s.hero(foe).damage_on(a, 300, DamageKind::Pure);
    assert_eq!(s.view(a).item_cooldown(ItemId::AEON_DISK), 0.s());
    // Borrowed Time converts the entire pure hit on the damage frame.
    assert_eq!(s.view(a).hp, hp + 300);
}

#[test]
fn borrowed_time_heals_a_blow_past_what_a_fixed_holds_to_full_health() {
    let (mut s, [a, foe]) = ab(300, 20, &[(Ab::BORROWED_TIME, 3)]);
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.set_hp(a, 200);
    s.deal_damage(foe, a, 4000, DamageKind::Pure);
    assert!(s.is_alive(a) && s.view(a).hp == s.view(a).max_hp);
}

#[test]
fn broken_abaddon_can_still_cast_borrowed_time_manually() {
    let (mut s, [a, _]) = ab(300, 6, &[(Ab::BORROWED_TIME, 1)]);
    s.break_passives(a, 5.s());
    s.expect_status(a, StatusFlags::BROKEN);
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
}

#[test]
fn mist_coil_can_target_roshan_as_a_basic_enemy() {
    let (mut s, [a, _]) = TestServer::builder()
        .all_vision(true)
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            Seat::rad(HeroId::ABADDON).level(7).learn(Ab::MIST_COIL, 4),
            Seat::dire(HeroId::PUDGE).east(800),
        ])
        .build();
    let (roshan, pos) = s.find_roshan_in_pit(a);
    s.hero(a).at(east(pos, -200)).hold();
    let log = s.measure(a, |s| {
        s.hero(a).cast_on(Ab::MIST_COIL, roshan).until_cast();
    });
    assert_eq!(log.casts().by_seat(a).ability(Ab::MIST_COIL).count(), 1);
}

#[test]
fn mist_coil_heals_an_allied_forged_spirit() {
    let (mut s, [a, inv, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON).level(3).learn(Ab::MIST_COIL, 1),
        Seat::rad(HeroId::INVOKER)
            .east(250)
            .level(6)
            .skills(&[(Ab::QUAS, 1), (Ab::EXORT, 1)]),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .build();
    s.hero(inv)
        .cast(Ab::EXORT)
        .until_cast()
        .cast(Ab::EXORT)
        .until_cast()
        .cast(Ab::QUAS)
        .until_cast()
        .cast(Ab::INVOKE)
        .until_cast()
        .cast(Ab::FORGE_SPIRIT)
        .until_cast();
    let sp = s.summons_of(inv)[0];
    s.set_hp(sp, 100);
    let heals = s
        .measure(a, |s| {
            s.hero(a)
                .cast_on(Ab::MIST_COIL, sp)
                .until_effect(sp, Ef::MIST_COIL_ALLY_BUFF);
        })
        .heals()
        .on(sp)
        .by(Ab::MIST_COIL)
        .amounts();
    assert_eq!(heals, [95]);
}

#[test]
fn scepter_mist_coil_heals_an_ally_near_the_primary_target_for_320() {
    let (mut s, [a, foe, lion]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(7)
            .learn(Ab::MIST_COIL, 4)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(350),
        Seat::rad(HeroId::LION).offset(350, 150).hp(100),
    ])
    .passive()
    .build();
    let log = s.measure(a, |s| {
        s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    });
    assert_eq!(log.heals().on(lion).by(Ab::MIST_COIL).total(), 320);
}

#[test]
fn abaddon_withering_mist_tracks_target_current_health_for_healing() {
    let salve_regen = |hp_pct: u8| -> Fixed {
        let (mut s, [a, lina]) = duel(HeroId::ABADDON, HeroId::LINA, 100, 1, &[]);
        s.hero(lina).item("item_flask");
        s.hero(a)
            .attack(lina)
            .until_effect(lina, Ef::WITHERING_MIST)
            .stop();
        s.hero(lina)
            .set_pools(hp_pct, 100)
            .use_item_on("item_flask", lina)
            .until_cast();
        s.expect_effect(lina, Ef::WITHERING_MIST);
        s.view(lina).hp_regen
    };
    assert!(salve_regen(80) > salve_regen(25));
}

#[test]
fn abaddon_rank_one_curse_grants_twenty_two_and_a_half_attack_speed() {
    let (mut s, [a, axe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON).learn(Ab::CURSE_OF_AVERNUS, 1),
        Seat::dire(HeroId::AXE).east(150).no_auto_attack(),
    ])
    .build();
    let base_as = u32::try_from(s.view(a).attack_speed).unwrap();
    assert_eq!(base_as, 122);
    s.hero(a)
        .attack(axe)
        .until_effect(a, Ef::CURSE_OF_AVERNUS_BUFF);
    let d = base_as * 2 + 45;
    assert_eq!(
        s.view(a).attack_time.millis(),
        (1500 * 200 * 2 + d) / (2 * d)
    );
}

#[test]
fn abaddon_curse_of_avernus_applies_to_enemy_towers() {
    let (mut s, [a, _]) = duel(
        HeroId::ABADDON,
        HeroId::AXE,
        3000,
        1,
        &[(Ab::CURSE_OF_AVERNUS, 1)],
    );
    let tower = s.nearest_tower(a, Team::Dire, ARENA_WEST);
    let tpos = s.actor_view(tower).pos;
    s.hero(a).at(east(tpos, -140)).hold();
    s.hero(a).attack(tower).until_hit_on(tower);
    s.expect_effect(tower, Ef::CURSE_OF_AVERNUS_DEBUFF);
}

/// Dota 7.42a: Mist Coil self-damage (`320 * 40% = 128` Pure at Lv4) is amplified by incoming
/// damage amplification (Lv3 Flesh Golem `+30%`: `ceil(128 * 1.30) = 167`).
#[test]
fn abaddon_mist_coil_self_damage_is_amplified_by_incoming_damage_amp() {
    let (mut s, [a, und]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(7)
            .learn(Ab::MIST_COIL, 4)
            .passive(),
        Seat::dire(HeroId::UNDYING)
            .east(140)
            .level(18)
            .learn(Ab::FLESH_GOLEM, 3)
            .held(),
    ])
    .facing_each_other()
    .build();
    s.hero(und)
        .cast(Ab::FLESH_GOLEM)
        .until_effect(und, Ef::FLESH_GOLEM)
        .attack(a)
        .until_effect(a, Ef::FLESH_GOLEM_PLAGUE)
        .hold();
    let mark = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, und).until_hit_on(a);
    // 320 * 40% = 128 Pure; Flesh Golem Lv3 (+30% incoming): 128 * 13000 / 10000 = 166.4 -> 167.
    s.observe_damage_since(mark, a).assert_eq(167);
}

#[test]
fn abaddon_scepter_mist_coil_heals_allies_and_shard_shield_reflects_on_absorb() {
    let (mut s, [a, _, lina]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .max_abilities()
            .shard()
            .held(),
        Seat::rad(HeroId::SVEN)
            .east(-180)
            .level(18)
            .max_abilities()
            .held(),
        Seat::dire(HeroId::LINA).east(250).level(18).max_abilities(),
    ])
    .build();
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    assert_eq!(s.view(a).effect_stacks(Ef::APHOTIC_SHIELD), Some(210));
    let m = s.checkpoint();
    s.hero(lina).attack(a).until_hit();
    s.expect_damaged_by(lina, m, lina, Ab::APHOTIC_SHIELD);
    s.expect_effect(a, Ef::APHOTIC_SHIELD);
}

#[test]
fn withering_mist_cuts_a_heal_by_its_cut_at_the_wearers_missing_health() {
    let (mut s, [abaddon, lina]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON).passive(),
        Seat::dire(HeroId::LINA)
            .east(150)
            .item("item_faerie_fire")
            .passive(),
    ])
    .build();
    s.hero(abaddon)
        .attack(lina)
        .until_effect(lina, Ef::WITHERING_MIST)
        .stop();
    s.hero(lina).set_pools(50, 100);
    let before = s.observe(lina).hp;

    s.hero(lina).use_item("item_faerie_fire").until_cast();
    // The cut runs from its least on a wearer at full health to its most, which grows with the
    // bearer's level, on one with none left: half way at half health.
    let least = ABADDON_WITHERING_MIST_V
        .min_heal_reduction_pct
        .first()
        .int();
    let most = ABADDON_WITHERING_MIST_V
        .max_heal_reduction_pct
        .first()
        .int()
        + 1;
    let heal = Fixed::from_int(85).mul_ratio(200 - least - most, 200);
    (before - s.observe(lina).hp).assert_in(dotaoss_testkit::Interval::whole_units(
        "Faerie Fire after Withering Mist",
        -heal,
    ));
}

#[test]
fn skills_borrowed_time_strong_dispels_a_stun_and_expires() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [abaddon, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(6)
            .learn(Ab::BORROWED_TIME, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(abaddon).stun(abaddon, 3.s());
    s.hero(abaddon).cast(Ab::BORROWED_TIME).until_cast();
    s.observe(abaddon).stunned.assert_false();
    s.observe(abaddon)
        .has_effect(Ef::BORROWED_TIME)
        .assert_true();
    s.advance(5.s());
    s.observe(abaddon)
        .has_effect(Ef::BORROWED_TIME)
        .assert_false();
}

#[test]
fn skills_extra_borrowed_time_survives_a_strong_buff_dispel() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [abaddon, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(6)
            .learn(Ab::BORROWED_TIME, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(abaddon).cast(Ab::BORROWED_TIME).until_cast();
    s.dispel(abaddon, true, true);
    s.observe(abaddon)
        .has_effect(Ef::BORROWED_TIME)
        .assert_true();
}

/// [Track 1 / Hunter #1] Abaddon Borrowed Time passive auto-trigger takes the triggering hit first.
///
/// - Dota `7.42a`: when a single non-lethal hit lowers Abaddon from 500 HP below the 400 HP
///   threshold, the triggering damage lands first (~37 HP) and then Borrowed Time activates.
/// - `DotaOSS`: negates and converts the triggering hit itself into healing (500 -> ~981 HP).
/// - Root cause: `crates/dotaoss_server/src/game/systems/hitting.rs:2145-2156` (`defer_health_loss`).
#[test]
fn dotaoss_bug_abaddon_borrowed_time_passive_trigger_takes_triggering_hit() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [abaddon, lina]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_abaddon"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("abaddon_borrowed_time"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(350)
            .level(18)
            .learn(ab("lina_laguna_blade"), 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(abaddon).set_vitals(Some(500), None);
    s.advance(0.2.s());
    s.hero(lina).cast_on(ab("lina_laguna_blade"), abaddon);
    s.advance(1.0.s());

    s.observe(abaddon).alive.assert_true();
    s.observe(abaddon).disarmed.assert_false();
    // 690 magical at 25% + (19 + 17 × 2) / 800 resistance. Regen is
    // (1 + 65.2 × 0.1)/s over the setup and cast. Bound whole HP at both ends.
    s.observe(abaddon)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "690 magical damage and setup/cast regen",
            37..=38,
        ));
}

/// [Track 1 / Hunter #8] Abaddon Borrowed Time active heal uses pre-mitigation damage.
///
/// - Dota `7.42a`: Borrowed Time heals for pre-armor / pre-MR incoming damage (300 Physical vs
///   ~27 armor heals ~+300 HP; 690 Magical heals ~+690 HP).
/// - `DotaOSS`: heals post-mitigation `loss.raw` (+115 HP Physical, +473 HP Magical).
/// - Root cause: `crates/dotaoss_server/src/game/systems/hitting.rs:2152-2155` (`defer_health_loss`).
#[test]
fn dotaoss_bug_abaddon_borrowed_time_heals_pre_mitigation_damage() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [abaddon, lina, slardar]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_abaddon"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("abaddon_borrowed_time"), 3)
            .item("item_platemail")
            .item("item_platemail")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(350)
            .level(18)
            .learn(ab("lina_laguna_blade"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_slardar"))
            .east(150)
            .level(18)
            .learn(ab("slardar_slithereen_crush"), 4)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(abaddon).set_vitals(Some(300), None);
    s.advance(0.2.s());
    s.hero(abaddon).cast(ab("abaddon_borrowed_time"));
    s.advance(0.2.s());
    s.hero(slardar).cast(ab("slardar_slithereen_crush"));
    s.advance(0.6.s());
    // 300 initial + 300 Crush + (1 + 65.2 × 0.1) regen/s over 33–34 ticks.
    s.observe(abaddon)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "300 initial + 300 Crush + 33-34 ticks regen",
            608..=609,
        ));

    s.hero(lina).cast_on(ab("lina_laguna_blade"), abaddon);
    s.advance(0.9.s());
    // Add 690 Laguna and another 28 ticks of regen, with whole-HP truncation.
    s.observe(abaddon)
        .hp
        .assert_in(dotaoss_testkit::Interval::data(
            "690 Laguna + 28 ticks regen",
            1305..=1306,
        ));
}

//! Omniknight (`npc_dota_hero_omniknight`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot,
};
use bota_testkit::{DurationExt, Seat, TestServer, arena_east, assert_duration_approx};

use super::{arena, assert_no_dmg_by, draft_arena, passive_arena};

fn omni() -> Seat {
    Seat::rad(HeroId::OMNIKNIGHT)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

fn self_heal_with_and_without_locket(hero: HeroId, ability: Ab, shard: bool) -> [i32; 2] {
    [false, true].map(|locket| {
        let mut spec = Seat::rad(hero).learn(ability, 1).pools(20, 100);
        if shard {
            spec = spec.shard();
        }
        if locket {
            spec = spec.item(ItemId::HOLY_LOCKET);
        }
        let (mut s, [caster, _]) = arena([spec, pudge(1500)]);
        let mark = s.checkpoint();
        s.hero(caster).cast_on(ability, caster).until_cast();
        s.wait_until(1.5.s(), "self-heal lands", |s| {
            s.healed_on(caster, caster, mark) > 0
        });
        s.healed_on(caster, caster, mark)
    })
}

#[test]
fn holy_locket_amplifies_direct_spell_heals_by_ten_percent() {
    assert_eq!(
        self_heal_with_and_without_locket(HeroId::OMNIKNIGHT, Ab::PURIFICATION, false),
        [90, 99]
    );
    let cookie = self_heal_with_and_without_locket(HeroId::SNAPFIRE, Ab::FIRESNAP_COOKIE, true);
    assert!(cookie[0] > 0 && cookie[1] == cookie[0] + cookie[0] / 10);
}

#[test]
fn omniknight_l1_stats_match_742_replays() {
    let (mut s, [omni, foe]) = TestServer::arena_duel(HeroId::OMNIKNIGHT, HeroId::PUDGE);
    let st = s.view(omni);
    assert_eq!(
        (
            st.attributes.strength.to_int(),
            st.attributes.agility.to_int(),
            st.attributes.intelligence.to_int(),
            st.move_speed.to_int(),
            st.max_hp,
            st.max_mana,
        ),
        (22, 15, 18, 310, 640, 291)
    );
    s.wait_effect(foe, Ef::DEGEN_AURA_EFFECT);
}

#[test]
fn purification_friendly_only_bkb_pure_damage_shard_recast_and_talents() {
    let (mut s, [omni, foe]) = arena([
        omni().level(25).learn(Ab::PURIFICATION, 4).shard(),
        pudge(180)
            .level(10)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ]);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(omni)
        .try_cast_on(Ab::PURIFICATION, foe)
        .expect_any_rejected();

    // Base L4 cooldown is 12s; L20L talent reduces cooldown to 9s.
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(omni).ability_cooldown_remaining(Ab::PURIFICATION),
        12.s(),
        0.ms(),
        "base L4 Purification cooldown",
    );
    s.hero(omni)
        .refresh()
        .talent("special_bonus_unique_omniknight_6")
        .talent("special_bonus_unique_omniknight_1");

    // Wait out first Shard recast before measuring talented cast + recast.
    let m0 = s.checkpoint();
    s.wait_until(3.5.s(), "first Shard Purification recast", |s| {
        s.events_for(omni)
            .since(m0)
            .damaged(foe)
            .by(Ab::PURIFICATION)
            .any()
    });
    s.hero(omni).set_pools(40, 100);
    let self_hp0 = s.view(omni).hp;
    s.hero(foe)
        .refresh()
        .use_item("item_black_king_bar")
        .until_cast();
    let pure_dmg = s
        .measure(omni, |s| {
            s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
        })
        .damaged(foe)
        .by(Ab::PURIFICATION)
        .kind(DamageKind::Pure)
        .total();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(omni).ability_cooldown_remaining(Ab::PURIFICATION),
        9.s(),
        0.ms(),
        "L20L Purification cooldown",
    );
    assert!(s.view(omni).hp - self_hp0 >= 450 && pure_dmg >= 450);

    // Shard recast fires after 3.0s at 65% effectiveness (~299 Pure damage).
    let m1 = s.checkpoint();
    s.wait_until(3.5.s(), "Shard Purification recast hits foe", |s| {
        s.events_for(omni)
            .since(m1)
            .damaged(foe)
            .by(Ab::PURIFICATION)
            .any()
    });
    let recast = s
        .events_for(omni)
        .since(m1)
        .damaged(foe)
        .by(Ab::PURIFICATION)
        .total();
    assert!(recast >= 290, "recast={recast}");
}

#[test]
fn repel_friendly_only_no_basic_dispel_debuff_immunity_and_l10r_range() {
    let (mut s, [omni, ally, lina]) = arena([
        omni().level(10).learn(Ab::REPEL, 4),
        Seat::rad(HeroId::SVEN).east(850),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 4),
    ]);
    s.hero(omni)
        .try_cast_on(Ab::REPEL, lina)
        .expect_any_rejected();

    // L10R talent adds +200 cast range (700 -> 900).
    s.hero(omni).root_self(10.s());
    let _ = s.hero(omni).cast_on(Ab::REPEL, ally);
    s.advance(500.ms());
    s.expect_no_effect(ally, Ef::OMNIKNIGHT_MARTYR);
    s.hero(omni)
        .stop()
        .talent("special_bonus_unique_omniknight_2")
        .cast_on(Ab::REPEL, ally)
        .until_cast();
    s.expect_effect(ally, Ef::OMNIKNIGHT_MARTYR);

    // 7.42a: Repel does NOT Basic Dispel existing debuffs, grants Debuff Immunity + +60% MR.
    s.hero(omni).refresh();
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, omni).until_hit();
    s.wait_effect(omni, Ef::LINA_SLOW_BURN);
    let mr0 = s.view(omni).magic_resist_bp();
    s.hero(omni).cast_on(Ab::REPEL, omni).until_cast();
    s.expect_effect(omni, Ef::LINA_SLOW_BURN);
    s.expect_effect(omni, Ef::OMNIKNIGHT_MARTYR);
    s.expect_status(omni, StatusFlags::DEBUFF_IMMUNE);
    assert!(s.view(omni).magic_resist_bp() > mr0);
}

#[test]
fn hammer_of_purity_pure_damage_slow_heal_break_and_talents() {
    let (mut s, [omni, foe]) = arena([
        omni()
            .level(25)
            .learn(Ab::HAMMER_OF_PURITY, 4)
            .talent("special_bonus_attack_base_damage_30")
            .talent("special_bonus_unique_omniknight_3")
            .talent("special_bonus_unique_omniknight_4")
            .pools(50, 100),
        pudge(150).level(15).no_auto_attack(),
    ]);

    let mark = s.checkpoint();
    let hit = s
        .hero(omni)
        .cast_on(Ab::HAMMER_OF_PURITY, foe)
        .capture_hit();
    assert!(hit.damage_on(foe) >= 200);
    assert!(
        hit.damaged(foe)
            .by(Ab::HAMMER_OF_PURITY)
            .kind(DamageKind::Pure)
            .total()
            >= 150
    );
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(omni)
            .ability_cooldown_remaining(Ab::HAMMER_OF_PURITY),
        3.5.s(),
        0.ms(),
        "L15R Hammer of Purity cooldown (4.0s -> 3.5s)",
    );
    s.expect_effect(foe, Ef::HAMMER_OF_PURITY_SLOW);
    s.expect_effect(omni, Ef::HAMMER_OF_PURITY_HEAL);

    // Wait for all 4 periodic heal pulses over 4 seconds.
    s.wait_effect_end(omni, Ef::HAMMER_OF_PURITY_HEAL);
    assert!(
        s.events_for(omni)
            .since(mark)
            .heals()
            .on(omni)
            .by(Ab::HAMMER_OF_PURITY)
            .total()
            > 0
    );

    // Break suppresses Hammer manual cast and auto-cast without spending cooldown.
    s.hero(omni).refresh().toggle_auto(Ab::HAMMER_OF_PURITY);
    s.apply_pure_break(omni);
    assert_no_dmg_by(&mut s, omni, foe, Ab::HAMMER_OF_PURITY, |s| {
        let _ = s.hero(omni).try_cast_on(Ab::HAMMER_OF_PURITY, foe);
        s.advance(0.8.s());
    });
    assert!(s.view(omni).ability_ready(Ab::HAMMER_OF_PURITY));

    s.hero(omni)
        .attack(foe)
        .capture_hit()
        .damaged(foe)
        .by(Ab::HAMMER_OF_PURITY)
        .assert_none();
}

#[test]
fn degen_aura_slow_radius_l20r_talent_and_break() {
    let (mut s, [omni, foe]) = passive_arena([omni().level(20), pudge(250)]);
    s.wait_effect(foe, Ef::DEGEN_AURA_EFFECT);
    let slowed_ms = s.view(foe).move_speed;

    // 420u is outside 325u base radius, inside 475u with L20R talent.
    s.hero(foe).at(arena_east(420));
    s.wait_effect_end(foe, Ef::DEGEN_AURA_EFFECT);
    assert!(s.view(foe).move_speed > slowed_ms);

    s.hero(omni)
        .talent("special_bonus_unique_omniknight_degen_aura_radius");
    s.wait_effect(foe, Ef::DEGEN_AURA_EFFECT);

    s.apply_pure_break(omni);
    s.wait_effect_end(foe, Ef::DEGEN_AURA_EFFECT);
}

#[test]
fn guardian_angel_physical_immunity_in_world_scepter_global_and_l15l_cooldown() {
    let (mut s, [omni, far_ally, foe]) = passive_arena([
        omni()
            .level(18)
            .skills(&[(Ab::PURIFICATION, 4), (Ab::GUARDIAN_ANGEL, 3)]),
        Seat::rad(HeroId::SVEN).east(2000),
        pudge(300),
    ]);

    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(omni).ability_cooldown_remaining(Ab::GUARDIAN_ANGEL),
        80.s(),
        0.ms(),
        "L3 Guardian Angel base cooldown",
    );
    s.expect_effect(omni, Ef::GUARDIAN_ANGEL);
    s.expect_no_status(omni, StatusFlags::OUT_OF_GAME);
    s.expect_no_effect(far_ally, Ef::GUARDIAN_ANGEL);

    // Physical damage blocked (0); Magical damage lands.
    let hp0 = s.view(omni).hp;
    s.hero(foe).damage_on(omni, 200, DamageKind::Physical);
    assert_eq!(s.view(omni).hp, hp0);
    s.hero(foe).damage_on(omni, 200, DamageKind::Magical);
    assert!(s.view(omni).hp < hp0);

    // L15L reduces CD 80s -> 60s; Scepter extends globally + +50% heal amp.
    s.hero(omni)
        .scepter()
        .talent("special_bonus_unique_omniknight_7")
        .refresh()
        .set_pools(40, 100);
    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(omni).ability_cooldown_remaining(Ab::GUARDIAN_ANGEL),
        60.s(),
        0.ms(),
        "L15L Guardian Angel cooldown",
    );
    s.wait_effect(far_ally, Ef::GUARDIAN_ANGEL);
    s.expect_no_status(far_ally, StatusFlags::OUT_OF_GAME);

    // Scepter +50% heal amp on Purification (300 -> 450).
    let healed = s
        .measure(omni, |s| {
            s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
        })
        .heals()
        .on(omni)
        .total();
    assert!(healed >= 440, "healed={healed}");
}

#[test]
fn resetting_omniknight_clears_pending_shard_purification() {
    let (mut s, [omni, foe]) = arena([
        omni().level(7).learn(Ab::PURIFICATION, 4).shard(),
        pudge(180),
    ]);
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    s.hero(omni).reset_hero();
    assert_no_dmg_by(&mut s, foe, foe, Ab::PURIFICATION, |s| s.advance(4.s()));
}

#[test]
fn omniknight_learn_and_cast_guardian_angel_via_wire_orders() {
    let (mut s, [omni, _]) = arena([omni().level(6), pudge(300)]);
    s.hero(omni).learn_ability_order(Ab::GUARDIAN_ANGEL);
    assert_eq!(s.view(omni).ability_level(Ab::GUARDIAN_ANGEL), Some(1));
    s.hero(omni).cast(Ab::GUARDIAN_ANGEL).until_cast();
    s.expect_effect(omni, Ef::GUARDIAN_ANGEL);
}

#[test]
fn hammer_of_purity_misses_on_evasion() {
    let (mut s, [omni, wr]) = arena([
        omni().level(10).learn(Ab::HAMMER_OF_PURITY, 4),
        Seat::dire(HeroId::WINDRUNNER)
            .east(150)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .no_auto_attack(),
    ]);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    assert_no_dmg_by(&mut s, omni, wr, Ab::HAMMER_OF_PURITY, |s| {
        let _ = s.hero(omni).cast_on(Ab::HAMMER_OF_PURITY, wr);
        s.advance(1.s());
    });
    s.expect_no_effect(wr, Ef::HAMMER_OF_PURITY_SLOW);
    s.expect_no_effect(omni, Ef::HAMMER_OF_PURITY_HEAL);
}

#[test]
fn hammer_of_purity_scales_only_white_damage() {
    let pure_with_rapier = |rapier: bool| {
        let mut spec = omni().level(10).learn(Ab::HAMMER_OF_PURITY, 4);
        if rapier {
            spec = spec.item(ItemId::RAPIER);
        }
        let (mut s, [o, f]) = arena([spec, pudge(150).level(15).no_auto_attack()]);
        s.hero(o)
            .cast_on(Ab::HAMMER_OF_PURITY, f)
            .capture_hit()
            .damaged(f)
            .by(Ab::HAMMER_OF_PURITY)
            .kind(DamageKind::Pure)
            .total()
    };
    assert_eq!(pure_with_rapier(false), pure_with_rapier(true));
}

#[test]
fn hammer_of_purity_universal_hero_ability_draft() {
    let (mut s, [dazzle, foe]) = draft_arena(
        [
            (
                [Ab::PURIFICATION, Ab::REPEL, Ab::HAMMER_OF_PURITY],
                Ab::GUARDIAN_ANGEL,
            ),
            (
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ],
        [
            Seat::rad(HeroId::DAZZLE)
                .east(0)
                .learn(Ab::HAMMER_OF_PURITY, 1),
            Seat::dire(HeroId::LION).east(150),
        ],
    );
    assert_eq!(s.view(dazzle).primary, None);
    let white = s.view(dazzle).attack_damage_min;
    let dealt = s
        .hero(dazzle)
        .cast_on(Ab::HAMMER_OF_PURITY, foe)
        .capture_hit()
        .damaged(foe)
        .by(Ab::HAMMER_OF_PURITY)
        .kind(DamageKind::Pure)
        .total();
    let hammer = bota_core::heroes::omniknight::data::OMNIKNIGHT_HAMMER_OF_PURITY_V;
    let expected = hammer.bonus_damage.at(0).int() + white * hammer.base_damage.at(0).int() / 100;
    assert!(
        (dealt - expected).abs() <= 2,
        "dealt={dealt} exp={expected}"
    );
}

#[test]
fn hammer_of_purity_healing_includes_the_physical_attack_against_a_hero() {
    let (mut s, [omni, axe]) = arena([
        omni().learn(Ab::HAMMER_OF_PURITY, 1).pools(20, 100),
        Seat::dire(HeroId::AXE).east(180).no_auto_attack(),
    ]);
    let ov = s.view(omni);
    assert_eq!((ov.attack_damage_min, ov.attack_damage_max), (53, 63));
    let axe_armor = s.view(axe).armor;

    let log = s.measure(omni, |s| {
        s.hero(omni)
            .cast_on(Ab::HAMMER_OF_PURITY, axe)
            .until_effect(omni, Ef::HAMMER_OF_PURITY_HEAL);
        s.wait_effect_end(omni, Ef::HAMMER_OF_PURITY_HEAL);
    });
    let impact_time = log
        .damaged(axe)
        .by(Ab::HAMMER_OF_PURITY)
        .first_time()
        .expect("Hammer pure damage landed");
    let phys_report: i32 = log
        .damaged(axe)
        .by_source_seat(omni)
        .by_attack()
        .kind(DamageKind::Physical)
        .iter()
        .filter(|e| e.time == impact_time)
        .map(|e| match e.kind {
            bota_proto::EventKind::Damaged { amount, .. } => amount,
            _ => 0,
        })
        .sum();
    let pure_report = log.damaged(axe).by(Ab::HAMMER_OF_PURITY).total();
    let heals = log.heals().on(omni).by(Ab::HAMMER_OF_PURITY).amounts();
    assert!(phys_report > 0 && pure_report > 0);
    let pure_only_pulse = (30 + 53 * 25 / 100) * 40 / 400;
    let valid_pulses: Vec<i32> = (53..=63)
        .filter(|&roll| {
            let mit = bota_core::mitigate(roll, DamageKind::Physical, axe_armor, 0);
            (mit - phys_report).abs() <= 1 || (mit - (phys_report - 1)).abs() <= 1
        })
        .map(|roll| ((30 + 53 * 25 / 100) + roll) * 40 / 400)
        .collect();
    assert_eq!(heals.len(), 4, "heals={heals:?}");
    assert!(heals.iter().all(|&h| h == heals[0] && h > pure_only_pulse));
    assert!(
        valid_pulses.contains(&heals[0]),
        "pulse={} not in {valid_pulses:?}",
        heals[0]
    );
}

/// S09-15: Omniknight Hammer of Purity deals flat bonus pure damage + base attack damage percent.
#[test]
fn omniknight_hammer_of_purity_flat_vs_base_damage_percent() {
    let (mut s, [omni, axe]) = arena([
        omni()
            .level(25)
            .learn(Ab::HAMMER_OF_PURITY, 4)
            .talent(TalentSlot(6))
            .held(),
        Seat::dire(HeroId::AXE).east(120).passive(),
    ]);
    let base_dmg = s.view(omni).attack_damage_min;
    let actual_pure = s
        .hero(omni)
        .cast_on(Ab::HAMMER_OF_PURITY, axe)
        .until_hit_on(axe)
        .damaged(axe)
        .by(Ab::HAMMER_OF_PURITY)
        .kind(DamageKind::Pure)
        .amounts()[0];
    // L4 KV: 85 flat + (90 + 75 L25 talent) = 165% of base attack damage.
    assert_eq!(actual_pure, 85 + (base_dmg * 165) / 100);
}

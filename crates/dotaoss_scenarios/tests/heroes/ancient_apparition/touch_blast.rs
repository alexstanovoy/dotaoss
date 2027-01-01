//! Ancient Apparition E (Chilling Touch) and R (Ice Blast & Release) E2E scenarios.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Target,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;
use dotaoss_proto::Team;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::arena_offset;

#[test]
fn chilling_touch_rank_sweep_mana_cd_damage_and_range() {
    // Chilling Touch ranks 1..4 (Dota 7.42a build 7029):
    // Mana: 30, CD: 10 / 7.5 / 5 / 2.5s, Damage: 40 / 80 / 120 / 160 Magical,
    // Slow: 100% for 0.7 / 0.8 / 0.9 / 1.0s, Range bonus: +60 / 90 / 120 / 150 (total 735..825).
    let (mut s, [aa, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION).level(7),
        Seat::dire(HeroId::SVEN).east(650).item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    for (cd_ms, raw_dmg, test_dist) in [
        (10_000u64, 40, 650),
        (7_500, 80, 680),
        (5_000, 120, 710),
        (2_500, 160, 740),
    ] {
        s.hero(aa)
            .learn(Ab::CHILLING_TOUCH, 1)
            .at(ARENA_WEST)
            .refresh_hero(true, true);
        s.hero(sven)
            .at(arena_east(test_dist))
            .refresh_hero(true, true);
        s.hero(aa).set_vitals(None, Some(200));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(aa).cast_on(Ab::CHILLING_TOUCH, sven).until_cast();
        s.hero(aa).hold();
        s.observe(aa).pos.assert_eq(ARENA_WEST);
        s.advance(0.9.s());
        s.observe(aa)
            .mana
            .assert_in(Interval::data("Chilling Touch 30 mana", 169..=176));
        s.observe(aa)
            .ability(Ab::CHILLING_TOUCH)
            .cooldown
            .assert_in(Interval::data(
                "Chilling Touch CD after projectile hit",
                Duration::from_millis(cd_ms - 1500)..=Duration::from_millis(cd_ms),
            ));
        let net = (raw_dmg * 73) / 100;
        s.observe_damage_since(m, sven)
            .by_ability(Ab::CHILLING_TOUCH)
            .assert_in(Interval::data(
                "Chilling Touch Magical bonus damage",
                (net - 2)..=(net + 3),
            ));
    }
}

#[test]
fn chilling_touch_l10r_l15l_scepter_evasion_dispel_and_bkb() {
    let (mut s, [aa, sven, wr, bkb_axe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(15)
            .skills(&[(Ab::CHILLING_TOUCH, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(1050) // outside 675+150+48=873, inside 675+450+48=1173 with L10R!
            .item(ItemId::HEART),
        Seat::dire(HeroId::WINDRUNNER)
            .offset(500, -140)
            .level(7)
            .skills(&[(Ab::WINDRUN, 4)])
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(500, 140)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L10R (+300 range -> 1125) + L15L (+65 dmg -> 225 Magical): hits Sven at 1050u without moving!
    s.hero(aa)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    let m0 = s.checkpoint();
    s.hero(aa)
        .cast_on(Ab::CHILLING_TOUCH, sven)
        .until_hit_on(sven);
    s.hero(aa).hold();
    s.observe(aa).pos.assert_eq(ARENA_WEST);
    s.observe(aa)
        .ability(Ab::CHILLING_TOUCH)
        .cooldown
        .assert_in(Interval::data(
            "R4 Chilling Touch 2.5s CD",
            1.5.s()..=2.5.s(),
        ));
    s.observe(sven)
        .has_effect(Ef::CHILLING_TOUCH_SLOW)
        .assert_true();
    s.observe_damage_since(m0, sven)
        .by_ability(Ab::CHILLING_TOUCH)
        .assert_in(Interval::data(
            "R4 + L15L Chilling Touch Magical bonus (225 * 0.73 = 164.25)",
            162..=167,
        ));
    // Basic dispel clears Chilling Touch slow immediately!
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::CHILLING_TOUCH_SLOW)
        .assert_false();

    // Windrun (100% evasion): missed Chilling Touch deals 0 bonus damage and applies no slow!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(aa).refresh_hero(true, true);
    let m_wr = s.checkpoint();
    s.hero(aa).cast_on(Ab::CHILLING_TOUCH, wr);
    s.advance(1.2.s());
    s.hero(aa).hold();
    s.observe_damage_since(m_wr, wr)
        .by_ability(Ab::CHILLING_TOUCH)
        .assert_eq(0);
    s.observe(wr)
        .has_effect(Ef::CHILLING_TOUCH_SLOW)
        .assert_false();

    // Scepter removes CD (0s) + BKB target takes 60%-MR reduced Magical bonus (225 * 0.291 = 65.5)!
    s.hero(aa).scepter().refresh_hero(true, true);
    s.hero(bkb_axe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(aa)
        .cast_on(Ab::CHILLING_TOUCH, bkb_axe)
        .until_hit_on(bkb_axe);
    s.hero(aa).hold();
    s.observe(aa)
        .ability(Ab::CHILLING_TOUCH)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe_damage_since(m_bkb, bkb_axe)
        .by_ability(Ab::CHILLING_TOUCH)
        .assert_in(Interval::data(
            "Chilling Touch R4+L15L on BKB Axe (225 * 0.291 = 65.5)",
            63..=68,
        ));
}

#[test]
fn chilling_touch_autocast_range_tracking_and_soul_ring_mana_first() {
    let (mut s, [aa, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(15)
            .skills(&[(Ab::CHILLING_TOUCH, 4)])
            .item("item_soul_ring"),
        Seat::dire(HeroId::SVEN).east(780).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(aa).max_mana.assert_eq(867);
    s.hero(aa).toggle_auto(Ab::CHILLING_TOUCH);
    s.hero(aa).use_item("item_soul_ring").until_cast();
    s.advance(100.ms());
    s.observe(aa).mana.assert_eq(867 + 170);

    // Issue attack at 780u, wait 0.55s for attack launch, then hold before CD drops range to 675!
    s.hero(aa).attack(sven);
    s.advance(0.55.s());
    s.hero(aa).hold();
    s.observe(aa).pos.assert_eq(ARENA_WEST);
    s.advance(0.8.s());
    s.observe(sven)
        .has_effect(Ef::CHILLING_TOUCH_SLOW)
        .assert_true();

    // While on CD, range drops to 675 (+48=723 < 780): issuing attack makes AA walk east!
    s.hero(aa).attack(sven);
    s.advance(0.6.s());
    s.hero(aa).hold();
    s.observe(aa).pos.assert_outside(ARENA_WEST, fx(30));

    // After Soul Ring expires (10.5s), AA returns to full 867 max_mana (30 mana came from Soul Ring)!
    s.advance(10.5.s());
    s.observe(aa).mana.assert_eq(867);
}

#[test]
fn ice_blast_rank_sweep_cd_impact_and_ally_shatter_credit() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana: 175, CD: 50 / 45 / 40s, Impact: 200 / 300 / 400 Magical (on 27% MR Sven: 146 / 219 / 292),
    // DPS: 12 / 24 / 36 Magical, kill_pct: 12 / 13 / 14%.
    // Plus: when an ally damages a Frostbitten enemy below kill_pct, the enemy shatters immediately
    // and the ally gains kill XP!
    let (mut s, [aa, ally, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION).level(18),
        Seat::rad(HeroId::LION).offset(500, 120).level(6),
        Seat::dire(HeroId::SVEN)
            .east(600)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    for (cd_s, raw_impact, dur_s) in [(50u64, 200, 11u64), (45, 300, 12), (40, 400, 0)] {
        s.hero(aa).learn(Ab::ICE_BLAST, 1).refresh_hero(true, true);
        s.hero(sven).refresh_hero(true, true);
        s.hero(aa).set_vitals(None, Some(300));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(aa)
            .cast_on(Ab::ICE_BLAST, arena_east(600))
            .until_cast();
        s.observe(aa)
            .mana
            .assert_in(Interval::data("Ice Blast 175 mana", 124..=129));
        s.observe(aa)
            .ability(Ab::ICE_BLAST)
            .cooldown
            .assert_in(Interval::data(
                "Ice Blast CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.advance(0.4.s());
        s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
        s.advance(1.0.s()); // hail arrives at 600/750 = 0.8s (before 1s DoT tick at 1.8s!)
        let net = (raw_impact * 73) / 100;
        s.observe_damage_since(m, sven)
            .by_ability(Ab::ICE_BLAST)
            .assert_in(Interval::data(
                "Ice Blast impact damage",
                (net - 3)..=(net + 4),
            ));
        if dur_s > 0 {
            s.advance(Duration::from_secs(dur_s));
        }
    }

    // Ally (Lion) deals Pure damage pushing Frostbitten Sven (~2000 / 2280) to 260 HP (11.4% < 14%)!
    // Sven shatters immediately and Lion gains hero-kill XP!
    let xp_before = s.observe(ally).xp;
    s.hero(ally).hit(sven, 1740, DamageKind::Pure);
    s.advance(0.3.s());
    s.observe(sven).alive.assert_false();
    // Hero-kill XP for the killing blow on L1 Sven: live 51, dotaoss 50. The Lua oracle widens XP
    // windows by 2 either way, so it cannot tell the two apart and the 1-XP gap stays unpinned.
    (s.observe(ally).xp - xp_before).assert_in(Interval::data(
        "L1 hero kill XP awarded to the killer (dotaoss 50 / live 51)",
        50..=51,
    ));
}

#[test]
fn ice_blast_release_while_silenced_path_bkb_antiheal_undispellable_and_l25l_shatter() {
    let (mut s, [aa, path_bkb_foe, blast_foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(25)
            .skills(&[(Ab::ICE_BLAST, 3)]),
        Seat::dire(HeroId::SVEN)
            .east(450)
            .item("item_black_king_bar")
            .item("item_cheese")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(950).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(aa)
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>()); // L20R +4s dur (16s), L25L +4% shatter (18%)
    s.advance(100.ms());

    s.hero(path_bkb_foe)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(path_bkb_foe).set_vitals(Some(600), None);
    s.advance(100.ms());

    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(950))
        .until_cast();
    s.hero(aa)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.advance(0.63.s());
    s.observe(aa).silenced.assert_true();
    // Release works while Silenced (`IGNORE_SILENCE`)!
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();

    s.advance(1.6.s());
    s.observe(path_bkb_foe)
        .has_effect(Ef::ICE_BLAST)
        .assert_true();
    s.observe(blast_foe).has_effect(Ef::ICE_BLAST).assert_true();

    // Anti-heal through BKB: Cheese heals 0 HP!
    let hp_pre_cheese = s.observe(path_bkb_foe).hp;
    s.hero(path_bkb_foe).use_item("item_cheese").until_cast();
    s.advance(100.ms());
    (s.observe(path_bkb_foe).hp - hp_pre_cheese).assert_in(Interval::data(
        "Ice Blast blocks Cheese heal through BKB",
        -30..=0,
    ));

    // Strong dispel does NOT remove Ice Blast!
    s.hero(blast_foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(blast_foe).has_effect(Ef::ICE_BLAST).assert_true();

    // L25L 18% shatter threshold (bare R3 = 14% = 210 HP, L25L = 18% = 270 HP):
    // Natural Pure damage drops Pudge (~1190 / 1480) to ~230 HP (15.5%: >14% bare, <18% L25L) -> shatters!
    s.hero(aa).hit(blast_foe, 960, DamageKind::Pure);
    s.advance(0.3.s());
    s.observe(blast_foe).alive.assert_false();
}

#[test]
fn ice_blast_l20r_16s_duration_timeline() {
    let (mut s, [aa, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(20)
            .skills(&[(Ab::ICE_BLAST, 3)]),
        Seat::dire(HeroId::SVEN)
            .east(600)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(aa).talent(TalentSlot::of::<5>()); // L20R +4s dur -> 16s!
    s.advance(100.ms());

    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(600))
        .until_cast();
    s.advance(0.4.s());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.advance(1.1.s());
    s.observe(sven).has_effect(Ef::ICE_BLAST).assert_true();

    // Still active at +14.5s (>12s bare R3!), expired by +17.0s!
    s.advance(14.0.s());
    s.observe(sven).has_effect(Ef::ICE_BLAST).assert_true();
    s.advance(2.5.s());
    s.observe(sven).has_effect(Ef::ICE_BLAST).assert_false();
}

#[test]
fn ice_blast_shard_stun_learned_path_bkb_and_aa_death_mid_hail() {
    let (mut s, [aa, path_foe, blast_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .skills(&[(Ab::COLD_FEET, 4), (Ab::ICE_BLAST, 3)])
            .shard(),
        Seat::dire(HeroId::AXE).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(750, -80)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(750, 80)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(750))
        .until_cast();
    s.advance(0.5.s());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.hero(aa).suicide();
    s.advance(1.3.s());
    s.observe(blast_foe).has_effect(Ef::ICE_BLAST).assert_true();
    s.observe(blast_foe)
        .has_effect(Ef::COLD_FEET_FREEZE)
        .assert_true();
    s.observe(blast_foe).stunned.assert_true();
    // Path target gets Ice Blast but NOT Shard Cold Feet stun!
    s.observe(path_foe).has_effect(Ef::ICE_BLAST).assert_true();
    s.observe(path_foe).stunned.assert_false();
    // BKB explosion target gets Ice Blast but NOT Shard Cold Feet stun!
    s.observe(bkb_foe).has_effect(Ef::ICE_BLAST).assert_true();
    s.observe(bkb_foe).stunned.assert_false();
    // 50% of 3.0s = 1.5s stun: unstunned by +1.6s!
    s.advance(1.6.s());
    s.observe(blast_foe).stunned.assert_false();
}

#[test]
fn ice_blast_shard_unlearned_cold_feet_does_not_stun() {
    let (mut s, [aa, naga]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .skills(&[(Ab::ICE_BLAST, 3)]) // Cold Feet level 0!
            .shard(),
        Seat::dire(HeroId::NAGA_SIREN).east(750).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(750))
        .until_cast();
    s.advance(0.5.s());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.advance(1.3.s());

    s.observe(naga).has_effect(Ef::ICE_BLAST).assert_true();
    s.observe(naga).stunned.assert_false();
}

#[test]
fn ice_blast_shatter_spares_shallow_grave_and_battle_trance_triggers_aegis() {
    let (mut s, [aa, dazzle, grave_foe, troll, aegis_foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .skills(&[(Ab::ICE_BLAST, 3)]),
        Seat::dire(HeroId::DAZZLE)
            .offset(550, -220)
            .level(7)
            .skills(&[(Ab::SHALLOW_GRAVE, 4)]),
        Seat::dire(HeroId::SVEN)
            .offset(550, -100)
            .item(ItemId::HEART),
        Seat::dire(HeroId::TROLL_WARLORD)
            .offset(550, 20)
            .level(18)
            .skills(&[(Ab::BATTLE_TRANCE, 3)])
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(550, 140)
            .item("item_aegis")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(550))
        .until_cast();
    s.advance(0.36.s());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.advance(0.3.s());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, grave_foe)
        .until_cast();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.hero(aa).hit(grave_foe, 1400, DamageKind::Pure);
    s.hero(aa).hit(troll, 1800, DamageKind::Pure);
    s.hero(aa).hit(aegis_foe, 1360, DamageKind::Pure);
    s.advance(0.8.s());

    s.observe(grave_foe).alive.assert_true();
    s.observe(troll).alive.assert_true();
    s.observe(aegis_foe).alive.assert_false();
    s.advance(5.5.s());
    s.observe(aegis_foe).alive.assert_true();
}

#[test]
fn ice_blast_does_not_apply_frostbite_to_illusions() {
    // Live Dota 7029: Ice Blast deals explosion impact damage to illusions, but NEVER applies
    // `modifier_ice_blast` (Frostbitten) to illusions on either flight path or explosion (illusions
    // keep regenerating HP and take 0 Frostbitten DoT).
    let (mut s, [aa, naga]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .skills(&[(Ab::ICE_BLAST, 3)]),
        Seat::dire(HeroId::NAGA_SIREN)
            .east(750)
            .level(18)
            .skills(&[(Ab::MIRROR_IMAGE, 1)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(500.ms());
    let path_illu = s.illusion(naga, 0);
    s.unit(path_illu).at(arena_east(350)).hold();
    s.advance(100.ms());

    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(750))
        .until_cast();
    s.advance(0.5.s());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.advance(1.3.s());

    // Control: real Naga hero gets Frostbitten!
    s.observe(naga).has_effect(Ef::ICE_BLAST).assert_true();
    // Live Dota 7029: illusion along flight path does NOT get `modifier_ice_blast` (`false`).
    s.observe_unit(path_illu)
        .has_effect(Ef::ICE_BLAST)
        .assert_false();
}

fn ice_blast_lands(s: &mut TestServer, apparition: SeatHandle, victim: SeatHandle) {
    s.hero(apparition)
        .cast_on(Ab::ICE_BLAST, arena_east(700))
        .until_cast();
    s.advance(500.ms());
    s.hero(apparition)
        .cast(Ab::ICE_BLAST_RELEASE)
        .until_effect(victim, Ef::ICE_BLAST);
    s.advance(1.s());
}

#[test]
#[ignore = "pv3 RED: Ice Blast leaves its frostbite on creeps"]
fn ice_blast_leaves_no_frostbite_on_a_creep() {
    let (mut s, [apparition, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(20)
            .learn(Ab::ICE_BLAST, 3),
        Seat::dire(HeroId::AXE).level(20).east(700),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(apparition, Team::Dire, arena_offset(700, 120));
    let mark = s.checkpoint();
    ice_blast_lands(&mut s, apparition, foe);
    s.observe_damage_since(mark, creep)
        .by_ability(Ab::ICE_BLAST)
        .assert_gt(0);
    s.observe(creep).has_effect(Ef::ICE_BLAST).assert_false();
}

#[test]
#[ignore = "pv3 RED: health grows with its maximum under Ice Blast"]
fn ice_blast_keeps_health_as_it_is_when_its_maximum_rises() {
    let (mut s, [apparition, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(20)
            .learn(Ab::ICE_BLAST, 1),
        Seat::dire(HeroId::AXE).level(20).east(700),
    ])
    .passive()
    .build();
    ice_blast_lands(&mut s, apparition, foe);
    s.set_hp(foe, 1000);
    s.hero(foe).item("item_reaver");
    s.advance(100.ms());
    s.observe(foe).max_hp.assert_gt(2200);
    s.observe(foe).hp.assert_le(1000);
}

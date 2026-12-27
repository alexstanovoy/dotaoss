//! Comprehensive parity scenarios for Book of the Dead (`item_demonicon`, Tier 4 neutral
//! artifact, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 4 (`50:00`, craft cost `14` / recraft `6`
//! Madstone, `pool_d`), `IMMEDIATE | NO_TARGET`, `75 s` CD, `0` mana, `bonus_strength = 0`,
//! `bonus_intellect = 0`, `summon_duration = 65` (`apply_curio_bonus = 1`).
//! Spawns 2 Demonic Warriors (`npc_dota_necronomicon_warrior_3`, `1600 HP`, Mana Break 50 mana /
//! 50% physical bonus, Last Will `800` Magical, `1000 u` True Sight) and 2 Demonic Archers
//! (`npc_dota_necronomicon_archer_3`, `1300 HP`, `+9%` MS aura non-stacking, Purge active).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_core::NECRONOMICON_ARCHER_PURGE;
use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn demonicon_zero_passive_stats_spawns_4_archer_9pct_aura_recast_kills_old_and_65s_expiry() {
    // L1 Lion (max_hp 560, max_mana 303, base MS 290) + Demonicon + Vampiric L1 (0 HP/mana/MS).
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            4,
            "item_demonicon",
            Some(item("item_enhancement_vampiric")),
        ),
        Seat::dire(HeroId::TIDEHUNTER).east(2200),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(lion, Team::Radiant, arena_east(120));
    s.advance(100.ms());

    // bonus_strength = 0, bonus_intellect = 0: L1 Lion keeps exact base 560 HP and 303 mana.
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(creep).move_speed.assert_eq(fx(325));

    // Cast Demonicon: 75 s CD, spawns 2 Warriors (1600 HP) + 2 Archers (1300 HP).
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion)
        .item("item_demonicon")
        .cooldown
        .assert_in(Interval::data("75 s Demonicon CD", 74.4.s()..=75.1.s()));

    let w0 = s.summoned_by_template(lion, "npc_dota_necronomicon_warrior_3", 0);
    let w1 = s.summoned_by_template(lion, "npc_dota_necronomicon_warrior_3", 1);
    let a0 = s.summoned_by_template(lion, "npc_dota_necronomicon_archer_3", 0);
    let a1 = s.summoned_by_template(lion, "npc_dota_necronomicon_archer_3", 1);
    s.observe(w0).max_hp.assert_eq(1600);
    s.observe(w1).max_hp.assert_eq(1600);
    s.observe(a0).max_hp.assert_eq(1300);
    s.observe(a1).max_hp.assert_eq(1300);

    // Two Demonic Archers apply a SINGLE non-stacking +9% MS aura (290 * 1.09 = 316.1; 325 * 1.09 = 354.25).
    s.advance(500.ms());
    s.observe(lion).move_speed.assert_in(Interval::data(
        "Lion +9% single Archer aura (316.1)",
        fx(315)..=fx(317),
    ));
    s.observe(creep).move_speed.assert_in(Interval::data(
        "Creep +9% single Archer aura (354.25)",
        fx(353)..=fx(355),
    ));

    // Recasting Demonicon kills previous 4 summons and spawns 4 fresh ones!
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_neutral().until_cast();
    s.advance(200.ms());
    s.observe(w0).alive.assert_false();
    s.observe(a0).alive.assert_false();
    let w_new = s.summoned_by_template(lion, "npc_dota_necronomicon_warrior_3", 0);
    let a_new = s.summoned_by_template(lion, "npc_dota_necronomicon_archer_3", 0);
    s.observe(w_new).alive.assert_true();
    s.observe(a_new).alive.assert_true();

    // 65 s summon_duration: alive at 30 s and 62 s, dead at 67 s!
    s.advance(30.s());
    s.observe(w_new).alive.assert_true();
    s.observe(a_new).alive.assert_true();
    s.advance(32.s());
    s.observe(w_new).alive.assert_true();
    s.observe(a_new).alive.assert_true();
    s.advance(5.s());
    s.observe(w_new).alive.assert_false();
    s.observe(a_new).alive.assert_false();
}

#[test]
fn demonicon_warrior_mana_break_last_will_archer_purge_bkb_silence_break_and_mute() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(6).neutral(
            4,
            "item_demonicon",
            Some(item("item_enhancement_vampiric")),
        ),
        Seat::dire(HeroId::LION).east(260).level(10).items([
            "item_shivas_guard",
            "item_black_king_bar",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();

    // Silence & Break do NOT block Demonicon cast.
    s.hero(sven)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(sven).use_neutral().until_cast();

    let w0 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 0);
    let w1 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 1);
    let a0 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 0);
    let a1 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 1);
    s.unit(w0).stop();
    s.unit(w1).stop();
    s.unit(a0).stop();
    s.unit(a1).stop();
    s.advance(100.ms());

    // 1) Warrior Mana Break: burns 50 mana on landed attack!
    s.hero(foe).set_vitals(None, Some(300));
    s.unit(w0).attack(foe).until_hit().stop();
    s.advance(100.ms());
    s.observe(foe)
        .mana
        .assert_in(Interval::data("300 - 50 Warrior Mana Break", 249..=253));

    // 2) Archer Purge slows enemy hero (L10 Lion base MS 290 -> 100% initial slow -> 100 MS floor).
    s.observe(foe).move_speed.assert_eq(fx(290));
    s.unit(a0)
        .cast_on(NECRONOMICON_ARCHER_PURGE, foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Archer Purge slows Lion to 100 MS floor",
        fx(100)..=fx(115),
    ));

    // 3) Warrior Last Will: isolate w0 beside foe (far from w1/a0/a1 so no stray summon hits),
    //    kill w0 with Shiva's Arctic Blast -> enemy hero takes 800 Magical (~31.3% MR -> 550)!
    s.unit(w0).at(arena_east(1200)).set_vitals(Some(50), None);
    s.hero(foe).at(arena_east(1250)).set_vitals(None, Some(500));
    s.advance(100.ms());
    let m_lw = s.checkpoint();
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m_lw, foe).assert_in(Interval::data(
        "Warrior Last Will 800 Magical (~31.3% MR -> 550)",
        540..=565,
    ));

    // 4) BKB blocks Warrior Mana Break (0 mana burned)! Set mana AFTER BKB (BKB costs 50 mana).
    s.hero(foe)
        .at(arena_east(260))
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(foe).set_vitals(None, Some(300));
    s.unit(w1).attack(foe).until_hit().stop();
    s.advance(100.ms());
    s.observe(foe)
        .mana
        .assert_in(Interval::data("BKB blocks Warrior Mana Break", 298..=305));

    // 5) Mute blocks Demonicon cast (put rejected check last).
    s.advance(3.2.s());
    s.hero(sven).refresh_hero(true, true).mute(3.s());
    s.hero(sven)
        .try_use_item("item_demonicon")
        .expect_any_rejected();
}

#[test]
fn demonicon_ordered_mid_tp_scroll_does_not_cancel_tp() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(4, "item_demonicon", Some(item("item_enhancement_vampiric")))
            .items(["item_tpscroll", "item_ancient_janggo"]),
        Seat::dire(HeroId::TIDEHUNTER).east(2200),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    // Control: an IGNORE_CHANNEL item ordered mid-channel goes off at once in both engines.
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(lion).use_neutral();
    s.advance(200.ms());
    // Live 7029 holds the order behind the channel: nothing has gone off yet...
    s.observe(lion)
        .item("item_demonicon")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.3.s());
    // ...the TP lands at the fountain...
    s.observe(lion).pos.assert_within(
        fountain,
        Interval::data("TP Scroll completes to Radiant Fountain", fx(0)..=fx(900)),
    );
    // ...and the held order goes off right after the landing.
    s.observe(lion)
        .item("item_demonicon")
        .cooldown
        .assert_in(Interval::data(
            "held order fires as the TP lands, 0.6..=1.0 s before this read (live 74.2)",
            74.0.s()..=74.4.s(),
        ));
}

#[test]
fn demonicon_warriors_mana_break_stops_under_break() {
    // Live Dota 7029: a Demonic Warrior burns 50 mana a hit, and none while broken.
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::LION).east(260).level(10),
    ])
    .passive()
    .build();
    s.hero(sven).use_neutral().until_cast();
    let [warrior, other] =
        [0, 1].map(|nth| s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", nth));
    // The other one joins in of itself on live Dota.
    for each in [warrior, other] {
        s.unit(each).stop();
        s.break_passives(each, 5.s());
    }
    s.advance(100.ms());
    s.hero(foe).set_vitals(None, Some(300));
    s.unit(warrior).attack(foe).until_hit().stop();
    s.advance(100.ms());
    s.observe(foe)
        .mana
        .assert_in(Interval::data("no mana burned under Break", 299..=304));
}

#[test]
#[ignore = "pv3 RED: the Purge of a Demonic Archer lasts 5 s, a Satyr's, where Dota gives it 4 (live: 290; dotaoss: 197.2)"]
fn demonicon_archer_purge_lasts_four_seconds() {
    // Stock `necronomicon_archer_purge`: purge_rate 5, duration 4. Live
    // `modifier_necronomicon_archer_purge` ends 4.0 s after the cast, and the slow with it.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::LION)
            .east(500)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.hero(lion).use_neutral().until_cast();
    for (index, away) in [(0, 2200), (1, 2000)] {
        let warrior = s.summoned_by_template(lion, "npc_dota_necronomicon_warrior_3", index);
        s.unit(warrior).at(arena_east(away)).hold();
    }
    let archer = s.summoned_by_template(lion, "npc_dota_necronomicon_archer_3", 0);
    s.unit(archer)
        .cast_on(NECRONOMICON_ARCHER_PURGE, foe)
        .until_cast();
    // Control: it slows to the floor of 100, in both engines.
    s.advance(200.ms());
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.advance(4.s());
    s.observe(foe).move_speed.assert_eq(fx(290));
}

#[test]
#[ignore = "pv3 RED: the aura of the Demonic Archers adds 20 attack speed that Dota's has not (live: 339; dotaoss: 389)"]
fn demonicon_archer_aura_adds_no_attack_speed() {
    // Stock `necronomicon_archer_aoe` at the third level: 9 % movement speed and nothing else.
    // Live a level 1 Sven swings on at 116 attack speed, once in 1.47 s; in dotaoss at 136, once
    // in 1.25 s.
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::LION)
            .east(130)
            .items(["item_heart", "item_heart"]),
    ])
    .no_auto_attack()
    .build();
    // From one blow on, 9.4 s hold six more at 116 attack speed and seven at 136.
    let blows_in_nine_seconds = |s: &mut TestServer| {
        s.hero(sven).attack(foe).until_hit_on(foe);
        let first = s.checkpoint();
        s.advance(9400.ms());
        let dealt = s.observe_damage_since(first, foe).total();
        s.hero(sven).stop();
        dealt
    };
    let six_blows = || Interval::data("six of 63..=65 through 2.5 armor", 325..=342);
    // Control: without the archers.
    blows_in_nine_seconds(&mut s).assert_in(six_blows());

    s.hero(sven).use_neutral().until_cast();
    for (index, away) in [(0, 2200), (1, 2000)] {
        let warrior = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", index);
        s.unit(warrior).at(arena_east(away)).hold();
    }
    for (index, aside) in [(0, 700), (1, 900)] {
        let archer = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", index);
        s.unit(archer).at(arena_offset(0, aside)).hold();
    }
    s.advance(500.ms());
    // Control: he stands in their aura.
    s.observe(sven)
        .move_speed
        .assert_in(Interval::data("440 and 9 %", fx(479)..=fx(480)));
    blows_in_nine_seconds(&mut s).assert_in(six_blows());
}

/// Live Dota 7029: Demonic Warrior's Last Will (800 Magical) still damages a debuff-immune (BKB)
/// killer, reduced by BKB's 60% magic resistance (~229 on L10 Lion with 28.6% base MR).
#[test]
#[ignore = "pv3 RED: Demonic Warrior Last Will skips debuff-immune killers in fight.rs (live act 220 Magical through BKB; dotaoss SOFT 0)"]
fn demonicon_warrior_last_will_damages_bkb_killer() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::LION).east(250).level(10).items([
            "item_black_king_bar",
            "item_shivas_guard",
            "item_heart",
        ]),
    ])
    .passive()
    .build();

    s.hero(sven).use_neutral().until_cast();
    let w0 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 0);
    let w1 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 1);
    let a0 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 0);
    let a1 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 1);
    s.unit(w0).at(arena_offset(1200, -250)).hold();
    s.unit(w1).at(arena_offset(1200, 0)).hold();
    s.unit(a0).at(arena_offset(1200, 250)).hold();
    s.unit(a1).at(arena_offset(1050, 250)).hold();

    // Control: non-BKB kill of w0 via Shiva's Arctic Blast deals 800 Magical (~540 on L10 Lion).
    s.hero(foe).at(arena_east(400)).hold();
    s.unit(w0)
        .at(arena_east(250))
        .hold()
        .set_vitals(Some(50), None);
    s.advance(100.ms());
    let m_ctrl = s.checkpoint();
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_ctrl, foe)
        .total()
        .assert_in(Interval::data(
            "Control: non-BKB Last Will (~540)",
            525..=565,
        ));

    // BKB active on killer: killing w1 STILL deals 800 * (1 - MR) * 0.40 (~216..230), NOT 0!
    s.hero(foe).refresh_hero(true, true);
    s.unit(w1)
        .at(arena_east(250))
        .hold()
        .set_vitals(Some(50), None);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(foe).debuff_immune.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_bkb, foe)
        .total()
        .assert_in(Interval::data(
            "Last Will damages BKB killer for 800 * (1 - MR) * 0.40 (~216..230)",
            205..=240,
        ));
}

/// Live Dota 7029: Demonic Warrior carries `creep_irresolute` (`-25%` damage vs heroes, `100%` vs
/// creeps). Against a 0-mana hero (no Mana Break bonus), its attack damage is reduced by 25%.
#[test]
fn demonicon_warrior_irresolute_reduces_hero_attack_damage_by_25_percent() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(sven, Team::Dire, arena_offset(200, 180));
    s.unit(creep).hold();
    s.hero(sven).use_neutral().until_cast();
    let w0 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 0);
    let w1 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 1);
    let a0 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 0);
    let a1 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 1);
    s.unit(w1).at(arena_offset(1200, -250)).hold();
    s.unit(a0).at(arena_offset(1200, 0)).hold();
    s.unit(a1).at(arena_offset(1200, 250)).hold();
    s.unit(w0).at(arena_east(120)).hold();
    s.advance(100.ms());

    // Control: Warrior vs 2-armor melee creep deals full 100% (~126..142 * 0.8929 = 112..135).
    let m_creep = s.checkpoint();
    s.unit(w0).attack(creep).until_hit_on(creep);
    s.unit(w0).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_creep, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Control: Warrior deals 100% attack damage vs 2-armor creep (~115..138)",
            110..=142,
        ));

    // Warrior vs 0-mana L1 Lion (3.0 armor -> 0.8475 mult): with creep_irresolute (-25%),
    // deals 75% (~81..96), NOT 100% (~108..128)!
    s.hero(foe).set_vitals(None, Some(0));
    s.advance(100.ms());
    let m_hero = s.checkpoint();
    s.unit(w0).attack(foe).until_hit_on(foe);
    s.unit(w0).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_hero, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Warrior creep_irresolute deals 75% attack damage to hero (~81..96)",
            78..=98,
        ));
}

/// Live Dota 7029: Demonic Archer carries `creep_piercing` (`-50%` damage vs heroes, `+50%` vs
/// lane creeps).
#[test]
fn demonicon_archer_piercing_deals_50_percent_to_heroes_and_150_percent_to_creeps() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(sven, Team::Dire, arena_offset(300, 180));
    s.unit(creep).hold();
    s.hero(sven).use_neutral().until_cast();
    let w0 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 0);
    let w1 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 1);
    let a0 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 0);
    let a1 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 1);
    s.unit(w0).at(arena_offset(1200, -250)).hold();
    s.unit(w1).at(arena_offset(1200, 0)).hold();
    s.unit(a1).at(arena_offset(1200, 250)).hold();
    s.unit(a0).at(arena_east(100)).hold();
    s.advance(100.ms());

    // Archer vs 2-armor melee creep: 150% piercing damage (~165..185, NOT ~110..125).
    let m_creep = s.checkpoint();
    s.unit(a0).attack(creep).until_hit_on(creep);
    s.unit(a0).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_creep, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Archer creep_piercing deals 150% damage to 2-armor creep (~165..190)",
            160..=195,
        ));

    // Archer vs L1 Lion (3.0 armor -> 0.8475 mult): 50% piercing damage (~53..62, NOT ~106..124).
    let m_hero = s.checkpoint();
    s.unit(a0).attack(foe).until_hit_on(foe);
    s.unit(a0).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_hero, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Archer creep_piercing deals 50% damage to hero (~53..62)",
            50..=66,
        ));
}

/// Live Dota 7029: Break disables Warrior Last Will, and Demonic Archer Purge basic-dispels enemy
/// buffs (Windrun) without rooting lane creeps.
#[test]
fn demonicon_warrior_last_will_stops_under_break_and_archer_purge_dispels_without_rooting_creeps() {
    let (mut s, [sven, foe, wr]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(10)
            .items(["item_shivas_guard", "item_heart"]),
        Seat::dire(HeroId::WINDRUNNER)
            .offset(300, 150)
            .level(6)
            .learn(Ab::WINDRUN, 1),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(sven, Team::Dire, arena_offset(300, -150));
    s.unit(creep).hold();
    s.hero(sven).use_neutral().until_cast();
    let w0 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 0);
    let w1 = s.summoned_by_template(sven, "npc_dota_necronomicon_warrior_3", 1);
    let a0 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 0);
    let a1 = s.summoned_by_template(sven, "npc_dota_necronomicon_archer_3", 1);
    s.unit(w1).at(arena_offset(1200, -250)).hold();
    s.unit(a1).at(arena_offset(1200, 250)).hold();
    s.unit(w0).at(arena_east(180)).hold();
    s.unit(a0).at(arena_east(100)).hold();
    s.advance(100.ms());

    // 1. Broken Warrior killed by Shiva's Arctic Blast deals 0 Last Will damage.
    s.unit(w0).set_vitals(Some(50), None);
    s.break_passives(w0, 4.s());
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_brk, foe).total().assert_eq(0);

    // 2. Archer Purge basic-dispels enemy Windrun.
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.advance(100.ms());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_true();
    s.unit(a0)
        .cast_on(NECRONOMICON_ARCHER_PURGE, wr)
        .until_cast();
    s.advance(150.ms());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_false();

    // 3. Archer Purge slows a lane creep without rooting it.
    s.unit(a0).at(arena_offset(1200, 0)).hold();
    s.unit(a1).at(arena_offset(100, -150)).hold();
    s.advance(100.ms());
    s.unit(a1)
        .cast_on(NECRONOMICON_ARCHER_PURGE, creep)
        .until_cast();
    s.advance(150.ms());
    s.observe(creep).rooted.assert_false();
    s.observe(creep).move_speed.assert_eq(fx(100));
}

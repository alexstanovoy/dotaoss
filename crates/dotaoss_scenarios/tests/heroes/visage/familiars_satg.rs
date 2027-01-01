//! Visage Innate (`visage_silent_as_the_grave` + Scepter) and R (`visage_summon_familiars`):
//! Silent as the Grave CD scaling (45.5 - 0.5*lvl), active bonus damage, Scepter
//! invisibility independence, undispellable; Summon Familiars rank sweep (HP/armor/dmg/CD),
//! L25L (+1 Familiar), L20L (-1 armor/hit stacking & Basic dispel), recast replacement,
//! Familiar Stone Form ranks & HP regen, independent CDs, silence/invis casting, Recall (4s),
//! death persistence, and Ancient flags.

use super::{pudge_foe, sven_foe, vis_hero};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};
use std::time::Duration;

/// Innate Silent as the Grave: 50 mana, CD = 45.5 - 0.5*lvl (45.0s at L1, 36.5s at L18, 33.0s at L25),
/// +12% MS without Scepter (no invis), breaking on attack grants +10% bonus damage for 2s on Visage
/// & Familiars, undispellable by Basic dispel; Scepter adds +12% MS (total +24%), Invisibility,
/// +20% bonus damage for 4s, and Familiar breaking its invis does NOT break Visage's invis.
#[test]
fn silent_as_the_grave_cd_scaling_bonus_damage_undispellable_and_scepter() {
    let (mut s, [vis, sven]) = TestServer::arena([
        vis_hero().level(1),
        sven_foe(550).level(1).item("item_heart"),
    ])
    .build();

    // L1 CD = 45.5 - 0.5*1 = 45.0s; +12% MS (285 * 1.12 = 319.2); NOT invisible.
    s.hero(vis).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
    s.observe(vis)
        .ability(Ab::SILENT_AS_THE_GRAVE)
        .cooldown
        .assert_in(Interval::data("L1 SatG 45.0s CD", 44.6.s()..=45.1.s()));
    s.observe(vis)
        .has_effect(Ef::SILENT_AS_THE_GRAVE)
        .assert_true();
    s.observe(vis).invisible.assert_false();
    s.observe(vis).move_speed.assert_in(Interval::data(
        "SatG +12% MS (319.2)",
        Fixed::from_int(318)..=Fixed::from_int(320),
    ));

    // Undispellable by Basic dispel.
    s.dispel(vis, false, true);
    s.advance(100.ms());
    s.observe(vis)
        .has_effect(Ef::SILENT_AS_THE_GRAVE)
        .assert_true();

    // L18 CD = 45.5 - 0.5*18 = 36.5s; attack breaks SatG on Visage and grants +10% dmg for 2s
    // to Visage and Familiars while Familiars retain SatG flight.
    s.hero(vis)
        .level(18)
        .learn(Ab::SUMMON_FAMILIARS, 3)
        .refresh_hero(true, true);
    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fam1 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 0);
    s.unit(fam1).at(arena_east(-150)).hold();
    s.advance(100.ms());

    s.hero(vis).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
    s.observe(vis)
        .ability(Ab::SILENT_AS_THE_GRAVE)
        .cooldown
        .assert_in(Interval::data("L18 SatG 36.5s CD", 36.1.s()..=36.6.s()));
    s.observe(fam1)
        .has_effect(Ef::SILENT_AS_THE_GRAVE)
        .assert_true();

    // Break Visage's SatG by attacking Sven.
    s.hero(vis).attack(sven).until_hit_on(sven);
    s.hero(vis).hold();
    s.observe(vis)
        .has_effect(Ef::SILENT_AS_THE_GRAVE)
        .assert_false();
    s.observe(vis)
        .has_effect(Ef::SILENT_AS_THE_GRAVE_BONUS)
        .assert_true();
    s.observe(fam1)
        .has_effect(Ef::SILENT_AS_THE_GRAVE_BONUS)
        .assert_true();
    // Visage L18 base 102 + 10% = 112; Familiar R3 base 75 + 10% = 82..=83.
    s.observe(vis).attack_damage.assert_in(Interval::data(
        "L18 Visage +10% SatG bonus dmg (112)",
        111..=113,
    ));
    s.observe(fam1)
        .attack_damage
        .assert_in(Interval::data("Familiar +10% SatG bonus dmg", 82..=83));
    // Wait for 2s bonus to expire on Visage (back to L18 base 102).
    s.advance(2.3.s());
    s.observe(vis)
        .has_effect(Ef::SILENT_AS_THE_GRAVE_BONUS)
        .assert_false();
    s.observe(vis).attack_damage.assert_eq(102);

    // Scepter upgrade at L25 (CD = 33.0s) with fresh Familiars: +24% MS (285 * 1.24 = 353.4),
    // Invisibility, +20% bonus dmg for 4s (Familiar 75 * 1.20 = 90), and Familiar breaking its
    // invisibility leaves Visage invisible!
    s.hero(vis)
        .level(25)
        .scepter()
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_FAMILIARS)
        .until_cast();
    let fam2 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 0);
    s.unit(fam2).at(arena_east(-150)).hold();
    s.advance(100.ms());

    s.hero(vis)
        .refresh_hero(true, true)
        .cast(Ab::SILENT_AS_THE_GRAVE)
        .until_cast();
    s.observe(vis)
        .ability(Ab::SILENT_AS_THE_GRAVE)
        .cooldown
        .assert_in(Interval::data("L25 SatG 33.0s CD", 32.6.s()..=33.1.s()));
    s.advance(200.ms());
    s.observe(vis).invisible.assert_true();
    s.observe(fam2).invisible.assert_true();
    s.observe(vis).move_speed.assert_in(Interval::data(
        "Scepter SatG +24% MS (353.4)",
        Fixed::from_int(352)..=Fixed::from_int(355),
    ));

    // Move Familiar to Sven and attack (use until_damage_on because Dota 7029 attributes
    // Familiar attacks to `visage_summon_familiars` instead of `__attack__`):
    // Familiar loses invis & has +20% dmg (90), while Visage remains invisible!
    s.unit(fam2).at(arena_east(430));
    s.advance(100.ms());
    s.unit(fam2).attack(sven).until_damage_on(sven);
    s.unit(fam2).at(arena_east(-150)).hold();
    s.observe(fam2).invisible.assert_false();
    s.observe(vis).invisible.assert_true();
    s.observe(fam2).attack_damage.assert_eq(90);
    // Scepter bonus lasts 4s: still active at 3.2s, gone by 4.4s.
    s.advance(3.2.s());
    s.observe(fam2)
        .has_effect(Ef::SILENT_AS_THE_GRAVE_BONUS)
        .assert_true();
    s.advance(1.2.s());
    s.observe(fam2)
        .has_effect(Ef::SILENT_AS_THE_GRAVE_BONUS)
        .assert_false();
}

/// Live Dota 7029: Silent as the Grave grants its +10% (+20% with Scepter) bonus attack damage
/// immediately WHILE ACTIVE (before breaking flight/invis), and breaking starts the 2s/4s linger.
/// dotaoss: `stats::silent_as_the_grave` only grants `move_speed_pct` (0% damage while active;
/// damage is only applied on `SILENT_AS_THE_GRAVE_BONUS` after breaking).
#[test]
fn silent_as_the_grave_grants_bonus_damage_while_active() {
    let (mut s, [vis, _sven]) = TestServer::arena([vis_hero().level(1), sven_foe(600)]).build();

    // Control: L1 base attack damage is 51 and SatG grants +12% MS (319.2) in both engines.
    s.observe(vis).attack_damage.assert_eq(51);
    s.hero(vis).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
    s.observe(vis).move_speed.assert_in(Interval::data(
        "SatG +12% MS control",
        Fixed::from_int(318)..=Fixed::from_int(320),
    ));

    // Live Dota 7029: immediately grants +10% attack damage (51 -> 56) while active.
    // dotaoss: stays 51 until Visage breaks SatG.
    s.observe(vis).attack_damage.assert_eq(56);
}

/// Summon Familiars ranks 1..3 (CD 120/110/100s, Familiar HP 450/600/750, armor 2/3/4,
/// attack damage 25/50/75, MS 430), L25L (+1 Familiar -> 3), recast replaces old Familiars,
/// L20L (-1 armor/hit stacking & Basic dispel), Familiar last-hit kills creep,
/// and Familiars survive Visage's death.
#[test]
fn summon_familiars_ranks_stats_talents_recast_and_death_persistence() {
    let (mut s, [vis, sven]) = TestServer::arena([
        vis_hero().level(25),
        sven_foe(450).level(10).item("item_heart"),
    ])
    .build();

    let ranks: [(u8, &str, u64, i32, i32, i32); 3] = [
        (1, "npc_dota_visage_familiar1", 120, 450, 2, 25),
        (2, "npc_dota_visage_familiar2", 110, 600, 3, 50),
        (3, "npc_dota_visage_familiar3", 100, 750, 4, 75),
    ];

    let mut prev_fam = None;
    for (_rank, unit_name, cd_s, hp, armor, dmg) in ranks {
        s.hero(vis)
            .learn(Ab::SUMMON_FAMILIARS, 1)
            .refresh_hero(true, true)
            .cast(Ab::SUMMON_FAMILIARS)
            .until_cast();
        s.observe(vis)
            .ability(Ab::SUMMON_FAMILIARS)
            .cooldown
            .assert_in(Interval::data(
                "Summon Familiars rank CD",
                Duration::from_millis(cd_s * 1000 - 300)..=Duration::from_millis(cd_s * 1000 + 100),
            ));
        if let Some(old) = prev_fam {
            s.observe(old).alive.assert_false();
        }
        let fam0 = s.summoned(vis, Ab::SUMMON_FAMILIARS, unit_name, 0);
        let fam1 = s.summoned(vis, Ab::SUMMON_FAMILIARS, unit_name, 1);
        s.unit(fam0).hold();
        s.unit(fam1).hold();
        s.observe(fam0).max_hp.assert_eq(hp);
        s.observe(fam0).armor.assert_in(Interval::data(
            "Familiar base armor",
            Fixed::from_ratio(armor * 10 - 1, 10)..=Fixed::from_ratio(armor * 10 + 1, 10),
        ));
        s.observe(fam0).attack_damage.assert_eq(dmg);
        s.observe(fam0).move_speed.assert_eq(Fixed::from_int(430));
        s.observe(fam1).alive.assert_true();
        prev_fam = Some(fam0);
    }

    // L25L TalentSlot::of::<6>(): +1 Familiar (3 total) and recast replaces previous Familiars.
    s.hero(vis)
        .talent(TalentSlot::of::<6>())
        .talent(TalentSlot::of::<4>()) // L20L -1 armor per hit for 10s
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_FAMILIARS)
        .until_cast();
    if let Some(old) = prev_fam {
        s.observe(old).alive.assert_false();
    }
    let f0 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 0);
    let f1 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 1);
    let f2 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 2);
    s.unit(f0).at(arena_east(-300)).hold();
    s.unit(f1).at(arena_east(-350)).hold();
    s.unit(f2).at(arena_east(-400)).hold();
    s.observe(f2).alive.assert_true();

    // L20L: Familiar hit applies -1 armor (L10 Sven armor ~6.3 -> 5.3 -> 4.3 -> Basic dispel 6.3).
    // Use until_damage_on because Dota 7029 attributes Familiar attacks to `visage_summon_familiars`.
    s.observe(sven).armor.assert_in(Interval::data(
        "L10 Sven base armor ~6.3",
        Fixed::from_ratio(61, 10)..=Fixed::from_ratio(65, 10),
    ));
    s.unit(f0).at(arena_east(340));
    s.advance(100.ms());
    s.unit(f0).attack(sven).until_damage_on(sven);
    s.unit(f0).at(arena_east(-300)).hold();
    s.observe(sven).armor.assert_in(Interval::data(
        "Sven armor after 1 Familiar L20L hit (~5.3)",
        Fixed::from_ratio(51, 10)..=Fixed::from_ratio(55, 10),
    ));
    s.unit(f1).at(arena_east(340));
    s.advance(100.ms());
    s.unit(f1).attack(sven).until_damage_on(sven);
    s.unit(f1).at(arena_east(-350)).hold();
    s.observe(sven).armor.assert_in(Interval::data(
        "Sven armor after 2 Familiar L20L hits (~4.3)",
        Fixed::from_ratio(41, 10)..=Fixed::from_ratio(45, 10),
    ));
    s.dispel(sven, false, false);
    s.advance(100.ms());
    s.observe(sven).armor.assert_in(Interval::data(
        "Basic dispel clears L20L armor debuff (~6.3)",
        Fixed::from_ratio(61, 10)..=Fixed::from_ratio(65, 10),
    ));

    // Familiar last-hit kills melee creep.
    let creep = s.spawn_demo_melee_creep(vis, Team::Dire, arena_east(-180));
    s.unit(creep).hold();
    s.hero(vis).damage_on(creep, 520, Dk::Pure);
    s.advance(100.ms());
    s.unit(f0).attack(creep).until_damage_on(creep);
    s.advance(150.ms());
    s.observe(creep).alive.assert_false();

    // Familiars survive when Visage dies.
    s.hero(vis).set_pools(20, 100);
    s.advance(100.ms());
    s.hero(sven)
        .item("item_dagon_5")
        .refresh_hero(true, true)
        .use_item_on("item_dagon_5", vis)
        .until_cast();
    s.advance(150.ms());
    s.observe(vis).alive.assert_false();
    s.observe(f0).alive.assert_true();
    s.observe(f1).alive.assert_true();
    s.observe(f2).alive.assert_true();
}

/// Familiar Stone Form across ranks 1..3 (0.55s delay, 60/100/140 Magical dmg, 0.8/1.0/1.2s stun,
/// 6s invuln stone form, 150/175/200 HP/s regen, 11s CD), independent cooldowns,
/// `STONE_FORM_SELF_CAST` ignoring Silence & Scepter Invisibility, and Familiar Recall
/// (`visage_summon_familiars_recall`: 4s `recall_duration` preserving Summon Familiars CD).
#[test]
fn familiar_stone_form_ranks_silence_invis_and_recall() {
    let (mut s, [vis, pudge]) = TestServer::arena([
        vis_hero().level(18).scepter(),
        pudge_foe(350).level(1).item("item_heart"),
    ])
    .build();

    // Ranks 1..3 Familiar Stone Form damage (60/100/140 * 0.738 = 44.3 / 73.8 / 103.3),
    // stun duration (0.8/1.0/1.2s), and HP regeneration (150/175/200 HP/s).
    let ranks: [(u8, &str, i32, i32, u64); 3] = [
        (1, "npc_dota_visage_familiar1", 43, 46, 800),
        (2, "npc_dota_visage_familiar2", 72, 75, 1000),
        (3, "npc_dota_visage_familiar3", 102, 105, 1200),
    ];
    for (_rank, uname, lo, hi, stun_ms) in ranks {
        s.hero(vis)
            .learn(Ab::SUMMON_FAMILIARS, 1)
            .refresh_hero(true, true)
            .cast(Ab::SUMMON_FAMILIARS)
            .until_cast();
        let f0 = s.summoned(vis, Ab::SUMMON_FAMILIARS, uname, 0);
        let f1 = s.summoned(vis, Ab::SUMMON_FAMILIARS, uname, 1);
        s.unit(f0).at(arena_east(350)).hold();
        s.unit(f1).at(arena_east(-350)).hold();
        s.hero(pudge).refresh_hero(true, true);
        s.advance(100.ms());

        // Damage f0 by 300 Pure so Stone Form HP regeneration is observable.
        s.hero(pudge).damage_on(f0, 300, Dk::Pure);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.unit(f0).cast(Ab::SUMMON_FAMILIARS_STONE_FORM);
        s.advance(700.ms());
        s.observe(f0).invulnerable.assert_true();
        s.observe(pudge).stunned.assert_true();
        s.observe_damage_since(m, pudge)
            .by(Ab::SUMMON_FAMILIARS_STONE_FORM)
            .assert_in(Interval::data(
                "Familiar Stone Form rank dmg on Pudge",
                lo..=hi,
            ));
        // Stun still active near end, cleared after stun_ms + 200ms.
        s.advance(Duration::from_millis(stun_ms - 350));
        s.observe(pudge).stunned.assert_true();
        s.advance(550.ms());
        s.observe(pudge).stunned.assert_false();
    }

    // Fresh R3 Familiars for silence/invis self-cast & Recall checks.
    s.hero(vis)
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_FAMILIARS)
        .until_cast();
    let f0 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 0);
    let f1 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 1);
    s.unit(f0).at(arena_east(120)).hold();
    s.unit(f1).at(arena_east(800)).hold();
    s.hero(pudge).at(arena_east(120)).refresh_hero(true, true);
    s.advance(100.ms());

    // STONE_FORM_SELF_CAST works while Visage is Scepter-invisible without breaking invis!
    s.hero(vis).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
    s.advance(200.ms());
    s.observe(vis).invisible.assert_true();

    // Nearest Familiar to Visage (f0 at east(120)) drops into Stone Form; f1 (east(800)) stays flying!
    s.hero(vis).cast(Ab::STONE_FORM_SELF_CAST);
    s.advance(750.ms());
    s.observe(f0).invulnerable.assert_true();
    s.observe(f1).invulnerable.assert_false();
    s.observe(pudge).stunned.assert_true();
    s.observe(vis).invisible.assert_true();

    // Also works while Visage is Silenced (IGNORE_SILENCE): Orchid Visage, then drop f1!
    s.hero(pudge)
        .item("item_orchid")
        .item("item_gem")
        .refresh_hero(true, true);
    s.advance(1.5.s());
    s.hero(pudge).use_item_on("item_orchid", vis).until_cast();
    s.observe(vis).silenced.assert_true();
    s.hero(vis).cast(Ab::STONE_FORM_SELF_CAST);
    s.advance(750.ms());
    s.observe(f1).invulnerable.assert_true();

    // Familiar Recall (`visage_summon_familiars_recall`): 4s recall_duration while preserving
    // Visage's Summon Familiars cooldown (>50s).
    s.advance(6.4.s());
    s.unit(f1).at(arena_east(900)).hold();
    s.advance(100.ms());
    s.unit(f1).cast(Ab::SUMMON_FAMILIARS_RECALL);
    // Still at 900u (> 700u) at 2.8s (recall_duration = 4s).
    s.advance(2.8.s());
    s.observe(f1)
        .pos
        .assert_outside(ARENA_WEST, Fixed::from_int(700));
    // Arrives near Visage (<= 280u) by 4.5s total.
    s.advance(1.7.s());
    s.observe(f1).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Recalled Familiar arrives near Visage",
            Fixed::ZERO..=Fixed::from_int(280),
        ),
    );
    s.observe(vis)
        .ability(Ab::SUMMON_FAMILIARS)
        .cooldown
        .assert_in(Interval::data(
            "Summon Familiars CD preserved after Recall",
            50.s()..=100.s(),
        ));
}

/// Ancient creep flags: CM Frostbite deals 6 hero ticks (96..=102 through 35% Familiar MR)
/// instead of 4x creep damage; Hand of Midas, Helm of the Dominator, and unsharded Doom Devour
/// all reject Visage Familiars.
#[test]
fn familiar_ancient_flag_frostbite_and_creep_spells() {
    let (mut s, [vis, cm, doom]) = TestServer::arena([
        vis_hero().level(6).learn(Ab::SUMMON_FAMILIARS, 1),
        Seat::dire(Hero::CRYSTAL_MAIDEN)
            .east(300)
            .learn(Ab::FROSTBITE, 1)
            .passive()
            .held(),
        Seat::dire(Hero::DOOM_BRINGER)
            .east(450)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .item("item_hand_of_midas")
            .item("item_helm_of_the_dominator")
            .passive()
            .held(),
    ])
    .build();

    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fam = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 0);
    s.unit(fam).at(arena_east(120)).hold();
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, fam).until_cast();
    s.advance(2.s());
    s.observe(fam).alive.assert_true();
    s.observe_damage_since(mark, fam)
        .by(Ab::FROSTBITE)
        .assert_in(Interval::data(
            "L1 Frostbite 6 hero ticks * 25 magical through 35% familiar MR (96..=102)",
            94..=103,
        ));

    // Hand of Midas, Helm of the Dominator, and unsharded Doom Devour all reject Visage Familiars.
    s.hero(doom).use_item_on("item_hand_of_midas", fam);
    s.hero(doom).use_item_on("item_helm_of_the_dominator", fam);
    s.hero(doom).cast_on(Ab::DEVOUR, fam);
    s.advance(400.ms());
    s.observe(fam).alive.assert_true();
    s.observe(doom)
        .item("item_hand_of_midas")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(doom)
        .item("item_helm_of_the_dominator")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(doom)
        .ability(Ab::DEVOUR)
        .cooldown
        .assert_eq(Duration::ZERO);
}

/// Both Familiars turn on an enemy in their reach on their own. Live 7029 lands their first hits on
/// Lion on the same tick, 21.8 each.
#[test]
fn visage_familiars_both_attack_a_nearby_enemy() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [visage, lion]) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .level(6)
            .learn(Ab::SUMMON_FAMILIARS, 1)
            .disarmed()
            .held(),
        Seat::dire(HeroId::LION).east(400).disarmed().held(),
    ])
    .build();
    s.hero(visage).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let summoned = s.checkpoint();
    s.advance(200.ms());
    s.observe_damage_since(summoned, lion).assert_eq(0);
    s.wait_for_damage_on(lion, lion, 3.s());
    s.advance(100.ms());
    s.observe_damage_since(summoned, lion)
        .assert_in(dotaoss_testkit::Interval::data(
            "two hits of 25 at 3 armor",
            43..=44,
        ));
}

#[test]
fn familiar_recall_completes_even_when_stunned_by_enemy_hero() {
    // Live Dota 7029 & dotaoss: Familiar Recall (`visage_summon_familiars_recall`, 4s delay) is
    // NOT cancelled by stun or hero damage (Lion Earth Spike); the Familiar still arrives near
    // Visage after 4s.
    let (mut s, [vis, lion]) = TestServer::arena([
        vis_hero().level(6).learn(Ab::SUMMON_FAMILIARS, 1),
        Seat::dire(Hero::LION)
            .east(700)
            .level(1)
            .learn(Ab::EARTH_SPIKE, 1)
            .passive()
            .held(),
    ])
    .build();

    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let f1 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 0);
    s.unit(f1).at(arena_east(900)).hold();
    s.advance(200.ms());

    // Start 4s Recall, then stun + damage f1 with Lion's point-targeted Earth Spike at +0.6s.
    s.unit(f1).cast(Ab::SUMMON_FAMILIARS_RECALL);
    s.advance(600.ms());
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_east(900))
        .until_cast();
    s.advance(400.ms());
    // Control: Earth Spike actually stunned f1.
    s.observe(f1).stunned.assert_true();

    // Wait past the 4s Recall window: f1 still arrives near Visage (<= 280u from ARENA_WEST).
    s.advance(4.2.s());
    s.observe(f1).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Recalled Familiar still arrives near Visage after stun",
            Fixed::ZERO..=Fixed::from_int(280),
        ),
    );
}

#[test]
fn visage_familiars_stay_invisible_during_scepter_satg_and_resume_auto_attack_after() {
    let (mut s, [vis, sven]) = TestServer::arena([
        Seat::rad(Hero::VISAGE)
            .level(25)
            .scepter()
            .learn(Ab::SUMMON_FAMILIARS, 3)
            .disarmed()
            .held(),
        Seat::dire(Hero::SVEN)
            .east(400)
            .item(Item::HEART)
            .disarmed()
            .held(),
    ])
    .build();

    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let f0 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 0);
    let f1 = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 1);

    // Cast Scepter Silent as the Grave immediately: Familiars must stay invisible and not
    // auto-attack Sven while hidden.
    let m_invis = s.checkpoint();
    s.hero(vis).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
    s.advance(3.0.s());
    s.observe(f0).invisible.assert_true();
    s.observe(f1).invisible.assert_true();
    s.observe_damage_since(m_invis, sven).assert_eq(0);

    // Let Scepter Silent as the Grave expire (30s total) and verify Familiars automatically
    // re-acquire and attack Sven without any player order.
    s.advance(28.0.s());
    s.observe(f0).invisible.assert_false();
    s.observe(f1).invisible.assert_false();
    let m_after = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m_after, sven)
        .assert_in(Interval::data(
            "Familiars resume auto-attacking after Scepter SatG ends",
            100..=3000,
        ));
}

#[test]
#[ignore = "pv3 RED: no dispel takes off the damage Visage has from Silent as the Grave"]
fn silent_as_the_grave_damage_is_taken_off_by_a_basic_dispel() {
    let (mut s, [visage, foe]) = TestServer::arena([
        Seat::rad(Hero::VISAGE).level(18),
        Seat::dire(Hero::SVEN).east(300).level(20),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(visage).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
    s.advance(900.ms());
    s.hero(visage).attack(foe).until_hit_on(foe);
    s.hero(visage).hold();
    s.observe(visage)
        .has_effect(Ef::SILENT_AS_THE_GRAVE_BONUS)
        .assert_true();
    s.hero(visage).dispel(false, true);
    s.advance(100.ms());
    s.observe(visage)
        .has_effect(Ef::SILENT_AS_THE_GRAVE_BONUS)
        .assert_false();
}

/// Visage with his Shard, and one of his familiars 600 units east of him.
fn visage_with_a_familiar() -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [visage]) = TestServer::arena([Seat::rad(HeroId::VISAGE)
        .level(20)
        .learn(Ab::SUMMON_FAMILIARS, 3)
        .learn(Ab::GRAVEKEEPERS_CLOAK, 4)
        .shard()
        .passive()])
    .build();
    s.hero(visage).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let familiar = s.summoned(visage, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 0);
    s.unit(familiar).at(arena_east(600)).hold();
    s.advance(100.ms());
    (s, visage, familiar)
}

#[test]
#[ignore = "pv3 RED: a familiar flies on while it turns to stone"]
fn stone_form_holds_a_familiar_over_the_spot_it_will_strike() {
    let (mut s, _visage, familiar) = visage_with_a_familiar();
    s.unit(familiar)
        .cast(Ab::SUMMON_FAMILIARS_STONE_FORM)
        .until_cast();
    s.unit(familiar).move_to(arena_east(1200));
    s.advance(400.ms());
    assert_eq!(s.unit_view(familiar).pos, arena_east(600));
}

#[test]
#[ignore = "pv3 RED: Visage walks on while he turns to stone"]
fn stone_form_holds_visage_where_he_cast_it() {
    let (mut s, visage, _familiar) = visage_with_a_familiar();
    let stood = s.view(visage).pos;
    s.hero(visage).cast(Ab::GRAVEKEEPERS_CLOAK).until_cast();
    s.hero(visage).move_to(arena_east(-800));
    s.advance(400.ms());
    assert_eq!(s.view(visage).pos, stood);
}

#[test]
#[ignore = "pv3 RED: Visage flies on after ordering a familiar to turn to stone"]
fn silent_as_the_grave_ends_when_visage_orders_a_stone_form() {
    let (mut s, visage, _familiar) = visage_with_a_familiar();
    s.hero(visage).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
    s.advance(300.ms());
    s.observe(visage)
        .has_effect(Ef::SILENT_AS_THE_GRAVE)
        .assert_true();
    s.hero(visage).cast(Ab::STONE_FORM_SELF_CAST).until_cast();
    s.advance(100.ms());
    s.observe(visage)
        .has_effect(Ef::SILENT_AS_THE_GRAVE)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: a familiar fights on while it is being recalled"]
fn a_recalled_familiar_cannot_attack() {
    let (mut s, [visage, axe]) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .level(20)
            .learn(Ab::SUMMON_FAMILIARS, 3)
            .passive(),
        Seat::dire(HeroId::AXE).level(20).east(700).passive(),
    ])
    .build();
    s.hero(visage).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let familiar = s.summoned(visage, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 0);
    s.unit(familiar).at(arena_east(600)).hold();
    s.advance(100.ms());
    // Control: left alone it strikes him.
    s.unit(familiar).attack(axe).until_hit_on(axe);
    s.unit(familiar).hold();
    s.advance(1.s());
    s.unit(familiar)
        .cast(Ab::SUMMON_FAMILIARS_RECALL)
        .until_cast();
    let mark = s.checkpoint();
    s.unit(familiar).attack(axe);
    s.advance(3.s());
    s.observe_damage_since(mark, axe).total().assert_eq(0);
}

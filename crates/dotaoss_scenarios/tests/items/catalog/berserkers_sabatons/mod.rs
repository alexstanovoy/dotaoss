//! Comprehensive parity scenarios for Berserker's Sabatons (`item_berserkers_sabatons` +
//! `item_recipe_berserkers_sabatons`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 5950 (`item_phase_boots` 1450 + `item_armlet` 2500 +
//! `item_recipe_berserkers_sabatons` 2000).
//! Carried: `+55` MS melee / `+45` MS ranged (boots non-stacking), `+40` damage, `+30` AS,
//! `+10` armor, `+5` HP regen.
//! Active Toggle (`NO_TARGET | TOGGLE | IGNORE_CHANNEL | IGNORE_INVISIBLE`, `SPELL_DISPELLABLE_NO`):
//! `+40` damage, `+30` STR (ramped over 0.6 s -> `+600` HP, `+3.0` HP/s), `+5` armor (after ramp),
//! `+20%` MS melee / `+10%` MS ranged + phased + melee fast turn rate, up to `40%` slow resistance
//! (scales down at low HP), `45` HP/s non-lethal HP removal drain (floors at 1 HP).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, ControlKind, Fixed, HeroId, ItemId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn berserkers_sabatons_recipe_combine_melee_vs_ranged_passive_stats_and_backpack() {
    // Melee L1 Tidehunter: MS 300, armor 2.5, dmg 53, hp_regen 2.75/s.
    // Passive Sabatons: MS 355 (+55), armor 12.5 (+10), dmg 93 (+40), hp_regen 7.75/s (+5).
    // Ranged L1 Lion: MS 290, armor 3.0, dmg 51 -> MS 335 (+45), armor 13.0 (+10), dmg 91 (+40).
    let (mut s, [tide, lion, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER),
        Seat::rad(HeroId::LION).east(200),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.observe(tide).move_speed.assert_eq(fx(300));
    s.observe(tide).armor.assert_eq(Fixed::from_ratio(5, 2));
    s.observe(tide).attack_damage.assert_eq(53);

    // Standalone recipe grants nothing.
    s.hero(tide).item("item_recipe_berserkers_sabatons");
    s.advance(100.ms());
    s.observe(tide)
        .item("item_recipe_berserkers_sabatons")
        .has
        .assert_true();
    s.observe(tide).move_speed.assert_eq(fx(300));

    // Phase Boots + Armlet + Recipe auto-combine into Berserker's Sabatons.
    s.hero(tide).item("item_phase_boots").item("item_armlet");
    s.advance(0.7.s());
    s.observe(tide)
        .item("item_berserkers_sabatons")
        .has
        .assert_true();
    s.observe(tide)
        .item("item_recipe_berserkers_sabatons")
        .has
        .assert_false();
    s.observe(tide).move_speed.assert_eq(fx(355));
    s.observe(tide).armor.assert_eq(Fixed::from_ratio(25, 2));
    s.observe(tide).attack_damage.assert_eq(93);

    // Passive +5 HP/s regen: 2.75 + 5.0 = 7.75/s -> +77.5 HP over 10 s.
    s.hero(tide).set_vitals(Some(200), None);
    let hp0 = s.observe(tide).hp;
    s.advance(10.s());
    (s.observe(tide).hp - hp0).assert_in(Interval::data(
        "Tidehunter 2.75 + 5.0 = 7.75 HP/s over 10 s = 77.5",
        76..=79,
    ));

    // Boots MS does not stack with Boots of Speed (+45).
    s.hero(tide).item("item_boots");
    s.advance(100.ms());
    s.observe(tide).move_speed.assert_eq(fx(355));

    // Ranged hero gets +45 MS (290 + 45 = 335), +10 armor (13), +40 dmg (91).
    s.hero(lion).item("item_berserkers_sabatons");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(335));
    s.observe(lion).armor.assert_eq(fx(13));
    s.observe(lion).attack_damage.assert_eq(91);

    // Backpack removes all passive stats; unbackpack restores after 6 s mute; drop removes stats.
    s.hero(lion).backpack("item_berserkers_sabatons", 0);
    s.advance(200.ms());
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(lion).armor.assert_eq(fx(3));
    s.observe(lion).attack_damage.assert_eq(51);
    s.hero(lion).unbackpack("item_berserkers_sabatons", 0);
    s.advance(6.5.s());
    s.observe(lion).move_speed.assert_eq(fx(335));
    s.hero(lion)
        .drop_item("item_berserkers_sabatons", arena_east(280));
    s.advance(200.ms());
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(lion).armor.assert_eq(fx(3));
}

#[test]
fn berserkers_sabatons_toggle_ramp_timeline_melee_vs_ranged_drain_and_1hp_floor() {
    // Melee STR hero Tidehunter (base STR 25 -> 700 HP, passive Sabatons: 12.5 armor, 93 dmg, 355 MS).
    // Active ON after 0.6 s ramp: +30 STR (+600 HP -> 1300, +3.0 HP/s, +30 STR dmg),
    // +40 dmg -> 163 total dmg, +5 armor -> 17.5, +20% MS -> 355 * 1.20 = 426, phased = true.
    // Net drain = 45 - (2.75 + 5.0 + 3.0) = 34.25 HP/s -> ~102.75 HP lost over 3 s.
    let (mut s, [tide, lion, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).item("item_berserkers_sabatons"),
        Seat::rad(HeroId::LION)
            .east(250)
            .item("item_berserkers_sabatons"),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.hero(tide).use_item("item_berserkers_sabatons");
    // Mid-ramp (166 ms): phased and MS +20% active immediately, bonus +5 armor delayed until ramp completes.
    s.advance(166.ms());
    s.observe(tide).phased.assert_true();
    s.observe(tide).move_speed.assert_eq(fx(426));
    s.observe(tide).armor.assert_eq(Fixed::from_ratio(25, 2));

    // Post-ramp (0.8 s total): full +30 STR (+600 max_hp -> 1300), +5 armor (17.5), +70 dmg (163).
    s.advance(650.ms());
    s.observe(tide).max_hp.assert_eq(1300);
    s.observe(tide).armor.assert_eq(Fixed::from_ratio(35, 2));
    s.observe(tide).attack_damage.assert_eq(163);
    s.observe(tide).move_speed.assert_eq(fx(426));

    // Drain timeline: 3 mid-beat reads at +1 s, +2 s, +3 s (34.25 HP/s net drain).
    s.hero(tide).set_vitals(Some(1000), None);
    let hp0 = s.observe(tide).hp;
    s.advance(1.s());
    (hp0.clone() - s.observe(tide).hp).assert_in(Interval::data("1 s drain ~34.25 HP", 32..=37));
    s.advance(1.s());
    (hp0.clone() - s.observe(tide).hp).assert_in(Interval::data("2 s drain ~68.5 HP", 66..=71));
    s.advance(1.s());
    (hp0 - s.observe(tide).hp).assert_in(Interval::data("3 s drain ~102.75 HP", 100..=106));

    // Non-lethal drain floor at 1 HP, and toggling OFF also floors at 1 HP without killing hero.
    s.hero(tide).set_vitals(Some(25), None);
    s.advance(2.s());
    s.observe(tide).alive.assert_true();
    s.observe(tide).hp.assert_eq(1);
    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(200.ms());
    s.observe(tide).alive.assert_true();
    s.observe(tide).hp.assert_in(Interval::data(
        "toggling OFF floors at 1 HP (+ ~1.5 HP passive regen over 200 ms)",
        1..=3,
    ));
    s.observe(tide).max_hp.assert_eq(700);
    s.observe(tide).phased.assert_false();
    s.observe(tide).armor.assert_eq(Fixed::from_ratio(25, 2));
    s.observe(tide).move_speed.assert_eq(fx(355));

    // Ranged INT hero Lion gets +10% MS (335 * 1.10 = 368.5) and +40 dmg (91 + 40 = 131), +600 HP (1160).
    s.hero(lion).use_item("item_berserkers_sabatons");
    s.advance(0.8.s());
    s.observe(lion).phased.assert_true();
    s.observe(lion).max_hp.assert_eq(1160);
    s.observe(lion).armor.assert_eq(fx(18));
    s.observe(lion).attack_damage.assert_eq(131);
    s.observe(lion).move_speed.assert_in(Interval::data(
        "ranged Lion 335 * 1.10 = 368.5 MS",
        Fixed::from_ratio(368, 1)..=Fixed::from_ratio(369, 1),
    ));
}

#[test]
fn berserkers_sabatons_slow_resistance_scales_down_at_low_hp() {
    // Active Sabatons grants up to 40% slow resistance scaling with current HP%.
    // Under Crystal Nova (-20% MS at L1) on Tidehunter (355 base MS, +20% active phase):
    // Full HP (100%): effective slow = 20% * (1 - 0.40) = 12% -> net +8% -> 355 * 1.08 = 383.4 MS.
    // Low HP (~10%): effective slow closer to 19.2% -> net ~+0.8% -> ~358 MS (strictly slower).
    let (mut s, [tide, cm]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).item("item_berserkers_sabatons"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(300)
            .learn(AbilityId::CRYSTAL_NOVA, 1),
    ])
    .passive()
    .build();

    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(0.8.s());
    s.hero(tide).set_vitals(Some(1300), None);
    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.advance(200.ms());
    s.observe(tide).move_speed.assert_in(Interval::data(
        "high HP slow resist under Crystal Nova (-20%): ~383 MS",
        fx(378)..=fx(388),
    ));

    // Drop Tidehunter to low HP (100 / 1300 ~ 8% HP): slow resistance shrinks -> MS drops sharply.
    s.hero(tide).set_vitals(Some(100), None);
    s.advance(200.ms());
    s.observe(tide).move_speed.assert_in(Interval::data(
        "low HP (~7%) reduced slow resist under Crystal Nova: ~356-364 MS",
        fx(354)..=fx(366),
    ));
}

#[test]
fn berserkers_sabatons_ignore_channel_ignore_invis_undispellable_silence_break_and_mute() {
    let (mut s, [tide, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).items([
            "item_berserkers_sabatons",
            "item_invis_sword",
            "item_tpscroll",
        ]),
        Seat::rad(HeroId::ABADDON)
            .east(-200)
            .learn(AbilityId::APHOTIC_SHIELD, 1),
        Seat::dire(HeroId::ORACLE)
            .east(300)
            .item("item_gem")
            .learn(AbilityId::FORTUNES_END, 1),
    ])
    .passive()
    .build();

    // IGNORE_INVISIBLE: toggling ON while Shadow Blade invisible does NOT break invisibility.
    s.hero(tide).use_item("item_invis_sword").until_cast();
    s.advance(0.5.s());
    s.observe(tide).invisible.assert_true();
    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(0.8.s());
    s.observe(tide).invisible.assert_true();
    s.observe(tide).max_hp.assert_eq(1300);
    s.observe(tide).phased.assert_true();

    // SPELL_DISPELLABLE_NO: basic dispel (Oracle Fortune's End) and strong dispel (Aphotic Shield)
    // do NOT remove active Sabatons. Stop Oracle right after cast so it doesn't attack Tidehunter.
    s.hero(foe)
        .cast_on(AbilityId::FORTUNES_END, tide)
        .until_cast();
    s.hero(foe).stop();
    s.advance(0.5.s());
    s.observe(tide).max_hp.assert_eq(1300);
    s.observe(tide).phased.assert_true();
    s.hero(ally)
        .cast_on(AbilityId::APHOTIC_SHIELD, tide)
        .until_cast();
    s.advance(200.ms());
    s.observe(tide).max_hp.assert_eq(1300);

    // Toggle OFF, wait for Shadow Blade invis (17 s) to expire, then verify Silence & Break allow toggle ON.
    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(18.s());
    s.observe(tide).invisible.assert_false();
    s.observe(tide).phased.assert_false();
    s.observe(tide).max_hp.assert_eq(700);

    s.hero(tide)
        .set_vitals(Some(700), None)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(0.8.s());
    s.observe(tide).phased.assert_true();
    s.observe(tide).max_hp.assert_eq(1300);

    // Toggle OFF, then IGNORE_CHANNEL: toggling ON mid-TP Scroll does NOT cancel TP!
    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(3.s());
    s.observe(tide).phased.assert_false();
    let tp_dest = s.fountain_pos(Team::Radiant);
    s.hero(tide)
        .refresh_hero(true, true)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .use_item_on("item_tpscroll", tp_dest);
    s.advance(1.s());
    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(3.2.s());
    s.observe(tide).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(tide).phased.assert_true();
    s.observe(tide).max_hp.assert_eq(1300);

    // Return to arena and wait past 3 s Fountain aura linger, then backpack while active removes
    // borrowed HP immediately without killing hero (floors at 1 HP).
    s.hero(tide).at(ARENA_WEST);
    s.advance(3.5.s());
    s.hero(tide)
        .set_vitals(Some(100), None)
        .backpack("item_berserkers_sabatons", 0);
    s.advance(200.ms());
    s.observe(tide).alive.assert_true();
    s.observe(tide)
        .hp
        .assert_in(Interval::data("backpack floors at 1 HP (+ regen)", 1..=3));
    s.observe(tide).max_hp.assert_eq(700);
    s.observe(tide).phased.assert_false();

    // Mute blocks toggle ON on a second hero (put rejected check last).
    s.hero(ally).item("item_berserkers_sabatons");
    s.advance(100.ms());
    s.hero(ally).mute(3.s());
    s.hero(ally)
        .try_use_item("item_berserkers_sabatons")
        .expect_any_rejected();
}

#[test]
fn berserkers_sabatons_manta_illusion_ramps_active_strength_from_zero() {
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).items(["item_berserkers_sabatons", "item_manta"]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    // Control: Tidehunter 700 + 200 (Manta +10 STR) + 600 (active +30 STR) after the 0.6 s ramp.
    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(0.8.s());
    s.observe(tide).max_hp.assert_eq(1500);

    s.hero(tide).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu0 = s.illusion(tide, 0);
    // The illusion starts its own 0.6 s ramp when it spawns: 900 + 100..=200 HP 0.1-0.2 s in
    // (1000 and 1100 seen in two live runs).
    s.observe(illu0).max_hp.assert_in(Interval::data(
        "illusion 0.1-0.2 s into its own 0.6 s STR ramp: 900 + 100..=200",
        1000..=1100,
    ));
    // Control: the ramp completes to 1500 in both engines.
    s.advance(1.0.s());
    s.observe(illu0).max_hp.assert_eq(1500);
}

#[test]
fn berserkers_sabatons_manta_illusion_lacks_active_move_speed_bonus() {
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).items(["item_berserkers_sabatons", "item_manta"]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(0.8.s());
    s.hero(tide).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu0 = s.illusion(tide, 0);
    s.advance(1.0.s());
    // Control: the hero keeps the active +20%: (300 + 55) * (1 + 0.20 + 0.06 Manta) = 447.3.
    s.observe(tide).move_speed.assert_in(Interval::data(
        "hero (300 + 55) * 1.26 = 447.3",
        Fixed::from_ratio(4472, 10)..=Fixed::from_ratio(4474, 10),
    ));
    // The illusion gets the passive +55 and Manta +6% only: (300 + 55) * 1.06 = 376.3.
    s.observe(illu0).move_speed.assert_in(Interval::data(
        "illusion (300 + 55) * 1.06 = 376.3 (no active +20%)",
        Fixed::from_ratio(3762, 10)..=Fixed::from_ratio(3764, 10),
    ));
}

#[test]
fn berserkers_sabatons_unbackpack_resumes_active_toggle_after_mute() {
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).item("item_berserkers_sabatons"),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    // Control: toggling ON grants 1300 max_hp, backpacking drops to 700 max_hp in both engines.
    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(0.8.s());
    s.observe(tide).max_hp.assert_eq(1300);
    s.hero(tide).backpack("item_berserkers_sabatons", 0);
    s.advance(200.ms());
    s.observe(tide).max_hp.assert_eq(700);

    // Unbackpack and wait past 6 s mute + 0.6 s ramp -> resumes active (1300 max_hp) on live 7029.
    s.hero(tide).unbackpack("item_berserkers_sabatons", 0);
    s.advance(7.0.s());
    s.observe(tide).max_hp.assert_eq(1300);
    s.observe(tide).phased.assert_true();
}

#[test]
fn berserkers_sabatons_assembled_from_toggled_on_armlet_starts_toggled_off() {
    // The toggle state belongs to the Armlet: the new Sabatons starts inactive (no STR, no phase).
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).items(["item_phase_boots", "item_armlet"]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.hero(tide).use_item("item_armlet");
    s.advance(0.8.s());
    s.observe(tide).max_hp.assert_eq(1200);
    s.hero(tide).item("item_recipe_berserkers_sabatons");
    s.advance(100.ms());
    s.observe(tide)
        .item("item_berserkers_sabatons")
        .has
        .assert_true();
    s.observe(tide).max_hp.assert_eq(700);
    s.advance(1.0.s());
    s.observe(tide).max_hp.assert_eq(700);
    s.observe(tide).phased.assert_false();
}

#[test]
#[ignore = "pv3 RED: Manta illusions inherit phased movement from active Berserker's Sabatons (live act: illusion status.phased=false; dotaoss SOFT: status.Phased=true)"]
fn berserkers_sabatons_manta_illusion_is_not_phased() {
    // Active Berserker's Sabatons grants phase movement to the hero, but Manta illusions spawned
    // while Sabatons is active do not inherit phased movement.
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items(["item_berserkers_sabatons", "item_manta"]),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();

    s.hero(sven).use_item("item_berserkers_sabatons");
    s.advance(0.8.s());
    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(1.2.s());
    let ill = s.illusion(sven, 0);

    // Controls: hero is phased and illusion completes the active +30 STR ramp (+600 HP -> 1480).
    s.observe(sven).phased.assert_true();
    s.observe(ill).max_hp.assert_eq(1480);
    // Illusion does not inherit phased movement.
    s.observe(ill).phased.assert_false();
}

#[test]
#[ignore = "pv3 RED: toggling Berserker's Sabatons ON while Armlet is active turns both OFF instead of switching to Sabatons (live act: max_hp=1300, phased=true; dotaoss SOFT: max_hp=700, phased=false)"]
fn berserkers_sabatons_toggling_on_switches_from_active_armlet() {
    // Carrying both Armlet of Mordiggian (+25 STR -> +500 HP) and Berserker's Sabatons (+30 STR
    // -> +600 HP, phased): toggling Sabatons ON while Armlet is active switches directly to
    // Sabatons (1300 HP, phased) rather than turning both items OFF (700 HP).
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).items(["item_armlet", "item_berserkers_sabatons"]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    // Control: Armlet toggled ON raises Tidehunter from 700 -> 1200 max HP.
    s.hero(tide).use_item("item_armlet");
    s.advance(0.8.s());
    s.observe(tide).max_hp.assert_eq(1200);
    s.observe(tide).phased.assert_false();

    // Toggling Berserker's Sabatons ON switches from Armlet to Sabatons (1300 max HP, phased).
    s.hero(tide).use_item("item_berserkers_sabatons");
    s.advance(0.8.s());
    s.observe(tide).max_hp.assert_eq(1300);
    s.observe(tide).phased.assert_true();
}

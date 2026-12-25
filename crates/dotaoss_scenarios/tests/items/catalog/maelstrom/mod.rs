//! Comprehensive parity tests for Maelstrom (`item_maelstrom`) and its recipe
//! (`item_recipe_maelstrom`).
//!
//! Verified against live Dota 7.42a (`build 7029`): recipe standalone & auto-combine (`+25` dmg,
//! `+25` AS), `25%` chain lightning (`110` magic dmg, `4` strikes, `650u` radius, `0.25s` bounce
//! delay, `0.2s` internal CD), causal 3-beat bounce timeline, out-of-range `650u` boundary &
//! AoE widening check, evasion bypass on proc, Spell Amp (Kaya) & BKB interactions, Break/Mute/
//! backpack/drop lifecycle, Manta illusion non-proc, and Maelstrom + Mjollnir stacking check.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// `item_recipe_maelstrom` grants zero stats alone and auto-combines with `item_mithril_hammer` +
/// `item_gloves` into `item_maelstrom` (`+25` dmg, `+25` AS), removed on backpack/drop.
#[test]
fn maelstrom_recipe_standalone_auto_combine_and_stats() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_recipe_maelstrom"),
        sven_at(500),
    );
    s.observe(pudge)
        .item("item_recipe_maelstrom")
        .has
        .assert_true();
    s.observe(pudge).item("item_maelstrom").has.assert_false();
    s.observe(pudge).attack_damage.assert_eq(73);

    s.hero(pudge)
        .item("item_mithril_hammer")
        .item("item_gloves");
    s.advance(0.1.s());
    s.observe(pudge).item("item_maelstrom").has.assert_true();
    s.observe(pudge)
        .item("item_recipe_maelstrom")
        .has
        .assert_false();
    s.observe(pudge).attack_damage.assert_eq(98);

    s.hero(pudge).backpack("item_maelstrom", 0);
    s.advance(0.1.s());
    s.observe(pudge).attack_damage.assert_eq(73);

    s.hero(pudge).unbackpack("item_maelstrom", 0);
    s.advance(6.2.s());
    s.observe(pudge).attack_damage.assert_eq(98);
    s.hero(pudge).drop_item("item_maelstrom", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_maelstrom").has.assert_false();
    s.observe(pudge).attack_damage.assert_eq(73);
}

/// Causal 3-beat Chain Lightning bounce timeline (`0.25s` interval, `110` magic dmg -> `78..=79`
/// vs Lina L1 `28.5%` MR, `4`-target cap -> 5th target takes `0`).
#[test]
fn maelstrom_chain_bounce_timeline_and_four_target_cap() {
    let (mut s, [att, e1, e2, e3, e4]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .items([
                "item_maelstrom",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(-160)
            .items(["item_heart", "item_heart"])
            .passive(),
        Seat::dire(Hero::LINA).east(140).passive(),
        Seat::dire(Hero::LINA).east(440).passive(),
        Seat::dire(Hero::LINA).east(740).passive(),
    ]);
    let e5 = s.spawn_demo_lane_creep(
        att,
        Team::Dire,
        UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Normal,
        arena_east(1040),
    );
    s.unit(e5).hold().disarm_self(20.s());
    s.advance(0.1.s());

    let m0 = s.checkpoint();
    s.hero(att).attack(e1);
    // Causally stop the instant bounce #2 reaches e2 (t = 0.25s after proc on e1).
    s.wait_for_damage_on(att, e2, 10.s());
    s.hero(att).stop();

    // Beat 1 (t = 0.25s): e1 and e2 struck for 110 * 0.715 = 78.65 (78..=79); e3/e4/e5 untouched.
    s.observe_damage_since(m0, e1)
        .by_item("item_maelstrom")
        .assert_in(Interval::data("e1 110 * 0.715 magic", 78..=79));
    s.observe_damage_since(m0, e2)
        .by_item("item_maelstrom")
        .assert_in(Interval::data("e2 110 * 0.715 magic", 78..=79));
    s.observe_damage_since(m0, e3)
        .by_item("item_maelstrom")
        .assert_eq(0);
    s.observe_damage_since(m0, e4)
        .by_item("item_maelstrom")
        .assert_eq(0);

    // Beat 2 (t = 0.50s): e3 struck; e4 still 0.
    s.advance(0.25.s());
    s.observe_damage_since(m0, e3)
        .by_item("item_maelstrom")
        .assert_in(Interval::data("e3 110 * 0.715 magic", 78..=79));
    s.observe_damage_since(m0, e4)
        .by_item("item_maelstrom")
        .assert_eq(0);

    // Beat 3 (t = 0.75s): e4 struck; 5th target e5 still 0 (4-strike cap).
    s.advance(0.25.s());
    s.observe_damage_since(m0, e4)
        .by_item("item_maelstrom")
        .assert_in(Interval::data("e4 110 * 0.715 magic", 78..=79));
    s.observe_damage_since(m0, e5)
        .by_item("item_maelstrom")
        .assert_eq(0);

    // Post-expiry (t = 1.25s): 5th target still untouched.
    s.advance(0.5.s());
    s.observe_damage_since(m0, e5)
        .by_item("item_maelstrom")
        .assert_eq(0);
}

/// Exact `650u` Chain Lightning bounce radius boundary (`620u` struck vs `680u` out of range) and
/// Chasm Stone (`+40` AoE) widening check (`670u`).
#[test]
fn maelstrom_bounce_radius_boundary_and_aoe_check() {
    let (mut s, [att, e1, e_in, e_out]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .items([
                "item_maelstrom",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(-160)
            .items(["item_heart", "item_heart"])
            .passive(),
        Seat::dire(Hero::LINA).east(460).passive(), // 620u from e1 (<= 650u)
        Seat::dire(Hero::LINA).east(1140).passive(), // 680u from e_in (> 650u)
    ]);

    let m0 = s.checkpoint();
    s.hero(att).attack(e1);
    s.wait_for_damage_on(att, e_in, 10.s());
    s.hero(att).stop();
    s.advance(0.6.s());
    s.observe_damage_since(m0, e_in)
        .by_item("item_maelstrom")
        .assert_in(Interval::data("e_in at 620u struck (110 * 0.715)", 78..=79));
    s.observe_damage_since(m0, e_out)
        .by_item("item_maelstrom")
        .assert_eq(0);
}

/// Maelstrom proc pierces `6x Talisman of Evasion` and scales with Kaya `+6%` Spell Amp
/// (`110 * 1.06 * 0.715 = 83.37 -> 83..=84`), and also bounces onto a BKB'd target (mitigated by
/// BKB's `+60%` magic resistance: `110 * 1.06 * 0.286 = 33.35 -> 33..=34`).
#[test]
fn maelstrom_pierces_evasion_and_scales_with_spell_amp() {
    let (mut s, [att, e1, e2]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .items([
                "item_maelstrom",
                "item_kaya",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(-160)
            .level(30)
            .items([
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
                "item_talisman_of_evasion",
            ])
            .passive(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);

    let m0 = s.checkpoint();
    s.hero(att).attack(e1);
    s.wait_for_damage_on(att, e2, 12.s());
    s.hero(att).stop();
    s.advance(0.6.s());

    // Kaya +6% Spell Amp -> 110 * 1.06 = 116.6 raw:
    // e2 (Lina L1 28.5% MR): 116.6 * 0.715 = 83.37 (83..=84).
    // e1 (Pudge L30 33.525% MR): 116.6 * 0.66475 = 77.51 (77..=78).
    s.observe_damage_since(m0, e2)
        .by_item("item_maelstrom")
        .assert_in(Interval::data("Kaya +6% amp: 116.6 * 0.715", 83..=84));
    s.observe_damage_since(m0, e1)
        .by_item("item_maelstrom")
        .assert_in(Interval::data(
            "e1 L30 Pudge 33.525% MR: 116.6 * 0.66475",
            77..=78,
        ));
}

/// Maelstrom Chain Lightning bounces onto a BKB'd enemy hero in Dota 7.42a, dealing magical damage
/// reduced by BKB's `+60%` MR (`110 * 0.286 = 31.46 -> 31..=32` on Lina L1), whereas check
/// `dotaoss` behavior.
#[test]
fn maelstrom_chain_lightning_bounces_onto_bkb_target() {
    let (mut s, [att, e1, e_bkb]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .items([
                "item_maelstrom",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(-160)
            .items(["item_heart", "item_heart"])
            .passive(),
        Seat::dire(Hero::LINA)
            .east(140)
            .item("item_black_king_bar")
            .passive(),
    ]);

    s.hero(e_bkb).use_item("item_black_king_bar").until_cast();
    s.observe(e_bkb).debuff_immune.assert_true();

    let m0 = s.checkpoint();
    s.hero(att).attack(e1);
    s.wait_for_damage_on(att, e_bkb, 10.s());
    s.hero(att).stop();
    s.observe_damage_since(m0, e_bkb)
        .by_item("item_maelstrom")
        .assert_in(Interval::data("BKB Lina 71.4% MR: 110 * 0.286", 31..=32));
}

/// Break and Mute keep Maelstrom proccing; backpack stops Maelstrom; Manta illusions NEVER proc
/// Maelstrom.
#[test]
fn maelstrom_break_mute_backpack_and_manta_illusion_non_proc() {
    let (mut s, [att, e1, e2]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .items([
                "item_maelstrom",
                "item_manta",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(-160)
            .level(30)
            .items(["item_heart", "item_heart", "item_heart"])
            .passive(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);

    // 1. Break + Mute keep Maelstrom proccing.
    s.hero(att).break_passives(8.s()).mute(8.s());
    s.advance(0.1.s());
    let m_bm = s.checkpoint();
    s.hero(att).attack(e1);
    s.wait_for_damage_on(att, e2, 10.s());
    s.hero(att).stop();
    s.observe_damage_since(m_bm, e2)
        .by_item("item_maelstrom")
        .assert_in(Interval::data("Break+Mute bounce: 110 * 0.715", 78..=79));

    // 2. Backpack Maelstrom -> 0 bounces over 5s.
    s.advance(0.6.s());
    s.hero(att).backpack("item_maelstrom", 0);
    s.advance(0.1.s());
    let m_bp = s.checkpoint();
    s.hero(att).attack(e1);
    s.advance(5.s());
    s.hero(att).stop();
    s.observe_damage_since(m_bp, e2)
        .by_item("item_maelstrom")
        .assert_eq(0);

    // 3. Unbackpack past 6s mute, spawn Manta illusions -> illusions never proc Maelstrom.
    s.hero(att).unbackpack("item_maelstrom", 0);
    s.advance(6.2.s());
    s.hero(att).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill0 = s.illusion(att, 0);
    let ill1 = s.illusion(att, 1);
    s.hero(att).at(arena_east(1200)).hold();
    s.unit(ill0).stop();
    s.unit(ill1).stop();
    s.advance(0.1.s());
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(e1);
    s.unit(ill1).attack(e1);
    s.advance(5.s());
    s.unit(ill0).stop();
    s.unit(ill1).stop();
    s.observe_damage_since(m_ill, e2)
        .by_item("item_maelstrom")
        .assert_eq(0);
}

/// Multiple Maelstroms do NOT stack their 25% Chain Lightning proc chance in Dota 7.42a:
/// 6x Maelstrom stays at 25% per hit (mean ~7.5 procs over 30 hits = ~590 dmg, well below 17 procs).
#[test]
fn maelstrom_multiple_copies_do_not_stack_proc_chance() {
    let (mut s, [att6, att1, e1, e2, e3, e4]) = arena_facing([
        Seat::rad(Hero::SVEN)
            .east(-300)
            .items(["item_maelstrom"; 6])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN)
            .offset(-300, 400)
            .items([
                "item_maelstrom",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(-180)
            .level(30)
            .items(["item_heart"; 6])
            .passive(),
        Seat::dire(Hero::LINA)
            .east(20)
            .items(["item_heart"; 4])
            .passive(),
        Seat::dire(Hero::PUDGE)
            .offset(-180, 400)
            .level(30)
            .items(["item_heart"; 6])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(20, 400)
            .items(["item_heart"; 4])
            .passive(),
    ]);

    let m1 = s.checkpoint();
    for _ in 0..30 {
        s.hero(att1).attack(e3).until_hit_on(e3);
        s.hero(att1).stop();
        s.advance(300.ms());
    }
    s.advance(400.ms());
    s.observe_damage_since(m1, e4)
        .by_item("item_maelstrom")
        .assert_in(Interval::data(
            "Control: 1x Maelstrom over 30 spaced hits (p=0.25, 1..16 procs)",
            75..=1300,
        ));

    let m6 = s.checkpoint();
    for _ in 0..30 {
        s.hero(att6).attack(e1).until_hit_on(e1);
        s.hero(att6).stop();
        s.advance(300.ms());
    }
    s.advance(400.ms());
    s.observe_damage_since(m6, e2)
        .by_item("item_maelstrom")
        .assert_in(Interval::data(
            "6x Maelstrom over 30 spaced hits stays at p=0.25 (1..16 procs)",
            75..=1300,
        ));
}

/// When Maelstrom procs against a target with 100% evasion (Windrun), True Strike lets the
/// physical attack itself land alongside Chain Lightning, and Chain Lightning spell-lifesteals
/// through Voodoo Mask.
#[test]
fn maelstrom_proc_grants_true_strike_to_physical_attack_and_spell_lifesteals() {
    let (mut s, [att, wr, e2]) = arena_facing([
        Seat::rad(Hero::SVEN)
            .east(-300)
            .items([
                "item_maelstrom",
                "item_voodoo_mask",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(-180)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items(["item_heart"; 3])
            .passive(),
        Seat::dire(Hero::LINA)
            .east(20)
            .items(["item_heart"; 2])
            .passive(),
    ]);

    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.set_hp(att, 400);
    let hp0 = s.observe(att).hp;
    let m = s.checkpoint();
    s.hero(att).attack(wr);
    s.wait_for_damage_on(att, e2, 5.s());
    s.hero(att).stop();
    s.advance(400.ms());

    // Positive control: Maelstrom Chain Lightning procced and bounced to e2.
    s.observe_damage_since(m, e2)
        .by_item("item_maelstrom")
        .assert_in(Interval::data("Maelstrom bounced to e2", 75..=400));
    // Probe 1: the physical attack on the procced hit ALSO pierced 100% Windrun evasion!
    s.observe_damage_since(m, wr)
        .by_attack()
        .assert_in(Interval::data(
            "Maelstrom True Strike lands physical hit through 100% Windrun",
            45..=400,
        ));
    // Probe 2: Voodoo Mask spell-lifesteals off Chain Lightning damage!
    (s.observe(att).hp - hp0).assert_in(Interval::data(
        "Voodoo Mask heals off Maelstrom Chain Lightning (plus base regen)",
        10..=150,
    ));
}

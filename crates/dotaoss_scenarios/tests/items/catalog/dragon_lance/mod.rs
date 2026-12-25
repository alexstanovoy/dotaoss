//! Comprehensive parity tests for Dragon Lance (`item_dragon_lance` + `item_recipe_dragon_lance`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 2000g = Blade of Alacrity (1000) + Belt of Strength (450) + Recipe (550).
//! - Passive `+15` Agility, `+10` Strength, `+130` ranged attack range, `+25` melee attack range.
//! - Duplicate Dragon Lance / Hurricane Pike stacks stats (`+15 AGI / +10 STR`), NOT attack range.
//! - Manta illusions inherit `+15 AGI`, `+10 STR`, and attack range; Break/Mute do not disable it;
//!   purely passive (non-activatable).
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed, offset};

/// Auto-combining Blade of Alacrity + Belt of Strength + Recipe creates Dragon Lance; verifies
/// `+15 AGI` / `+10 STR`, `+130` ranged attack range (non-stacking with 2nd Dragon Lance or
/// Hurricane Pike), and `+25` melee attack range (non-stacking with 2nd Dragon Lance).
#[test]
fn dragon_lance_combine_stats_ranged_and_melee_attack_range_and_non_stacking() {
    // Lina L1 (ranged, base range 670 + 48 hulls = 718 c2c; +130 = 848 c2c; STR 21->620 HP, AGI 21->3.5 armor).
    // Pudge L1 (melee, base range 175 + 48 hulls = 223 c2c; +25 = 248 c2c; STR 25->700 HP, AGI 14->2.33 armor).
    let (mut s, [lina, bare_lina, pudge, bare_pudge, foe_r, foe_m]) = arena_facing([
        Seat::rad(Hero::LINA).held().no_auto_attack(),
        Seat::rad(Hero::LINA).offset(0, 120).held().no_auto_attack(),
        Seat::rad(Hero::PUDGE)
            .offset(0, -160)
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::PUDGE)
            .offset(0, -300)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(780)
            .hp(2000)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(236, -160)
            .hp(2000)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Auto-combine on Lina: +10 STR (+200 HP -> 820), +15 AGI (+2.5 armor -> 6.0).
    s.hero(lina)
        .item("item_blade_of_alacrity")
        .item("item_belt_of_strength")
        .item("item_recipe_dragon_lance");
    s.advance(100.ms());
    s.observe(lina).item("item_dragon_lance").has.assert_true();
    s.observe(lina)
        .item("item_recipe_dragon_lance")
        .has
        .assert_false();
    s.observe(lina).max_hp.assert_eq(820);
    s.observe(lina).armor.assert_eq(fixed!(6));

    // 2. Ranged +130 attack range: at 780u c2c (732 edge-to-edge), Dragon Lance Lina fires
    //    without moving while bare Lina must walk east toward foe_r!
    let lina_start = ARENA_WEST;
    s.hero(lina).attack(foe_r);
    s.hero(bare_lina).attack(foe_r);
    s.advance(450.ms());
    s.hero(lina).stop();
    s.hero(bare_lina).stop();
    s.observe(lina).pos.assert_within(
        lina_start,
        Interval::data(
            "Dragon Lance Lina attacks at 780u without walking",
            fixed!(0)..=fixed!(2),
        ),
    );
    s.observe(bare_lina).pos.assert_within(
        offset(ARENA_WEST, 130, 120),
        Interval::data(
            "Bare Lina walks east toward foe_r: live 20 (walks in to 670u centre-to-centre), \
             dotaoss 54 (stops at 670 + 48 hulls), pinned by attack_order_walks_in_to_centre_to_centre_range_not_hull_range",
            fixed!(0)..=fixed!(55),
        ),
    );

    // 3. Duplicate Dragon Lance stacks stats (+30 AGI -> 8.5 armor, +20 STR -> 1020 HP) but does
    //    NOT stack attack range past +130 (at 880u c2c, 2x Dragon Lance Lina still walks east!).
    s.hero(lina).item("item_dragon_lance");
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(1020);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(17, 2));
    s.hero(foe_r).at(arena_east(880));
    s.advance(100.ms());
    s.hero(lina).attack(foe_r);
    s.advance(300.ms());
    s.hero(lina).stop();
    s.observe(lina).pos.assert_within(
        arena_east(65),
        Interval::data(
            "2x Dragon Lance still walks at 880u (range does not stack to +260): live 22, dotaoss 26, \
             pinned by attack_order_walks_in_to_centre_to_centre_range_not_hull_range",
            fixed!(0)..=fixed!(27),
        ),
    );

    // 4. Hurricane Pike + Dragon Lance also does NOT stack attack range past +130.
    s.hero(lina).at(ARENA_WEST).item("item_hurricane_pike");
    s.advance(100.ms());
    s.hero(lina).attack(foe_r);
    s.advance(300.ms());
    s.hero(lina).stop();
    s.observe(lina).pos.assert_within(
        arena_east(65),
        Interval::data(
            "Dragon Lance + Hurricane Pike still walks at 880u (non-stacking range): live 22, \
             dotaoss 26, pinned by attack_order_walks_in_to_centre_to_centre_range_not_hull_range",
            fixed!(0)..=fixed!(27),
        ),
    );

    // 5. Melee +25 attack range (`base_attack_range_melee = 25`): at 236u c2c, Dragon Lance Pudge
    //    attacks without moving (200+48=248), while bare Pudge must walk east (175+48=223)!
    s.hero(pudge).item("item_dragon_lance");
    s.advance(100.ms());
    s.hero(foe_m).at(offset(ARENA_WEST, 236, -160));
    let pudge_start = offset(ARENA_WEST, 0, -160);
    s.hero(pudge).attack(foe_m);
    s.advance(400.ms());
    s.hero(pudge).stop();
    s.observe(pudge).pos.assert_within(
        pudge_start,
        Interval::data(
            "Dragon Lance Pudge attacks at 236u without walking (+25 melee range)",
            fixed!(0)..=fixed!(2),
        ),
    );

    // Control: bare Pudge at same 236u separation must walk!
    s.hero(foe_m).at(offset(ARENA_WEST, 236, -300));
    s.advance(100.ms());
    s.hero(bare_pudge).attack(foe_m);
    s.advance(300.ms());
    s.hero(bare_pudge).stop();
    s.observe(bare_pudge).pos.assert_within(
        offset(ARENA_WEST, 50, -300),
        Interval::data(
            "Bare Pudge walks east at 236u: live 15 (walks in to 175u centre-to-centre), dotaoss 31 \
             (stops at 175 + 48 hulls), pinned by attack_order_walks_in_to_centre_to_centre_range_not_hull_range",
            fixed!(0)..=fixed!(32),
        ),
    );

    // 6. 2x Dragon Lance does NOT stack melee range past +25 (at 270u c2c > 248u, walks east).
    s.hero(pudge).item("item_dragon_lance");
    s.hero(foe_m).at(offset(ARENA_WEST, 270, -160));
    s.advance(100.ms());
    s.hero(pudge).attack(foe_m);
    s.advance(300.ms());
    s.hero(pudge).stop();
    s.observe(pudge).pos.assert_within(
        offset(ARENA_WEST, 50, -160),
        Interval::data(
            "2x Dragon Lance Pudge walks east at 270u (melee range does not stack): live 25, \
             dotaoss 22, pinned by attack_order_walks_in_to_centre_to_centre_range_not_hull_range",
            fixed!(0)..=fixed!(26),
        ),
    );
}

/// Manta illusions inherit Dragon Lance's `+15 AGI`, `+10 STR`, and `+130` ranged attack range;
/// backpack (>5s + 6s mute) and drop remove stats; Break and Mute do not disable stats; purely
/// passive (non-activatable).
#[test]
fn dragon_lance_illusion_backpack_drop_break_mute_and_passive() {
    // Anti-Mage L1 (AGI): STR 21 (620 HP), AGI 24 (4 armor, +15 AGI -> +15 dmg & +2.5 armor).
    // Lina L1 (ranged): Manta (+10 STR, +26 AGI, +10 INT) + Dragon Lance (+10 STR, +15 AGI) =
    //   STR 41 (1020 HP), AGI 62 (62/6 armor).
    let (mut s, [lina, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_dragon_lance", "item_manta"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(780)
            .hp(2000)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Break & Mute do not remove Dragon Lance stats (test before Manta illusions disguise hero).
    s.hero(foe).at(arena_east(400));
    s.hero(foe).control(lina, ControlKind::Break, 2.s());
    s.hero(foe).control(lina, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(1020);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(62, 6));
    s.advance(2.1.s());

    // 2. Backpack immediately removes stats; >5s + 6s mute restores them; purely passive.
    s.hero(lina).backpack("item_dragon_lance", 0);
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(820);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(47, 6));
    s.advance(5.2.s());
    s.hero(lina).unbackpack("item_dragon_lance", 0);
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(820); // 6s backpack mute active
    s.advance(6.2.s());
    s.observe(lina).max_hp.assert_eq(1020);
    s.hero(lina)
        .try_use_item("item_dragon_lance")
        .expect_any_rejected();

    // 3. Manta illusion inherits +10 STR (max_hp 1020), +15 AGI (armor 62/6), AND +130 range!
    s.hero(foe).at(arena_east(780));
    s.hero(lina).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(lina, 0);
    let ill1 = s.illusion(lina, 1);
    s.hero(lina).at(offset(ARENA_WEST, 0, 180));
    s.unit(ill1).at(offset(ARENA_WEST, 0, -300)).stop();
    s.advance(100.ms());
    s.unit(ill).at(ARENA_WEST).stop();
    s.advance(100.ms());
    s.observe(ill).max_hp.assert_eq(1020);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(62, 6));
    s.unit(ill).attack(foe);
    s.advance(450.ms());
    s.unit(ill).stop();
    s.observe(ill).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Ranged Manta illusion inherits Dragon Lance +130 range at 780u",
            fixed!(0)..=fixed!(2),
        ),
    );

    // 4. Drop removes stats immediately.
    s.hero(lina)
        .drop_item("item_dragon_lance", offset(ARENA_WEST, -40, 180));
    s.advance(300.ms());
    s.observe(lina).max_hp.assert_eq(820);
}

/// Live Dota 7029 attacks from attack range plus both hulls (a Dragon Lance Lina, `800 + 48`,
/// attacks a target `780u` away without walking; so does a Dragon Lance Pudge at `236u`), but a
/// hero that must WALK to attack keeps walking until it is within its attack range centre-to-centre:
/// bare Lina (`670` range, `290` MS = `9.667u` per tick) ordered onto a target `780u` away stops on
/// the first tick within `670u` (`664u` apart, `116u` walked), not at range plus hulls (`718u`).
#[test]
fn attack_order_walks_in_to_centre_to_centre_range_not_hull_range() {
    let (mut s, [bare, lance, foe]) = arena_facing([
        Seat::rad(Hero::LINA).held().no_auto_attack(),
        Seat::rad(Hero::LINA)
            .offset(0, 120)
            .item("item_dragon_lance")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(780)
            .hp(2000)
            .held()
            .no_auto_attack(),
    ]);
    s.hero(bare).attack(foe);
    s.hero(lance).attack(foe);
    s.advance(1.5.s());
    // Control (equal in both engines): 789u (780 east, 120 north) is inside Dragon Lance's
    // 800u range, so this Lina attacks without walking.
    s.observe(lance).pos.assert_within(
        offset(ARENA_WEST, 0, 120),
        Interval::data(
            "Dragon Lance Lina attacks at 789u without walking",
            fixed!(0)..=fixed!(1),
        ),
    );
    s.observe(bare).pos.assert_within(
        arena_east(116),
        Interval::data(
            "Bare Lina walks in to the first tick within 670u centre-to-centre (12 ticks * 9.667u)",
            fixed!(0)..=fixed!(1),
        ),
    );
}

/// Dragon Lance dynamically switches between `+130` ranged and `+25` melee attack range when
/// Troll Warlord toggles Berserker's Rage, and grants `+25` melee range to Lone Druid's Spirit Bear.
#[test]
fn dragon_lance_troll_warlord_stance_swap_and_spirit_bear_melee_range() {
    let (mut s, [troll, foe]) = arena_facing([
        Seat::rad(Hero::TROLL_WARLORD)
            .level(1)
            .learn(Ab::BERSERKERS_RAGE, 1)
            .item("item_dragon_lance")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(600)
            .hp(2000)
            .held()
            .no_auto_attack(),
    ]);

    // Ranged Troll (500 + 130 = 630 range): attacks at 600u without walking!
    s.hero(troll).attack(foe);
    s.advance(400.ms());
    s.hero(troll).stop();
    s.observe(troll).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Ranged Troll + Dragon Lance attacks at 600u without walking",
            fixed!(0)..=fixed!(2),
        ),
    );

    // Toggle melee Berserker's Rage (150 + 25 = 175 melee range + 48 hulls = 223 c2c):
    // at 210u c2c (outside bare 198, inside 223), Dragon Lance melee Troll attacks without walking!
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());
    s.hero(foe).at(arena_east(210)).hold();
    s.advance(100.ms());
    s.hero(troll).attack(foe);
    s.advance(400.ms());
    s.hero(troll).stop();
    s.observe(troll).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Melee Troll + Dragon Lance attacks at 210u without walking",
            fixed!(0)..=fixed!(2),
        ),
    );

    // Control: at 250u (> 175 + 48 = 223), melee Troll + Dragon Lance must walk east!
    s.hero(foe).at(arena_east(250)).hold();
    s.advance(100.ms());
    s.hero(troll).attack(foe);
    s.advance(300.ms());
    s.hero(troll).stop();
    s.observe(troll).pos.assert_outside(ARENA_WEST, fixed!(15));
}

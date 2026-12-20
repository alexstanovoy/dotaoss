//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Dagon 1–5
//! (`item_dagon`, `item_dagon_2..5`) and its paid recipe (`item_recipe_dagon`).

mod legacy_non_vscript;

use std::time::Duration;

use dotaoss_proto::{ControlKind, Fixed, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, ability, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn dagon_all_five_tiers_stats_damage_mana_cd_and_zero_spell_lifesteal() {
    // Dagon 1–5 (`item_dagon`..`item_dagon_5`, 7.42a build 7029):
    //   Recipe: item_point_booster (1200) + item_crown (450) + item_wizard_hat (250) +
    //           item_recipe_dagon (1100) = 3000; each upgrade + item_recipe_dagon (1100) -> 7400.
    //   Passive stats per tier (1..5):
    //     bonus_all_stats: 6 / 7 / 8 / 9 / 10
    //     bonus_health:    200 / 210 / 220 / 230 / 240
    //     bonus_mana:      350 / 375 / 400 / 425 / 450
    //     cast_range_bonus: 60 / 90 / 120 / 150 / 180
    //   Active (`cast_range 640`, `shared_cd "dagon"`):
    //     damage:   400 / 500 / 600 / 700 / 800 Magical
    //     mana:     120 / 140 / 160 / 180 / 200
    //     cooldown: 27 / 24 / 21 / 18 / 15 s
    //     Dota 7.42a: NO innate spell lifesteal (wounded caster does not heal!).
    // Lion L1: base STR 18 (560 HP), AGI 18 (3.0 armor), INT 19 (303 mana, 27.375% MR -> mult 0.72625).
    // Foe Lion L1 + Heart (+35 STR, 0 INT -> 1260 HP, 27.375% MR unchanged).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Standalone recipe grants zero stats.
    s.hero(lion).item("item_recipe_dagon");
    s.advance(100.ms());
    s.observe(lion).item("item_recipe_dagon").has.assert_true();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);

    // Combine Point Booster + Crown + Wizard Hat + Recipe -> Dagon 1.
    s.hero(lion)
        .item("item_point_booster")
        .item("item_crown")
        .item("item_wizard_hat");
    s.advance(200.ms());
    s.observe(lion).item("item_dagon").has.assert_true();
    s.observe(lion).item("item_recipe_dagon").has.assert_false();

    // Verify all 5 tiers in sequence via `item_recipe_dagon` upgrades:
    // (item_key, max_hp, max_mana, dmg_lo, dmg_hi, mana_cost, cd_secs)
    let tiers: [(&str, i32, i32, i32, i32, i32, u64); 5] = [
        ("item_dagon", 880, 725, 291, 291, 120, 27),
        ("item_dagon_2", 910, 762, 364, 364, 140, 24),
        ("item_dagon_3", 940, 799, 436, 436, 160, 21),
        ("item_dagon_4", 970, 836, 509, 509, 180, 18),
        // [live 581, dotaoss 582]: pinned by `dagon_5_on_a_27_375_mr_hero_deals_exactly_581`.
        ("item_dagon_5", 1000, 873, 581, 582, 200, 15),
    ];

    for (idx, &(key, exp_hp, exp_mana, dmg_lo, dmg_hi, mana_cost, cd_secs)) in
        tiers.iter().enumerate()
    {
        if idx > 0 {
            s.hero(lion).item("item_recipe_dagon").refresh();
            s.advance(100.ms());
        } else {
            s.hero(lion).refresh();
            s.advance(100.ms());
        }
        s.observe(lion).item(key).has.assert_true();
        s.observe(lion).max_hp.assert_eq(exp_hp);
        s.observe(lion).max_mana.assert_eq(exp_mana);

        // Set caster HP to 300 on tier 5 to verify zero innate spell lifesteal in 7.42a.
        if idx == 4 {
            s.set_hp(lion, 300);
        }
        s.set_hp(foe, 1260);
        let m = s.checkpoint();
        s.hero(lion).use_item_on(key, foe).until_cast();
        s.advance(100.ms());
        s.observe_damage_since(m, foe)
            .by_item(key)
            .assert_in(Interval::data(
                "Dagon 400..800 magic * 0.72625 (27.375% MR) = 290.5 / 363.1 / 435.8 / 508.4 / 581.0, each hit rounded up",
                dmg_lo..=dmg_hi,
            ));
        s.observe(lion).mana.assert_in(Interval::data(
            "Dagon tier mana cost deducted from full mana",
            (exp_mana - mana_cost - 1)..=(exp_mana - mana_cost + 2),
        ));
        s.observe(lion).item(key).cooldown.assert_in(Interval::data(
            "Dagon tier exact cooldown",
            (cd_secs * 1000 - 500).ms()..=(cd_secs * 1000).ms(),
        ));
        if idx == 4 {
            // 7.42a removed Dagon spell lifesteal: Lion stays at ~300 HP (0.1s regen = +0.3 HP).
            s.observe(lion).hp.assert_in(Interval::data(
                "Dagon 5 has 0% spell lifesteal in 7.42a (wounded caster stays at ~300 HP)",
                300..=302,
            ));
        }
    }

    // Spell Amp (Kaya +6% in 7.42a) scales Dagon 5: 800 * 1.06 * 0.72625 = 615.86 -> 615..617.
    s.hero(lion).item("item_kaya").refresh();
    s.set_hp(foe, 1360);
    s.advance(100.ms());
    let m_amp = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_5", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_amp, foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Dagon 5 + Kaya (+6% spell amp in 7.42a) on 27.375% MR = 615.86",
            615..=617,
        ));
}

#[test]
fn dagon_instant_illusion_kill_cast_range_and_duplicate_non_stacking() {
    // 1. Dagon 1 (400 dmg) instantly kills a tanky Manta illusion (>1400 HP)!
    // 2. Dagon 5 (+180 cast_range_bonus) extends both Dagon itself (640 + 180 = 820u)
    //    and Lion Hex (550 + 180 = 730u) without walking.
    // 3. Two Dagon 5s do NOT stack cast range (stays +180 -> 730u Hex, walks at 820u)
    //    and share `"dagon"` cooldown (blocks second Dagon cast).
    // 4. Upgrading Dagon 1 (on 27s CD) into Dagon 2 inherits cooldown (`shared_cd "dagon"`).
    let (mut s, [lion, foe, range_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .learn(ability("lion_voodoo"), 1)
            .at(ARENA_WEST)
            .item("item_dagon"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart")
            .item("item_manta"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(700)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Spawn high-HP Dire Manta illusion (Lion 560 + Heart 800 + Manta 200 = 1560 HP) -> Dagon 1 kills it!
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(foe, 0);
    s.observe(ill).max_hp.assert_eq(1560);
    s.hero(lion).use_item_on("item_dagon", ill).until_cast();
    s.advance(100.ms());
    s.observe(ill).alive.assert_false();

    // 2. Upgrading Dagon 1 (currently on ~27s CD) into Dagon 2 inherits CD!
    s.hero(lion).item("item_recipe_dagon");
    s.advance(100.ms());
    s.observe(lion).item("item_dagon_2").has.assert_true();
    s.observe(lion)
        .item("item_dagon_2")
        .cooldown
        .assert_in(Interval::data(
            "Upgrading Dagon 1 mid-CD into Dagon 2 preserves cooldown (~26.7s)",
            25.5.s()..=27.0.s(),
        ));

    // 3. Upgrade to Dagon 5 -> +180 cast range extends Hex (550 + 180 = 730u) and Dagon (640 + 180 = 820u).
    s.hero(lion)
        .item("item_recipe_dagon")
        .item("item_recipe_dagon")
        .item("item_recipe_dagon")
        .refresh();
    s.advance(100.ms());
    s.observe(lion).item("item_dagon_5").has.assert_true();
    s.hero(lion)
        .cast_on(ability("lion_voodoo"), range_foe)
        .until_cast();
    s.observe(lion).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Dagon 5 (+180) extends Lion Hex to 730u (no walk at 700u)",
            Fixed::ZERO..=Fixed::from_int(1),
        ),
    );
    s.observe(range_foe).hexed.assert_true();

    // 4. Add a second Dagon 5: cast range does NOT stack, and casting first Dagon 5 puts
    //    shared `"dagon"` CD on the second (blocks recast).
    s.hero(lion).item("item_dagon_5").refresh();
    s.dispel(range_foe, true, false);
    s.hero(range_foe).at(arena_east(800));
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_dagon_5", range_foe)
        .until_cast();
    s.observe(lion).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Dagon 5 cast range is 640 + 180 = 820u (no walk at 800u)",
            Fixed::ZERO..=Fixed::from_int(1),
        ),
    );
    s.hero(lion)
        .try_use_item_on("item_dagon_5", range_foe)
        .expect_any_rejected();
}

#[test]
fn dagon_linkens_lotus_bkb_silence_mute_illusion_and_recipe() {
    // 1. Linken's Sphere blocks Dagon (0 dmg, Linken's goes on CD).
    // 2. Lotus Orb reflects Dagon 5 back onto caster (both take 581 magic dmg).
    // 3. Debuff Immunity (BKB) blocks Dagon (0 dmg).
    // 4. Silenced hero CAN cast Dagon; Muted hero CANNOT.
    // 5. Manta illusion inherits Dagon 5 all stats (+10 STR/AGI/INT) + flat HP (+240) + flat mana (+450).
    let (mut s, [lion, linkens_foe, lotus_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dagon_5")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_heart")
            .item("item_sphere"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .item("item_heart")
            .item("item_lotus_orb"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(500)
            .item("item_heart")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Linken's blocks Dagon 5.
    let m1 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_dagon_5", linkens_foe)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, linkens_foe).assert_eq(0);
    s.observe(linkens_foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's popped by Dagon 5",
            13.0.s()..=14.0.s(),
        ));

    // 2. Lotus reflects Dagon 5 back onto Lion (Lion has Heart + Dagon 5: INT 29 -> MR 28.625%,
    //    800 * 0.71375 = 571.0; lotus_foe Lion + Heart + Lotus: INT 19 -> MR 27.375%, 800 * 0.72625 = 581.0).
    s.hero(lion).refresh();
    s.hero(lotus_foe)
        .use_item_on("item_lotus_orb", lotus_foe)
        .until_cast();
    let m2 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_dagon_5", lotus_foe)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, lotus_foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Lotus foe takes Dagon 5: 800 * 0.72625 = 581.0 [live 581, dotaoss 582: see dagon_5_on_a_27_375_mr_hero_deals_exactly_581]",
            581..=582,
        ));
    s.observe_damage_since(m2, lion)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Reflected Dagon 5 hits Lion: 800 * 0.71375 (28.625% MR) = 571.0 [live 571, dotaoss 572: see dagon_5_on_a_27_375_mr_hero_deals_exactly_581]",
            571..=572,
        ));

    // 3. BKB (+60% MR in 7.42a): Dagon 5 still hits BKB'd enemy for reduced magic damage:
    //    800 * 0.72625 * 0.40 = 232.4 (232..=234)!
    s.hero(lion).refresh();
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m3 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_dagon_5", bkb_foe)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m3, bkb_foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Dagon 5 through BKB (+60% MR): 800 * 0.72625 * 0.40 = 232.4",
            232..=234,
        ));

    // 4. Manta illusion inherits Dagon 5 stats: Lion (560/303) + Heart (800/0) + Dagon 5 (440/570) + Manta (200/120)
    //    = max_hp 2000, max_mana 993.
    s.hero(lion).item("item_manta").refresh();
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(2000);
    s.observe(ill).max_mana.assert_eq(993);

    // 5. Silenced -> CAN cast Dagon 5; Muted -> CANNOT (hard-stopping check last).
    s.hero(lion)
        .refresh()
        .control(Target::None, ControlKind::Silence, 2.s());
    let m5 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_dagon_5", lotus_foe)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m5, lotus_foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Silenced Lion still casts Dagon 5: 581.0 [live 581, dotaoss 582: see dagon_5_on_a_27_375_mr_hero_deals_exactly_581]",
            581..=582,
        ));

    s.hero(lion).refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_dagon_5", lotus_foe)
        .expect_any_rejected();
}

#[test]
fn dagon_recipe_non_activatable() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_recipe_dagon"),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    s.observe(lion).item("item_recipe_dagon").has.assert_true();
    s.hero(lion)
        .try_use_item("item_recipe_dagon")
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Dagon ordered mid-TP Scroll waits for the teleport to land on live Dota 7.42a (item_cd.item_dagon 0 at +1s, then the TP lands >1000u away), while dotaoss uses it at once and cancels the TP (item_cd.item_dagon 26.2s at +1s, caster still at the start)"]
fn dagon_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`UNIT_TARGET` (enemy)): the item stays unused mid-channel and the caster
    // teleports, then the order runs. `dotaoss` (`match_world.rs` `interrupt`) uses the item at
    // once and cancels the TP.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dagon")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(450),
    ])
    .passive()
    .build();

    s.hero(lion).use_item_on("item_dagon", foe).until_cast();
    s.observe(lion)
        .item("item_dagon")
        .cooldown
        .assert_in(Interval::data(
            "Dagon 27s cooldown starts at once outside a channel",
            26.9.s()..=27.s(),
        ));
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_item_on("item_dagon", foe);
    s.advance(800.ms());
    s.observe(lion)
        .item("item_dagon")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}

#[test]
#[ignore = "pv3 RED: Dagon 5 on a 27.375% MR hero deals exactly 800 * 0.72625 = 581 on live Dota 7.42a (damage_taken.item_dagon_5 581), while dotaoss deals 582 (Q16.16 MR multiplier 47596/65536 = 0.7262573 -> 581.006, rounded up)"]
fn dagon_5_on_a_27_375_mr_hero_deals_exactly_581() {
    // Live Dota 7.42a (`7029`): 800 magic on Lion L1 (27.375% MR) is exactly 581.0 and costs
    // 581 HP. `dotaoss` multiplies by a Q16.16 `1 - 0.27375` that rounds up to 0.7262573, deals
    // 581.006 and charges 582 HP (each hit's loss is rounded up).
    // Control (same Dagon 5 hit, non-integer product): through BKB (+60% MR) the hit is
    // 800 * 0.72625 * 0.40 = 232.4 -> 233 in both engines.
    let (mut s, [lion, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dagon_5"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(500)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m0 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_dagon_5", bkb_foe)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m0, bkb_foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Dagon 5 through BKB: 800 * 0.72625 * 0.40 = 232.4, rounded up",
            233..=233,
        ));

    s.hero(lion).refresh();
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_5", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Dagon 5: 800 * 0.72625 = 581.0 exactly",
            581..=581,
        ));
}

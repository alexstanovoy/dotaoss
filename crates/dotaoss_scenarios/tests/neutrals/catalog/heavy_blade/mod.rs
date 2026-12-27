//! Dota 7.42a (`build 7029`) parity tests for Witchbane (`item_heavy_blade`, T4 artifact).

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item};

mod legacy_non_vscript;

#[test]
fn heavy_blade_passive_max_mana_scaling_creep_zero_bkb_miss_controls_and_manta() {
    // Witchbane (`item_heavy_blade`, T4 artifact) passive Subjugate:
    // - Every attack hit deals `4%` of target's `max_mana` as Magical damage
    //   (`by_item("item_heavy_blade")`).
    // - Scales with target max_mana (303 bare vs 1153 with 2x Soul Booster).
    // - Deals 0 on 0-mana enemy lane creeps.
    // - Blocked by BKB; does not proc on Windrun miss.
    // - Probe Mute/Break and Manta illusion behavior on live Dota 7029!
    let (mut s, [lion, bare_foe, rich_foe, wr]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::MANTA)
            .neutral(
                4,
                "item_heavy_blade",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item(ItemId::HEART), // 303 max_mana
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .item(ItemId::HEART)
            .item("item_black_king_bar")
            .items([ItemId::SOUL_BOOSTER; 2]), // 303 + 850 = 1153 max_mana!
        Seat::dire(HeroId::WINDRUNNER)
            .level(1)
            .east(500)
            .skills(&[(Ab::WINDRUN, 1)]),
    ])
    .passive()
    .build();

    // 1. Bare foe (303 max_mana, 3.0 armor, 26.425% MR):
    //    Lion + Manta attack (58..64 * 0.84746 = 49.2..54.2) + Witchbane 4% * 303 * 0.73575 (8.92)
    //    = 58.1..63.1 (57..=64 total)!
    let m1 = s.checkpoint();
    s.hero(lion).attack(bare_foe).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m1, bare_foe)
        .total()
        .assert_in(Interval::data(
            "Witchbane vs 303 max_mana foe: attack (49..54) + 4% magic (8.9) = 57..64",
            57..=64,
        ));

    // 2. High-mana foe (1153 max_mana, 3.0 armor, 26.425% MR):
    //    attack (49.2..54.2) + Witchbane 4% * 1153 * 0.73575 (33.93) = 83.1..88.2 (82..=89 total)!
    let m2 = s.checkpoint();
    s.hero(lion).attack(rich_foe).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m2, rich_foe)
        .total()
        .assert_in(Interval::data(
            "Witchbane vs 1153 max_mana foe: attack (49..54) + 4% magic (33.9) = 82..89",
            82..=89,
        ));

    // 3. 0-mana enemy melee lane creep (2 armor -> 0.8929 phys mult): 0 Witchbane bonus!
    //    Bare attack = 58..64 * 0.8929 = 51.8..57.1 (51..=58 total)!
    let creep = s.spawn_demo_melee_creep(lion, Team::Dire, arena_east(150));
    s.advance(100.ms()); // Allow spawned creep to become targetable in live Dota!
    let m_creep = s.checkpoint();
    s.hero(lion)
        .attack(creep)
        .until_damage_on(creep)
        .stop()
        .hold();
    s.advance(100.ms());
    s.observe_damage_since(m_creep, creep)
        .total()
        .assert_in(Interval::data(
            "0-mana 2-armor creep takes bare attack only (51..58), 0 Witchbane bonus",
            51..=58,
        ));

    // 4. BKB on rich_foe (60% MR Debuff Immunity -> 46.12 * 0.73575 * 0.40 = 13.57):
    //    attack (49.2..54.2) + BKB-reduced Witchbane (13.6) = 62.8..67.8 (61..=69 total)!
    s.hero(rich_foe).use_item("item_black_king_bar");
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(lion).attack(rich_foe).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, rich_foe)
        .total()
        .assert_in(Interval::data(
            "Witchbane vs BKB 1153-mana foe: attack (49..54) + 60%-MR magic (13.6) = 61..69",
            61..=69,
        ));

    // 5. Windrun miss -> 0 total damage!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_miss = s.checkpoint();
    s.hero(lion).attack(wr).until_launched().stop().hold();
    s.advance(600.ms());
    s.observe_damage_since(m_miss, wr).total().assert_eq(0);

    // 6. Mute & Break: passive still procs on bare_foe (57..64 total)!
    s.hero(lion).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    let m_mb = s.checkpoint();
    s.hero(lion).attack(bare_foe).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m_mb, bare_foe)
        .total()
        .assert_in(Interval::data(
            "Witchbane passive persists through Mute and Break (57..64 total)",
            57..=64,
        ));

    // 7. Manta illusion does NOT proc Witchbane (deals bare 25% attack = ~12..16 total on rich_foe)!
    s.advance(9500.ms());
    s.hero(lion).use_item(ItemId::MANTA);
    s.advance(200.ms());
    let ill1 = s.illusion(lion, 0);
    let ill2 = s.illusion(lion, 1);
    s.hero(lion).destroy(ill2);
    s.unit(ill1).stop();
    s.advance(700.ms());
    let m_ill = s.checkpoint();
    s.unit(ill1).attack(rich_foe).until_hit().stop();
    s.advance(100.ms());
    s.observe_damage_since(m_ill, rich_foe)
        .total()
        .assert_in(Interval::data(
            "Manta illusion deals bare 25% attack (~13) with 0 Witchbane mana-damage proc",
            11..=16,
        ));
    s.hero(lion).destroy(ill1);
}

#[test]
fn heavy_blade_active_cleanse_dispels_ally_debuff_and_enemy_buff_aoe_octarine_bkb_silence_and_mute()
{
    // Witchbane (`item_heavy_blade`) active Cleanse:
    // - 50 mana, 24s CD (19.2s w/ Octarine Core), 700 cast range, 300 AoE (340 w/ Chasm Stone).
    // - Basic-dispels allies' debuffs AND enemies' buffs in the same AoE, dealing 0 damage.
    // - Does NOT dispel BKB'd enemies (`SPELL_IMMUNITY_ENEMIES_NO`).
    // - Probe BKB'd ally dispel on live Dota 7029!
    // - Allowed while Silenced; blocked while Muted.
    let (mut s, [caster, ally, wr, foe_diffusal]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral(
            4,
            "item_heavy_blade",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(250)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::WINDRUNNER)
            .level(1)
            .east(350)
            .skills(&[(Ab::WINDRUN, 1)])
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(450)
            .item(ItemId::DIFFUSAL_BLADE)
            .item("item_desolator"),
    ])
    .passive()
    .build();

    // 1. Single Cleanse at east(300) hits BOTH ally (250u, 50u away) AND enemy WR (350u, 50u away):
    //    Dispels ally's Diffusal Inhibit slow AND WR's Windrun buff, deals 0 damage, costs 50 mana,
    //    and puts Witchbane on 24.0s CD!
    s.hero(foe_diffusal)
        .use_item_on(ItemId::DIFFUSAL_BLADE, ally);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.observe(wr).has_effect(Ef::WINDRUN).assert_true();

    s.set_mana(caster, 250);
    let m_cleanse = s.checkpoint();
    s.hero(caster).use_neutral_on(arena_east(300)).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.observe(wr).has_effect(Ef::WINDRUN).assert_false();
    s.observe_damage_since(m_cleanse, wr).total().assert_eq(0);
    s.observe(caster).mana.assert_in(Interval::data(
        "Witchbane Cleanse costs 50 mana (250 -> 200)",
        200..=201,
    ));
    s.observe(caster)
        .item("item_heavy_blade")
        .cooldown
        .assert_in(Interval::data(
            "Witchbane Cleanse 24s CD minus ~0.1s elapsed",
            23_700.ms()..=24_000.ms(),
        ));

    // 2. AoE boundary 300u vs 325u + Chasm Stone (+40 AoE -> 340u):
    //    Cast at east(300) with WR at east(625) (325u away -> OUTSIDE 300u bare!): WR keeps Windrun!
    s.hero(caster).refresh_hero(true, true);
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).at(arena_east(625));
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.advance(100.ms());
    s.hero(caster).use_neutral_on(arena_east(300)).until_cast();
    s.advance(100.ms());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_true();

    // Grant Chasm Stone (+40 AoE -> 340u) -> NOW WR at 325u IS dispelled!
    s.hero(caster).refresh_hero(true, true);
    s.hero(caster).item("item_chasm_stone");
    s.advance(100.ms());
    s.hero(caster).use_neutral_on(arena_east(300)).until_cast();
    s.advance(100.ms());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_false();

    // 3. Octarine Core (-20% CD -> 19.2s):
    s.hero(caster).refresh_hero(true, true);
    s.hero(caster).item("item_octarine_core");
    s.advance(100.ms());
    s.hero(caster).use_neutral_on(arena_east(300)).until_cast();
    s.advance(100.ms());
    s.observe(caster)
        .item("item_heavy_blade")
        .cooldown
        .assert_in(Interval::data(
            "Octarine Core cuts Witchbane Cleanse CD 24s -> 19.2s",
            18_900.ms()..=19_200.ms(),
        ));

    // 4. Silenced caster CAN cast Cleanse; Muted caster CANNOT cast Cleanse!
    s.hero(caster).refresh_hero(true, true);
    s.hero(foe_diffusal).refresh_hero(true, true);
    s.hero(foe_diffusal)
        .use_item_on(ItemId::DIFFUSAL_BLADE, ally);
    s.hero(caster).control(caster, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(caster).use_neutral_on(arena_east(250)).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();

    // Muted blocks Cleanse:
    s.advance(2500.ms());
    s.hero(caster).refresh_hero(true, true);
    s.hero(foe_diffusal).refresh_hero(true, true);
    s.hero(foe_diffusal)
        .use_item_on(ItemId::DIFFUSAL_BLADE, ally);
    s.hero(caster).mute(2.s());
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_heavy_blade", arena_east(250))
        .expect_any_rejected();
    s.observe(ally)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();

    // 5. BKB'd ALLY: ally pops BKB, gets hit by Desolator Corruption (BKB-piercing,
    //    Basic-dispellable), then Witchbane Cleanse dispels it off the BKB'd ally!
    s.advance(2500.ms());
    s.hero(caster).refresh_hero(true, true);
    s.hero(ally).use_item("item_black_king_bar");
    s.advance(100.ms());
    s.hero(foe_diffusal).attack(ally).until_hit().stop().hold();
    s.observe(ally)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.hero(caster).use_neutral_on(arena_east(250)).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_false();
}

#[test]
fn heavy_blade_active_cleanse_dispels_enemy_buffs_through_bkb() {
    // Verified on live Dota 7.42a (`build 7029`): Witchbane Cleanse dispels a BKB'd enemy's
    // Windrun buff (`modifier_windrunner_windrun` transitions true -> false while debuff_immune).
    // Control (same Cleanse, equal in both engines): a second Windrunner without BKB inside the
    // same area loses Windrun.
    let (mut s, [caster, wr_bkb, wr]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral(
            4,
            "item_heavy_blade",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::WINDRUNNER)
            .level(1)
            .east(350)
            .skills(&[(Ab::WINDRUN, 1)])
            .item("item_black_king_bar"),
        Seat::dire(HeroId::WINDRUNNER)
            .level(1)
            .offset(350, 100)
            .skills(&[(Ab::WINDRUN, 1)]),
    ])
    .passive()
    .build();

    s.hero(wr_bkb).cast(Ab::WINDRUN).until_cast();
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(wr_bkb).use_item("item_black_king_bar");
    s.advance(100.ms());
    s.observe(wr_bkb).has_effect(Ef::WINDRUN).assert_true();
    s.observe(wr).has_effect(Ef::WINDRUN).assert_true();
    s.observe(wr_bkb).debuff_immune.assert_true();
    s.hero(caster)
        .use_neutral_on(arena_offset(350, 50))
        .until_cast();
    s.advance(100.ms());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_false();
    s.observe(wr_bkb).has_effect(Ef::WINDRUN).assert_false();
}

/// Live Dota 7029: Witchbane's passive Subjugate (`4%` target max mana as Magical damage) is
/// reported as attack damage (`inflictor = None`, `by_item("item_heavy_blade") == 0`), not under
/// `item_heavy_blade`.
#[test]
#[ignore = "pv3 RED: Witchbane Subjugate attaches item_heavy_blade inflictor instead of reporting bonus damage as attack damage (live act by_item=0 by_attack=77; dotaoss SOFT by_item=34 by_attack=45)"]
fn heavy_blade_subjugate_damage_is_reported_as_attack_damage_not_item_inflictor() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral(
            4,
            "item_heavy_blade",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item(ItemId::HEART)
            .items([ItemId::SOUL_BOOSTER; 2]), // 1153 max_mana -> 4% * 0.72625 = 33.5 bonus magic
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).stop().hold();
    s.advance(100.ms());
    // Control: total damage includes both physical attack (~42..48) and Subjugate (~33..34) = 74..83.
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data("Attack + 4% max_mana Subjugate", 73..=84));
    // Live attributes 0 damage to `item_heavy_blade` and puts the full amount under `by_attack()`.
    s.observe_damage_since(m, foe)
        .by_item("item_heavy_blade")
        .assert_eq(0);
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Full attack + Subjugate reported as attack damage",
            73..=84,
        ));
}

/// Live Dota 7029: Witchbane Cleanse does not dispel invisible enemies inside the AoE, and Chasm
/// Stone (+40 AoE -> 340u) extends Cleanse's dispel reach for allies as well as enemies.
#[test]
fn heavy_blade_cleanse_skips_invisible_enemy_and_scales_ally_aoe_with_chasm_stone() {
    let (mut s, [caster, ally, bh, foe_diff]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral(
            4,
            "item_heavy_blade",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(625),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .level(10)
            .offset(300, 100)
            .learn(Ab::SHADOW_WALK, 4),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(720)
            .item(ItemId::DIFFUSAL_BLADE),
    ])
    .passive()
    .build();

    // 1. Invisible enemy Bounty Hunter inside 300u AoE is NOT dispelled by Cleanse.
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(1.2.s());
    s.observe(bh).invisible.assert_true();
    s.hero(caster)
        .use_neutral_on(arena_offset(300, 100))
        .until_cast();
    s.advance(150.ms());
    s.observe(bh).invisible.assert_true();

    // 2. Ally at 325u from cast center (east 300 -> east 625): outside bare 300u AoE, inside 340u
    //    with Chasm Stone!
    s.hero(caster).refresh_hero(true, true);
    s.hero(foe_diff)
        .use_item_on(ItemId::DIFFUSAL_BLADE, ally)
        .until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.hero(caster).use_neutral_on(arena_east(300)).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();

    s.hero(caster)
        .refresh_hero(true, true)
        .item("item_chasm_stone");
    s.advance(100.ms());
    s.hero(caster).use_neutral_on(arena_east(300)).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
}

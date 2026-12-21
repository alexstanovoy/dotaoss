//! Lycan Howl and Feral Impulse tests: all ranks, Day 2000u (+ wolves + Gleipnir) vs Night global,
//! L10R -3 armor, L25R total attack damage reduction vs spell damage, Basic dispel, BKB dormancy,
//! Status Resistance, Feral Impulse global aura on owned units (wolves, dominated creeps), Break,
//! and Lycan death aura linger (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Team,
};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{WOLF_KEYS, fx};

#[test]
fn lycan_howl_all_ranks_mana_cd_armor_base_damage_reduction_duration_dispel_and_l10r() {
    // Howl: mana 40 all ranks, CD 22/20/18/16, duration 8.0s, Basic dispellable.
    // Armor reduction: -4/-5/-6/-7 (+L10R -3 -> -10 at R4).
    // Base attack damage reduction: -25/-30/-35/-40% (does NOT reduce bonus green damage like Demon Edge +40!).
    // Target: L1 Lion (armor 3.0, base dmg 29..=35 + 19 INT = 48..=54, avg 51) + Demon Edge (+40 green -> avg 91).
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(12),
        Seat::dire(HeroId::LION)
            .east(300)
            .item("item_demon_edge")
            .item(ItemId::HEART),
    ])
    .day()
    .passive()
    .build();

    // Control: Lion armor 3.0, avg dmg = 51 base + 40 bonus = 91.
    s.observe(foe).armor.assert_eq(fx(3));
    s.observe(foe).attack_damage.assert_eq(91);

    // (cd_s, armor_red, dmg_red_pct)
    // Base avg = 51 -> reduced by pct -> 51*(1-pct) + 40 bonus:
    //   R1 (25%): 38.25 + 40 = 78; R2 (30%): 35.7 + 40 = 76; R3 (35%): 33.15 + 40 = 73; R4 (40%): 30.6 + 40 = 71.
    let ranks: [(u64, i32, i32); 4] = [(22, 4, 78), (20, 5, 76), (18, 6, 73), (16, 7, 71)];
    for (cd_s, armor_red, exp_dmg) in ranks {
        s.hero(lycan)
            .learn(Ab::HOWL, 1)
            .refresh_hero(true, true)
            .set_vitals(None, Some(200));
        s.hero(foe).dispel(false, false);
        s.advance(100.ms());

        s.hero(lycan).cast(Ab::HOWL).until_cast();
        s.observe(lycan)
            .mana
            .assert_in(Interval::data("Howl 40 mana cost", 159..=163));
        s.observe(lycan)
            .ability(Ab::HOWL)
            .cooldown
            .assert_in(Interval::data(
                "Howl CD",
                (cd_s * 1000 - 400).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe(foe).has_effect(Ef::HOWL).assert_true();
        s.observe(foe).armor.assert_eq(fx(3 - armor_red));
        s.observe(foe).attack_damage.assert_in(Interval::data(
            "Howl reduces ONLY base damage, Demon Edge +40 intact",
            (exp_dmg - 1)..=(exp_dmg + 1),
        ));
    }

    // L10R (-3 additional Howl armor -> -10 total -> 3 - 10 = -7 armor!).
    s.hero(lycan)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    s.observe(foe).armor.assert_eq(fx(-7));

    // Basic dispel removes Howl cleanly.
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::HOWL).assert_false();
    s.observe(foe).armor.assert_eq(fx(3));

    // Duration timeline (8.0s) & Status Resistance (S&Y 20% -> 6.4s):
    s.hero(foe).item(ItemId::SANGE_AND_YASHA);
    s.hero(lycan)
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    s.advance(6.0.s());
    s.observe(foe).has_effect(Ef::HOWL).assert_true();
    s.advance(800.ms());
    s.observe(foe).has_effect(Ef::HOWL).assert_false();
}

#[test]
fn lycan_howl_day_2000u_radius_from_lycan_and_wolves_gleipnir_vs_night_global_and_bkb() {
    // Daytime: Howl affects enemies within 2000u (+60 with Gleipnir -> 2060u) of Lycan OR his wolves;
    // does NOT hit at 2500u. Nighttime: GLOBAL (hits 2500u away!).
    // BKB dispels Howl and suppresses new Howl dormantly (armor untouched!).
    let (mut s, [lycan, foe_far]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(10)
            .skills(&[(Ab::SUMMON_WOLVES, 1), (Ab::HOWL, 4)]),
        Seat::dire(HeroId::LION)
            .east(2040)
            .item("item_black_king_bar"),
    ])
    .day()
    .passive()
    .build();

    // 1. Bare Daytime radius = 2000u (Lion hull 24 -> 2040 > 2024 misses!).
    s.hero(lycan).cast(Ab::HOWL).until_cast();
    s.observe(foe_far).has_effect(Ef::HOWL).assert_false();

    // 2. Gleipnir (+60 AoE -> 2060u + 24 hull = 2084): NOW hits at 2040u!
    s.hero(lycan)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    s.observe(foe_far).has_effect(Ef::HOWL).assert_true();

    // Move foe_far to 2500u -> outside even Gleipnir radius during Day.
    s.hero(foe_far).at(arena_east(2500)).dispel(false, false);
    s.hero(lycan)
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    s.observe(foe_far).has_effect(Ef::HOWL).assert_false();

    // 3. Daytime with a Lycan wolf standing at +1000 (1500u from foe_far <= 2000u): HITS!
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[0], 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[0], 1);
    s.unit(w0).at(arena_east(1000)).hold();
    s.unit(w1).hold();
    s.hero(lycan)
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    s.observe(foe_far).has_effect(Ef::HOWL).assert_true();
    s.observe(foe_far).armor.assert_eq(fx(-4));

    // 4. Destroy wolves, clear Howl, switch to NIGHT -> hits globally at 2500u with NO wolves!
    s.hero(lycan).destroy(w0).destroy(w1);
    s.hero(foe_far).dispel(false, false);
    s.time_of_day(true);
    s.hero(lycan)
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    s.observe(foe_far).has_effect(Ef::HOWL).assert_true();
    s.observe(foe_far).armor.assert_eq(fx(-4));

    // 5. BKB dispels existing Howl and suppresses new Howl armor reduction.
    s.hero(foe_far).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(foe_far).armor.assert_eq(fx(3));
    s.hero(lycan)
        .refresh_hero(true, true)
        .cast(Ab::HOWL)
        .until_cast();
    s.observe(foe_far).armor.assert_eq(fx(3));
}

#[test]
fn lycan_howl_l25r_reduces_total_attack_damage_including_bonus_but_not_spell_damage() {
    // L25R (`total_attack_damage_reduction`): Howl reduces BOTH base AND bonus attack damage by 40%,
    // while NOT reducing spell damage (Lion R1 Finger of Death = 570 Magical -> 383 vs L25 Lycan 32.975% MR)!
    // Use ranged Sniper ally as target of Lion's attack to avoid melee damage-block randomness.
    let (mut s, [lycan, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(25)
            .learn(Ab::HOWL, 4)
            .talent(TalentSlot::of::<7>())
            .item(ItemId::HEART),
        Seat::rad(HeroId::SNIPER)
            .east(120)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(6)
            .learn(Ab::FINGER_OF_DEATH, 1)
            .item("item_rapier") // +350 bonus green attack damage!
            .held()
            .no_auto_attack(),
    ])
    .day()
    .build();

    // L6 Lion base dmg = 65..=71 (avg 68) + 350 Rapier = 415..=421!
    // L1 Sniper armor = 27/6 = 4.5 -> phys mult 100/127 = 0.7874 (ranged = zero melee block!).
    // Positive control BEFORE Howl: (415..=421) * 0.7874 = 327..=332!
    let m_atk0 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m_atk0, ally)
        .by_attack()
        .assert_in(Interval::data(
            "L6 Lion + Rapier attack on ranged Sniper before L25R Howl",
            325..=335,
        ));

    // Positive control: L25R Howl cuts TOTAL attack damage (base + Rapier) by 40% -> 60% of 330 = 196..=200!
    s.hero(lycan).cast(Ab::HOWL).until_cast();
    s.observe(lion).has_effect(Ef::HOWL).assert_true();
    let m_atk1 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m_atk1, ally)
        .by_attack()
        .assert_in(Interval::data(
            "L6 Lion + Rapier attack under L25R Howl (-40% total attack)",
            194..=203,
        ));

    // Finger of Death R1 (570 Magical) vs L25 Lycan (INT 63.8 -> MR = 32.975% -> mult 0.67025):
    //   Live Dota 7029: full 570 * 0.67025 = 382..=383 (dotaoss wrongly cuts by 40% to ~229!).
    let m_spell = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, lycan)
        .until_damage_on(lycan);
    s.observe_damage_since(m_spell, lycan)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "L25R Howl must NOT reduce spell damage (R1 Finger 570 * 0.67025 = 382)",
            378..=386,
        ));
}

#[test]
fn lycan_feral_impulse_all_ranks_global_owned_units_regen_and_break() {
    // Feral Impulse: R1..R4 +10/20/30/40% base attack damage and +2/4/6/8 HP/s regen
    // globally for Lycan-controlled units (wolves at +1400, dominated melee creep).
    // Break suppresses Feral Impulse across owned units!
    // (Note: dotaoss_testkit VScript exporter omits SetControllableByPlayer on spawned rad_0, so
    // live Dota modifier_lycan_feral_impulse_aura skips rad_0 itself while applying to wolves/creeps.)
    let (mut s, [lycan, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(10)
            .learn(Ab::SUMMON_WOLVES, 1)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();

    // Spawn R1 wolf (base dmg 22, global distance +1400) & dominated melee creep (base dmg 21 + HotD -> 46? check creep dmg).
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[0], 0);
    s.unit(w0).at(arena_east(1400)).hold();
    let creep = s.spawn_demo_melee_creep(lycan, Team::Dire, arena_east(200));
    s.unit(creep).hold();
    s.hero(lycan)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.unit(creep).hold();

    // Control before learning Feral Impulse: R1 wolf damage = 22, no FERAL_IMPULSE effect.
    s.observe(w0).has_effect(Ef::FERAL_IMPULSE).assert_false();
    s.observe(w0).attack_damage.assert_in(Interval::data(
        "R1 wolf base dmg before Feral Impulse",
        21..=23,
    ));

    // Rank sweep R1..R4 on R1 wolf (22 base -> +10/20/30/40% = 24/26/28/30) and dominated creep!
    for exp_w_dmg in [24, 26, 28, 30] {
        s.hero(lycan).learn(Ab::FERAL_IMPULSE, 1);
        s.advance(200.ms());
        s.observe(w0).has_effect(Ef::FERAL_IMPULSE).assert_true();
        s.observe(creep).has_effect(Ef::FERAL_IMPULSE).assert_true();
        s.observe(w0).attack_damage.assert_in(Interval::data(
            "R1 wolf + Feral Impulse R1..R4 (+10/20/30/40% of 22)",
            (exp_w_dmg - 1)..=(exp_w_dmg + 1),
        ));
    }

    // Break suppresses Feral Impulse bonus damage on Lycan's owned units (wolf drops 30 -> 22)!
    // Note: on live Dota 7029 Break keeps the aura modifier attached while zeroing its bonuses,
    // so assert the functional damage drop after 0.7s rather than modifier removal.
    s.hero(lycan).break_passives(3.s());
    s.advance(700.ms());
    s.observe(w0).attack_damage.assert_in(Interval::data(
        "Broken Lycan wolf drops to base 22 dmg",
        21..=23,
    ));
    s.wait_status_end(lycan, StatusFlags::BROKEN);
    s.advance(200.ms());
    s.observe(w0).attack_damage.assert_in(Interval::data(
        "Wolf regains +40% Feral Impulse (30 dmg) after Break ends",
        29..=31,
    ));
}

#[test]
#[ignore = "pv3 RED: dotaoss truncates Feral Impulse's base damage bonus separately on the minimum damage and the spread, so a 46-damage dominated creep reads 54/63 at R2/R4 instead of live floor(46 * 1.2/1.4) = 55/64"]
fn lycan_feral_impulse_bonus_scales_average_base_damage() {
    // Live Dota 7029 scales the creep's average base damage in float32:
    //   floor(46 * 1.1 / 1.2 / 1.3 / 1.4) = 50 / 55 / 59 / 64.
    // dotaoss adds floor(44 * pct) to the 44 minimum and floor(4 * pct) to the 4-point spread:
    //   50 / 54 / 59 / 63.
    let (mut s, [lycan, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(10)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(lycan, Team::Dire, arena_east(200));
    s.unit(creep).hold();
    s.hero(lycan)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.unit(creep).hold();
    // Control: the dominated creep averages 46 damage before Feral Impulse in both engines.
    s.observe(creep).attack_damage.assert_in(Interval::data(
        "Helm of the Dominator melee creep average damage",
        46..=46,
    ));

    for exp_dmg in [50, 55, 59, 64] {
        s.hero(lycan).learn(Ab::FERAL_IMPULSE, 1);
        s.advance(200.ms());
        s.observe(creep).has_effect(Ef::FERAL_IMPULSE).assert_true();
        s.observe(creep).attack_damage.assert_in(Interval::data(
            "floor(46 * (1 + Feral Impulse 10/20/30/40%))",
            exp_dmg..=exp_dmg,
        ));
    }
}

#[test]
fn lycan_feral_impulse_clears_on_owned_units_when_lycan_dies() {
    // Verified on live Dota 7029: Feral Impulse aura ends on Lycan's dominated creep after Lycan dies!
    let (mut s, [lycan, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(10)
            .learn(Ab::FERAL_IMPULSE, 4)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(lycan, Team::Dire, arena_east(200));
    s.unit(creep).hold();
    s.hero(lycan)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.unit(creep).hold();
    s.advance(200.ms());

    // Positive control: dominated creep has Feral Impulse while Lycan is alive.
    s.observe(creep).has_effect(Ef::FERAL_IMPULSE).assert_true();

    // Kill Lycan -> after 1.0s (> 0.5s aura linger), creep loses Feral Impulse!
    s.hero(lycan).suicide();
    s.wait_death(lycan);
    s.advance(1.0.s());
    s.observe(creep)
        .has_effect(Ef::FERAL_IMPULSE)
        .assert_false();
}

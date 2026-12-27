//! Healing Ward (W) ranks, % max HP regen, Shard +1.5%, L10R -12s CD, linger, Gleipnir, and Blade Dance (E) crit, L20R, L25L lifesteal, Break (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

#[test]
fn healing_ward_ranks_allied_pct_regen_shard_l10r_cd_and_linger() {
    // Build 7029: mana 110, CD 60s (-12s L10R -> 48s), aura_radius 400,
    // heal 2/3/4/5% max HP/s (+1.5% Shard -> 6.5%), linger 2.5s, duration 18/20/22/24s, pierces BKB!
    let (mut s, [j, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(300) // inside bare 400u ward at ARENA_WEST
            .level(10)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1200).held().no_auto_attack(),
    ])
    .build();

    // 1. R1 (2% max HP/s): 110 mana, 60s CD; heals Jugg & ally inside 400u!
    s.hero(j).learn(Ab::HEALING_WARD, 1);
    s.set_mana(j, 300);
    s.set_hp(j, 200);
    s.hero(j).cast_on(Ab::HEALING_WARD, ARENA_WEST).until_cast();
    let hp_r1 = s.observe(j).hp;
    s.observe(j)
        .mana
        .assert_in(Interval::data("Healing Ward 110 mana", 189..=193));
    s.observe(j)
        .ability(Ab::HEALING_WARD)
        .cooldown
        .assert_in(Interval::data("Healing Ward 60s CD", 59.5.s()..=60.s()));
    s.advance(2.s());
    s.observe(j).has_effect(Ef::HEALING_WARD_HEAL).assert_true();
    s.observe(ally)
        .has_effect(Ef::HEALING_WARD_HEAL)
        .assert_true();
    // L10 Jugg max HP = 960 -> 2% = 19.2/s + ~4.3 base = ~23.5/s -> ~47 HP in 2s!
    (s.observe(j).hp - hp_r1)
        .assert_in(Interval::data("Healing Ward R1 2% regen over 2s", 40..=56));

    // Ally steps out to east(900) (> 400u from ward at ARENA_WEST): aura lingers 2.5s (still active at 1.5s, gone by 3.5s)!
    s.hero(ally).at(arena_east(900)).hold();
    s.advance(1.5.s());
    s.observe(ally)
        .has_effect(Ef::HEALING_WARD_HEAL)
        .assert_true();
    s.advance(2.2.s());
    s.observe(ally)
        .has_effect(Ef::HEALING_WARD_HEAL)
        .assert_false();

    // 2. R4 (5%) + Shard (+1.5% = 6.5%) + L10R (-12s CD -> 48s): heals ~6.5% max HP/s!
    s.hero(j)
        .learn(Ab::HEALING_WARD, 3)
        .shard()
        .talent("special_bonus_unique_juggernaut_5")
        .refresh_hero(true, true);
    s.advance(16.s()); // clear old R1 ward
    s.set_hp(j, 200);
    s.hero(j).cast_on(Ab::HEALING_WARD, ARENA_WEST).until_cast();
    let hp_r4 = s.observe(j).hp;
    s.observe(j)
        .ability(Ab::HEALING_WARD)
        .cooldown
        .assert_in(Interval::data(
            "Healing Ward L10R 48s CD",
            47.5.s()..=48.s(),
        ));
    s.advance(2.s());
    // L10 Jugg max HP = 960 -> 6.5% = 62.4/s + ~4.3 = 66.7/s -> ~133 HP in 2s!
    (s.observe(j).hp - hp_r4).assert_in(Interval::data(
        "Healing Ward R4+Shard 6.5% regen over 2s",
        122..=150,
    ));
}

#[test]
fn healing_ward_aura_radius_widens_with_juggernaut_gleipnir() {
    // The ward is cast on an empty point 200u ahead of Juggernaut: a ward cast onto his own spot is
    // pushed off him in a session-dependent direction on live Dota, which moved a 450u ally across
    // the aura edge between sessions. Distances below are from the ward point P = east(600):
    //   near_ally at P + 300: inside the bare 400u aura (+24 hero hull).
    //   far_ally at P + 460: outside 400 + 24 = 424, inside Gleipnir's 475 + 24 = 499.
    let (mut s, [j, near_ally, far_ally]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .east(400)
            .level(10)
            .skills(&[(Ab::HEALING_WARD, 4)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(900).held().no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(1060).held().no_auto_attack(),
    ])
    .build();

    // Control: the bare 400u aura heals near_ally only.
    s.hero(j)
        .cast_on(Ab::HEALING_WARD, arena_east(600))
        .until_cast();
    s.advance(1.s());
    s.observe(near_ally)
        .has_effect(Ef::HEALING_WARD_HEAL)
        .assert_true();
    s.observe(far_ally)
        .has_effect(Ef::HEALING_WARD_HEAL)
        .assert_false();

    // The R4 ward lives 24s and its aura lingers 2.5s.
    s.advance(26.5.s());
    s.observe(near_ally)
        .has_effect(Ef::HEALING_WARD_HEAL)
        .assert_false();

    // Gleipnir's +75 AoE widens the next ward's aura to 475u, reaching far_ally.
    s.hero(j).item(item("item_gungir")).refresh_hero(true, true);
    s.hero(j)
        .cast_on(Ab::HEALING_WARD, arena_east(600))
        .until_cast();
    s.advance(1.s());
    s.observe(near_ally)
        .has_effect(Ef::HEALING_WARD_HEAL)
        .assert_true();
    s.observe(far_ally)
        .has_effect(Ef::HEALING_WARD_HEAL)
        .assert_true();
}

#[test]
fn blade_dance_crit_l20r_mult_l25l_lifesteal_and_break() {
    // Build 7029: 35% PRD crit, 140/160/180/200% (+15% L20R -> 215%), L25L +40% lifesteal on crits,
    // disabled by Break!
    // Give Jugg 3 Hyperstones + Rapier (+350 dmg) so over 10 swings:
    //   Broken (0% crit): 10 swings deal ~10x normal damage and 0 lifesteal!
    //   R4 + L20R + L25L (35% crit for 215% + 40% crit lifesteal): 10 swings deal significantly more damage
    //   AND heal hundreds of HP from crit lifesteal!
    let (mut s, [j, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .skills(&[(Ab::BLADE_DANCE, 4)])
            .items([
                item("item_hyperstone"),
                item("item_hyperstone"),
                item("item_hyperstone"),
                ItemId::RAPIER,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART; 4])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(j)
        .talent("special_bonus_unique_juggernaut_4")
        .talent("special_bonus_unique_juggernaut_blade_dance_lifesteal");

    // 1. Broken: 0 Blade Dance crits -> 0 crit lifesteal over 3.0s (~6-7 swings)!
    s.set_hp(j, 300);
    s.hero(j).break_passives(4.s());
    let hp_br = s.observe(j).hp;
    s.hero(j).attack(foe);
    s.advance(2.5.s());
    s.hero(j).hold();
    // Base HP regen over 2.5s is only ~18 HP (NO crit lifesteal!).
    (s.observe(j).hp - hp_br).assert_in(Interval::data(
        "Broken Jugg 0 Blade Dance crit lifesteal over 2.5s",
        10..=35,
    ));
    s.advance(1.7.s()); // wait Break off

    // 2. Unbroken R4+L20R+L25L: over 3.5s (~8-10 swings), >= 2 crits fire and heal >= 350 HP from 40% crit lifesteal!
    s.hero(foe).set_pools(100, 100);
    s.set_hp(j, 300);
    let hp_ls = s.observe(j).hp;
    s.hero(j).attack(foe);
    s.advance(3.5.s());
    s.hero(j).hold();
    (s.observe(j).hp - hp_ls).assert_in(Interval::data(
        "L25L Blade Dance 40% crit lifesteal over 3.5s",
        350..=1400,
    ));
}

#[test]
fn blade_dance_l25l_lifesteal_does_not_proc_on_daedalus_crits() {
    // Live Dota 7029: L25L `+40% Blade Dance Lifesteal` only lifesteals on Blade Dance crits,
    // not on item crits (Daedalus) when Blade Dance is unlearned.
    // With 3x Daedalus (each 30%, combined 65.7% crit per hit) and 2x Moon Shard over 2.5s
    // (~8 swings, P(>=1 crit) > 0.9998): Daedalus crits deal huge damage but heal 0 extra HP.
    let (mut s, [j, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .items([
                item("item_greater_crit"),
                item("item_greater_crit"),
                item("item_greater_crit"),
                item("item_moon_shard"),
                item("item_moon_shard"),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .build();

    s.hero(j)
        .talent("special_bonus_unique_juggernaut_blade_dance_lifesteal");
    s.set_hp(j, 400);
    let m = s.checkpoint();
    let hp0 = s.observe(j).hp;
    s.hero(j).attack(foe);
    s.advance(2.5.s());
    s.hero(j).hold();
    // Positive control: Juggernaut landed Daedalus crits (far above 8x base non-crit damage).
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "3x Daedalus attacks + crits over 2.5s",
            2000..=12000,
        ));
    // Only passive HP regen (~18..25 HP over 2.5s), zero crit lifesteal from Daedalus!
    (s.observe(j).hp - hp0).assert_in(Interval::data(
        "0 lifesteal on Daedalus crits without Blade Dance (passive regen only ~15..35)",
        10..=45,
    ));
}

#[test]
fn blade_dance_l25l_lifesteal_takes_40_pct_creep_penalty() {
    // Live Dota 7029: L25L `+40% Blade Dance Lifesteal` is true lifesteal and suffers the 40%
    // creep lifesteal penalty (24% effective lifesteal vs lane creeps instead of 40%).
    // Over 18 swings (~3.5s, 35% PRD Blade Dance crit -> ~6 crits):
    //   Hero control heals ~40% of crit damage; creep target heals only ~24% of crit damage.
    // Use an ancient/high-HP melee creep so it survives ~12 swings (~2.5s), measuring ratio
    // directly by comparing creep lifesteal total against hero damage bounds.
    let (mut s, [j, _foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(25)
            .learn(Ab::BLADE_DANCE, 4)
            .items([
                item("item_hyperstone"),
                item("item_hyperstone"),
                item("item_moon_shard"),
                ItemId::RAPIER,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1400).passive(),
    ])
    .build();

    s.hero(j)
        .talent("special_bonus_unique_juggernaut_blade_dance_lifesteal");
    // Spawn an enemy Ancient Black Dragon (2000 HP, creep class) right in melee range.
    let dragon = s.spawn_demo_neutral_at(
        j,
        dotaoss_core::NeutralKind::BlackDragon,
        dotaoss_testkit::arena_east(120),
    );
    s.unit(dragon).hold();
    s.set_hp(j, 300);
    let m = s.checkpoint();
    let hp0 = s.observe(j).hp;
    s.hero(j).attack(dragon);
    s.advance(1.8.s());
    s.hero(j).hold();
    // Positive control: Juggernaut heavily damaged/killed the Black Dragon (~1500..=2600 damage).
    s.observe_damage_since(m, dragon)
        .by_attack()
        .assert_in(Interval::data(
            "attacks on Ancient Black Dragon",
            1500..=2600,
        ));
    // At 24% creep crit lifesteal on ~1..2 crits of ~900 dmg, heal is ~150..=520 (+ ~15 regen);
    // without the 40% creep lifesteal penalty (40% heal_from), heal jumps far higher.
    (s.observe(j).hp - hp0).assert_in(Interval::data(
        "L25L creep lifesteal with 40% creep penalty (24% effective)",
        100..=550,
    ));
}

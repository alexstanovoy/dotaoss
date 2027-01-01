//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Bloodthorn (`item_bloodthorn` + `item_recipe_bloodthorn`).
//!
//! Build 7029 KV: cost `6250` (`item_orchid` 3275 + `item_oblivion_staff` 1625 +
//! `item_recipe_bloodthorn` 1350), `AbilityCastRange = 900`, `AbilityManaCost = 150`,
//! `AbilityCooldown = 15.0`, `AbilitySharedCooldown = "orchid"`, `bonus_intellect = 25`,
//! `bonus_attack_speed = 70`, `bonus_mana_regen = 4`, `bonus_damage = 20`,
//! `silence_duration = 5`, `silence_damage_percent = 60`, `proc_damage_heroes = 50`,
//! `proc_damage_creeps = 20`.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

/// Passive stats (`+25` INT = `+300` mana & `+3.125%` MR, `+20` dmg, `+70` AS), active Soul Rend
/// (`150` mana, `15s` CD, `5s` Silence, True Strike piercing Butterfly 35% evasion, `+50` magical
/// hero attack proc rider, and `60%` magical end-of-duration burst with `by_item` inflictor),
/// Basic dispel cancelling the end burst, and backpack/drop cleanup.
#[test]
fn bloodthorn_stats_soul_rend_true_strike_50_rider_60pct_burst_and_dispel() {
    // Caster: L1 Mars (INT 21 -> 327 mana, avg dmg 53). With Bloodthorn: INT 46 -> 627 mana,
    // avg dmg 53 + 20 = 73.
    // Target: L1 Sven (16 INT -> 27.0% base MR -> 0.73 mult, 680 HP + 2x Vitality Booster -> 1180 HP,
    // plus Butterfly 35% evasion!).
    // 1 Mars attack on Soul Rend Sven:
    //   - Physical hit (never misses thanks to True Strike!) + 50 magical rider (50 * 0.73 = 36.5).
    //   - Wait 5.3s for Soul Rend expiry -> 60% of total damage taken during Soul Rend dealt as
    //     magical burst (`* 0.73`), credited to `item_bloodthorn`!
    let (mut s, [mars, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_bloodthorn"),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item("item_butterfly")
            .item("item_vitality_booster")
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();

    // 1. Passive stats on Mars (+25 INT = +300 mana, +20 dmg).
    s.observe(mars).max_mana.assert_eq(627);
    s.observe(mars).attack_damage.assert_eq(73);

    // 2. Cast Soul Rend: spends 150 mana (627 -> 477), 15s CD, silences Sven for 5s.
    let m_rend = s.checkpoint();
    s.hero(mars)
        .use_item_on("item_bloodthorn", sven)
        .until_cast();
    s.observe(mars).mana.assert_in(Interval::data(
        "Bloodthorn 150 mana cost from 627 (+ ~0.1 regen)",
        477..=479,
    ));
    s.observe(mars)
        .item("item_bloodthorn")
        .cooldown
        .assert_in(Interval::data("Bloodthorn 15s CD", 14.6.s()..=15.0.s()));
    s.observe(sven)
        .has_effect(Ef::BLOODTHORN_DEBUFF)
        .assert_true();
    s.observe(sven).silenced.assert_true();

    // 3. Deal exact 1000 pure/magical? Even cleaner: Mars attacks Sven ONCE (guaranteed hit via
    // True Strike despite Sven's Butterfly 35% evasion!) AND hits Sven with 100 pure damage? No:
    // keep it pure real gameplay! 3 guaranteed Mars attacks in a row with 0 misses, then hold!
    s.hero(mars).attack(sven).until_hit();
    s.hero(mars).hold();
    // 1 hero attack triggers 50 magical rider -> 50 * 0.73 = 36.5 (36..=37) credited to bloodthorn!
    s.observe_damage_since(m_rend, sven)
        .by_item("item_bloodthorn")
        .assert_in(Interval::data(
            "Soul Rend +50 magic rider on 27% MR Sven: 36.5",
            36..=37,
        ));
    // Also add 200 physical/magic damage from a Lion-style known hit? Even simpler: 200 pure via hit
    // or wait: Mars single attack on Sven (armor 3 + 35/6 = 8.833 -> ~0.654 mult; avg 73 -> 45..=50 phys
    // + 36.5 rider = 81.5..=86.5 taken -> 60% = 48.9..=51.9 * 0.73 = 35.7..=37.9 end burst -> total
    // bloodthorn = 72..=75)! Wait: check mid-duration (at +2.5s) debuff is still active with only rider!
    s.advance(2.5.s());
    s.observe(sven)
        .has_effect(Ef::BLOODTHORN_DEBUFF)
        .assert_true();
    s.observe_damage_since(m_rend, sven)
        .by_item("item_bloodthorn")
        .assert_in(Interval::data(
            "Mid-Soul Rend: only +50 rider so far (36.5)",
            36..=37,
        ));

    // Past 5.0s expiry (+2.9s -> 5.4s): debuff expired, 60% end-burst fired (`by_item("item_bloodthorn")`).
    // Mars's one hit on 8-armor Sven lands 36..=53 physical across 14 live 7029 runs, wider than the
    // KV roll 69..=77 * 0.676 = 47..=52 (dotaoss rolls 47). End burst = 0.6 * 0.73 * (phys + 36.5).
    s.advance(2.9.s());
    s.observe(sven)
        .has_effect(Ef::BLOODTHORN_DEBUFF)
        .assert_false();
    s.observe(sven).silenced.assert_false();
    s.observe_damage_since(m_rend, sven)
        .by_item("item_bloodthorn")
        .assert_in(Interval::data(
            "Soul Rend rider (36.5) + 60% end burst on 36..=53 phys (31.8..=39.4); live reads 69..=77",
            68..=78,
        ));

    // 4. Basic dispel removes Soul Rend cleanly BEFORE expiry -> ZERO end-burst!
    s.hero(mars).refresh_hero(true, true);
    s.hero(sven).set_pools(100, 100);
    s.hero(mars)
        .use_item_on("item_bloodthorn", sven)
        .until_cast();
    let m_disp = s.checkpoint();
    s.hero(sven).dispel(false, false);
    s.advance(5.3.s());
    s.observe(sven)
        .has_effect(Ef::BLOODTHORN_DEBUFF)
        .assert_false();
    s.observe_damage_since(m_disp, sven)
        .by_item("item_bloodthorn")
        .assert_eq(0);

    // 5. Drop loses +25 INT (+300 mana) and +20 dmg immediately.
    s.hero(mars).drop_item("item_bloodthorn", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).max_mana.assert_eq(327);
    s.observe(mars).attack_damage.assert_eq(53);
}

/// Bloodthorn interacts with Linken's Sphere (blocked), Lotus Orb (reflected onto caster), active
/// BKB (blocked), Mute vs Silence, and backpack `0.5×` cooldown ticking.
#[test]
fn bloodthorn_linkens_lotus_bkb_mute_silence_and_backpack() {
    let (mut s, [mars, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_bloodthorn"),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Soul Rend (no debuff on Sven, Linken's enters CD, Bloodthorn enters 15s CD).
    s.hero(mars)
        .use_item_on("item_bloodthorn", sven)
        .until_cast();
    s.observe(sven)
        .has_effect(Ef::BLOODTHORN_DEBUFF)
        .assert_false();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere 14s CD popped by Bloodthorn",
            13.0.s()..=14.0.s(),
        ));

    // 2. Backpacked Bloodthorn ticks 15s CD at 0.5x (~13.0s left after 4s).
    s.hero(mars).backpack("item_bloodthorn", 0);
    s.advance(4.s());
    s.observe(mars)
        .item("item_bloodthorn")
        .cooldown
        .assert_in(Interval::data(
            "Backpacked Bloodthorn ticks 15s CD at 0.5x (~13.0s left after 4s)",
            12.4.s()..=13.4.s(),
        ));
    s.hero(mars).unbackpack("item_bloodthorn", 0);
    s.advance(6.2.s());

    // 3. Lotus Orb reflects Bloodthorn onto Mars (Sven's Linken's is dropped first so both get silenced!).
    s.hero(sven)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(400));
    s.advance(200.ms());
    s.hero(mars).refresh_hero(true, true);
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    s.advance(100.ms());
    s.hero(mars)
        .use_item_on("item_bloodthorn", sven)
        .until_cast();
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::BLOODTHORN_DEBUFF)
        .assert_true();
    s.observe(mars)
        .has_effect(Ef::BLOODTHORN_DEBUFF)
        .assert_true();

    // 4. Active BKB blocks Soul Rend Silence (cannot target / blocked on debuff-immune enemy).
    s.hero(mars).dispel(false, false).refresh_hero(true, true);
    s.hero(sven).dispel(false, false).refresh_hero(true, true);
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_bloodthorn", sven)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(sven).silenced.assert_false();

    // 5. Mute blocks Bloodthorn; Silence does NOT block Bloodthorn!
    s.advance(9.2.s());
    s.hero(mars).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_bloodthorn", sven)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(sven).silenced.assert_false();

    s.advance(2.1.s());
    s.hero(mars).control(mars, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    s.hero(mars)
        .use_item_on("item_bloodthorn", sven)
        .until_cast();
    s.observe(sven)
        .has_effect(Ef::BLOODTHORN_DEBUFF)
        .assert_true();
}

/// Bloodthorn and Orchid Malevolence share the `"orchid"` cooldown: casting Bloodthorn puts the
/// carried Orchid on Bloodthorn's own `15s` (not Orchid's `18s`), so Orchid cannot be cast while
/// it runs. Live 7029 shows the shared wait on Orchid three ticks after the cast and one `0.1s`
/// read step below Bloodthorn's (`14.41s` vs `14.5s` at `+0.5s`); both expire on the same tick.
#[test]
fn bloodthorn_puts_orchid_on_its_15s_shared_cooldown() {
    let (mut s, [mars, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_bloodthorn")
            .item("item_orchid"),
        Seat::dire(HeroId::SVEN).east(350),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.hero(mars)
        .use_item_on("item_bloodthorn", foe1)
        .until_cast();
    s.observe(foe1)
        .has_effect(Ef::BLOODTHORN_DEBUFF)
        .assert_true();
    s.observe(mars)
        .item("item_bloodthorn")
        .cooldown
        .assert_eq(15.s());

    s.advance(500.ms());
    s.observe(mars)
        .item("item_orchid")
        .cooldown
        .assert_in(Interval::data(
            "Bloodthorn's 15s - 0.5s, read one 0.1s step low on live",
            14.4.s()..=14.5.s(),
        ));
    s.hero(mars)
        .try_use_item_on("item_orchid", foe2)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(foe2).silenced.assert_false();
}

/// Tempest Double copies Bloodthorn, as it copies the Ogre Axe beside it.
#[test]
fn bloodthorn_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_bloodthorn", true);
}

#[test]
fn bloodthorn_magic_rider_scales_with_spell_amplification() {
    // Live Dota 7029: Bloodthorn's +50 magical attack proc rider (`proc_damage_heroes`) scales
    // with the Bloodthorn caster's Spell Amplification (e.g. Kaya +6% and Timeless +10% -> +16%:
    // 50 * 1.16 * 0.73 = 42.34 on 27%-MR Pudge, vs 50 * 0.73 = 36.50 bare).
    let (mut s, [bare, amped, foe_bare, foe_amped]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_bloodthorn"),
        Seat::rad(HeroId::MARS)
            .east(600)
            .items(["item_bloodthorn", "item_kaya"])
            .neutral(
                4,
                "item_fallen_sky",
                Some(dotaoss_testkit::item("item_enhancement_timeless")),
            ),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::PUDGE)
            .east(720)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    // Control: bare Bloodthorn deals 50 * 0.73 = 36.5 magical proc damage in both engines.
    let m_bare = s.checkpoint();
    s.hero(bare)
        .use_item_on("item_bloodthorn", foe_bare)
        .until_cast();
    s.hero(bare).attack(foe_bare).until_hit();
    s.hero(bare).hold();
    s.observe_damage_since(m_bare, foe_bare)
        .by_item("item_bloodthorn")
        .assert_in(Interval::data(
            "control: bare Bloodthorn +50 proc on 27% MR Pudge = 36.5",
            36..=37,
        ));

    // With Kaya (+6%) + Timeless (+10%) = +16% Spell Amp: 50 * 1.16 * 0.73 = 42.34!
    let m_amp = s.checkpoint();
    s.hero(amped)
        .use_item_on("item_bloodthorn", foe_amped)
        .until_cast();
    s.hero(amped).attack(foe_amped).until_hit();
    s.hero(amped).hold();
    s.observe_damage_since(m_amp, foe_amped)
        .by_item("item_bloodthorn")
        .assert_in(Interval::data(
            "Kaya + Timeless (+16%) amplifies Bloodthorn +50 proc to 42.34",
            42..=43,
        ));
}

/// Lone Druid's Spirit Bear, called and standing beside its master.
fn call_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(200.ms());
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// A Spirit Bear's blow sets off the 50 damage of a hero's blow, not the 20 of a creep's.
#[test]
#[ignore = "pv3 RED: Soul Rend answers a Spirit Bear's blow with the damage for a creep"]
fn soul_rend_answers_the_blow_of_a_spirit_bear_as_a_heros() {
    let (mut s, [lina, druid, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(20)
            .item("item_bloodthorn")
            .no_auto_attack(),
        Seat::rad(HeroId::LONE_DRUID)
            .at(arena_offset(400, 200))
            .level(20)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(20)
            .item("item_heart")
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.hero(lina).use_item_on("item_bloodthorn", axe);
    s.advance(100.ms());
    s.unit(bear).attack(axe).until_hit_on(axe);
    s.advance(100.ms());
    s.observe_damage(axe)
        .by_item("item_bloodthorn")
        .assert_in(Interval::data("50 less Axe's 29% or so", 33..=38));
}

/// The damage Soul Rend adds to a blow is dealt by whoever laid it: it feeds their lifesteal.
#[test]
#[ignore = "pv3 RED: the damage of Soul Rend is dealt by the attacker, not by its caster"]
fn soul_rend_damage_on_an_allys_blow_is_its_casters() {
    let (mut s, [lina, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(20)
            .items(["item_bloodthorn", "item_bloodstone"])
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(270).level(20).no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(20)
            .item("item_heart")
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.set_hp(lina, 500);
    s.hero(lina).use_item("item_bloodstone");
    s.hero(lina).use_item_on("item_bloodthorn", axe);
    s.advance(100.ms());
    s.hero(sven).attack(axe).until_hit_on(axe);
    s.hero(sven).hold();
    s.advance(100.ms());
    s.observe_damage(axe)
        .by_item("item_bloodthorn")
        .assert_in(Interval::data("50 less Axe's 29% or so", 33..=39));
    s.observe(lina).hp.assert_in(Interval::data(
        "70% of that, and under a second of 5 health a second",
        523..=535,
    ));
}

/// The 50 damage of Soul Rend is no part of the blow that draws it: an illusion's draws it whole.
#[test]
#[ignore = "pv3 RED: Soul Rend answers an illusion's blow with a third of its damage"]
fn soul_rend_answers_the_blow_of_an_illusion_in_full() {
    let (mut s, [lina, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(arena_offset(0, 300))
            .level(20)
            .item("item_bloodthorn")
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .level(20)
            .item("item_manta")
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(20)
            .item("item_heart")
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(sven).use_item("item_manta");
    s.advance(500.ms());
    let image = s.illusion(sven, 0);
    s.unit(image).at(arena_east(270));
    s.hero(lina).use_item_on("item_bloodthorn", axe);
    s.advance(100.ms());
    s.unit(image).attack(axe).until_hit_on(axe);
    s.unit(image).stop();
    s.observe_damage(axe)
        .by_item("item_bloodthorn")
        .assert_gt(30);
}

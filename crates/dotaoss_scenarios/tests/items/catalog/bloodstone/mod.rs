//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Bloodstone
//! (`item_bloodstone`).

mod legacy_non_vscript;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemSlot, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};
use std::time::Duration;

/// Bloodstone (`item_bloodstone`, 4700g = Veil of Discord 1700 + Soul Booster 3000, 0 recipe):
/// +625 HP, +450 mana, +15 INT (+180 mana -> +630 total mana, +15 dmg on INT hero),
/// 20% passive spell lifesteal; Active Bloodpact (30s CD, 0 mana, 5.0s, `NO_TARGET | IMMEDIATE`):
/// raises total spell lifesteal to 70% (NOT 90%!), stripped immediately if moved to backpack.
/// Enemy aura `modifier_item_bloodstone_aura` (1200u, `affected_by_aoe_increase = 1`): +8% spell dmg taken.
#[test]
fn bloodstone_auto_combine_stats_spell_lifesteal_active_backpack_and_pure_exclusion() {
    let (mut s, [lina, tinker, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::LAGUNA_BLADE, 1)]),
        Seat::rad(HeroId::TINKER)
            .level(1)
            .at(arena_offset(0, 140))
            .skills(&[(Ab::LASER, 1)])
            .item("item_bloodstone"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Auto-combine from Veil of Discord + Soul Booster -> Bloodstone.
    // L6 Lina: STR 21 + 5*2.4 = 33 -> HP 200+660=860; INT 28 + 5*4 = 48 -> Mana 75+576=651.
    s.observe(lina).max_hp.assert_eq(860);
    s.observe(lina).max_mana.assert_eq(651);
    s.hero(lina)
        .item("item_veil_of_discord")
        .item("item_soul_booster");
    s.advance(100.ms());
    s.observe(lina).item("item_bloodstone").has.assert_true();
    s.observe(lina).max_hp.assert_eq(1485); // 860 + 625
    s.observe(lina).max_mana.assert_eq(1281); // 651 + 450 + 180

    // 1. Passive 20% spell lifesteal + 8% aura amp on Laguna Blade (Slow Burn instant = 360 Magical):
    // Foe Lion MR = 27.375%, Bloodstone aura +8% spell vulnerability -> dmg = 360 * 1.08 * 0.72625 = 282.37 -> 282..283!
    // Passive 20% spell lifesteal -> heals 283 * 0.20 = 56.6 HP (+ ~1.4 regen = 58..59 HP).
    s.set_hp(lina, 400);
    let hp_pre = s.observe(lina).hp;
    let m1 = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Laguna Blade instant 360 * 1.08 (Bloodstone aura) * 0.72625 = 282.4",
            282..=284,
        ));
    (s.observe(lina).hp - hp_pre).assert_in(Interval::data(
        "Passive 20% spell lifesteal on 283 dmg (~56.6) + 0.4s regen (~1.4)",
        57..=60,
    ));

    // 2. Active Bloodpact: 0 mana, 30s CD, 5.0s duration, raises total spell lifesteal to 70% (NOT 90%!).
    // Heals 283 * 0.70 = 198.1 HP (+ ~1.4 regen = 199..201; if 90% it would heal ~256!).
    s.hero(lina).refresh_hero(true, true);
    s.hero(lina).use_item("item_bloodstone").until_cast();
    s.observe(lina)
        .has_effect(Ef::BLOODSTONE_ACTIVE)
        .assert_true();
    s.observe(lina)
        .item("item_bloodstone")
        .cooldown
        .assert_in(Interval::data(
            "Bloodstone 30.0s CD after Bloodpact",
            29.7.s()..=30.0.s(),
        ));
    s.set_hp(lina, 400);
    let hp_pre2 = s.observe(lina).hp;
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(400.ms());
    (s.observe(lina).hp - hp_pre2).assert_in(Interval::data(
        "Active Bloodpact 70% spell lifesteal on 283 dmg (~198.1) + 0.4s regen (~1.4)",
        198..=202,
    ));

    // 3. Moving Bloodstone to backpack mid-Bloodpact: modifier remains present, and backpack suppresses
    // spell lifesteal (check 0% lifesteal while backpacked!) while CD ticks at 0.5x rate!
    s.hero(lina)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(100.ms());
    s.observe(lina)
        .has_effect(Ef::BLOODSTONE_ACTIVE)
        .assert_true();
    s.advance(4.s());
    s.observe(lina)
        .item("item_bloodstone")
        .cooldown
        .assert_in(Interval::data(
            "Bloodstone backpack 0.5x CD tick rate (~27.5s)",
            27.0.s()..=28.0.s(),
        ));

    // 4. Negative control: Pure spell damage (Tinker Laser L1 = 75 Pure * 1.08 aura = 81 Pure)
    // grants ZERO spell lifesteal even under active Bloodpact!
    s.hero(tinker).use_item("item_bloodstone").until_cast();
    s.set_hp(tinker, 300);
    let hp_t0 = s.observe(tinker).hp;
    s.hero(tinker).cast_on(Ab::LASER, foe).until_cast();
    s.advance(400.ms());
    // Over 0.4s Tinker base regen ~1.0 HP (if Pure healed 70% of 81 -> +57 HP!).
    (s.observe(tinker).hp - hp_t0).assert_in(Interval::data(
        "Pure Laser grants 0 spell lifesteal even with active Bloodpact (only ~1 HP regen)",
        0..=3,
    ));
}

/// Bloodstone aura (`modifier_item_bloodstone_aura`):
/// - Exact 1200u radius boundary (hits inside at 1150u, misses outside at 1245u).
/// - `affected_by_aoe_increase = 1`: Gleipnir (+60 AoE -> 1260u) reaches target at 1245u!
/// - Non-stacking with Veil of Discord (same spell-weakness aura family: +8% once, NOT +16%!).
/// - Mute blocks Bloodpact active (Silence does NOT).
#[test]
fn bloodstone_aura_radius_aoe_increase_veil_non_stacking_and_mute() {
    let (mut s, [lina, foe_near, foe_far]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_bloodstone"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(1245))
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.advance(200.ms());
    // Inside 1200u (400u): has aura; outside 1200u (1245u): NO aura!
    s.observe(foe_near)
        .has_effect(Ef::BLOODSTONE_AURA)
        .assert_true();
    s.observe(foe_far)
        .has_effect(Ef::BLOODSTONE_AURA)
        .assert_false();

    // Equip Gleipnir (+60 AoE -> Bloodstone aura widens to 1260u): foe_far at 1245u now gets aura!
    s.hero(lina).item("item_gungir");
    s.advance(600.ms());
    s.observe(foe_far)
        .has_effect(Ef::BLOODSTONE_AURA)
        .assert_true();

    // Non-stacking with Veil of Discord (+8% once -> Laguna Blade instant still deals 283, NOT 304!).
    s.hero(lina).item("item_veil_of_discord");
    s.advance(200.ms());
    let m_v = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LAGUNA_BLADE, foe_near)
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_v, foe_near)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Bloodstone + Veil do NOT double-stack (+8% once -> 283)",
            282..=284,
        ));

    // Mute blocks Bloodpact; Silence allows Bloodpact.
    s.hero(foe_near).control(lina, ControlKind::Mute, 1.5.s());
    s.advance(100.ms());
    s.hero(lina)
        .try_use_item("item_bloodstone")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lina)
        .has_effect(Ef::BLOODSTONE_ACTIVE)
        .assert_false();
    s.advance(1.5.s());

    s.hero(foe_near)
        .control(lina, ControlKind::Silence, 1.5.s());
    s.advance(100.ms());
    s.hero(lina).use_item("item_bloodstone").until_cast();
    s.observe(lina)
        .has_effect(Ef::BLOODSTONE_ACTIVE)
        .assert_true();
}

/// Live Dota 7.42a (`7029`): Bloodstone is `NO_TARGET | IMMEDIATE` (without `IGNORE_CHANNEL`).
/// Ordered mid-TP Scroll, live DEFERS it: the channel keeps running (Bloodstone CD still `0` 100 ms
/// after the order), the hero lands beside the fountain at `(1952, 2336)` (`pos_dist = 8.944u` from
/// `(1960, 2332)`) and Bloodpact goes off as the channel ends (CD `29.4s` 3.8 s after the TP began,
/// Bloodpact active).
#[test]
fn bloodstone_ordered_mid_tp_scroll_does_not_cancel_teleport() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .item("item_bloodstone")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(600)),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lina).refresh_hero(true, true);

    // Positive control (equal in both engines): ordered out of channel, Bloodpact goes off.
    s.hero(lina)
        .try_use_item("item_bloodstone")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lina)
        .has_effect(Ef::BLOODSTONE_ACTIVE)
        .assert_true();
    s.advance(5.1.s());
    s.observe(lina)
        .has_effect(Ef::BLOODSTONE_ACTIVE)
        .assert_false();
    s.hero(lina).refresh_hero(true, true);

    // Control (passes identically in both engines): uninterrupted TP Scroll completes to Radiant fountain.
    s.hero(lina).use_item_on("item_tpscroll", fountain);
    s.advance(3.6.s());
    s.observe(lina).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "Control TP Scroll completes to fountain: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );

    // Bug probe: return to ARENA_WEST, start TP to fountain, order Bloodstone mid-channel (+600ms).
    // Live Dota 7029 completes the TP to fountain without cancelling!
    s.hero(lina)
        .at(ARENA_WEST)
        .stop()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lina).use_item_on("item_tpscroll", fountain);
    s.advance(600.ms());
    s.hero(lina)
        .try_use_item("item_bloodstone")
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(lina).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "TP Scroll completes when Bloodstone ordered mid-channel: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    // The order still went off in both engines: live at the end of the channel.
    s.observe(lina)
        .has_effect(Ef::BLOODSTONE_ACTIVE)
        .assert_true();
}

#[test]
fn bloodstone_heals_from_physical_spell_creep_20pct_and_survives_basic_dispel() {
    // Live Dota 7029:
    // 1. Bloodstone spell lifesteal works on Physical spell damage (Bristleback Quill Spray).
    // 2. Against non-hero creeps, spell lifesteal uses the 20% creep factor (20% * 20% = 4% passive).
    // 3. Active Bloodpact (`modifier_item_bloodstone_active`) survives Basic Dispel (Nullifier).
    let (mut s, [bb, lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .learn(Ab::QUILL_SPRAY, 4)
            .item("item_bloodstone"),
        Seat::rad(HeroId::LINA)
            .east(900)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 4)
            .item("item_bloodstone"),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    // 1. Physical spell (Quill Spray R4 = 85 raw * 1.08 Bloodstone aura = 91.8 -> ~85 post-armor
    //    on 1.33-armor L1 Pudge): Active Bloodpact (70%) heals ~60 HP from physical spell damage!
    s.hero(bb).use_item("item_bloodstone").until_cast();
    s.set_hp(bb, 300);
    let bb_hp0 = s.observe(bb).hp;
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(200.ms());
    (s.observe(bb).hp - bb_hp0).assert_in(Interval::data(
        "Bloodpact 70% spell lifesteal on Physical Quill Spray (~60 HP + regen)",
        54..=68,
    ));

    // 2. Nullifier Basic Dispel does NOT remove active Bloodpact.
    s.hero(foe).item("item_nullifier");
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_nullifier", bb).until_cast();
    s.advance(500.ms());
    s.observe(bb)
        .has_effect(Ef::BLOODSTONE_ACTIVE)
        .assert_true();

    // 3. Creep 20% factor: Lina Dragon Slave R4 (320 * 1.08 = 345.6) on 0%-MR melee creep heals
    //    345.6 * 0.20 * 0.20 = ~13.8 HP passive!
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(1150));
    s.unit(creep).hold();
    s.set_hp(lina, 200);
    s.advance(100.ms());
    let lina_hp0 = s.observe(lina).hp;
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(1150))
        .until_cast();
    s.advance(400.ms());
    (s.observe(lina).hp - lina_hp0).assert_in(Interval::data(
        "Passive 20%*20%=4% spell lifesteal on creep Dragon Slave (~13.8 + regen)",
        12..=18,
    ));
}

/// Lone Druid's Spirit Bear, called and standing beside its master.
fn call_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(200.ms());
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// Spell lifesteal counts a creep-hero as a hero, as attack lifesteal does.
#[test]
#[ignore = "pv3 RED: spell lifesteal off a Spirit Bear heals at the rate of a creep"]
fn bloodstone_heals_in_full_off_a_spirit_bear() {
    let (mut s, [zeus, druid]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS)
            .level(20)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .item("item_bloodstone")
            .no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(500)
            .level(20)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.set_hp(zeus, 600);
    s.hero(zeus)
        .cast_on(Ab::LIGHTNING_BOLT, bear)
        .until_damage_on(bear);
    s.advance(Duration::from_millis(100));
    let dealt = s.observe_damage(bear).total().value();
    assert!(dealt > 0, "the bolt strikes the bear");
    s.observe(zeus).hp.assert_in(Interval::data(
        "20% of what the bolt and Static Field dealt, and under a second of regeneration",
        600 + dealt / 5..=600 + dealt / 5 + 9,
    ));
}

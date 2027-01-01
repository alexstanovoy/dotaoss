//! Comprehensive parity scenarios for Aeon Disk (`item_aeon_disk` +
//! `item_recipe_aeon_disk`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 3000 (`item_vitality_booster` 1000 + `item_energy_booster` 800 +
//! `item_recipe_aeon_disk` 1200).
//! Carried: `+250` HP, `+300` mana.
//! Passive Combo Breaker: starts on `6 s` initial CD on assembly; triggers on player damage
//! dropping wearer to/below `70%` max HP, clamps triggering hit to `70%`, applies Strong Dispel,
//! grants `2.5 s` buff (`0` incoming & outgoing damage, `+75%` status resistance), escalates CD
//! `105 / 125 / 145 / 165 s` (`max_level = 4`).

mod legacy_non_vscript;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId, DamageKind, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn aeon_disk_recipe_combine_initial_6s_cd_stats_backpack_and_drop() {
    // L1 Lion: max_hp 560, max_mana 303.
    // Combining Vitality Booster + Energy Booster + Recipe -> Aeon Disk (+250 HP -> 810,
    // +300 mana -> 603) with a 6 s initial cooldown on assembly.
    let (mut s, [lion, _]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(500)])
            .passive()
            .build();

    s.hero(lion).item("item_recipe_aeon_disk");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_aeon_disk")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);

    s.hero(lion)
        .item("item_vitality_booster")
        .item("item_energy_booster");
    s.advance(100.ms());
    s.observe(lion).item("item_aeon_disk").has.assert_true();
    s.observe(lion)
        .item("item_recipe_aeon_disk")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(810);
    s.observe(lion).max_mana.assert_eq(603);
    s.observe(lion)
        .item("item_aeon_disk")
        .cooldown
        .assert_in(Interval::data("6 s initial assembly CD", 5.2.s()..=6.1.s()));

    // Wait past 6 s initial CD -> ready (0 s).
    s.advance(6.2.s());
    s.observe(lion)
        .item("item_aeon_disk")
        .cooldown
        .assert_eq(0.s());

    // Backpack & drop remove +250 HP and +300 mana; unbackpack restores after 6 s mute.
    s.hero(lion).backpack("item_aeon_disk", 0);
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
    s.hero(lion).unbackpack("item_aeon_disk", 0);
    s.advance(6.5.s());
    s.observe(lion).max_hp.assert_eq(810);
    s.observe(lion).max_mana.assert_eq(603);
    s.hero(lion).drop_item("item_aeon_disk", arena_east(40));
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
}

#[test]
fn aeon_disk_combo_breaker_clamp_strong_dispel_zero_in_out_damage_and_75pct_status_resist() {
    // L10 Tidehunter + Aeon Disk: max_hp = 1385 + 250 = 1635 -> 70% threshold = 1144.5.
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .item("item_aeon_disk"),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(10)
            .item("item_rod_of_atos")
            .learn(AbilityId::LAGUNA_BLADE, 1),
    ])
    .passive()
    .build();

    // Wait past 6 s initial CD on spawn.
    s.advance(6.5.s());
    s.observe(tide)
        .item("item_aeon_disk")
        .cooldown
        .assert_eq(0.s());

    // Stun Tidehunter, drop HP just above 70%, then hit with enemy player damage to cross 70%.
    let max_hp = 1635;
    let thresh = (max_hp * 70) / 100; // 1144
    s.hero(tide).set_vitals(Some(thresh + 50), None);
    s.hero(foe).stun(tide, 4.s());
    s.advance(100.ms());
    s.observe(tide).stunned.assert_true();

    // Player damage crossing 70% triggers Combo Breaker:
    // 1) clamps HP at 70%, 2) strong-dispels stun, 3) grants 2.5 s AEON_DISK_BUFF, 4) 105 s CD.
    s.hero(foe).hit(tide, 300, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(tide).has_effect(Ef::AEON_DISK_BUFF).assert_true();
    s.observe(tide).stunned.assert_false();
    s.observe(tide).hp.assert_in(Interval::data(
        "clamped at 70% max HP (1144..=1148 with brief regen)",
        thresh - 2..=thresh + 8,
    ));
    s.observe(tide)
        .item("item_aeon_disk")
        .cooldown
        .assert_in(Interval::data("1st proc 105 s CD", 104.0.s()..=105.1.s()));

    // During 2.5 s Combo Breaker: incoming player damage is 0 AND outgoing damage to foe is 0!
    let m_in = s.checkpoint();
    let m_out = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::LAGUNA_BLADE, tide)
        .until_cast();
    s.hero(tide).hit(foe, 200, DamageKind::Pure);
    s.advance(200.ms());
    s.observe_damage_since(m_in, tide).total().assert_eq(0);
    s.observe_damage_since(m_out, foe).total().assert_eq(0);

    // 75% status resistance during Combo Breaker: a 2.0 s Rod of Atos root lasts only 0.5 s!
    s.hero(foe)
        .use_item_on("item_rod_of_atos", tide)
        .until_cast();
    s.advance(250.ms());
    s.observe(tide).rooted.assert_true();
    s.advance(650.ms());
    s.observe(tide).rooted.assert_false();

    // Wait past 2.5 s buff expiry -> AEON_DISK_BUFF expires and damage resumes normally.
    s.advance(2.2.s());
    s.observe(tide)
        .has_effect(Ef::AEON_DISK_BUFF)
        .assert_false();
    let m_after = s.checkpoint();
    s.hero(foe).hit(tide, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_after, tide).total().assert_eq(100);
}

#[test]
fn aeon_disk_cd_escalation_105_125_145_165_and_non_triggers() {
    // Verify 105 / 125 / 145 / 165 / 165 s CD escalation across 5 procs, Break does not disable,
    // neutral damage does not trigger, and Manta illusions do not proc Combo Breaker.
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .items(["item_aeon_disk", "item_manta"]),
        Seat::dire(HeroId::LION).east(300),
    ])
    .passive()
    .build();

    s.advance(6.5.s());
    // Tidehunter L10 (1385) + Aeon (250) + Manta (+10 STR = 200) = 1835 max_hp -> 70% = 1284.
    let expected_cds: [u64; 5] = [105, 125, 145, 165, 165];
    for (idx, &cd_s) in expected_cds.iter().enumerate() {
        if idx > 0 {
            s.advance(2.8.s());
            s.hero(tide).refresh_hero(true, true);
            s.advance(100.ms());
        }
        s.hero(tide).set_vitals(Some(1320), None);
        if idx == 1 {
            // Break does NOT disable Aeon Disk.
            s.hero(tide).break_passives(3.s());
        }
        s.hero(foe).hit(tide, 200, DamageKind::Pure);
        s.advance(100.ms());
        s.observe(tide).has_effect(Ef::AEON_DISK_BUFF).assert_true();
        s.observe(tide)
            .item("item_aeon_disk")
            .cooldown
            .assert_in(Interval::data(
                "escalating Aeon Disk CD",
                (cd_s - 1).s()..=cd_s.s() + 100.ms(),
            ));
    }

    // Wait buff expiry, refresh, and test non-triggers:
    // 1) Manta illusion taking player damage below 70% does NOT proc Combo Breaker.
    s.advance(2.8.s());
    s.hero(tide)
        .refresh_hero(true, true)
        .use_item("item_manta")
        .until_cast();
    s.advance(300.ms());
    let illu0 = s.illusion(tide, 0);
    let illu1 = s.illusion(tide, 1);
    s.hero(foe).hit(illu0, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(illu0)
        .has_effect(Ef::AEON_DISK_BUFF)
        .assert_false();
    s.hero(tide).destroy(illu0).destroy(illu1);

    // 2) Neutral creep attack crossing 70% does NOT proc Combo Breaker.
    let troll = s.spawn_demo_neutral_at(tide, NeutralKind::Kobold, arena_east(-120));
    s.advance(100.ms());
    s.hero(tide).set_vitals(Some(1290), None);
    s.unit(troll).attack(tide).until_hit_on(tide);
    s.advance(200.ms());
    s.observe(tide)
        .has_effect(Ef::AEON_DISK_BUFF)
        .assert_false();
    s.observe(tide)
        .item("item_aeon_disk")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn aeon_disk_lethal_blow_from_full_hp_clamped_to_70pct() {
    // L10 Tidehunter + Aeon Disk: max_hp 1635 -> 70% = 1144.5 -> 1145.
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .item("item_aeon_disk"),
        Seat::dire(HeroId::LINA).east(300),
    ])
    .immortal_heroes(false)
    .passive()
    .build();
    s.advance(6.5.s());
    s.observe(tide).hp.assert_eq(1635);

    // A single 5000 Pure blow from full HP is clamped to 70% instead of killing.
    s.hero(foe).hit(tide, 5000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(tide).alive.assert_true();
    s.observe(tide).has_effect(Ef::AEON_DISK_BUFF).assert_true();
    s.observe(tide).hp.assert_eq(1145);
}

/// Live Dota 7029 verified (probe P-06): Aeon Disk's 105 s cooldown starts on the lethal trigger
/// tick (`105.0 s`). Live Dota's cooldown getter steps on a 10 Hz think clock (`105.0 s` at
/// `+0.1 s` and `104.0 s` at `+1.1 s`, lag `+0.10 s` and never early), while `dotaoss` counts down
/// every tick from the trigger tick (exact `104.9 s` at `+0.1 s`, `103.9 s` at `+1.1 s`).
#[test]
fn aeon_disk_cooldown_starts_105s_on_lethal_trigger() {
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .item("item_aeon_disk"),
        Seat::dire(HeroId::LINA).east(300),
    ])
    .immortal_heroes(false)
    .passive()
    .build();
    s.advance(6.5.s());

    s.hero(foe).hit(tide, 5000, DamageKind::Pure);
    // Control: the blow triggers Combo Breaker and starts the full 105 s cooldown.
    s.observe(tide).alive.assert_true();
    s.observe(tide)
        .item("item_aeon_disk")
        .cooldown
        .assert_eq_10hz(105.s());
    s.advance(100.ms());
    // Exact 104.9 s in dotaoss; live reads 105.0 s under its 10 Hz clock (lag-only).
    s.observe(tide)
        .item("item_aeon_disk")
        .cooldown
        .assert_eq_10hz(104_900.ms());
    s.advance(1.0.s());
    // Exact 103.9 s in dotaoss; live reads 104.0 s under its 10 Hz clock (lag-only).
    s.observe(tide)
        .item("item_aeon_disk")
        .cooldown
        .assert_eq_10hz(103_900.ms());
}

#[test]
fn aeon_disk_dropped_copy_shares_cooldown_with_fresh_copy() {
    // Live Dota 7.42a build 7029: after Aeon Disk procs (105s CD), dropping that Aeon Disk on
    // the ground and acquiring a second Aeon Disk still shares the hero's remaining ~95.3s CD,
    // so taking player damage below 70% does NOT trigger Combo Breaker a second time.
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .item("item_aeon_disk")
            .item("item_heart"),
        Seat::dire(HeroId::LINA).east(300),
    ])
    .passive()
    .build();
    s.advance(6.5.s());

    // Control: first proc triggers Combo Breaker and starts 105s CD.
    s.hero(foe).hit(tide, 1500, DamageKind::Pure);
    s.observe(tide)
        .item("item_aeon_disk")
        .cooldown
        .assert_in(Interval::data("1st proc 105s CD", 104.0.s()..=105.1.s()));

    // Wait for Combo Breaker to expire, drop old Aeon Disk, give a fresh Aeon Disk, wait 6.5s.
    s.advance(3.s());
    s.hero(tide)
        .drop_item("item_aeon_disk", dotaoss_testkit::ARENA_WEST);
    s.advance(100.ms());
    s.hero(tide).item("item_aeon_disk");
    s.advance(6.5.s());
    // Tidehunter L10 (1385) + Aeon Disk (250) + Heart (800) = 2435 max HP.
    s.set_hp(tide, 2435);
    s.hero(foe).hit(tide, 1500, DamageKind::Pure);
    s.observe(tide)
        .has_effect(Ef::AEON_DISK_BUFF)
        .assert_false();
    s.observe(tide)
        .item("item_aeon_disk")
        .cooldown
        .assert_in(Interval::data(
            "fresh Aeon Disk copy still shares remaining ~95.3s CD from dropped copy",
            94.0.s()..=96.5.s(),
        ));
}

#[test]
fn aeon_disk_on_spirit_bear_triggers_combo_breaker() {
    let (mut s, [ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(10)
            .item("item_aeon_disk"),
        Seat::dire(HeroId::LINA).east(400),
    ])
    .passive()
    .build();
    s.hero(ld)
        .cast(dotaoss_proto::AbilityId::SPIRIT_BEAR)
        .until_cast();
    let bear = s.summoned(
        ld,
        dotaoss_proto::AbilityId::SPIRIT_BEAR,
        "npc_dota_lone_druid_bear1",
        0,
    );
    s.unit(bear).at(arena_east(120)).hold();
    s.hero(ld).put_item("item_aeon_disk", bear);
    // Wait past 6s initial/transfer cooldown.
    s.advance(6.5.s());
    s.observe(bear).item("item_aeon_disk").has.assert_true();

    // Bear (1500 base + 900 level scaling + 250 Aeon Disk) hit for 1200 Pure crosses 70% HP.
    s.hero(foe).hit(bear, 1200, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(bear).has_effect(Ef::AEON_DISK_BUFF).assert_true();
}

/// A Necrophos whose aura reaches `foe_hero` once he is put beside it, and that foe.
fn heartstopped(foe: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(20)
            .learn(AbilityId::HEARTSTOPPER_AURA, 4),
        foe.east(1500).level(20),
    ])
    .passive()
    .build()
}

/// Tooltip: when you take damage and your health falls below 70%, on player based damage.
#[test]
#[ignore = "pv3 RED: Heartstopper Aura never sets off an Aeon Disk"]
fn heartstopper_aura_sets_off_an_aeon_disk() {
    let (mut s, [necro, foe]) = heartstopped(Seat::dire(HeroId::AXE).item("item_aeon_disk"));
    s.advance(7.s());
    s.hero(foe).set_pools(71, 100);
    s.observe(foe).has_effect(Ef::AEON_DISK_BUFF).assert_false();
    s.hero(necro).at(arena_east(1200)).hold();
    s.advance(3.s());
    s.observe(foe).has_effect(Ef::AEON_DISK_BUFF).assert_true();
}

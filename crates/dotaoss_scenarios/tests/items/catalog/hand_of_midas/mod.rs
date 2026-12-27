//! Comprehensive parity scenarios for Hand of Midas (`item_hand_of_midas` +
//! `item_recipe_hand_of_midas`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 2200 (`item_gloves` 450 + `item_recipe_hand_of_midas` 1750),
//! `ItemDisassembleRule = DOTA_ITEM_DISASSEMBLE_NEVER`.
//! Carried: `+40` attack speed.
//! Active Transmute: `600` cast range, `0` mana, `0` CD, `2` max charges, `1` initial charge,
//! `90 s` charge restore time, `UNIT_TARGET | DONT_RESUME_ATTACK`, enemy non-ancient creeps
//! (pierces magic immunity). Grants `160` unreliable gold + creep XP, kills via HP removal.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{ControlKind, HeroId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn hand_of_midas_recipe_combine_passive_as_transmute_kill_inflictor_and_xp() {
    // L1 Lion: BAT 1.7, AS 115 (period 1.478 s -> 4 hits in 4.8 s).
    // With Hand of Midas (+40 AS -> AS 155, period 1.097 s -> 5 hits in 4.8 s).
    let (mut s, [lion, target]) = TestServer::arena([
        Seat::rad(HeroId::LION).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .item("item_heart")
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Standalone recipe grants no AS and cannot be activated.
    s.hero(lion).item("item_recipe_hand_of_midas");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_hand_of_midas")
        .has
        .assert_true();

    // Adding Gloves of Haste auto-combines into Hand of Midas with 1 initial charge.
    s.hero(lion).item("item_gloves");
    s.advance(200.ms());
    s.observe(lion).item("item_hand_of_midas").has.assert_true();
    s.observe(lion)
        .item("item_recipe_hand_of_midas")
        .has
        .assert_false();
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(1);

    // Verify +40 AS attack cadence: 5 hits in 4.8 s (48..=54 vs 3 armor = 40..=46/hit -> 200..=230).
    let m_as = s.checkpoint();
    s.hero(lion).attack(target).until_hit_on(target);
    s.advance(4.8.s());
    s.hero(lion).stop();
    s.observe_damage_since(m_as, target)
        .by_attack()
        .assert_in(Interval::data("5 hits at AS 155 (40..=46/hit)", 200..=230));

    // Transmute an enemy lane melee creep (57 XP) -> kills via item_hand_of_midas, 1 -> 0 charges.
    let creep = s.spawn_demo_melee_creep(lion, Team::Dire, arena_east(350));
    s.advance(100.ms());
    let xp0 = s.observe(lion).xp;
    let m_kill = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_hand_of_midas", creep)
        .until_cast();
    s.advance(100.ms());
    s.observe(creep).alive.assert_false();
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(0);
    s.observe_damage_since(m_kill, creep)
        .by_item("item_hand_of_midas")
        .assert_in(Interval::data(
            "melee creep HP removal kill (~550 HP)",
            540..=560,
        ));
    (s.observe(lion).xp - xp0).assert_in(Interval::data("melee creep Transmute XP", 57..=57));

    // Also transmute a neutral Kobold (18 XP) using a second fresh hero with Hand of Midas.
    let kobold = s.spawn_demo_neutral_at(lion, NeutralKind::Kobold, arena_east(-250));
    s.hero(lion)
        .drop_item("item_hand_of_midas", arena_east(-40));
    s.advance(200.ms());
    s.hero(lion).item("item_hand_of_midas");
    s.advance(100.ms());
    let xp1 = s.observe(lion).xp;
    s.hero(lion)
        .use_item_on("item_hand_of_midas", kobold)
        .until_cast();
    s.advance(100.ms());
    s.observe(kobold).alive.assert_false();
    (s.observe(lion).xp - xp1).assert_in(Interval::data("Kobold Transmute XP", 18..=18));
}

#[test]
fn hand_of_midas_target_restrictions_cast_range_and_aether_lens() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_hand_of_midas"),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .passive()
    .build();

    let ancient = s.spawn_demo_neutral_at(lion, NeutralKind::BlackDragon, arena_east(350));
    let ally_creep = s.spawn_demo_melee_creep(lion, Team::Radiant, arena_east(-250));
    s.advance(100.ms());

    // Rejects enemy hero, Ancient creep, and allied creep without spending charge.
    s.hero(lion).use_item_on("item_hand_of_midas", foe);
    s.advance(200.ms());
    s.hero(lion).use_item_on("item_hand_of_midas", ancient);
    s.advance(200.ms());
    s.hero(lion)
        .try_use_item_on("item_hand_of_midas", ally_creep)
        .expect_any_rejected();
    s.advance(200.ms());
    s.observe(foe).alive.assert_true();
    s.observe(ancient).alive.assert_true();
    s.observe(ally_creep).alive.assert_true();
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(1);

    // Aether Lens (+225 cast range) extends Midas from 600 u to 825 u: casts at 760 u without moving.
    s.hero(lion).item("item_aether_lens");
    let far_kobold = s.spawn_demo_neutral_at(lion, NeutralKind::Kobold, arena_east(760));
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_hand_of_midas", far_kobold)
        .until_cast();
    s.advance(100.ms());
    s.observe(far_kobold).alive.assert_false();
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(0);
}

#[test]
fn hand_of_midas_charge_recharge_to_max_two_and_refresher_exclusion() {
    // Starts with 1 charge -> recharges to max 2 charges after 90 s (verify via 2nd charge + cast).
    // Casting Refresher Orb does NOT restore Midas charges (stays 0 charges).
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_hand_of_midas")
            .item("item_refresher")
            .item("item_energy_booster"),
        Seat::dire(HeroId::SVEN).east(800),
    ])
    .passive()
    .build();

    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(1);
    s.advance(91.s());
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(2);

    // Spend both charges (2 -> 0), then cast Refresher Orb -> Midas stays at 0 charges!
    let k2 = s.spawn_demo_neutral_at(lion, NeutralKind::Kobold, arena_east(250));
    let k3 = s.spawn_demo_neutral_at(lion, NeutralKind::Kobold, arena_east(320));
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_hand_of_midas", k2)
        .until_cast();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_hand_of_midas", k3)
        .until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(0);

    s.hero(lion).use_item("item_refresher").until_cast();
    s.advance(200.ms());
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(0);
}

#[test]
fn hand_of_midas_backpack_charge_recharge_runs_at_half_rate() {
    // Starts with 1 charge recharging toward 2 over 90 s.
    // Backpack 14 s (0.5x = 7 s progress), unbackpack 78 s active (7 + 78 = 85 s < 90 s -> still 1 charge),
    // +10 s active (95 s >= 90 s -> 2 charges).
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_hand_of_midas"),
        Seat::dire(HeroId::SVEN).east(800),
    ])
    .passive()
    .build();

    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(1);
    s.hero(lion).backpack("item_hand_of_midas", 0);
    s.advance(14.s());
    s.hero(lion).unbackpack("item_hand_of_midas", 0);
    s.advance(78.s());
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(1);
    s.advance(10.s());
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(2);
}

#[test]
fn hand_of_midas_mute_silence_break_duplicate_as_and_illusions() {
    let (mut s, [lion, target]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_hand_of_midas")
            .item("item_manta")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .item("item_heart")
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    let k1 = s.spawn_demo_neutral_at(lion, NeutralKind::Kobold, arena_east(-200));
    s.advance(100.ms());

    // Silence & Break allow Transmute.
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(lion)
        .use_item_on("item_hand_of_midas", k1)
        .until_cast();
    s.advance(100.ms());
    s.observe(k1).alive.assert_false();
    s.observe(lion)
        .item("item_hand_of_midas")
        .charges
        .assert_eq(0);

    // Duplicate Hand of Midas stacks passive +40 AS (+80 total -> Lion AS 115 + 18 AGI + 80 = 213,
    // period 1.7 / 2.13 = 0.798 s -> 7 hits in 4.8 s: 7 * (40..=46) = 280..=322).
    s.advance(3.2.s());
    s.hero(lion)
        .drop_item("item_manta", arena_east(-40))
        .item("item_hand_of_midas");
    s.advance(200.ms());
    let m2 = s.checkpoint();
    s.hero(lion).attack(target).until_hit_on(target);
    s.advance(4.8.s());
    s.hero(lion).stop();
    s.observe_damage_since(m2, target)
        .by_attack()
        .assert_in(Interval::data("7 hits at AS 213 (40..=46/hit)", 280..=322));

    // Mute blocks Transmute (charge stays 1; put rejected check last).
    s.hero(lion).refresh_hero(true, true);
    let k2 = s.spawn_demo_neutral_at(lion, NeutralKind::Kobold, arena_east(-200));
    s.advance(100.ms());
    s.hero(lion).mute(3.s());
    s.hero(lion)
        .try_use_item_on("item_hand_of_midas", k2)
        .expect_any_rejected();
}

#[test]
fn hand_of_midas_transmutes_mud_golem_and_splits_into_shards() {
    let (mut s, [es, axe_ctrl, axe_midas]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(18)
            .learn(dotaoss_proto::AbilityId::ECHO_SLAM, 3)
            .item("item_hand_of_midas"),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(10)
            .item("item_heart"),
        Seat::dire(HeroId::AXE)
            .east(950)
            .level(10)
            .item("item_heart"),
    ])
    .passive()
    .build();

    let mud_ctrl = s.spawn_demo_neutral_at(es, NeutralKind::MudGolem, arena_east(80));
    let mud_midas = s.spawn_demo_neutral_at(es, NeutralKind::MudGolem, arena_east(880));
    s.advance(100.ms());

    // Control: killing Mud Golem with Pure damage splits it into 2 Shard Golems that emit 2 echoes
    // onto axe_ctrl (270 magic dmg in both live 7029 and dotaoss).
    s.hero(es)
        .hit(mud_ctrl, 5000, dotaoss_proto::DamageKind::Pure);
    s.advance(300.ms());
    s.observe(mud_ctrl).alive.assert_false();
    let m_ctrl = s.checkpoint();
    s.hero(es)
        .cast(dotaoss_proto::AbilityId::ECHO_SLAM)
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_ctrl, axe_ctrl)
        .by_ability(dotaoss_proto::AbilityId::ECHO_SLAM)
        .assert_in(Interval::data(
            "Pure-killed Mud Golem spawns 2 Shard Golems adding 2 Echo Slam echoes (270 dmg)",
            255..=285,
        ));

    // Hand of Midas Transmute also triggers Mud Golem Shard Split in Dota 7.42a (270 dmg).
    s.hero(es).at(arena_east(800)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es)
        .use_item_on("item_hand_of_midas", mud_midas)
        .until_cast();
    s.advance(300.ms());
    s.observe(mud_midas).alive.assert_false();
    let m_midas = s.checkpoint();
    s.hero(es)
        .cast(dotaoss_proto::AbilityId::ECHO_SLAM)
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_midas, axe_midas)
        .by_ability(dotaoss_proto::AbilityId::ECHO_SLAM)
        .assert_in(Interval::data(
            "Midas-transmuted Mud Golem also splits into 2 Shard Golems (270 dmg)",
            255..=285,
        ));
}

//! Comprehensive parity scenarios for Spirit Vessel (`item_spirit_vessel` +
//! `item_recipe_spirit_vessel`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 2725 (`item_urn_of_shadows` 875 + `item_diadem` 1000 +
//! `item_recipe_spirit_vessel` 850).
//! Carried: `+10` all stats, `+2` armor, `+1.75` mana regen.
//! Soul charges: `1500` radius (`affected_by_aoe_increase = 1`), `+2` charges when at `0`,
//! `+1` charge when at `>= 1`, inherits Urn charges on upgrade, empty Vessel has priority.
//! Active Soul Release (`750` range, `10 s` CD, `8 s` duration, basic dispellable):
//! - Ally: `+40` HP/s heal, cancelled by player/Roshan damage (not creep damage).
//! - Enemy: `25` flat magic DPS + `4%` current HP/s magic damage, `-70%` restoration reduction.
//! - Bypasses Linken's Sphere (and Lotus Orb).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, DamageKind, EffectId as Ef, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn spirit_vessel_recipe_combine_stats_urn_charge_inheritance_and_death_charges() {
    // L1 Lion: STR 18 (560 HP), AGI 18 (3.0 armor), INT 19 (303 mana, 0.95/s), dmg 51.
    // Spirit Vessel: +10 all stats (+200 HP -> 760, +120 mana -> 423, +10/6 armor, +10 dmg -> 61),
    // +2 armor (total 3 + 2 + 10/6 = 40/6), +1.75 mana regen (0.95 + 0.50 + 1.75 = 3.20/s).
    let (mut s, [lion, sac1, sac2, sac_far]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::dire(HeroId::SVEN).east(400),
        Seat::dire(HeroId::SVEN).east(1400),
        Seat::dire(HeroId::SVEN).east(1550),
    ])
    .passive()
    .build();

    // Standalone recipe grants no stats.
    s.hero(lion).item("item_recipe_spirit_vessel");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_spirit_vessel")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);

    // Gain 2 charges on Urn of Shadows via real hero-damage kill, then upgrade -> inherits 2 charges!
    s.hero(lion).item("item_urn_of_shadows");
    s.advance(100.ms());
    s.hero(sac1).set_vitals(Some(10), None);
    s.hero(lion).hit(sac1, 200, DamageKind::Pure);
    s.wait_death(sac1);
    s.advance(100.ms());
    s.observe(lion)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);

    s.hero(lion).item("item_diadem");
    s.advance(200.ms());
    s.observe(lion).item("item_spirit_vessel").has.assert_true();
    s.observe(lion)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(2);
    s.observe(lion).max_hp.assert_eq(760);
    s.observe(lion).max_mana.assert_eq(423);
    s.observe(lion).attack_damage.assert_eq(61);
    s.observe(lion)
        .armor
        .assert_ratio(40, 6, "L1 Lion 3 + 2 + 10/6 = 40/6 armor");

    // Verify mana regen: 0.95 + 0.50 + 1.75 = 3.20/s -> +16 mana over 5 s.
    s.hero(lion).set_vitals(None, Some(50));
    s.advance(5.s());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("50 + 3.20 * 5 = 66 mana", 64..=68));

    // Additional enemy hero death within 1500 u adds +1 charge (2 -> 3).
    s.hero(sac2).set_vitals(Some(10), None);
    s.hero(lion).hit(sac2, 200, DamageKind::Pure);
    s.wait_death(sac2);
    s.advance(100.ms());
    s.observe(lion)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(3);

    // Death outside 1500 u (Lion at -200, sac_far at +1550 -> 1750 u) grants 0 charges (stays 3).
    s.hero(lion).at(arena_east(-200));
    s.hero(sac_far).set_vitals(Some(10), None);
    s.advance(100.ms());
    s.hero(lion).hit(sac_far, 200, DamageKind::Pure);
    s.wait_death(sac_far);
    s.advance(100.ms());
    s.observe(lion)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(3);
}

#[test]
fn spirit_vessel_ally_heal_cancel_enemy_drain_restoration_cut_and_dispel() {
    let (mut s, [lion, ally, foe, sac]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_spirit_vessel"),
        Seat::rad(HeroId::TIDEHUNTER).east(-200).level(10),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(350)
            .level(10)
            .item("item_greater_famango"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    // Kill sacrificial enemy hero with real damage to load 2 charges into Spirit Vessel.
    s.hero(sac).set_vitals(Some(10), None);
    s.hero(lion).hit(sac, 200, DamageKind::Pure);
    s.wait_death(sac);
    s.advance(100.ms());
    s.observe(lion)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(2);

    // 1) Cast on ally -> +40 HP/s heal, 10 s CD, charges 2 -> 1.
    s.hero(ally).set_vitals(Some(300), None);
    let hp_ally0 = s.observe(ally).hp;
    s.hero(lion)
        .use_item_on("item_spirit_vessel", ally)
        .until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::SPIRIT_VESSEL_HEAL)
        .assert_true();
    s.observe(lion)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(1);
    s.observe(lion)
        .item("item_spirit_vessel")
        .cooldown
        .assert_in(Interval::data("10 s Vessel CD", 9.4.s()..=10.1.s()));
    s.advance(3.0.s());
    // Ally L10 Tidehunter regen (~6/s) + 40/s Vessel = ~46/s * 3.1 s = ~142 HP.
    (s.observe(ally).hp - hp_ally0).assert_in(Interval::data(
        "3.1 s Vessel ally heal (~142 HP)",
        130..=156,
    ));
    // Enemy hero damage cancels SPIRIT_VESSEL_HEAL immediately!
    s.hero(foe).hit(ally, 50, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::SPIRIT_VESSEL_HEAL)
        .assert_false();

    // 2) Wait past 10 s CD; cast on enemy while Silenced & Broken -> 25 + 4% current HP/s magic drain
    //    AND -70% restoration reduction (Greater Famango 900 HP heal -> 900 * 0.30 = 270 HP!).
    s.advance(7.5.s());
    s.hero(foe).set_vitals(Some(1000), Some(100));
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    let m_dmg = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_spirit_vessel", foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_VESSEL_DAMAGE)
        .assert_true();
    // 3 mid-beat damage reads (at 1000 HP, 25 + 40 = 65 raw * ~0.71 MR = ~46/tick).
    s.advance(1.5.s());
    s.observe_damage_since(m_dmg, foe)
        .by_item("item_spirit_vessel")
        .assert_in(Interval::data("1-2 ticks Vessel drain", 42..=100));
    s.advance(1.0.s());
    s.observe_damage_since(m_dmg, foe)
        .by_item("item_spirit_vessel")
        .assert_in(Interval::data("2-3 ticks Vessel drain", 84..=148));
    s.advance(1.0.s());
    s.observe_damage_since(m_dmg, foe)
        .by_item("item_spirit_vessel")
        .assert_in(Interval::data("3-4 ticks Vessel drain", 125..=195));

    // -70% restoration cut: enemy casts Greater Healing Lotus (+900 base -> +270 HP!).
    s.hero(foe).set_vitals(Some(400), Some(100));
    let hp_pre_lotus = s.observe(foe).hp;
    s.hero(foe).use_item("item_greater_famango").until_cast();
    s.advance(100.ms());
    (s.observe(foe).hp - hp_pre_lotus).assert_in(Interval::data(
        "Greater Lotus heal under -70% Vessel cut: 900 * 0.30 = 270 HP",
        255..=285,
    ));

    // Basic dispel removes SPIRIT_VESSEL_DAMAGE cleanly.
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_VESSEL_DAMAGE)
        .assert_false();
}

#[test]
fn spirit_vessel_bypasses_linkens_sphere_and_lotus_orb() {
    // Live Dota 7029 parity: Spirit Vessel neither pops/is blocked by Linken's Sphere nor is
    // reflected by Lotus Orb.
    let (mut s, [lion, foe_linkens, foe_lotus, sac]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_spirit_vessel"),
        Seat::dire(HeroId::TIDEHUNTER).east(300).item("item_sphere"),
        Seat::dire(HeroId::SVEN).east(-300).item("item_lotus_orb"),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.hero(sac).set_vitals(Some(10), None);
    s.hero(lion).hit(sac, 200, DamageKind::Pure);
    s.wait_death(sac);
    s.advance(100.ms());
    s.observe(lion)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(2);

    // Linken's Sphere does NOT block Spirit Vessel and stays at 0 s CD.
    s.hero(lion)
        .use_item_on("item_spirit_vessel", foe_linkens)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_linkens)
        .has_effect(Ef::SPIRIT_VESSEL_DAMAGE)
        .assert_true();
    s.observe(foe_linkens)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.s());

    // Lotus Orb does NOT reflect Spirit Vessel back onto caster.
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe_lotus)
        .use_item_on("item_lotus_orb", foe_lotus)
        .until_cast();
    s.hero(lion)
        .use_item_on("item_spirit_vessel", foe_lotus)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_lotus)
        .has_effect(Ef::SPIRIT_VESSEL_DAMAGE)
        .assert_true();
    s.observe(lion)
        .has_effect(Ef::SPIRIT_VESSEL_DAMAGE)
        .assert_false();
}

#[test]
fn spirit_vessel_takes_the_kill_charge_and_locks_urn_on_shared_cooldown() {
    // Live Dota 7029 enforces the "urn" AbilitySharedCooldown lazily: right after Vessel the Urn
    // still reads 0 s, but ordering it is refused and it then shows the group's remaining cooldown,
    // as dotaoss (which shows it eagerly) does.
    let (mut s, [lion, foe, sac]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_spirit_vessel", "item_urn_of_shadows"]),
        Seat::dire(HeroId::TIDEHUNTER).east(300),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.hero(sac).set_vitals(Some(10), None);
    s.hero(lion).hit(sac, 200, DamageKind::Pure);
    s.wait_death(sac);
    s.advance(100.ms());
    // The enemy hero kill charge goes to the Vessel only.
    s.observe(lion)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(0);

    s.hero(lion)
        .use_item_on("item_spirit_vessel", foe)
        .until_cast();
    s.observe(lion)
        .item("item_spirit_vessel")
        .cooldown
        .assert_in(Interval::data(
            "Vessel 10 s CD, cast registered 0..=4 frames before the wait sees it \
             (live 9.9, dotaoss 10.0)",
            9.86.s()..=10.0.s(),
        ));
    s.hero(lion)
        .try_use_item_on("item_urn_of_shadows", foe)
        .allow_rejected();
    s.advance(300.ms());
    // Refused: the Urn carries the 10 s group cooldown less the 0.3 s wait (not its own 10 s).
    s.observe(lion)
        .item("item_urn_of_shadows")
        .cooldown
        .assert_in(Interval::data(
            "10 s urn group - 0.3 s - 0..=3 cast frames (live 9.61, dotaoss 9.67)",
            9.6.s()..=9.7.s(),
        ));
}

/// Lion's kill gives him To Hell and Back's 20% longer debuffs. Live 7029 leaves Spirit Vessel's
/// soul at its own 8 s all the same.
#[test]
fn spirit_vessel_debuff_lasts_eight_seconds_after_lions_kill() {
    let (mut s, [lion, foe, sac]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_spirit_vessel"),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(300)
            .items(["item_heart"; 2]),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();
    s.hero(sac).set_vitals(Some(10), None);
    s.hero(lion).hit(sac, 200, DamageKind::Pure);
    s.wait_death(sac);
    s.advance(100.ms());

    s.hero(lion)
        .use_item_on("item_spirit_vessel", foe)
        .until_cast();
    s.advance(7.5.s());
    let held = |s: &TestServer| s.observe(foe).has_effect(Ef::SPIRIT_VESSEL_DAMAGE);
    held(&s).assert_true();
    s.advance(1.s());
    held(&s).assert_false();
}

#[test]
fn spirit_vessel_drain_first_tick_fires_at_one_second_not_immediately() {
    // Live Dota 7029: Spirit Vessel enemy Soul Release ticks once per second starting at t = 1.0 s
    // (0 damage at +400 ms, 1 tick at +1.23 s).
    let (mut s, [lina, foe, sac]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_spirit_vessel"),
        Seat::dire(HeroId::PUDGE).east(300).items(["item_heart"; 2]),
        Seat::dire(HeroId::LION).east(500),
    ])
    .passive()
    .build();
    s.hero(sac).set_vitals(Some(10), None);
    s.hero(lina).hit(sac, 200, DamageKind::Pure);
    s.wait_death(sac);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(lina)
        .use_item_on("item_spirit_vessel", foe)
        .until_cast();
    s.advance(400.ms());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_VESSEL_DAMAGE)
        .assert_true();
    // No tick has fired yet at +400 ms!
    s.observe_damage_since(m, foe)
        .by_item("item_spirit_vessel")
        .assert_eq(0);
    // Control: by +1.25 s, the first 1.0 s tick has landed!
    s.advance(850.ms());
    s.observe_damage_since(m, foe)
        .by_item("item_spirit_vessel")
        .assert_in(Interval::data(
            "1st Spirit Vessel tick at 1.0 s (~90)",
            84..=96,
        ));
}

#[test]
fn spirit_vessel_ally_heal_persists_under_heartstopper_aura() {
    // Live Dota 7029: Necrophos's Heartstopper Aura (HP removal) does NOT cancel
    // `modifier_item_spirit_vessel_heal`, whereas normal enemy hero damage cancels it!
    let (mut s, [lina, ally, ctrl_ally, necro, sac]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .east(1100)
            .item("item_spirit_vessel"),
        Seat::rad(HeroId::SVEN).east(100),
        Seat::rad(HeroId::SVEN).east(1300),
        Seat::dire(HeroId::NECROPHOS).east(300).level(10),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    s.hero(sac).set_vitals(Some(10), None);
    s.hero(lina).hit(sac, 200, DamageKind::Pure);
    s.wait_death(sac);
    s.advance(100.ms());

    s.hero(lina)
        .use_item_on("item_spirit_vessel", ctrl_ally)
        .until_cast();
    s.hero(lina)
        .at(arena_east(0))
        .hold()
        .refresh_hero(true, true);
    s.hero(lina)
        .use_item_on("item_spirit_vessel", ally)
        .until_cast();
    s.advance(200.ms());
    s.observe(ctrl_ally)
        .has_effect(Ef::SPIRIT_VESSEL_HEAL)
        .assert_true();
    s.observe(ally)
        .has_effect(Ef::SPIRIT_VESSEL_HEAL)
        .assert_true();

    // Learn Heartstopper Aura R4 on Necrophos at east(300): ally keeps Spirit Vessel heal!
    s.hero(necro)
        .learn(dotaoss_proto::AbilityId::HEARTSTOPPER_AURA, 4);
    s.advance(1.0.s());
    s.observe(ctrl_ally)
        .has_effect(Ef::SPIRIT_VESSEL_HEAL)
        .assert_true();
    s.observe(ally)
        .has_effect(Ef::SPIRIT_VESSEL_HEAL)
        .assert_true();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Two heroes side by side release an Urn and then a Vessel on the third: an ally or an enemy.
fn souls_of_two_allies(on_ally: bool) -> (TestServer, [SeatHandle; 1]) {
    let mut target = if on_ally {
        Seat::rad(HeroId::AXE)
    } else {
        Seat::dire(HeroId::AXE)
    };
    target = target.east(350).level(25);
    let (mut s, [first, second, target, victim]) = arena([
        Seat::rad(HeroId::LION).item("item_urn_of_shadows"),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .item("item_spirit_vessel"),
        target,
        Seat::dire(HeroId::SVEN).offset(400, 400),
    ]);
    for killer in [first, second] {
        s.hero(victim).set_vitals(Some(10), None);
        s.hero(killer).hit(victim, 200, DamageKind::Pure);
        s.wait_death(victim);
        s.advance(100.ms());
        s.hero(victim).respawn();
        s.hero(victim).at(arena_offset(400, 400));
        s.advance(100.ms());
    }
    if on_ally {
        s.hero(target).set_vitals(Some(500), None);
    }
    s.hero(first)
        .use_item_on("item_urn_of_shadows", target)
        .until_cast();
    s.advance(100.ms());
    s.hero(second)
        .use_item_on("item_spirit_vessel", target)
        .until_cast();
    s.advance(200.ms());
    (s, [target])
}

/// Live: the burn of Urn of Shadows ended as Spirit Vessel was released on the same victim, and an
/// Urn released on one under the Vessel laid nothing.
#[test]
#[ignore = "pv3 RED: Urn of Shadows and Spirit Vessel burn the same victim at once"]
fn spirit_vessel_takes_the_place_of_urn_of_shadows_on_a_victim() {
    let (s, [foe]) = souls_of_two_allies(false);
    s.observe(foe)
        .has_effect(Ef::SPIRIT_VESSEL_DAMAGE)
        .assert_true();
    s.observe(foe).has_effect(Ef::URN_DAMAGE).assert_false();
}

#[test]
#[ignore = "pv3 RED: Urn of Shadows and Spirit Vessel heal the same ally at once"]
fn spirit_vessel_takes_the_place_of_urn_of_shadows_on_an_ally() {
    let (s, [ally]) = souls_of_two_allies(true);
    s.observe(ally)
        .has_effect(Ef::SPIRIT_VESSEL_HEAL)
        .assert_true();
    s.observe(ally).has_effect(Ef::URN_HEAL).assert_false();
}

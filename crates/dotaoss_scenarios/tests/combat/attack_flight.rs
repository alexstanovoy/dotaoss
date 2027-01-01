//! What an attack takes from its attacker as it begins, as it is let go and as it lands: an item's
//! cooldown and critical strike, an invisibility, a debuff, a pierce. Verified against live Dota
//! 7.42a (`build 7029`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, Vec2};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

/// Where the foe blinks to: ahead of them, so that no turn holds the Blink up.
const DODGE: Vec2 = arena_offset(1550, 0);

/// A Lion who throws from 590 units, 0.66 s of flight at 900 units a second, and a foe with a Blink
/// Dagger to dodge with.
fn thrower_with(item: &str) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).item(item),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(590)
            .item("item_blink"),
    ])
    .passive()
    .build();
    s.hero(seats[1]).refresh_hero(true, true).face_toward(DODGE);
    s.advance(500.ms());
    (s, seats)
}

/// Orders the throw and stops with the missile in the air.
fn throw(s: &mut TestServer, thrower: SeatHandle, foe: SeatHandle) {
    throw_and_stop_after(s, thrower, foe, 800.ms());
}

fn throw_and_stop_after(
    s: &mut TestServer,
    thrower: SeatHandle,
    foe: SeatHandle,
    windup: Duration,
) {
    let m = s.checkpoint();
    s.hero(thrower).attack(foe);
    s.advance(windup);
    s.hero(thrower).hold();
    s.observe_damage_since(m, foe).assert_eq(0);
}

#[test]
fn desolator_put_away_in_flight_takes_no_armor() {
    let (mut s, [lion, foe]) = thrower_with("item_desolator");
    s.observe(foe).armor.assert_eq(Fixed::from_int(3));

    // Control: held to the hit, Corruption takes 6 armor.
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.advance(100.ms());
    s.observe(foe).armor.assert_eq(Fixed::from_int(-3));
    s.advance(7.5.s());
    s.observe(foe).armor.assert_eq(Fixed::from_int(3));

    s.hero(foe).refresh_hero(true, true);
    let m = s.checkpoint();
    throw(&mut s, lion, foe);
    s.hero(lion).backpack("item_desolator", 0);
    s.advance(700.ms());
    // The attack keeps the 55 damage it was thrown with.
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "(48..54 + 55) * 0.8475 = 87.3..92.4",
            87..=93,
        ));
    s.observe(foe).armor.assert_eq(Fixed::from_int(3));
}

#[test]
fn dodged_attack_costs_witch_blade_its_cooldown_and_parasma_nothing() {
    for (item, costs) in [("item_witch_blade", true), ("item_devastator", false)] {
        let (mut s, [lion, foe]) = thrower_with(item);
        let m = s.checkpoint();
        // Both items hasten the swing and the missile, which is home 0.8 s after the order.
        throw_and_stop_after(&mut s, lion, foe, 700.ms());
        s.hero(foe).use_item_on("item_blink", DODGE).until_cast();
        s.advance(700.ms());
        s.observe_damage_since(m, foe).assert_eq(0);
        let cooldown = s.observe(lion).item(item).cooldown;
        if costs {
            cooldown.assert_in(Interval::data(
                "9.0 s from the launch, 0.3..0.6 s after the order and 1.4 s before the read",
                7.8.s()..=8.3.s(),
            ));
        } else {
            cooldown.assert_eq(0.s());
        }
    }
}

#[test]
fn friendly_shadow_hides_a_thrower_until_its_missile_hits() {
    let (mut s, [bh, lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(10)
            .offset(-100, 100)
            .learn(Ab::SHADOW_WALK, 4)
            .shard()
            .held(),
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(590)
            .item("item_blink")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(foe).face_toward(DODGE);
    s.advance(100.ms());
    s.hero(bh).cast_on(Ab::FRIENDLY_SHADOW, lion).until_cast();
    s.advance(1.5.s());
    s.observe(lion).invisible.assert_true();

    // Dodged: nothing hit, and nothing ends.
    throw(&mut s, lion, foe);
    s.observe(lion).invisible.assert_true();
    s.hero(foe).use_item_on("item_blink", DODGE).until_cast();
    s.advance(700.ms());
    s.observe(lion).invisible.assert_true();
    s.observe(foe).stunned.assert_false();

    s.hero(foe).at(arena_east(590)).stop();
    s.advance(100.ms());
    throw(&mut s, lion, foe);
    s.observe(lion).invisible.assert_true();
    s.advance(700.ms());
    s.observe(lion).invisible.assert_false();
    s.observe(foe).stunned.assert_true();
}

#[test]
fn shadow_walk_outlives_an_attack_that_hits_in_its_fade() {
    // Rank 1 fades for 1.0 s, and Bounty Hunter's swing falls in half of that.
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(1)
            .learn(Ab::SHADOW_WALK, 1),
        Seat::dire(HeroId::AXE)
            .level(6)
            .east(130)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe(foe).stunned.assert_false();
    s.observe(bh)
        .has_effect(Ef::BOUNTY_HUNTER_WIND_WALK)
        .assert_true();
    s.advance(1.s());
    s.observe(bh).invisible.assert_true();

    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe(foe).stunned.assert_true();
    s.observe(bh).invisible.assert_false();
}

#[test]
fn silver_edge_break_is_on_before_the_damage_of_its_attack() {
    // Rank 4 Kraken Shell stops far more of a plain swing than it lets through; Break takes it off
    // before the backstab is felt.
    let (mut s, [am, tide]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_silver_edge"),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(120)
            .level(7)
            .learn(Ab::KRAKEN_SHELL, 4)
            .item("item_heart"),
    ])
    .passive()
    .build();
    let mut backstab = |broken: bool| {
        s.hero(am).refresh_hero(true, true);
        s.hero(tide).refresh_hero(true, true);
        s.hero(am).use_item("item_silver_edge").until_cast();
        s.advance(450.ms());
        if broken {
            s.hero(tide).break_passives(3.s());
            s.advance(100.ms());
        }
        let m = s.checkpoint();
        s.hero(am).attack(tide).until_hit_on(tide);
        s.hero(am).stop();
        s.observe_damage_since(m, tide)
            .by_attack()
            .assert_in(Interval::data(
                "(53..57 + 70 + 300, 16 less on a block) * 0.82 of Tidehunter's armor",
                325..=355,
            ));
        s.advance(6.s());
    };
    backstab(true);
    backstab(false);
}

#[test]
fn blade_mail_returns_meet_a_damage_block() {
    let (mut s, [lion, tide]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(10).item("item_blade_mail"),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(120)
            .level(7)
            .learn(Ab::KRAKEN_SHELL, 4),
    ])
    .passive()
    .build();
    let mut returned = |shell: bool, active: bool| {
        s.hero(lion).refresh_hero(true, true);
        s.hero(tide).refresh_hero(true, true);
        if !shell {
            s.hero(tide).break_passives(2.s());
        }
        if active {
            s.hero(lion).use_item("item_blade_mail").until_cast();
        }
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(tide).attack(lion).until_hit().stop();
        s.advance(200.ms());
        let damage = s.observe_damage_since(m, tide).by_item("item_blade_mail");
        match (shell, active) {
            (true, false) => damage.assert_eq(0),
            (true, true) => damage.assert_in(Interval::data("what the shell leaves", 0..=30)),
            (false, _) => damage.assert_in(Interval::data("no shell", 1..=90)),
        }
        s.advance(6.s());
    };
    returned(false, false);
    returned(true, false);
    returned(false, true);
    returned(true, true);
}

#[test]
fn imp_claw_is_spent_by_a_swing_broken_off() {
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).neutral(2, "item_imp_claw", None),
        Seat::dire(HeroId::LINA).east(120).item("item_heart"),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    // Pudge's attack point is 0.4425 s: broken off once live, too, has begun the swing.
    let m = s.checkpoint();
    s.hero(pudge).attack(foe);
    s.advance(400.ms());
    s.hero(pudge).stop();
    s.advance(100.ms());
    s.observe_damage_since(m, foe).assert_eq(0);
    s.observe(pudge)
        .item("item_imp_claw")
        .cooldown
        .assert_in(Interval::data(
            "7.0 s from the start of the swing",
            6.4.s()..=6.9.s(),
        ));

    s.hero(pudge).attack(foe).until_hit_on(foe);
    s.hero(pudge).stop();
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "no critical strike: 70..76 * 0.82645 = 57.9..62.8",
            56..=65,
        ));
}

#[test]
fn reflected_hex_procs_its_reflectors_phylactery() {
    // Hex hits at once: the copy an Echo Shell sends back is felt with no missile to land.
    let (mut s, [caster, wearer]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .learn(Ab::HEX, 1)
            .item("item_heart"),
        Seat::dire(HeroId::LION).level(1).east(350).items([
            "item_lotus_orb",
            "item_phylactery",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.hero(wearer)
        .use_item_on("item_lotus_orb", wearer)
        .until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(caster).cast_on(Ab::HEX, wearer).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m, caster)
        .by_item("item_phylactery")
        .assert_in(Interval::data("130 * 0.72625 = 94.4", 94..=95));
    s.observe(wearer)
        .item("item_phylactery")
        .cooldown
        .assert_in(Interval::data("8.0 s from the proc", 7.6.s()..=8.0.s()));
}

#[test]
fn hurricane_pike_follow_up_waits_out_a_disarm_and_a_stop_calls_it_off() {
    let (mut s, [sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_hurricane_pike"),
        Seat::dire(HeroId::LINA)
            .east(300)
            .items(["item_heart", "item_heavens_halberd"]),
    ])
    .passive()
    .build();
    s.hero(foe)
        .control(sniper, dotaoss_proto::ControlKind::Disarm, 1.5.s());
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(sniper)
        .use_item_on("item_hurricane_pike", foe)
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m, foe).assert_eq(0);
    s.advance(1.6.s());
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "one or two hits after the disarm, each (60..66 + 0..17.25) * 0.82645",
            49..=138,
        ));

    s.hero(sniper)
        .at(ARENA_WEST)
        .stop()
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).stop();
    s.advance(500.ms());
    let m = s.checkpoint();
    s.hero(sniper)
        .use_item_on("item_hurricane_pike", foe)
        .until_cast();
    s.hero(sniper).stop();
    s.advance(2.s());
    s.observe_damage_since(m, foe).assert_eq(0);
    s.observe(sniper)
        .has_effect(Ef::HURRICANE_PIKE_RANGE)
        .assert_true();
}

#[test]
fn mark_of_death_is_neither_lost_nor_won_by_a_swing_broken_off() {
    // Rank 3 marks one swing in six, for 10 s; Imp Claw resolves its critical strike as a swing
    // begins, and the mark must not go with it.
    let (mut s, [pa, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(18)
            .learn(Ab::COUP_DE_GRACE, 3)
            .neutral(2, "item_imp_claw", None),
        Seat::dire(HeroId::LION).east(130).level(1).items([
            "item_heart",
            "item_heart",
            "item_heart",
        ]),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    // Phantom Assassin's attack point is 0.3 s at 100 attack speed.
    let break_off = |s: &mut TestServer| {
        s.hero(pa).refresh_hero(true, true).attack(foe);
        s.advance(100.ms());
        s.hero(pa).stop();
        s.advance(100.ms());
    };
    let m = s.checkpoint();
    for _ in 0..30 {
        break_off(&mut s);
        s.observe(pa).has_effect(Ef::MARK_OF_DEATH).assert_false();
    }
    s.observe_damage_since(m, foe).assert_eq(0);

    s.hero(pa).attack(foe);
    s.wait_effect(pa, Ef::MARK_OF_DEATH);
    s.hero(pa).stop();
    s.advance(300.ms());
    let m = s.checkpoint();
    for _ in 0..3 {
        break_off(&mut s);
        s.observe(pa).has_effect(Ef::MARK_OF_DEATH).assert_true();
    }
    s.observe_damage_since(m, foe).assert_eq(0);
    s.hero(pa)
        .refresh_hero(true, true)
        .attack(foe)
        .until_hit_on(foe);
    s.hero(pa).stop();
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data("450% of the mark", 380..=460));
    s.observe(pa)
        .item("item_imp_claw")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn imp_claw_is_unspent_where_walrus_punch_is_the_stronger() {
    let (mut s, [tusk, foe]) = TestServer::arena([
        Seat::rad(HeroId::TUSK)
            .level(18)
            .learn(Ab::WALRUS_PUNCH, 3)
            .neutral(2, "item_imp_claw", None),
        Seat::dire(HeroId::LINA)
            .east(120)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.hero(tusk).toggle_auto(Ab::WALRUS_PUNCH);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(tusk).attack(foe).until_hit_on(foe);
    s.hero(tusk).stop();
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "(118..122 + 120) * 3.0 * 0.82645 = 590..601",
            588..=603,
        ));
    s.observe(tusk)
        .item("item_imp_claw")
        .cooldown
        .assert_eq(0.s());

    // Walrus Punch waits now, and the next swing is the claw's.
    s.advance(1.5.s());
    let m = s.checkpoint();
    s.hero(tusk).attack(foe).until_hit_on(foe);
    s.hero(tusk).stop();
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "118..122 * 1.3 * 0.82645 = 126.8..131.1",
            126..=132,
        ));
    s.observe(tusk)
        .item("item_imp_claw")
        .cooldown
        .assert_gt(6.s());
}

#[test]
fn imp_claw_is_unspent_by_a_walrus_punch_cast_by_hand() {
    let (mut s, [tusk, foe]) = TestServer::arena([
        Seat::rad(HeroId::TUSK)
            .level(18)
            .learn(Ab::WALRUS_PUNCH, 3)
            .neutral(2, "item_imp_claw", None),
        Seat::dire(HeroId::LINA)
            .east(120)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(tusk)
        .cast_on(Ab::WALRUS_PUNCH, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_PUNCH_AIR);
    s.hero(tusk).stop();
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "(118..122 + 120) * 3.0 * 0.82645 = 590..601",
            588..=603,
        ));
    s.observe(tusk)
        .item("item_imp_claw")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn imp_claw_ready_mid_windup_leaves_a_manual_orb_plain() {
    let (mut s, [drow, foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(1)
            .learn(Ab::FROST_ARROWS, 1)
            .neutral(2, "item_imp_claw", None),
        Seat::dire(HeroId::LINA).east(300).item("item_heart"),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    // The claw's 7.0 s run from the start of this swing.
    s.hero(drow).attack(foe);
    s.advance(700.ms());
    s.hero(drow).stop();
    s.advance(6.15.s());
    s.observe(drow)
        .item("item_imp_claw")
        .cooldown
        .assert_in(Interval::data("less than a windup", 0.067.s()..=0.5.s()));
    let m = s.checkpoint();
    s.hero(drow)
        .cast_on(Ab::FROST_ARROWS, foe)
        .until_damage_on(foe);
    s.hero(drow).stop();
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data("no critical strike", 40..=60));
    s.observe(drow)
        .item("item_imp_claw")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn ghost_form_returns_meet_a_damage_block() {
    let (mut s, [lion, tide]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(10)
            .items(["item_blade_mail", "item_ghost"]),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(120)
            .level(7)
            .learn(Ab::KRAKEN_SHELL, 4),
    ])
    .passive()
    .build();
    let mut returned = |shell: bool| {
        s.hero(lion).refresh_hero(true, true);
        s.hero(tide).refresh_hero(true, true);
        if !shell {
            s.hero(tide).break_passives(3.s());
        }
        s.hero(lion).use_item("item_blade_mail").until_cast();
        s.hero(lion).use_item("item_ghost").until_cast();
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(tide)
            .hit(lion, 100, dotaoss_proto::DamageKind::Physical);
        s.advance(200.ms());
        s.observe_damage_since(m, lion).assert_eq(0);
        let damage = s.observe_damage_since(m, tide).by_item("item_blade_mail");
        damage.assert_in(if shell {
            Interval::data("what the shell leaves", 0..=30)
        } else {
            Interval::data("no shell", 40..=100)
        });
        s.advance(6.s());
    };
    returned(false);
    returned(true);
}

#[test]
fn silver_edge_break_takes_passive_armor_off_before_the_damage_of_its_attack() {
    // Dragon Blood is worth 2 + 0.5 a level of armor.
    let (mut s, [am, dk]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_silver_edge"),
        Seat::dire(HeroId::DRAGON_KNIGHT)
            .east(120)
            .level(20)
            .item("item_heart"),
    ])
    .passive()
    .build();
    let mut backstab = |broken: bool| {
        s.hero(am).refresh_hero(true, true);
        s.hero(dk).refresh_hero(true, true);
        s.hero(am).use_item("item_silver_edge").until_cast();
        s.advance(450.ms());
        if broken {
            s.hero(dk).break_passives(3.s());
            s.advance(100.ms());
        }
        let m = s.checkpoint();
        s.hero(am).attack(dk).until_hit_on(dk);
        s.hero(am).stop();
        s.observe_damage_since(m, dk)
            .by_attack()
            .assert_in(Interval::data(
                "(53..57 + 70 + 300, 16 less on a block) * 0.6579 of 52 agility's armor",
                267..=282,
            ));
        s.advance(6.s());
    };
    backstab(true);
    backstab(false);
}

#[test]
fn silver_edge_breaks_an_ally_it_denies() {
    // The Break and the damage of its Shadow Walk ask for no enemy.
    let (mut s, [am, ally, veno]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_silver_edge"),
        Seat::rad(HeroId::TIDEHUNTER)
            .offset(120, 0)
            .level(7)
            .learn(Ab::KRAKEN_SHELL, 4)
            .items(["item_heart", "item_heart", "item_heart"]),
        Seat::dire(HeroId::VENOMANCER)
            .offset(120, 500)
            .level(7)
            .learn(Ab::VENOMOUS_GALE, 1),
    ])
    .passive()
    .build();
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.hero(veno)
        .cast_on(Ab::VENOMOUS_GALE, arena_offset(120, 0))
        .until_effect(ally, Ef::VENOMANCER_VENOMOUS_GALE);
    s.hero(ally).set_vitals(Some(700), None);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(am).attack(ally).until_hit_on(ally);
    s.hero(am).stop();
    s.observe(ally).broken.assert_true();
    s.observe_damage_since(m, ally)
        .by_attack()
        .assert_in(Interval::data(
            "as an enemy's: (53..57 + 70 + 300, 16 less on a block) * 0.82",
            325..=355,
        ));
}

#[test]
fn a_volley_has_no_windup_and_takes_imp_claw_as_it_goes_off() {
    let (mut s, [enchantress, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(10)
            .learn(Ab::IMPETUS, 1)
            .scepter()
            .shard()
            .neutral(2, "item_imp_claw", None),
        Seat::dire(HeroId::LINA).east(300).item("item_heart"),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(enchantress).cast(Ab::BUNNY_HOP).until_cast();
    s.advance(1.s());
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "level 10 Enchantress' attack * 1.3 * 0.82645",
            88..=96,
        ));
    s.observe(enchantress)
        .item("item_imp_claw")
        .cooldown
        .assert_gt(5.5.s());
}

/// Client projection contract: ranged attack projectiles launch ahead of the caster's center
/// (weapon/hand attachment) and strike at the target's collision hull rather than center-to-center
/// (`actions.rs:3245` spawns at hero `pos`; `missile.rs:140` flies to target center `to`).
#[test]
fn ranged_attack_projectile_launches_from_hand_and_strikes_target_hull() {
    use dotaoss_proto::{EventKind, FlightEnd};

    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).east(590),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).stop();
    s.advance(100.ms());

    let lion_id = s.view(lion).id;
    let (launched_missile, launched_from) = s
        .events_for(lion)
        .since(m)
        .all()
        .find_map(|ev| match &ev.kind {
            EventKind::ProjectileLaunched {
                missile,
                source: Some(src),
                inflictor: None,
                from,
                ..
            } if **src == lion_id => Some((*missile, *from)),
            _ => None,
        })
        .expect("control: ranged attack emitted ProjectileLaunched");
    let impact_at = s
        .events_for(lion)
        .since(m)
        .all()
        .find_map(|ev| match &ev.kind {
            EventKind::ProjectileEnded {
                missile,
                at,
                reason: FlightEnd::Impact,
                ..
            } if *missile == launched_missile => Some(*at),
            _ => None,
        })
        .expect("control: ranged attack emitted ProjectileEnded::Impact");

    assert!(
        launched_from.x > ARENA_WEST.x + Fixed::from_int(5),
        "attack projectile must launch ahead of attacker center ({:?}), got {:?}",
        ARENA_WEST,
        launched_from
    );
    assert!(
        impact_at.x < arena_east(590).x - Fixed::from_int(5),
        "attack projectile must impact target hull ahead of target center ({:?}), got {:?}",
        arena_east(590),
        impact_at
    );
}

/// A physical attack is lost on a target that is ethereal as the missile lands. One that was
/// ethereal for a part of the flight and no longer is takes the blow.
#[test]
#[ignore = "pv3 RED: a missile is given up by a ghost form that ends before it lands"]
fn missile_hits_a_target_whose_ghost_form_ended_in_its_flight() {
    let (mut s, [thrower, target]) = TestServer::arena([
        Seat::rad(HeroId::LICH).level(10),
        Seat::dire(HeroId::SVEN)
            .east(550)
            .item(ItemId::GHOST_SCEPTER),
    ])
    .passive()
    .build();
    let launch = s.checkpoint();
    s.hero(thrower).attack(target).until_launched();
    s.hero(thrower).hold();
    s.hero(target).use_item(ItemId::GHOST_SCEPTER).until_cast();
    s.advance(100.ms());
    // Controls: the ghost form was on, and is off with the missile still on its way.
    s.observe(target).ethereal.assert_true();
    s.dispel(target, false, true);
    s.advance(33.ms());
    s.observe(target).ethereal.assert_false();
    s.observe_damage_since(launch, target).total().assert_eq(0);
    s.advance(1.s());
    s.observe_damage_since(launch, target)
        .by_attack()
        .assert_in(Interval::data("one attack of Lich", 50..=85));
}

//! Fog-of-war attack/cast reveal radius and AI-only summon order resistance.

use dotaoss_proto::{AbilityId as Ab, AttackTarget, HeroId, ItemId, Order};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

/// Attacking from fog reveals a 200-unit circle around the attacker.
/// An ally standing 185 units from Sniper is revealed to the struck enemy, while an ally 230 units
/// away stays hidden.
#[test]
fn attacking_from_fog_reveals_allies_within_200_units() {
    let (mut s, [sniper, ally_near, ally_far, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .east(0)
            .facing(arena_east(950))
            .level(20)
            .learn(Ab::TAKE_AIM, 4)
            .item("item_dragon_lance"),
        Seat::rad(HeroId::AXE)
            .offset(0, 185)
            .facing(arena_east(950))
            .level(1),
        Seat::rad(HeroId::SVEN)
            .offset(0, -230)
            .facing(arena_east(950))
            .level(1),
        Seat::dire(HeroId::AXE)
            .east(950)
            .facing(arena_east(-950))
            .level(20),
    ])
    .passive()
    .with_fog()
    .night()
    .build();
    s.advance(5.s());
    // Baseline: Sniper's 1100 night vision sees the enemy at 950u, while the enemy's 800 night
    // vision sees none of Radiant.
    s.observe_visible(foe, sniper).assert_false();
    s.observe_visible(foe, ally_near).assert_false();
    s.observe_visible(foe, ally_far).assert_false();

    s.hero(sniper).attack(foe);
    s.advance(500.ms());
    // Control: the attacker itself is revealed and the 230u ally stays outside the 200u circle.
    s.observe_visible(foe, sniper).assert_true();
    s.observe_visible(foe, ally_far).assert_false();
    // Guarded property: the 185u ally lies inside Dota's 200u fog-reveal radius.
    s.observe_visible(foe, ally_near).assert_true();
}

/// Casting a unit-targeted item from fog reveals the same 200-unit circle around the caster.
#[test]
fn casting_unit_target_item_from_fog_reveals_allies_within_200_units() {
    let (mut s, [sniper, ally_near, ally_far, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .east(0)
            .facing(arena_east(850))
            .level(20)
            .items(["item_dagon_5", "item_aether_lens"]),
        Seat::rad(HeroId::AXE)
            .offset(0, 185)
            .facing(arena_east(850))
            .level(1),
        Seat::rad(HeroId::SVEN)
            .offset(0, -230)
            .facing(arena_east(850))
            .level(1),
        Seat::dire(HeroId::AXE)
            .east(850)
            .facing(arena_east(-850))
            .level(20),
    ])
    .passive()
    .with_fog()
    .night()
    .build();
    s.advance(5.s());
    s.observe_visible(foe, sniper).assert_false();
    s.observe_visible(foe, ally_near).assert_false();
    s.observe_visible(foe, ally_far).assert_false();

    s.hero(sniper)
        .use_item_on("item_dagon_5", foe)
        .until_damage_on(foe);
    s.advance(100.ms());
    s.observe_visible(foe, sniper).assert_true();
    s.observe_visible(foe, ally_far).assert_false();
    s.observe_visible(foe, ally_near).assert_true();
}

/// Invisible heroes and summons given Attack-Move or Patrol orders still engage enemies in range,
/// while holding position while invisible stays hidden without attacking.
#[test]
fn invisible_hero_and_summons_attack_on_attack_move_and_patrol() {
    // 1. Invisible Riki: Hold stays invisible and deals 0; Attack-Move attacks; Patrol attacks.
    let (mut s, [riki, sven]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(6)
            .learn(Ab::CLOAK_AND_DAGGER, 1),
        Seat::dire(HeroId::SVEN)
            .east(260)
            .item(ItemId::HEART)
            .disarmed()
            .held(),
    ])
    .build();
    s.hero(riki).hold();
    s.advance(4.5.s());
    s.observe(riki).invisible.assert_true();
    let m_hold = s.checkpoint();
    s.advance(1.5.s());
    s.observe(riki).invisible.assert_true();
    s.observe_damage_since(m_hold, sven).assert_eq(0);

    // Attack-Move while invisible breaks invisibility and deals attack damage.
    let m_amove = s.checkpoint();
    s.hero(riki).order(Order::Attack {
        target: AttackTarget::Pos(arena_east(500)),
    });
    s.advance(2.5.s());
    s.observe(riki).invisible.assert_false();
    s.observe_damage_since(m_amove, sven)
        .by_attack()
        .assert_in(Interval::data(
            "invisible Riki attack-move hits Sven",
            80..=1500,
        ));

    // Patrol while invisible breaks invisibility and deals attack damage.
    s.hero(riki).at(arena_east(0)).hold();
    s.advance(4.5.s());
    s.observe(riki).invisible.assert_true();
    let m_patrol = s.checkpoint();
    s.hero(riki).order(Order::Patrol {
        to: arena_east(500),
    });
    s.advance(2.5.s());
    s.observe(riki).invisible.assert_false();
    s.observe_damage_since(m_patrol, sven)
        .by_attack()
        .assert_in(Interval::data("invisible Riki patrol hits Sven", 80..=1500));

    // 2. Invisible Lycan wolves given Attack-Move engage enemy in range.
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(7)
            .learn(Ab::SUMMON_WOLVES, 4)
            .disarmed()
            .held(),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::HEART)
            .disarmed()
            .held(),
    ])
    .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf4", 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf4", 1);
    s.unit(w0).at(arena_east(0)).hold();
    s.unit(w1).at(arena_east(0)).hold();
    s.advance(2.5.s());
    s.observe(w0).invisible.assert_true();
    s.observe(w1).invisible.assert_true();

    let m_wolves = s.checkpoint();
    let amove = Order::Attack {
        target: AttackTarget::Pos(arena_east(600)),
    };
    s.unit(w0).order(amove);
    s.unit(w1).order(amove);
    s.advance(3.0.s());
    s.observe(w0).invisible.assert_false();
    s.observe(w1).invisible.assert_false();
    s.observe_damage_since(m_wolves, foe)
        .by_attack()
        .assert_in(Interval::data(
            "invisible Lycan wolves attack-move hits Sven",
            100..=1500,
        ));

    // 3. Invisible Sven with Shadow Blade given Attack-Move engages enemy in range.
    let (mut s, [sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10).item("item_invis_sword"),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::HEART)
            .disarmed()
            .held(),
    ])
    .build();
    s.hero(sven).hold();
    s.hero(sven).use_item("item_invis_sword").until_cast();
    s.advance(400.ms());
    s.observe(sven).invisible.assert_true();
    let m_sven = s.checkpoint();
    s.hero(sven).order(Order::Attack {
        target: AttackTarget::Pos(arena_east(500)),
    });
    s.advance(2.5.s());
    s.observe(sven).invisible.assert_false();
    s.observe_damage_since(m_sven, pudge)
        .by_attack()
        .assert_in(Interval::data(
            "invisible Sven with Shadow Blade attack-move hits Pudge",
            150..=2500,
        ));
}

/// An invisible hero given an explicit Attack order whose target briefly drops out of sight
/// (degrading Attack into Attack-Move) still re-acquires and attacks once the target reappears.
#[test]
fn invisible_hero_reacquires_attack_target_after_brief_loss_of_sight() {
    let (mut s, [sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10).item("item_invis_sword"),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .item(ItemId::HEART)
            .disarmed()
            .held(),
    ])
    .with_fog()
    .night()
    .build();
    s.advance(1.0.s());
    s.observe_visible(sven, pudge).assert_true();

    // Activate Shadow Blade and confirm Sven is invisible.
    s.hero(sven).use_item("item_invis_sword").until_cast();
    s.advance(400.ms());
    s.observe(sven).invisible.assert_true();

    // Issue explicit Attack on Pudge, then briefly hide Pudge outside 800u night vision for 0.3s.
    let m = s.checkpoint();
    s.hero(sven).attack(pudge);
    s.advance(100.ms());
    s.hero(pudge).at(arena_east(1200)).hold();
    s.advance(100.ms());
    s.observe_visible(sven, pudge).assert_false();
    s.observe(sven).invisible.assert_true();
    s.advance(200.ms());

    // Target reappears at the last-seen position: Sven must re-acquire and attack.
    s.hero(pudge).at(arena_east(500)).hold();
    s.advance(3.0.s());
    s.observe(sven).invisible.assert_false();
    s.observe_damage_since(m, pudge)
        .by_attack()
        .assert_in(Interval::data(
            "invisible Sven re-acquires and attacks after brief loss of sight",
            150..=2500,
        ));
}

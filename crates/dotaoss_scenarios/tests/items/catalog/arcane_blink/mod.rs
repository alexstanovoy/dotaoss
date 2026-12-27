//! Dota 7.42a (`build 7029`) parity tests for Arcane Blink (`item_arcane_blink`) and its recipe
//! (`item_recipe_arcane_blink`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, Fixed, HeroId, ItemId, ItemSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

mod dotaoss_only;
mod legacy_non_vscript;

#[test]
fn arcane_blink_combine_stats_exact_range_overshoot_full_range_heal_mana_cd_and_shared_cd() {
    // Arcane Blink = Blink Dagger + Mystic Staff + Recipe (1750g; 6800g total):
    // - Passive: +25 INT (+300 max mana, +25 dmg on INT, +3.125% MR; Manta illusion inherits +25 INT).
    // - Active: 0 mana, 9.0s CD (shared cooldown group "blink" with Blink Dagger / Swift / Overwhelming),
    //   1400 max range (7.42a removed the 4/5 overshoot penalty — >1400u blinks full 1400u!), heals +250 HP & +100 mana!
    // No Heart: Lion's bare 2.3 HP/s regen keeps the +250 heal read exact. With Heart (~36 HP/s),
    // each dotaoss `set_hp`/`set_mana` cheat costs one tick that the exported VScript (same-frame
    // cheats) does not, so dotaoss read 553-554 vs live 550 (testkit timeline drift, not a heal gap).
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).east(-350),
        Seat::dire(HeroId::LION).level(1).east(1550),
    ])
    .passive()
    .build();

    // Wait past live Dota's initial 3.0s game-time Blink floor (`m_flLastDamageTime = 0.0`).
    s.advance(3500.ms());

    // Auto-combine from Blink Dagger + Mystic Staff + Recipe!
    s.hero(lion)
        .item("item_blink")
        .item("item_mystic_staff")
        .item("item_recipe_arcane_blink");
    s.advance(100.ms());
    s.observe(lion).item("item_arcane_blink").has.assert_true();
    s.observe(lion).item("item_blink").has.assert_false();
    s.observe(lion).item("item_mystic_staff").has.assert_false();
    s.observe(lion)
        .item("item_recipe_arcane_blink")
        .has
        .assert_false();

    // Passive +25 INT: Lion L1 (19 -> 44 INT): max mana 303 + 300 = 603, avg dmg 51 + 25 = 76.
    s.observe(lion).max_mana.assert_eq(603);
    s.observe(lion).attack_damage.assert_eq(76);

    // 1. Exact range <= 1400 (1350u: east(-350) -> east(1000)): lands at exact target, 9.0s CD, +250 HP & +100 mana!
    //    Also equip Swift Blink to verify shared cooldown group "blink"!
    s.hero(lion)
        .item("item_swift_blink")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(lion)
        .item("item_arcane_blink")
        .cooldown
        .assert_eq(0.ms());
    s.set_hp(lion, 300);
    s.set_mana(lion, 100);
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(1000))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(1000),
        Interval::data(
            "1350u <= 1400u lands at target",
            Fixed::ZERO..=Fixed::from_int(8),
        ),
    );
    // 300 + 250 = 550; Lion's 2.3 HP/s regen adds < 1 HP before the read in both engines.
    s.observe(lion).hp.assert_eq(550);
    s.observe(lion).mana.assert_in(Interval::data(
        "Arcane Blink restores +100 mana (100 -> 200)",
        200..=202,
    ));
    s.observe(lion)
        .item("item_arcane_blink")
        .cooldown
        .assert_in(Interval::data(
            "Arcane Blink CD = 9.0s",
            8700.ms()..=9050.ms(),
        ));
    // Shared cooldown group "blink": Swift Blink cannot blink while Arcane Blink is on 9s CD!
    // (After the `refresh_hero` cheat above, live Dota reads Swift Blink's sibling cooldown as 0, so
    // verify behaviorally here; the clean cooldown read is in
    // `arcane_blink_shared_cooldown_starts_on_blink_dagger_and_swift_blink`.)
    drop(
        s.hero(lion)
            .try_use_item_on("item_swift_blink", arena_east(1250)),
    );
    s.advance(500.ms());
    s.observe(lion).pos.assert_within(
        arena_east(1000),
        Interval::data(
            "Shared cooldown group 'blink' blocked Swift Blink cast",
            Fixed::ZERO..=Fixed::from_int(8),
        ),
    );

    // 2. Overshoot (> 1400u): from east(-350) target east(1200) (1550u > 1400) ->
    //    probing live Dota 7.42a: clamps to full 1400u (east(1050)) vs legacy 4/5 1120u (east(770)).
    s.hero(lion)
        .at(arena_east(-350))
        .hold()
        .refresh_hero(true, true);
    s.set_hp(lion, 300);
    s.set_mana(lion, 100);
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(1200))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(1050),
        Interval::data(
            "Overshoot 1550u > 1400u clamps to 1400u in 7.42a (east(-350) + 1400 = east(1050))",
            Fixed::ZERO..=Fixed::from_int(12),
        ),
    );
    s.observe(lion).hp.assert_eq(550);
    s.observe(lion).mana.assert_in(Interval::data(
        "Overshoot Arcane Blink still restores +100 mana",
        200..=202,
    ));

    // 3. Backpack CD tick rate (0.5x): 9s CD -> backpack for 4s ticks only 2s -> ~7s remaining!
    s.hero(lion).backpack("item_arcane_blink", 0);
    s.advance(4.s());
    s.observe(lion)
        .item("item_arcane_blink")
        .cooldown
        .assert_in(Interval::data(
            "Backpack ticks Arcane Blink CD at 0.5x (9s - 2s = 7s remaining)",
            6600.ms()..=7200.ms(),
        ));
}

#[test]
fn arcane_blink_damage_lockout_creep_self_barrier_exemptions_and_disjoint() {
    // 1. Enemy hero damage locks Arcane Blink for 3.0s (blocked at +1.5s, usable at +3.5s).
    // 2. Enemy lane creep damage does NOT lock Arcane Blink!
    // 3. Damage 100% absorbed by barrier (Pipe Barrier vs Magic) does NOT lock Arcane Blink!
    // 4. Blinking disjoints Sven's Storm Bolt projectile (0 damage, not stunned)!
    let (mut s, [lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_arcane_blink")
            .item("item_pipe")
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(7)
            .east(550)
            .skills(&[(Ab::STORM_BOLT, 1)]),
    ])
    .passive()
    .build();

    // Wait past live Dota's initial 3.0s game-time Blink floor (`m_flLastDamageTime = 0.0`).
    s.advance(3500.ms());

    // 1. Enemy lane creep attack does NOT lock Arcane Blink!
    let creep = s.spawn_demo_melee_creep(sven, Team::Dire, arena_east(90));
    s.advance(100.ms());
    s.unit(creep).attack(lion).until_damage_on(lion);
    s.unit(creep).hold();
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(-250))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(-250),
        Interval::data(
            "Creep damage did not lock Arcane Blink",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    s.hero(sven).destroy(creep);

    // 2. Barrier-absorbed hero Magical damage (Pipe 425 barrier absorbs 200 Magic -> 0 HP lost) does NOT lock!
    s.hero(lion)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .use_item("item_pipe")
        .until_cast();
    s.hero(sven).hit(lion, 200, DamageKind::Magical);
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(-250))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(-250),
        Interval::data(
            "Barrier-absorbed hero damage did not lock Arcane Blink",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );

    // 3. Disjoint Sven Storm Bolt in flight -> Lion blinks out, takes 0 Storm Bolt damage and is NOT stunned!
    s.hero(lion).at(ARENA_WEST).hold().refresh_hero(true, true);
    let m_bolt = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, lion).until_cast();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(-350))
        .until_cast();
    s.advance(1.5.s());
    s.observe(lion).stunned.assert_false();
    s.observe_damage_since(m_bolt, lion)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(0);

    // 4. Enemy hero damage locks Arcane Blink for 3.0s: blocked at +1.5s, succeeds at +3.5s!
    s.hero(lion).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(sven).hit(lion, 100, DamageKind::Pure);
    s.advance(1.5.s());
    s.hero(lion)
        .try_use_item_on("item_arcane_blink", arena_east(-250))
        .expect_any_rejected();
    s.advance(2.s());
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(-250))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(-250),
        Interval::data(
            "Arcane Blink unlocked after 3.0s hero damage lockout",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
}

#[test]
fn arcane_blink_controls_silence_root_mute_cancels_channel_and_manta_illusion() {
    // 1. Manta illusions inherit +25 INT (+300 max mana).
    // 2. Silenced CAN use Arcane Blink; Rooted & Muted CANNOT.
    // 3. Arcane Blink cancels a non-TP channel (Meteor Hammer) because it lacks IGNORE_CHANNEL.
    let (mut s, [lion, ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_arcane_blink"),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(200)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1400)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Wait past live Dota's initial 3.0s game-time Blink floor (`m_flLastDamageTime = 0.0`).
    s.advance(3500.ms());

    // Manta illusion inherits Arcane Blink's +25 INT (+300 max mana: 423 -> 723).
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_lion = s.illusion(lion, 0);
    s.observe(ill_ctrl).max_mana.assert_eq(423);
    s.observe(ill_lion).max_mana.assert_eq(723);

    // Silenced CAN cast Arcane Blink!
    s.hero(lion)
        .at(arena_east(-250))
        .hold()
        .control(lion, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(lion).silenced.assert_true();
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(-400))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(-400),
        Interval::data(
            "Silenced hero can cast Arcane Blink",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    s.advance(2.s());

    // Casting Arcane Blink mid-Meteor-Hammer channel cancels the channel (0 Meteor Hammer damage on foe)!
    s.hero(lion)
        .item("item_meteor_hammer")
        .at(arena_east(950))
        .hold()
        .refresh_hero(true, true);
    let m_chan = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_meteor_hammer", arena_east(1400));
    s.advance(500.ms());
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(700))
        .until_cast();
    s.advance(3.s());
    s.observe(lion).pos.assert_within(
        arena_east(700),
        Interval::data(
            "Arcane Blink cancelled Meteor Hammer channel",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    s.observe_damage_since(m_chan, foe).total().assert_eq(0);

    // Rooted CANNOT cast Arcane Blink (hard-stopping rejections at the end)!
    s.hero(lion).refresh_hero(true, true).root_self(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_arcane_blink", ARENA_WEST)
        .expect_any_rejected();
    s.advance(2.s());

    // Muted CANNOT cast Arcane Blink!
    s.hero(lion).mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_arcane_blink", ARENA_WEST)
        .expect_any_rejected();
    let _ = ItemSlot::of::<0>();
}

#[test]
fn arcane_blink_hero_damage_lockout_shows_as_three_second_item_cooldown() {
    // Live Dota 7.42a (`build 7029`): enemy hero damage puts Arcane Blink on a real 3.0s cooldown
    // (`GetCooldownTimeRemaining()` counts it down); live reads cooldowns in 0.1s steps.
    // Control (same item, same reads): 0 before damage and the full 9.0s after its own cast in both engines.
    let (mut s, [lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_arcane_blink")
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).level(7).east(550),
    ])
    .passive()
    .build();

    // Wait past live Dota's initial 3.0s game-time Blink floor (`m_flLastDamageTime = 0.0`).
    s.advance(3500.ms());
    s.observe(lion)
        .item("item_arcane_blink")
        .cooldown
        .assert_eq(0.ms());

    // Subject: 3.0s lockout from the hit tick, read at +0.5s and +1.5s (0.1s live read steps).
    s.hero(sven).hit(lion, 100, DamageKind::Pure);
    s.advance(500.ms());
    s.observe(lion)
        .item("item_arcane_blink")
        .cooldown
        .assert_in(Interval::data(
            "3.0s hero-damage lockout - 0.5s = 2.5s (live 0.1s read step 2.6 + f32 slack)",
            2500.ms()..=2650.ms(),
        ));
    s.advance(1.s());
    s.observe(lion)
        .item("item_arcane_blink")
        .cooldown
        .assert_in(Interval::data(
            "3.0s hero-damage lockout - 1.5s = 1.5s (live 0.1s read step 1.6 + f32 slack)",
            1500.ms()..=1650.ms(),
        ));

    // Control: after the lockout, its own blink starts the 9.0s cooldown in both engines.
    s.advance(2.s());
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(-250))
        .until_cast();
    s.observe(lion)
        .item("item_arcane_blink")
        .cooldown
        .assert_in(Interval::data(
            "Arcane Blink CD = 9.0s",
            8700.ms()..=9050.ms(),
        ));
}

#[test]
fn arcane_blink_shared_cooldown_starts_on_blink_dagger_and_swift_blink() {
    // Shared cooldown group "blink": casting Arcane Blink starts the same cooldown on a carried
    // Blink Dagger and Swift Blink (live Dota 7029 act 7.91-8.01s on both at +1s), and the sibling cast
    // is refused. (After a `refresh_hero` cheat live reads the sibling's cooldown as 0 although the
    // cast is still refused; this clean setup avoids that cheat artifact.)
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_arcane_blink")
            .item("item_blink")
            .item("item_swift_blink"),
        Seat::dire(HeroId::SVEN).level(7).east(1400),
    ])
    .passive()
    .build();

    // Wait past live Dota's initial 3.0s game-time Blink floor (`m_flLastDamageTime = 0.0`).
    s.advance(3500.ms());
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(-250))
        .until_cast();
    s.advance(1.s());
    s.observe(lion)
        .item("item_arcane_blink")
        .cooldown
        .assert_in(Interval::data(
            "Arcane Blink 9.0s - 1.0s = 8.0s (+-0.1s live read step: live 8.00/8.10)",
            7900.ms()..=8150.ms(),
        ));
    s.observe(lion)
        .item("item_blink")
        .cooldown
        .assert_in(Interval::data(
            "Shared \"blink\" cooldown on Blink Dagger: 8.0s (+-0.1s live read step: live 7.91/8.01)",
            7900.ms()..=8150.ms(),
        ));
    s.observe(lion)
        .item("item_swift_blink")
        .cooldown
        .assert_in(Interval::data(
            "Shared \"blink\" cooldown on Swift Blink: 8.0s (+-0.1s live read step: live 7.91/8.01)",
            7900.ms()..=8150.ms(),
        ));
    drop(
        s.hero(lion)
            .try_use_item_on("item_swift_blink", arena_east(-600)),
    );
    s.advance(300.ms());
    s.observe(lion).pos.assert_within(
        arena_east(-250),
        Interval::data(
            "Swift Blink cast refused while the shared blink cooldown runs",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
}

/// Live Dota 7.42a (`build 7029`):
/// - Aether Lens (+200 cast range) extends Arcane Blink's actual blink distance from 1400 to 1600u (1550u lands exact).
/// - Holy Locket amplifies Arcane Blink's +250 heal (live 279 vs base 250).
/// - Octarine Core (-20% CDR) reduces Arcane Blink's 9.0s cooldown to 7.2s (live 7.10s).
#[test]
fn arcane_blink_aether_lens_holy_locket_and_octarine_cdr() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).east(-350).items([
            "item_arcane_blink",
            "item_aether_lens",
            "item_holy_locket",
            "item_octarine_core",
        ]),
        Seat::dire(HeroId::SVEN).level(1).east(1600),
    ])
    .passive()
    .build();

    s.advance(3500.ms());
    s.set_hp(lion, 200);
    s.hero(lion)
        .use_item_on("item_arcane_blink", arena_east(1200))
        .until_cast();
    // 1550u blink succeeds cleanly with Aether Lens (1400 + 200 = 1600u).
    s.observe(lion).pos.assert_within(
        arena_east(1200),
        Interval::data(
            "1550u blink with Aether Lens",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    // Holy Locket amplifies +250 heal (+10%..+15% -> ~275..288 vs unamped 250).
    s.observe(lion).hp.assert_in(Interval::data(
        "Arcane Blink +250 heal amplified by Holy Locket (200 + 275..288)",
        470..=492,
    ));
    // Octarine Core (-20% CDR): 9.0s * 0.80 = 7.2s.
    s.observe(lion)
        .item("item_arcane_blink")
        .cooldown
        .assert_in(Interval::data(
            "Arcane Blink + Octarine 7.2s CD",
            7.0.s()..=7.3.s(),
        ));
}

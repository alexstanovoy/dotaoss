//! Monkey King Wukong's Command (R), Scepter soldiers, L25L 3rd ring, Aegis,
//! and Transfiguration scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

use super::fx;

#[test]
fn monkey_king_wukongs_command_ranks_armor_soldier_delay_duration_leave_ring_and_aegis() {
    // Build 7029 Wukong's Command:
    //   mana = 100, cast point = 1.0s, CD = 100 / 90 / 80s, duration = 14.0s.
    //   bonus_armor = +15 / +20 / +25 while inside outer radius (750u).
    //   L18 MK base armor: 1 + (23 + 17*3.7)/6 = 1 + 85.9/6 = 15.31667 (919/60).
    //   Soldiers travel to ring first (0 dmg at 500ms after cast), then attack enemy heroes.
    //   Leaving the 750u ring or dying with Aegis ends Wukong's Command immediately.
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(18)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(240)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    for (bonus_armor, expected_cd) in [(15, 100.0), (20, 90.0), (25, 80.0)] {
        s.hero(mk)
            .learn(Ab::WUKONGS_COMMAND, 1)
            .at(ARENA_WEST)
            .stop()
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(mk)
            .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
            .until_cast();
        s.observe(mk)
            .has_effect(Ef::WUKONGS_COMMAND_BUFF)
            .assert_true();
        s.observe(mk).armor.assert_in(Interval::data(
            "L18 MK armor (15.317) + Wukong bonus armor",
            dotaoss_proto::Fixed::from_ratio(918 + 60 * bonus_armor, 60)
                ..=dotaoss_proto::Fixed::from_ratio(920 + 60 * bonus_armor, 60),
        ));
        // Soldiers travel to the ring before attacking (0 damage within 500ms).
        s.advance(500.ms());
        s.observe_damage_since(m, lion).assert_eq(0);
        // Soldiers attack Lion after arriving (~1.5s more).
        s.advance(1.5.s());
        s.observe_damage_since(m, lion).assert_in(Interval::data(
            "Wukong soldiers deal physical hits after reaching ring",
            80..=900,
        ));
        // Leaving the 750u ring ends the arena and armor buff immediately.
        s.hero(mk).at(arena_east(1050)).stop();
        s.wait_effect_end(mk, Ef::WUKONGS_COMMAND_BUFF);
        s.observe(mk)
            .ability(Ab::WUKONGS_COMMAND)
            .cooldown
            .assert_in(Interval::data(
                "Wukong's Command rank CD after leaving ring",
                ((expected_cd - 3.0).s())..=(expected_cd.s()),
            ));
    }

    // Full 14.0s duration timeline (active at 13.0s, expired at 14.5s).
    s.hero(mk).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.advance(13.0.s());
    s.observe(mk)
        .has_effect(Ef::WUKONGS_COMMAND_BUFF)
        .assert_true();
    s.advance(1.5.s());
    s.observe(mk)
        .has_effect(Ef::WUKONGS_COMMAND_BUFF)
        .assert_false();

    // Aegis death inside ring immediately ends Wukong's Command.
    s.hero(mk)
        .item(ItemId::AEGIS)
        .refresh_hero(true, true)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.hero(mk).set_vitals(Some(10), None);
    s.hero(lion)
        .item(ItemId::DAGON)
        .use_item_on(ItemId::DAGON, mk)
        .until_cast();
    s.advance(300.ms());
    s.observe(mk)
        .has_effect(Ef::WUKONGS_COMMAND_BUFF)
        .assert_false();
}

#[test]
fn monkey_king_wukongs_command_soldier_hit_cadence_matches_live() {
    // R1 Wukong's Command from L18 MK (116 avg damage -> ~99 per soldier hit on 3.0-armor Lion),
    // Lion standing 240u east of the ring centre. Live Dota 7029 damage since cast:
    //   0 by 1.0s, 200 by 1.5-2.0s, 400 by 3.0-3.5s, 597 by 4.0-4.5s, 794 by 5.0-5.5s.
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(18)
            .learn(Ab::WUKONGS_COMMAND, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(240)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();
    let m = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    // Control: soldiers are still travelling to the ring 0.5s after the cast.
    s.advance(500.ms());
    s.observe_damage_since(m, lion).assert_eq(0);
    s.advance(1.5.s());
    s.observe_damage_since(m, lion).assert_in(Interval::data(
        "Live Dota 7029: two soldier hits by 2.0s after the cast",
        150..=250,
    ));
    s.advance(2.5.s());
    s.observe_damage_since(m, lion).assert_in(Interval::data(
        "Live Dota 7029: six soldier hits by 4.5s after the cast",
        500..=700,
    ));
}

#[test]
fn monkey_king_wukongs_command_cooldown_observable_while_arena_active() {
    // Live Dota 7029: Wukong's Command cooldown (80s at R3) is immediately active and observable
    // while the arena is up (Transfiguration does not zero out R's cooldown).
    let (mut s, [mk, _]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(18)
            .learn(Ab::WUKONGS_COMMAND, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.observe(mk)
        .ability(Ab::WUKONGS_COMMAND)
        .cooldown
        .assert_in(Interval::data(
            "R3 Wukong's Command 80s CD while active",
            79.0.s()..=80.0.s(),
        ));
    // Positive control: after leaving ring, cooldown is also ~79s.
    s.hero(mk).at(arena_east(1050)).stop();
    s.wait_effect_end(mk, Ef::WUKONGS_COMMAND_BUFF);
    s.observe(mk)
        .ability(Ab::WUKONGS_COMMAND)
        .cooldown
        .assert_in(Interval::data(
            "R3 Wukong's Command 80s CD after ending",
            78.0.s()..=80.0.s(),
        ));
}

#[test]
fn monkey_king_wukongs_command_soldiers_preserve_jingu_and_l25l_third_ring() {
    // - Arena soldiers do NOT spend MK's 4 Jingu Mastery charges and do NOT inherit MK's Jingu bonus.
    // - L25L (+1 ring: third_radius = 1100, +350 cast range) reaches enemy at 900u and extends leave radius.
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(25)
            .learn(Ab::JINGU_MASTERY, 4)
            .learn(Ab::WUKONGS_COMMAND, 3)
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Build 4 Jingu charges on Lion, then disarm MK and cast Wukong's Command.
    s.hero(mk).attack(lion);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).stop().disarm_self(5.s());

    let m = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m, lion).assert_in(Interval::data(
        "Soldiers hit Lion without spending Jingu",
        80..=1500,
    ));
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_true();

    // Leave ring, wait for disarm to end, confirm all 4 Jingu charges are still intact!
    s.hero(mk).at(arena_east(1050)).stop();
    s.wait_effect_end(mk, Ef::WUKONGS_COMMAND_BUFF);
    s.hero(mk).at(ARENA_WEST).stop();
    s.advance(3.s());
    for rem in (0..4).rev() {
        s.hero(mk).attack(lion).until_hit_on(lion);
        s.hero(mk).stop();
        s.observe(mk)
            .has_effect(Ef::JINGU_MASTERY_BUFF)
            .assert_eq(rem > 0);
    }

    // L25L third ring reaches Lion at 900u and keeps arena active while MK stands at 1050u.
    s.hero(mk)
        .talent(TalentSlot::of::<6>())
        .at(ARENA_WEST)
        .stop()
        .refresh_hero(true, true);
    s.hero(lion)
        .at(arena_east(900))
        .stop()
        .refresh_hero(true, true);
    let m25 = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.hero(mk).at(arena_east(1050)).stop();
    s.advance(2.5.s());
    s.observe(mk)
        .has_effect(Ef::WUKONGS_COMMAND_BUFF)
        .assert_true();
    s.observe_damage_since(m25, lion).assert_in(Interval::data(
        "L25L 3rd ring soldiers damage Lion at 900u",
        80..=1500,
    ));
}

#[test]
fn monkey_king_wukongs_command_scepter_periodic_soldier_rank0_guard_and_backpack() {
    // Build 7029 Scepter:
    //   - With Wukong's Command rank 0: NO periodic soldier spawns (0 dmg over 5.5s).
    //   - With Wukong's Command learned: spawns a soldier every 4s (lasts 15s) that attacks nearby foe.
    //   - Backpacking Scepter after a soldier spawns: existing soldier KEEPS attacking!
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(18)
            .item("item_ultimate_scepter")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Rank 0 guard: 5.5s with Scepter and R=0 deals 0 damage.
    let m0 = s.checkpoint();
    s.advance(5.5.s());
    s.observe_damage_since(m0, lion).assert_eq(0);

    // Learn R3: soldier spawns within 4.5s and attacks Lion even while MK is held/passive.
    s.hero(mk).learn(Ab::WUKONGS_COMMAND, 3);
    let m1 = s.checkpoint();
    s.advance(5.5.s());
    s.observe_damage_since(m1, lion).assert_in(Interval::data(
        "Scepter periodic soldier attacks Lion at 200u",
        80..=800,
    ));

    // Backpack Scepter: already-spawned soldier KEEPS attacking for remaining duration!
    s.hero(mk).backpack("item_ultimate_scepter", 0);
    let m_bp = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m_bp, lion).assert_in(Interval::data(
        "Existing Scepter soldier continues attacking after Scepter is backpacked",
        80..=900,
    ));
}

#[test]
fn wukongs_command_scepter_soldier_comes_at_once() {
    // The first soldier stands up as soon as Monkey King has both the Scepter and the ability, the
    // next ones every 4 seconds. Its place around him is random, so Lion stands close to him, where
    // each of them reaches him.
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(18)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(60)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();
    // Control: nobody strikes Lion before the ability is learned.
    let unlearned = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(unlearned, lion).assert_eq(0);
    s.hero(mk).learn(Ab::WUKONGS_COMMAND, 3);
    let learned = s.checkpoint();
    s.advance(3.s());
    s.observe_damage_since(learned, lion)
        .assert_in(Interval::data("one to three hits", 60..=400));
}

#[test]
fn wukongs_command_does_not_end_in_its_first_second() {
    // Monkey King who leaves the ring at once keeps the buff until the ring is a second old.
    let (mut s, [mk, _]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(18)
            .learn(Ab::WUKONGS_COMMAND, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    // Control: the buff is on in the ring.
    s.observe(mk)
        .has_effect(Ef::WUKONGS_COMMAND_BUFF)
        .assert_true();
    s.hero(mk).at(arena_east(1050)).stop();
    s.advance(500.ms());
    s.observe(mk)
        .has_effect(Ef::WUKONGS_COMMAND_BUFF)
        .assert_true();
}

#[test]
fn monkey_king_transfiguration_disjoints_invuln_timeline_and_root_disables() {
    // Build 7029 Transfiguration:
    //   - 1.0s initial CD after casting Wukong's Command; 5.0s CD after cast.
    //   - Disjoints incoming Magic Missile, grants 1.5s invulnerability.
    //   - ROOT_DISABLES: rooted MK cannot cast Transfiguration.
    let (mut s, [mk, vs, cm]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::WUKONGS_COMMAND, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(850)
            .learn(Ab::MAGIC_MISSILE, 1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(220, 220)
            .learn(Ab::FROSTBITE, 2)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.advance(1.2.s());

    // Disjoint incoming Magic Missile + 1.5s invulnerability timeline (0.3s cast point).
    let m = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, mk).until_cast();
    s.hero(mk)
        .cast_on(Ab::TRANSFIGURATION, arena_east(300))
        .until_cast();
    s.observe(mk).invulnerable.assert_true();
    s.advance(1.1.s());
    s.observe(mk).invulnerable.assert_true();
    s.advance(0.6.s());
    s.observe(mk).invulnerable.assert_false();
    s.observe_damage_since(m, mk)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    s.observe(mk).stunned.assert_false();

    // Root disables Transfiguration (5.0s CD after prior cast -> wait 4.0s more).
    s.advance(4.0.s());
    s.hero(cm).cast_on(Ab::FROSTBITE, mk).until_cast();
    s.observe(mk).rooted.assert_true();
    s.hero(mk)
        .try_cast_on(Ab::TRANSFIGURATION, ARENA_WEST)
        .allow_rejected();
    s.advance(450.ms());
    s.observe(mk).invulnerable.assert_false();
}

#[test]
fn monkey_king_transfiguration_modifier_is_not_fur_army_soldier() {
    // Live Dota 7029: Transfiguration applies modifier_monkey_king_transfiguration_hidden (1.5s,
    // invulnerable), NOT modifier_monkey_king_fur_army_soldier (which belongs to soldier units).
    let (mut s, [mk, _]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::WUKONGS_COMMAND, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.advance(1.2.s());
    s.hero(mk)
        .cast_on(Ab::TRANSFIGURATION, arena_east(300))
        .until_cast();
    // Positive control: Transfiguration succeeded and made MK invulnerable.
    s.observe(mk).invulnerable.assert_true();
    // Live Dota 7029 does NOT put modifier_monkey_king_fur_army_soldier on MK.
    s.observe(mk)
        .has_effect(Ef::WUKONGS_COMMAND_SOLDIER)
        .assert_false();
    s.observe(mk).pos.assert_within(
        arena_east(300),
        Interval::data("MK inside ring during Transfiguration", fx(0)..=fx(350)),
    );
}

#[test]
fn monkey_king_wukongs_command_soldiers_do_not_proc_skull_basher() {
    // Monkey King holds Skull Basher (25% melee bash, 2.3s CD).
    // Positive control: MK's own attacks bash and interrupt Crystal Maiden's 10s Freezing Field.
    // Test: disarmed MK casts Wukong's Command around channeling CM; over 8s soldiers land 16+ hits
    // (P(0 bashes if soldiers could bash) < 0.01) and CM keeps channeling uninterrupted.
    let (mut s, [mk, cm]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(18)
            .learn(Ab::WUKONGS_COMMAND, 3)
            .items([
                "item_basher",
                "item_moon_shard",
                "item_moon_shard",
                "item_moon_shard",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(120)
            .level(18)
            .learn(Ab::FREEZING_FIELD, 3)
            .items(["item_heart", "item_heart", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: MK himself bashes and interrupts CM's Freezing Field.
    s.hero(cm)
        .cast(Ab::FREEZING_FIELD)
        .until_effect(cm, Ef::FREEZING_FIELD);
    s.hero(mk).attack(cm);
    s.wait_for_effect_end(cm, Ef::FREEZING_FIELD, 7.s());
    s.hero(mk).stop();
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_false();

    // Test: disarmed MK casts Wukong's Command; soldiers deal heavy damage without interrupting.
    s.hero(cm)
        .at(arena_east(120))
        .stop()
        .refresh_hero(true, true)
        .set_pools(100, 100);
    s.hero(mk)
        .at(ARENA_WEST)
        .stop()
        .refresh_hero(true, true)
        .disarm_self(12.s());
    let m = s.checkpoint();
    s.hero(cm)
        .cast(Ab::FREEZING_FIELD)
        .until_effect(cm, Ef::FREEZING_FIELD);
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.advance(7.5.s());
    // Positive control: soldiers landed many hits on CM inside the ring.
    s.observe_damage_since(m, cm).assert_in(Interval::data(
        "Wukong soldiers land hits on CM over 7.5s",
        200..=6000,
    ));
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();
}

#[test]
fn monkey_king_wukongs_command_soldiers_attack_manta_illusions() {
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(18)
            .learn(Ab::WUKONGS_COMMAND, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(240)
            .level(1)
            .items([ItemId::MANTA, ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let illu = s.illusion(lion, 0);
    let illu2 = s.illusion(lion, 1);
    s.hero(lion).at(arena_east(1500)).hold();
    s.unit(illu2).at(arena_east(1400)).hold();
    s.unit(illu).at(arena_east(120)).hold();

    let m = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.advance(3.5.s());
    // Isolated Manta illusion inside the ring is attacked by Wukong soldiers in both engines.
    s.observe_damage_since(m, illu).assert_in(Interval::data(
        "Wukong soldiers attack Manta illusion inside the ring",
        200..=3000,
    ));
}

#[test]
fn monkey_king_wukongs_command_banished_inside_ring_persists() {
    let (mut s, [mk, od]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(18)
            .learn(Ab::WUKONGS_COMMAND, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::OBSIDIAN_DESTROYER)
            .east(400)
            .level(7)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, ARENA_WEST)
        .until_cast();
    s.advance(1.5.s());
    s.observe(mk)
        .has_effect(Ef::WUKONGS_COMMAND_BUFF)
        .assert_true();

    // Astral Imprisonment banishes MK for 4s inside the ring; arena persists when MK returns.
    s.hero(od).cast_on(Ab::ASTRAL_IMPRISONMENT, mk).until_cast();
    s.advance(4.5.s());
    s.observe(mk)
        .has_effect(Ef::WUKONGS_COMMAND_BUFF)
        .assert_true();
}

#[test]
fn monkey_king_scepter_drop_and_pickup_does_not_spawn_extra_soldiers() {
    // Regression (`R2-S1-082` / P1-4): dropping and re-picking Aghanim's Scepter every 0.5s must
    // keep the spawn cooldown ticking rather than resetting it for instant bonus soldiers.
    let run = |drop_cycle: bool| -> u32 {
        let (mut s, [mk, lion]) = TestServer::arena([
            Seat::rad(HeroId::MONKEY_KING)
                .level(18)
                .learn(Ab::WUKONGS_COMMAND, 3)
                .item("item_ultimate_scepter")
                .held()
                .no_auto_attack(),
            Seat::dire(HeroId::LION)
                .east(180)
                .level(20)
                .items([ItemId::HEART; 4])
                .held()
                .no_auto_attack(),
        ])
        .build();
        let m = s.checkpoint();
        let end_tick = s.view_of(mk).tick.index() + 450;
        if !drop_cycle {
            while s.view_of(mk).tick.index() < end_tick {
                s.advance(33.ms());
            }
        } else {
            while s.view_of(mk).tick.index() < end_tick {
                let target = (s.view_of(mk).tick.index() + 15).min(end_tick);
                while s.view_of(mk).tick.index() < target {
                    s.advance(33.ms());
                }
                if s.view_of(mk).tick.index() >= end_tick {
                    break;
                }
                s.hero(mk).drop_item("item_ultimate_scepter", ARENA_WEST);
                if s.view_of(mk).tick.index() + 3 >= end_tick {
                    while s.view_of(mk).tick.index() < end_tick {
                        s.advance(33.ms());
                    }
                    break;
                }
                s.advance(100.ms());
                if let Some(loot) = s.view_of(mk).loot.first() {
                    let id = loot.id;
                    s.hero(mk).take(id);
                }
            }
        }
        assert_eq!(
            s.view_of(mk).tick.index(),
            end_tick,
            "both runs must cover exact 450 ticks"
        );
        s.events_for(mk).since(m).damaged(lion).count() as u32
    };

    let steady_hits = run(false);
    let drop_pickup_hits = run(true);
    assert!(
        steady_hits >= 20,
        "control: steady Scepter soldiers must hit Lion repeatedly, got {steady_hits}"
    );
    assert!(
        drop_pickup_hits <= steady_hits,
        "dropping/picking Scepter must not spawn extra soldiers (drop/pickup={drop_pickup_hits} > steady={steady_hits})"
    );
}

fn rad(hero: HeroId) -> Seat {
    Seat::rad(hero).held().no_auto_attack()
}

fn dire(hero: HeroId) -> Seat {
    Seat::dire(hero).held().no_auto_attack()
}

fn sturdy(hero: HeroId) -> Seat {
    dire(hero).level(25).items([ItemId::HEART; 2])
}

fn spirit_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// Live: soldiers of the inner ring strike a Spirit Bear and a Familiar as they strike heroes.
#[test]
#[ignore = "pv3 RED: the soldiers of Wukong's Command leave a Spirit Bear alone"]
fn wukongs_command_soldiers_attack_a_spirit_bear() {
    let (mut s, [king, druid]) = TestServer::arena([
        rad(HeroId::MONKEY_KING)
            .level(18)
            .learn(Ab::WUKONGS_COMMAND, 3),
        sturdy(HeroId::LONE_DRUID).offset(700, 700),
    ])
    .build();
    let bear = spirit_bear(&mut s, druid);
    s.unit(bear).at(arena_east(300)).hold();
    s.hero(king)
        .cast_on(Ab::WUKONGS_COMMAND, arena_east(10))
        .until_cast();
    let mark = s.checkpoint();
    s.advance(5.s());
    s.observe_damage_since(mark, bear).assert_gt(0);
}

/// Live: every blow of a soldier names the ability, as Gunslinger's second gun does.
#[test]
#[ignore = "pv3 RED: the blows of Wukong's soldiers are told as plain attacks"]
fn wukongs_command_is_credited_with_the_blows_of_its_soldiers() {
    let (mut s, [king, foe]) = TestServer::arena([
        rad(HeroId::MONKEY_KING)
            .level(18)
            .learn(Ab::WUKONGS_COMMAND, 3),
        sturdy(HeroId::AXE).east(300),
    ])
    .build();
    s.hero(king)
        .cast_on(Ab::WUKONGS_COMMAND, arena_east(10))
        .until_cast();
    let mark = s.checkpoint();
    s.advance(5.s());
    s.observe_damage_since(mark, foe).assert_gt(0);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::WUKONGS_COMMAND)
        .assert_gt(0);
}

//! Overcharge (`wisp_overcharge`) & Relocate (`wisp_relocate`) scenarios for Io:
//! Overcharge ranks 1–4 AS/spell amp/% HP regen/mana/CD/L10L +1s/L20L +0.2% regen/undispellable/
//! Tether attach & break mirroring; Relocate ranks 1–3 mana/CD/delay/L20R -30s/L25L -2s/12s return/
//! carries tethered hero NOT creep NOT Duel-locked ally/rooted Io CAN cast Relocate/Slark Leash
//! cancels outbound/brief Silence completes/Manta banish prevents return/death cancels return.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use super::fx;

#[test]
fn overcharge_ranks_1_to_4_spell_amp_regen_talents_tether_mirroring_and_undispellable() {
    // KV 7029 `wisp_overcharge`:
    //   mana: 40/60/80/100, CD: 25/22/19/16s, duration: 7s (+1s L10L `special_bonus_unique_wisp_overcharge_duration` -> 8s)
    //   bonus_attack_speed: 35/60/85/110, bonus_spell_amp: 8/10/12/14%,
    //   hp_regen: 0.5/0.6/0.7/0.8% max HP (+0.2% L20L `special_bonus_unique_wisp_10` -> 1.0%)
    //   Undispellable, mirrors to tethered ally on cast & attach, drops from ally on Tether break!
    let (mut s, [io, ally, pudge]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(20)
            .skills(&[(Ab::WISP_TETHER, 4), (Ab::WISP_OVERCHARGE, 1)])
            .item("item_dagon"),
        Seat::rad(HeroId::SVEN)
            .east(220)
            .item("item_dagon")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // R1: 40 mana, 25s CD, +8% spell amp mirrored to tethered Sven!
    // Baseline Sven Dagon 1 on L1 Pudge (0% amp): ~293!
    let m_base = s.checkpoint();
    s.hero(ally).use_item_on("item_dagon", pudge).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_base, pudge)
        .total()
        .assert_in(Interval::data(
            "control: bare Sven Dagon 1 (~293)",
            290..=298,
        ));

    s.hero(pudge).refresh_hero(true, true);
    s.hero(ally).refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    s.hero(io).cast(Ab::WISP_OVERCHARGE).until_cast();
    s.advance(100.ms());
    s.observe(io).has_effect(Ef::WISP_OVERCHARGE).assert_true();
    s.observe(ally)
        .has_effect(Ef::WISP_OVERCHARGE)
        .assert_true();
    s.observe(io)
        .ability(Ab::WISP_OVERCHARGE)
        .cooldown
        .assert_in(Interval::data("R1 Overcharge 25s CD", 24.5.s()..=25.0.s()));

    // Undispellable by Strong Dispel on BOTH Io and Sven!
    s.dispel(io, true, true);
    s.dispel(ally, true, true);
    s.advance(100.ms());
    s.observe(io).has_effect(Ef::WISP_OVERCHARGE).assert_true();
    s.observe(ally)
        .has_effect(Ef::WISP_OVERCHARGE)
        .assert_true();

    // Breaking Tether (after 1.0s lockout CD!) strips Overcharge from ally while Io keeps it; re-tethering mirrors it back!
    s.advance(0.95.s());
    s.hero(io).cast(Ab::WISP_TETHER_BREAK);
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_OVERCHARGE).assert_true();
    s.observe(ally)
        .has_effect(Ef::WISP_OVERCHARGE)
        .assert_false();
    s.hero(io).refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(150.ms());
    s.observe(ally)
        .has_effect(Ef::WISP_OVERCHARGE)
        .assert_true();

    // R4 + L10L (+1s -> 8s dur) + L20L (+0.2% -> 1.0% max HP/s regen): applied fresh after R1 expires!
    // 16s CD, +14% spell amp on Sven (~334)!
    s.advance(7.2.s());
    s.observe(io).has_effect(Ef::WISP_OVERCHARGE).assert_false();
    s.hero(io)
        .learn(Ab::WISP_OVERCHARGE, 3)
        .talent("special_bonus_unique_wisp_overcharge_duration")
        .talent("special_bonus_unique_wisp_10")
        .refresh_hero(true, true);
    // Wounded Io (50% of 2040 = 1020 HP) with R4+L20L (1.0% max HP/s = +20.4 HP/s + base regen -> ~43..60 HP in 2s)!
    s.hero(io).set_pools(50, 100);
    s.advance(50.ms());
    let io_hp0 = s.observe(io).hp;
    s.hero(io).cast(Ab::WISP_OVERCHARGE).until_cast();
    s.observe(io)
        .ability(Ab::WISP_OVERCHARGE)
        .cooldown
        .assert_in(Interval::data("R4 Overcharge 16s CD", 15.5.s()..=16.0.s()));
    s.advance(100.ms());
    let m_r4 = s.checkpoint();
    s.hero(ally).use_item_on("item_dagon", pudge).until_cast();
    s.advance(1.9.s());
    s.observe_damage_since(m_r4, pudge)
        .total()
        .assert_in(Interval::data(
            "R4 Overcharge (+14% spell amp) Sven Dagon 1 (~333)",
            328..=340,
        ));
    (s.observe(io).hp - io_hp0).assert_in(Interval::data(
        "R4+L20L Overcharge 1.0% max HP/s + base regen over 2.0s (~43..65 HP)",
        38..=65,
    ));

    // L10L +1s duration (8s total): still active at +7.3s (> bare 7.0s!), expired by +8.4s!
    s.advance(5.3.s());
    s.observe(io).has_effect(Ef::WISP_OVERCHARGE).assert_true();
    s.advance(1.2.s());
    s.observe(io).has_effect(Ef::WISP_OVERCHARGE).assert_false();
}

#[test]
fn relocate_ranks_talents_carries_ally_leaves_lane_creep_and_returns() {
    // KV 7029 `wisp_relocate`:
    //   mana: 175, CD: 90/80/70s (-30s L20R `special_bonus_unique_wisp_6` -> 40s)
    //   cast_delay: 3.5/3.25/3.0s (-2.0s L25L `special_bonus_unique_wisp_relocate_delay` -> 1.0s)
    //   return_time: 12.0s; carries tethered allied hero out & back, leaves tethered lane creep behind!
    let (mut s, [io, ally]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(25)
            .skills(&[(Ab::WISP_TETHER, 4), (Ab::WISP_RELOCATE, 1)]),
        Seat::rad(HeroId::SVEN).east(200),
    ])
    .passive()
    .build();
    let dest = offset(ARENA_WEST, 800, 120);
    s.advance(100.ms());

    // 0. R1 (90s CD, 3.5s delay) and R2 (80s CD) rank verification!
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.observe(io)
        .ability(Ab::WISP_RELOCATE)
        .cooldown
        .assert_in(Interval::data("R1 Relocate 90s CD", 89.4.s()..=90.0.s()));
    s.advance(3.2.s());
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data("R1 Relocate still in 3.5s delay at 3.2s", fx(0)..=fx(40)),
    );
    s.advance(0.6.s());
    s.observe(io).pos.assert_within(
        dest,
        Interval::data("R1 Relocate arrives after 3.5s delay", fx(0)..=fx(120)),
    );
    s.advance(12.2.s());
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data("R1 Relocate returns after 12s", fx(0)..=fx(120)),
    );

    s.hero(io)
        .learn(Ab::WISP_RELOCATE, 1)
        .refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.observe(io)
        .ability(Ab::WISP_RELOCATE)
        .cooldown
        .assert_in(Interval::data("R2 Relocate 80s CD", 79.4.s()..=80.0.s()));
    s.advance(15.6.s());
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data("R2 Relocate returns to ARENA_WEST", fx(0)..=fx(120)),
    );

    // 1. R3 + L20R (-30s -> 40s CD) + L25L (-2.0s -> 1.0s delay): Tether Sven -> both arrive & return after 12s!
    s.hero(io)
        .learn(Ab::WISP_RELOCATE, 1)
        .talent("special_bonus_unique_wisp_6")
        .talent("special_bonus_unique_wisp_relocate_delay")
        .refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(100.ms());
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.observe(io)
        .ability(Ab::WISP_RELOCATE)
        .cooldown
        .assert_in(Interval::data(
            "R3+L20R Relocate 40s CD",
            39.4.s()..=40.0.s(),
        ));
    s.advance(1.3.s());
    s.observe(io)
        .has_effect(Ef::WISP_RELOCATE_RETURN)
        .assert_true();
    s.observe(io).pos.assert_within(
        dest,
        Interval::data("Io relocated to dest", fx(0)..=fx(120)),
    );
    s.observe(ally).pos.assert_within(
        dest,
        Interval::data("Tethered Sven relocated to dest", fx(0)..=fx(400)),
    );
    s.advance(12.2.s());
    s.observe(io)
        .has_effect(Ef::WISP_RELOCATE_RETURN)
        .assert_false();
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data("Io returned to ARENA_WEST", fx(0)..=fx(120)),
    );
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data("Tethered Sven returned to ARENA_WEST", fx(0)..=fx(400)),
    );

    // 2. Tethered lane creep is NOT carried by Relocate!
    s.hero(io).cast(Ab::WISP_TETHER_BREAK);
    s.advance(150.ms());
    s.hero(io).at(ARENA_WEST).hold().refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(io, Team::Radiant, offset(ARENA_WEST, 0, 150));
    s.advance(100.ms());
    s.unit(creep).hold();
    s.hero(io).cast_on(Ab::WISP_TETHER, creep);
    s.advance(100.ms());
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(1.3.s());
    s.observe(io).pos.assert_within(
        dest,
        Interval::data("Io teleports without creep", fx(0)..=fx(120)),
    );
    s.observe_unit(creep).pos.assert_within(
        offset(ARENA_WEST, 0, 150),
        Interval::data("Tethered lane creep stays at origin", fx(0)..=fx(60)),
    );
}

#[test]
fn relocate_carries_duel_locked_tethered_ally() {
    // Control: tethered Sven is carried by Relocate to `dest` when not dueling (and Io arrives at `dest`
    // in BOTH engines). When Legion Commander casts Duel on tethered Sven during Relocate delay:
    // live Dota 7029 STILL carries Duel-locked Sven to `dest` (within 400u of dest), whereas
    // dotaoss (`wisp.rs:1110` `can_carry_ally`) leaves Duel-locked Sven behind at `ARENA_WEST`!
    let (mut s, [io, ally, lc]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(25)
            .skills(&[(Ab::WISP_TETHER, 4), (Ab::WISP_RELOCATE, 3)])
            .talent("special_bonus_unique_wisp_relocate_delay"),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .east(340)
            .level(6)
            .learn(Ab::DUEL, 1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let dest = offset(ARENA_WEST, 1100, 120);
    s.advance(100.ms());

    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(100.ms());
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.hero(lc).cast_on(Ab::DUEL, ally).until_cast();
    s.advance(1.3.s());
    // Control: Io arrives at dest in BOTH engines.
    s.observe(io).pos.assert_within(
        dest,
        Interval::data("control: Io arrives at dest", fx(0)..=fx(120)),
    );
    // Duel-locked Sven is carried to dest on live Dota 7029 (dotaoss leaves Sven at ARENA_WEST, dist ~900)!
    s.observe(ally).pos.assert_within(
        dest,
        Interval::data(
            "Duel-locked tethered Sven is carried to dest",
            fx(0)..=fx(450),
        ),
    );
}

#[test]
fn relocate_completes_when_root_expires_before_cast_delay_ends() {
    // Control: when Root (4.0s) is STILL active at the 3.0s Relocate completion moment, Relocate
    // is canceled (`pos` stays at ARENA_WEST) in BOTH engines.
    // When a 1.5s Root expires BEFORE the 3.0s Relocate delay completes: live Dota 7029 still
    // teleports Io to `dest` (Root is checked at completion, just like Silence/Leash), whereas
    // dotaoss (`control.rs:110` `allows_relocate_delay` checks `!self.rooted` every tick) cancels
    // Relocate immediately during the delay (`dist = 809u`)!
    let (mut s, [io, slark]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(18)
            .learn(Ab::WISP_RELOCATE, 3),
        Seat::dire(HeroId::SLARK).east(300),
    ])
    .passive()
    .build();
    let dest = offset(ARENA_WEST, 800, 120);
    s.advance(100.ms());

    // Control: 4.0s Root spanning the 3.0s delay cancels Relocate in BOTH engines!
    s.hero(slark).control(io, ControlKind::Root, 4.0.s());
    s.advance(100.ms());
    s.observe(io).rooted.assert_true();
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(3.3.s());
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data("control: 4.0s Root cancels 3.0s Relocate", fx(0)..=fx(40)),
    );

    // Wait out 4.0s Root, refresh, apply brief 1.5s Root + cast 3.0s Relocate -> completes on live Dota 7029!
    s.advance(1.2.s());
    s.observe(io).rooted.assert_false();
    s.hero(io).refresh_hero(true, true);
    s.hero(slark).control(io, ControlKind::Root, 1.5.s());
    s.advance(100.ms());
    s.observe(io).rooted.assert_true();
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(3.3.s());
    s.observe(io).pos.assert_within(
        dest,
        Interval::data(
            "Relocate completes after brief 1.5s Root expires before 3.0s delay",
            fx(0)..=fx(120),
        ),
    );
}

#[test]
fn relocate_outbound_completes_while_leashed_by_slark_pounce() {
    // Control: Stun during Relocate delay cancels outbound Relocate (`pos` stays at ARENA_WEST) in BOTH.
    // When Slark lands R4 Pounce (`3.25s` leash, active past the `3.0s` delay) after Io starts Relocate:
    // live Dota 7029 still teleports Io to `dest` (`dist=0u`), whereas dotaoss (`wisp.rs:1123` uses
    // `TeleportKind::Spell` rejecting `!self.leashed`) leaves Io at `ARENA_WEST` (`dist=808u`)!
    let (mut s, [io, slark]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(18)
            .learn(Ab::WISP_RELOCATE, 3),
        Seat::dire(HeroId::SLARK)
            .east(260)
            .level(4)
            .learn(Ab::POUNCE, 4),
    ])
    .passive()
    .build();
    let dest = offset(ARENA_WEST, 800, 120);
    s.advance(100.ms());

    // Control: Stun during Relocate delay cancels outbound Relocate in BOTH engines!
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(0.4.s());
    s.hero(slark).control(io, ControlKind::Stun, 1.0.s());
    s.advance(3.0.s());
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data("control: Stun cancels outbound Relocate", fx(0)..=fx(40)),
    );

    // Now start Relocate cleanly and apply Slark R4 Pounce Leash (`3.25s`, lasts past `3.0s` delay!):
    s.hero(io).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(slark)
        .at(arena_east(260))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(0.4.s());
    s.hero(slark).face_toward(io);
    s.advance(150.ms());
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(0.4.s());
    s.hero(slark).stop();
    s.observe(io).has_effect(Ef::POUNCE_LEASH).assert_true();
    s.advance(2.5.s());
    s.observe(io).pos.assert_within(
        dest,
        Interval::data(
            "Outbound Relocate completes to dest despite Slark Pounce Leash",
            fx(0)..=fx(120),
        ),
    );
}

#[test]
fn relocate_rooted_cast_brief_silence_death_cancel_and_manta_banish() {
    // 1. Rooted Io CAN begin Relocate (pays 175 mana & enters 70s CD; 4.0s Root cancels outbound at 3.0s).
    // 2. Death during Relocate cast delay cancels outbound teleport!
    // 3. Un-rooted Io + brief Silence (0.5s) expiring BEFORE 3.0s teleport lets Relocate complete!
    // 4. Manta Style banish (0.1s) right across 12.0s return moment does NOT prevent Relocate return!
    let (mut s, [io, slark]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(18)
            .learn(Ab::WISP_RELOCATE, 3)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::SLARK).east(260),
    ])
    .passive()
    .build();
    let dest = offset(ARENA_WEST, 800, 120);
    s.advance(100.ms());

    // 1. Rooted Io CAN begin Relocate (L18 Io + Manta max_mana = 783 -> 783 - 175 = 608, 70s CD);
    //    4.0s Root persists through 3.0s delay and cancels outbound Relocate!
    s.observe(io).max_mana.assert_eq(783);
    s.hero(slark).control(io, ControlKind::Root, 4.0.s());
    s.advance(100.ms());
    s.observe(io).rooted.assert_true();
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.observe(io).mana.assert_in(Interval::data(
        "Rooted Io pays 175 mana to begin Relocate (783 - 175 = 608)",
        608..=613,
    ));
    s.observe(io)
        .ability(Ab::WISP_RELOCATE)
        .cooldown
        .assert_in(Interval::data("R3 Relocate 70s CD", 69.4.s()..=70.0.s()));

    // Wait out 4.0s Root (4.3s), confirm Io stayed at ARENA_WEST!
    s.advance(4.3.s());
    s.observe(io).rooted.assert_false();
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data("4.0s Root canceled 3.0s Relocate", fx(0)..=fx(40)),
    );

    // 2. Death during Relocate cast delay cancels outbound teleport!
    s.hero(io).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(0.5.s());
    s.hero(slark).hit(io, 9999, DamageKind::Pure);
    s.advance(3.0.s());
    s.observe(io).alive.assert_false();
    s.observe(io)
        .has_effect(Ef::WISP_RELOCATE_RETURN)
        .assert_false();

    // 3. Respawn Io, cast Relocate cleanly + 0.5s brief Silence expiring before 3.0s -> completes to dest!
    // 4. Manta Style banish (0.1s) right across the 12.0s return moment does NOT prevent Relocate return!
    s.hero(io)
        .respawn()
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(0.5.s());
    s.hero(slark).control(io, ControlKind::Silence, 0.5.s());
    s.advance(2.8.s());
    s.observe(io).pos.assert_within(
        dest,
        Interval::data("Relocate completes after brief silence", fx(0)..=fx(120)),
    );

    s.advance(11.65.s());
    s.hero(io).use_item(ItemId::MANTA).until_cast();
    s.advance(0.6.s());
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Relocate return pierces Manta Style banish",
            fx(0)..=fx(200),
        ),
    );
}

#[test]
fn wisp_relocate_return_teleports_io_back_during_legion_commander_duel() {
    let (mut s, [io, lc]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(18)
            .learn(Ab::WISP_RELOCATE, 3)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .east(2080)
            .level(18)
            .learn(Ab::DUEL, 3)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let dest = arena_east(2000);
    s.advance(100.ms());

    // Control: without Duel, Relocate moves Io to dest after 3.0s and returns to ARENA_WEST after 12s.
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(3.2.s());
    s.observe(io).pos.assert_within(
        dest,
        Interval::data("control: Io arrives at dest", fx(0)..=fx(120)),
    );
    s.advance(12.2.s());
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data("control: Io returns to ARENA_WEST", fx(0)..=fx(120)),
    );

    // Subject: Legion Commander Duels Io 2s before Relocate expires; Relocate STILL returns Io.
    s.hero(io).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(io).cast_on(Ab::WISP_RELOCATE, dest).until_cast();
    s.advance(3.2.s());
    s.observe(io).pos.assert_within(
        dest,
        Interval::data("Io arrives at dest before Duel", fx(0)..=fx(120)),
    );
    s.advance(10.0.s());
    s.hero(lc).cast_on(Ab::DUEL, io).until_cast();
    s.advance(200.ms());
    s.observe(io).has_effect(Ef::DUEL).assert_true();
    s.advance(2.3.s());
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Relocate returns Io to ARENA_WEST even while in Duel (walks a bit toward LC)",
            fx(0)..=fx(700),
        ),
    );
}

/// Io fells the trees within 150 of where he arrives.
#[test]
#[ignore = "pv3 RED: Relocate leaves the trees around the spot standing (live fells them out to 150)"]
fn relocate_fells_the_trees_where_io_arrives() {
    let (mut s, [io, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(20)
            .learn(Ab::WISP_RELOCATE, 3),
        Seat::dire(HeroId::SVEN).east(2500),
    ])
    .passive()
    .build();
    // In his sight at night, and neither hides the other.
    let (near, far) = (arena_east(550), arena_offset(450, 250));
    s.plant_tree(io, near);
    s.plant_tree(io, far);
    s.advance(100.ms());
    assert_eq!(s.view_of(io).planted_trees.len(), 2);
    s.hero(io)
        .cast_on(Ab::WISP_RELOCATE, arena_east(450))
        .until_cast();
    s.advance(4.s());
    // Control: he has arrived.
    assert!(s.view(io).pos.x > arena_east(350).x);
    let standing: Vec<_> = s
        .view_of(io)
        .planted_trees
        .iter()
        .map(|tree| tree.pos)
        .collect();
    assert_eq!(standing, [far]);
}

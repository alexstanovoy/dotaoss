//! Void Spirit Aether Remnant (Q) rank sweep (mana/CD/damage), L15L bonus damage,
//! BKB block, Silence block, and pull-not-stunned RED scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

#[test]
fn void_spirit_aether_remnant_rank_sweep_l15l_bkb_and_silence() {
    // Build 7029 Aether Remnant:
    //   mana = 75 / 80 / 85 / 90, CD = 17 / 15 / 13 / 11s,
    //   damage = 90 / 140 / 190 / 240 (+65 L15L -> 305) Magical,
    //   reduced Magic damage through BKB (~89), cast blocked while silenced.
    //   Vector gaze aligns along the NW ray toward map origin `(0, 0)` from
    //   `arena_offset(400, -200)` (Dota `(4432, -4416)`) through `arena_offset(200, 0)` so
    //   the VScript exporter's vector fallback matches `dotaoss` within <1u.
    //   (Pull movement, Basic dispel, and TP cancel are covered in `legacy_non_vscript.rs`
    //    because playerless VScript `ExecuteOrderFromTable` does not attach
    //    `modifier_void_spirit_aether_remnant_pull` in `vscript_oracle`.)
    let (mut s, [vs, foe, silencer]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(15)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(200, 0)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(-250, -200)
            .level(1)
            .item("item_orchid")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Rank sweep R1..R4: mana 75/80/85/90, CD 17/15/13/11s, Magical damage 90/140/190/240.
    //    L1 Lion MR = 27.38% (25% base + 20*0.1% INT -> 0.7262x -> ~65 / 102 / 138 / 174).
    let max_mana = 879; // L15 Void Spirit: 75 + (24 + 14*3.1)*12 = 75 + 67*12 = 879
    let ranks: [(i32, u64, i32, i32); 4] = [
        (75, 17, 62, 70),
        (80, 15, 98, 108),
        (85, 13, 134, 145),
        (90, 11, 170, 181),
    ];
    for (i, (mana_cost, cd_s, dmg_lo, dmg_hi)) in ranks.into_iter().enumerate() {
        let rank = i + 1;
        s.hero(vs)
            .learn(Ab::AETHER_REMNANT, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(vs)
            .cast_vector(
                Ab::AETHER_REMNANT,
                arena_offset(400, -200),
                arena_offset(100, 100),
            )
            .until_cast();
        s.observe(vs).mana.assert_in(Interval::data(
            &format!("Aether Remnant R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 4),
        ));
        s.observe(vs)
            .ability(Ab::AETHER_REMNANT)
            .cooldown
            .assert_in(Interval::data(
                &format!("Aether Remnant R{rank} {cd_s}s CD"),
                (cd_s.s() - 0.8.s())..=cd_s.s(),
            ));
        s.wait_for_damage_on(vs, foe, 3.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::AETHER_REMNANT)
            .assert_in(Interval::data(
                &format!("Aether Remnant R{rank} Magical damage"),
                dmg_lo..=dmg_hi,
            ));
        // Clear any pull before next rank.
        s.hero(foe).dispel(false, false);
        s.hero(foe).at(arena_offset(200, 0));
    }

    // 2. L15L +65 impact damage -> 305 Magical (~222 on L1 Lion).
    s.hero(vs)
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m_l15 = s.checkpoint();
    s.hero(vs)
        .cast_vector(
            Ab::AETHER_REMNANT,
            arena_offset(400, -200),
            arena_offset(100, 100),
        )
        .until_cast();
    s.wait_for_damage_on(vs, foe, 3.s());
    s.observe_damage_since(m_l15, foe)
        .by_ability(Ab::AETHER_REMNANT)
        .assert_in(Interval::data(
            "R4 + L15L Aether Remnant 305 Magical (~222)",
            216..=230,
        ));
    s.hero(foe).dispel(false, false);
    s.hero(foe).at(arena_offset(200, 0));

    // 3. Through BKB (Debuff Immunity +60% MR): Aether Remnant still deals reduced Magical
    //    impact damage (305 * (1 - 0.2738) * 0.4 = 88.6 -> 89 in both engines!).
    s.hero(vs).refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    let m_bkb = s.checkpoint();
    s.hero(vs)
        .cast_vector(
            Ab::AETHER_REMNANT,
            arena_offset(400, -200),
            arena_offset(100, 100),
        )
        .until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::AETHER_REMNANT)
        .assert_in(Interval::data(
            "R4 + L15L Aether Remnant reduced Magic through BKB (~89)",
            85..=93,
        ));

    // 4. Silence blocks casting Aether Remnant (cooldown stays 0).
    s.hero(vs).refresh_hero(true, true);
    s.hero(silencer).use_item_on("item_orchid", vs).until_cast();
    s.observe(vs).silenced.assert_true();
    s.hero(vs)
        .try_cast_vector(
            Ab::AETHER_REMNANT,
            arena_offset(400, -200),
            arena_offset(100, 100),
        )
        .allow_rejected();
    s.advance(300.ms());
    s.observe(vs)
        .ability(Ab::AETHER_REMNANT)
        .cooldown
        .assert_eq(0.s());
}

/// Void Spirit Aether Remnant pull must NOT set `stunned`.
///
/// - Live Dota 7029 verified: `modifier_void_spirit_aether_remnant_pull` sets
///   `IsStunned() == false`, `IsSilenced() == true`, `IsCommandRestricted() == true`,
///   `IsRooted() == false`, `IsTaunted() == false`.
/// - Note: on Dota 7029 dedicated server, VScript `ExecuteOrderFromTable` leaves
///   `DOTA_UNIT_ORDER_VECTOR_TARGET_POSITION` at `(0, 0)` and VScript-cast Aether Remnant deals
///   impact damage without attaching `modifier_void_spirit_aether_remnant_pull`; status flags are
///   reproducibly verified directly via `tools/probes/void_spirit_aether_remnant_pull.lua`.
#[test]
fn dotaoss_bug_void_spirit_aether_remnant_pull_wrongly_sets_stunned() {
    let (mut s, [vs, axe]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .at(ARENA_WEST)
            .level(18)
            .learn(Ab::AETHER_REMNANT, 4)
            .disarmed(),
        Seat::dire(HeroId::AXE)
            .offset(360, 160)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let _ = s.hero(vs).cast_vector(
        Ab::AETHER_REMNANT,
        arena_offset(400, -200),
        arena_offset(100, 100),
    );
    let _ = s.hero(axe).move_to(arena_offset(40, -160));
    s.wait_for_damage_on(vs, axe, 4.s());
    s.observe(axe).stunned.assert_false();
}

/// Two seats, and the Spirit Bear of an enemy Lone Druid put where the test wants it.
fn with_spirit_bear(seats: [Seat; 2], bear_at: i32) -> (TestServer, [SeatHandle; 3], UnitHandle) {
    let [first, second] = seats;
    let druid = Seat::dire(HeroId::LONE_DRUID)
        .level(7)
        .offset(900, 900)
        .passive();
    let (mut s, seats) = TestServer::arena([first, second, druid]).build();
    s.hero(seats[2]).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(seats[2], Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(bear_at)).hold();
    (s, seats, bear)
}

#[test]
#[ignore = "pv3 RED: a Shard's Aether Remnant burns a Spirit Bear like a creep"]
fn aether_remnant_with_a_shard_is_set_off_by_a_spirit_bear() {
    let (mut s, [void, _, _], bear) = with_spirit_bear(
        [
            Seat::rad(HeroId::VOID_SPIRIT)
                .level(20)
                .learn(Ab::AETHER_REMNANT, 4)
                .shard()
                .passive(),
            Seat::dire(HeroId::AXE).offset(-900, 900).passive(),
        ],
        500,
    );
    let mark = s.checkpoint();
    s.hero(void)
        .cast_vector(Ab::AETHER_REMNANT, arena_east(300), arena_east(600))
        .until_cast();
    s.advance(1.5.s());
    // The impact's 240 at the bear's own resistance, where a creep's burn starts with 60.
    s.observe_damage_since(mark, bear)
        .by_ability(Ab::AETHER_REMNANT)
        .assert_ge(150);
}

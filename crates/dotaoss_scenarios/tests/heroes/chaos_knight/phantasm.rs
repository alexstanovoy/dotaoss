//! Section F: R — Phantasm (`chaos_knight_phantasm`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

use super::{ck_passive_vs_pudge, pudge_l1_magic};

#[test]
fn phantasm_rank_sweep_mana_cd_invuln_illusions_outgoing_and_incoming_damage() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 100 / 200 / 300, CD = 85 / 80 / 75s, cast_point = 0.4s, invuln = 0.5s, duration = 30.0s.
    // images_count = 3, outgoing_damage = 60 / 80 / 100%, incoming_damage = 350%.
    // Use enemy Lina R4 Dragon Slave (245 raw Magical, point-targeted!) to verify exact 350% incoming
    // damage without Dagon illusion instant-kill:
    // L18 CK: INT = floor(18 + 17*1.2) = 38 -> MR = 29.75% -> keep = 0.7025.
    // 245 * 3.50 * 0.7025 = 602.39 -> 602..603 Magical damage!
    for (rank, mana_cost, cd_s, out_pct) in
        [(1u8, 100, 85u64, 60), (2, 200, 80, 80), (3, 300, 75, 100)]
    {
        let (mut s, [ck, lina]) = TestServer::arena([
            Seat::rad(HeroId::CHAOS_KNIGHT)
                .level(18)
                .learn(Ab::PHANTASM, rank),
            Seat::dire(HeroId::LINA)
                .east(600)
                .level(7)
                .learn(Ab::DRAGON_SLAVE, 4)
                .item(ItemId::HEART)
                .item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(ck).set_vitals(None, Some(400));
        s.advance(100.ms());

        s.hero(ck).cast(Ab::PHANTASM).until_cast();
        s.observe(ck).mana.assert_in(Interval::data(
            "Phantasm mana cost + 0.4s regen",
            (400 - mana_cost)..=(400 - mana_cost + 3),
        ));
        s.observe(ck)
            .ability(Ab::PHANTASM)
            .cooldown
            .assert_in(Interval::data(
                "Phantasm CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        // Invulnerable during 0.5s split!
        s.advance(0.2.s());
        s.observe(ck).invulnerable.assert_true();

        // After 0.5s split completes: invuln ends, 3 illusions spawn!
        s.advance(0.5.s());
        s.observe(ck).invulnerable.assert_false();
        let ill0 = s.illusion(ck, 0);
        let ill1 = s.illusion(ck, 1);
        let ill2 = s.illusion(ck, 2);
        s.unit(ill0).hold();
        s.unit(ill1).hold();
        s.unit(ill2).hold();
        s.observe(ill0).alive.assert_true();
        s.observe(ill1).alive.assert_true();
        s.observe(ill2).alive.assert_true();

        // Outgoing damage scaling (60 / 80 / 100%):
        // L18 CK base dmg = 113..123 vs L7 Lina (armor = 0 + (23 + 6*2.4)/6 = 37.4/6 = 6.23 -> phys keep ~0.73).
        let min_hit = 113 * out_pct * 71 / 10_000;
        let max_hit = 123 * out_pct * 76 / 10_000 + 2;
        s.unit(ill0).at(arena_east(480));
        s.advance(100.ms());
        let m_out = s.checkpoint();
        s.unit(ill0).attack(lina).until_hit_on(lina);
        s.unit(ill0).hold();
        s.advance(100.ms());
        s.observe_damage_since(m_out, lina)
            .assert_in(Interval::data(
                "Phantasm illusion outgoing attack damage",
                min_hit..=max_hit,
            ));

        // 350% incoming Magical damage from point-targeted R4 Dragon Slave (245 * 3.5 * 0.7025 = 602.4)!
        let m_in = s.checkpoint();
        s.hero(lina)
            .cast_on(Ab::DRAGON_SLAVE, arena_east(480))
            .until_cast();
        s.advance(0.4.s());
        s.observe(ill0).alive.assert_true();
        s.observe_damage_since(m_in, ill0)
            .by_ability(Ab::DRAGON_SLAVE)
            .assert_in(Interval::data(
                "Phantasm 350% incoming Dragon Slave damage (~602)",
                598..=607,
            ));
    }
    let _ = pudge_l1_magic(0);
}

#[test]
fn phantasm_l25l_incoming_damage_disjoint_item_potency_and_duration() {
    // 1. L25L TalentSlot::of::<6>() (-125% incoming damage -> 225% instead of 350%!) + 100% item potency
    //    (Diffusal burns 40 mana) + 30.0s illusion lifetime!
    //    L25 CK + Diffusal (+10 INT -> 56 INT -> MR = 25% + 7% = 32.0% -> keep = 0.68).
    //    Lina R4 Dragon Slave (245 raw) * 2.25 * 0.68 = 374.85 -> 375 Magical damage (vs 583 without L25L)!
    let (mut s, [ck, lina]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(25)
            .learn(Ab::PHANTASM, 3)
            .item(ItemId::DIFFUSAL_BLADE),
        Seat::dire(HeroId::LINA)
            .east(500)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ck).talent(TalentSlot::of::<6>());
    s.advance(100.ms());

    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(0.7.s());
    let ill0 = s.illusion(ck, 0);
    let ill1 = s.illusion(ck, 1);
    let ill2 = s.illusion(ck, 2);
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    s.unit(ill2).hold();
    s.unit(ill0).at(arena_east(380));
    s.advance(100.ms());

    // L25L 225% incoming damage (~375 vs ~583 without talent)!
    let m_in = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(380))
        .until_cast();
    s.advance(0.4.s());
    s.observe_damage_since(m_in, ill0)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "L25L Phantasm 225% incoming Dragon Slave damage (~375)",
            371..=379,
        ));

    // 100% item potency: 1 Phantasm hit burns 40 mana via Diffusal Blade!
    s.hero(lina).set_vitals(None, Some(200));
    s.advance(100.ms());
    s.unit(ill0).attack(lina).until_hit_on(lina);
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.observe(lina).mana.assert_in(Interval::data(
        "200 - 40 Phantasm 100% Diffusal burn + regen",
        158..=164,
    ));

    // Duration 30.0s: alive at 29.0s, expired by 31.0s!
    s.advance(27.5.s());
    s.observe(ill0).alive.assert_true();
    s.advance(3.5.s());
    s.observe(ill0).alive.assert_false();

    // 2. Projectile disjoint on Phantasm cast (disjoint enemy Chaos Bolt mid-flight)!
    //    600u / 900 speed = 0.67s flight > 0.4s Phantasm cast point!
    let (mut s2, [ck2, enemy_ck]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(6)
            .learn(Ab::PHANTASM, 1),
        Seat::dire(HeroId::CHAOS_KNIGHT)
            .east(600)
            .level(7)
            .learn(Ab::CHAOS_BOLT, 4),
    ])
    .passive()
    .build();
    let m_disj = s2.checkpoint();
    s2.hero(enemy_ck).cast_on(Ab::CHAOS_BOLT, ck2).until_cast();
    s2.hero(ck2).cast(Ab::PHANTASM).until_cast();
    s2.advance(1.2.s());
    s2.observe_damage_since(m_disj, ck2)
        .by_ability(Ab::CHAOS_BOLT)
        .assert_eq(0);
    s2.observe(ck2).stunned.assert_false();
}

#[test]
fn phantasm_basic_dispel_clears_debuff_and_scepter_spawns_allied_hero_illusion() {
    // 1. Basic dispel removes a dispellable debuff (e.g. Batrider Sticky Napalm) on Phantasm split!
    let (mut s, [ck, bat]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(6)
            .learn(Ab::PHANTASM, 1),
        Seat::dire(HeroId::BATRIDER)
            .east(400)
            .level(7)
            .learn(Ab::STICKY_NAPALM, 4),
    ])
    .passive()
    .build();
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    s.observe(ck).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(0.7.s());
    s.observe(ck).has_effect(Ef::STICKY_NAPALM).assert_false();

    // 2. Aghanim's Scepter spawns an illusion of an allied hero globally!
    //    Allied Sven carries Radiance at east(1050) (1400u east of CK at east(-350)). After Scepter
    //    Phantasm spawns the Sven illusion beside Sven, move real Sven to east(100) and place enemy
    //    Pudge at east(1130): CK (>1400u) & real Sven (1030u) are outside 700u Radiance, so ONLY the
    //    globally-spawned Sven illusion's copied Radiance (35 DPS * 0.73 = ~25.5 DPS) burns Pudge!
    let (mut s2, [ck2, ally_sven, pudge2]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .at(arena_east(-350))
            .level(18)
            .learn(Ab::PHANTASM, 3)
            .scepter(),
        Seat::rad(HeroId::SVEN)
            .at(arena_east(1050))
            .item("item_radiance"),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(1400))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(ck2).cast(Ab::PHANTASM).until_cast();
    s2.advance(0.7.s());
    s2.hero(ally_sven).at(arena_east(100));
    s2.hero(pudge2).at(arena_east(1130));
    s2.advance(100.ms());
    let m_rad = s2.checkpoint();
    s2.advance(3.2.s());
    s2.observe_damage_since(m_rad, pudge2)
        .by_item("item_radiance")
        .assert_in(Interval::data(
            "Scepter Phantasm allied Sven illusion Radiance burn (2-3 ticks ~51..77 Magical)",
            48..=82,
        ));
}

#[test]
fn phantasm_illusions_instant_killed_by_hex() {
    // Control: Phantasm spawns 3 alive illusions; keep Lion >600u away during split so illusions stay still,
    // then move Lion into Hex range and Hex all 3 illusions (order-independent).
    // Live Dota 7029: Phantasmagoria facet was deprecated; Phantasm illusions are regular illusions
    // instant-killed by Lion Hex (alive == false).
    let (mut s, [ck, lion]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(18)
            .learn(Ab::PHANTASM, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(900)
            .level(7)
            .learn(Ab::HEX, 4)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(0.7.s());
    let ill0 = s.illusion(ck, 0);
    let ill1 = s.illusion(ck, 1);
    let ill2 = s.illusion(ck, 2);
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    s.unit(ill2).hold();
    s.observe(ill0).alive.assert_true();
    s.observe(ill1).alive.assert_true();
    s.observe(ill2).alive.assert_true();

    // Move Lion into Hex range (east(350) — clear of CK & illusions around ARENA_WEST) and Hex all 3!
    s.hero(lion).at(arena_east(350));
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::HEX, ill0).until_cast();
    s.hero(lion)
        .refresh_hero(true, true)
        .cast_on(Ab::HEX, ill1)
        .until_cast();
    s.hero(lion)
        .refresh_hero(true, true)
        .cast_on(Ab::HEX, ill2)
        .until_cast();
    s.advance(100.ms());
    s.observe(ill0).alive.assert_false();
    s.observe(ill1).alive.assert_false();
    s.observe(ill2).alive.assert_false();
}

#[test]
fn phantasm_recast_replaces_previous_illusions() {
    // Control: after 1st Phantasm cast, ill0 is alive.
    // Recasting Phantasm via refresh kills the previous Phantasm illusions (alive == false).
    let (mut s, [ck, _pudge]) = ck_passive_vs_pudge(18, &[(Ab::PHANTASM, 3)], 800);
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(0.7.s());
    let ill0 = s.illusion(ck, 0);
    s.observe(ill0).alive.assert_true();

    s.hero(ck)
        .refresh_hero(true, true)
        .cast(Ab::PHANTASM)
        .until_cast();
    s.advance(0.7.s());
    s.observe(ill0).alive.assert_false();
}

/// Level 18 Chaos Knight in the middle of the split of rank 3 Phantasm. Both heroes only hold their
/// ground: `passive()` would disarm them itself.
fn splitting_into_phantasms() -> (TestServer, SeatHandle) {
    let (mut s, [ck, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(18)
            .learn(Ab::PHANTASM, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(800)
            .level(18)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(200.ms());
    s.hero(ck).cast(Ab::PHANTASM);
    s.advance(550.ms());
    (s, ck)
}

#[test]
fn phantasm_split_leaves_chaos_knight_invulnerable_and_stunned() {
    let (s, ck) = splitting_into_phantasms();
    s.observe(ck).invulnerable.assert_true();
    s.observe(ck).stunned.assert_true();
}

/// During Phantasm's 0.5s split, Chaos Knight projects `OUT_OF_GAME` and `HIDDEN_BODY` like Manta
/// Style (split out of `OS-014`; already green in `dotaoss` via `banish_out_of_world`).
#[test]
fn phantasm_projects_out_of_game_and_hidden_body_like_manta() {
    use dotaoss_proto::StatusFlags;

    // Control: Manta Style sets INVULNERABLE | OUT_OF_GAME | HIDDEN_BODY.
    {
        let (mut s, [jugg, _foe]) = TestServer::arena([
            Seat::rad(HeroId::JUGGERNAUT).level(18).item(ItemId::MANTA),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        s.hero(jugg).use_item(ItemId::MANTA).until_cast();
        s.advance(34.ms());
        let v = s.view(jugg);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(v.has_status(StatusFlags::OUT_OF_GAME));
        assert!(v.has_status(StatusFlags::HIDDEN_BODY));
        assert!(!v.has_world_body());
    }

    // Chaos Knight Phantasm (0.5s split): must set OUT_OF_GAME & HIDDEN_BODY.
    let (mut s, [ck, _foe]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(18)
            .learn(Ab::PHANTASM, 3),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(150.ms());
    let v = s.view(ck);
    assert!(v.has_status(StatusFlags::INVULNERABLE));
    assert!(
        v.has_status(StatusFlags::OUT_OF_GAME) && v.has_status(StatusFlags::HIDDEN_BODY),
        "Chaos Knight Phantasm must project OUT_OF_GAME and HIDDEN_BODY (bits={:#x})",
        v.statuses.bits
    );
}

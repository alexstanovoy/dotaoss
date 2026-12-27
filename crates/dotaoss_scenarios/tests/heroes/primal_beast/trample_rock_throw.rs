//! Primal Beast Trample (W) and Shard Rock Throw (D) scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn primal_beast_trample_ranks_live_atk_l10l_mr_l15r_cd_l20r_bkb_and_blink() {
    // Build 7029 Trample:
    //   mana = 100, CD = 30 / 27 / 24 / 21s (-5s L15R -> 16s), duration = 5.5s, step = 140u,
    //   base_damage = 15 / 30 / 45 / 60 + 35% atk dmg (+20% L20R -> 55%) Magical,
    //   L10L +25% MR (multiplicative), Blink >400u ignored, walking hits through BKB (60% MR).
    let (mut s, [pb, foe, caster]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(20)
            .learn(Ab::TRAMPLE, 4)
            .item("item_blink")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(0, 260)
            .level(1)
            .item("item_dagon_5")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. L10L (+25% MR during Trample) + L15R (-5s CD -> 16s) + L20R (+20% atk dmg -> 55%).
    s.hero(pb)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>());
    let m_pre = s.checkpoint();
    s.hero(caster).use_item_on("item_dagon_5", pb).until_cast();
    s.observe_damage_since(m_pre, pb).assert_in(Interval::data(
        "Dagon 5 vs L20 PB base MR (~542 dmg)",
        530..=565,
    ));

    s.hero(caster).refresh_hero(true, true);
    s.hero(pb).refresh_hero(true, true);
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    s.observe(pb).disarmed.assert_true();
    s.observe(pb).phased.assert_true();
    s.observe(pb)
        .ability(Ab::TRAMPLE)
        .cooldown
        .assert_in(Interval::data(
            "L15R Trample R4 CD = 16s",
            15.5.s()..=16.0.s(),
        ));
    let m_tr = s.checkpoint();
    s.hero(caster).use_item_on("item_dagon_5", pb).until_cast();
    s.observe_damage_since(m_tr, pb).assert_in(Interval::data(
        "Dagon 5 vs L20 PB + L10L +25% MR during Trample (~407 dmg)",
        395..=425,
    ));

    // 2. Walking past BKB'd foe deals Trample Magical stomps through BKB (~42 dmg per stomp)!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_walk = s.checkpoint();
    let _ = s.hero(pb).move_to(arena_east(520));
    s.advance(1.5.s());
    s.observe_damage_since(m_walk, foe)
        .by_ability(Ab::TRAMPLE)
        .assert_in(Interval::data(
            "Walking triggers Trample Magical stomps through BKB",
            30..=260,
        ));

    // 3. Blink Dagger >400u jump does NOT trigger burst Trample stomps.
    s.advance(1.8.s()); // wait out Blink Dagger 3s damage cooldown from Dagon 5
    s.hero(pb)
        .at(ARENA_WEST)
        .stop()
        .dispel(false, true)
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(500)).stop().dispel(false, true);
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    let m_blk = s.checkpoint();
    s.hero(pb)
        .use_item_on("item_blink", arena_east(950))
        .until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_blk, foe)
        .by_ability(Ab::TRAMPLE)
        .assert_eq(0);
}

#[test]
fn primal_beast_trample_ignores_force_staff_movement() {
    // Live Dota 7029: Force Staff pushes Primal Beast 600u straight over an enemy at east(260)
    // without triggering any Trample stomps (0 damage).
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::TRAMPLE, 4)
            .item("item_force_staff")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(pb).face_toward(foe);
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    s.advance(100.ms());
    let m_fs = s.checkpoint();
    s.hero(pb).use_item_on("item_force_staff", pb).until_cast();
    s.advance(700.ms());
    // Positive controls: Trample is active and Force Staff slid PB 600u east past foe.
    s.observe(pb).has_effect(Ef::TRAMPLE).assert_true();
    s.observe(pb).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Force Staff pushed PB 600u east",
            super::fx(0)..=super::fx(25),
        ),
    );
    // Force Staff deals 0 Trample damage.
    s.observe_damage_since(m_fs, foe)
        .by_ability(Ab::TRAMPLE)
        .assert_eq(0);
}

#[test]
fn primal_beast_trample_is_unbreakable_on_live_dota() {
    // Live Dota 7029: despite KV `IsBreakable = 1`, Trample walking stomps are NOT suppressed by
    // Break (Viper Strike / Silver Edge).
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::TRAMPLE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    s.break_passives(pb, 3.s());
    // Positive controls: PB is Broken and Trample is active.
    s.observe(pb).broken.assert_true();
    s.observe(pb).has_effect(Ef::TRAMPLE).assert_true();
    let m_brk = s.checkpoint();
    let _ = s.hero(pb).move_to(arena_east(420));
    s.advance(1.1.s());
    // Positive control: PB actually walked past foe (> 280u traveled).
    s.observe(pb).pos.assert_within(
        arena_east(420),
        Interval::data(
            "PB walked past Lion while Broken",
            super::fx(0)..=super::fx(140),
        ),
    );
    // At least 1 Trample stomp (~77 dmg each) even while Broken.
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::TRAMPLE)
        .assert_in(Interval::data(
            "Unbreakable Trample deals walking stomp damage under Break (~77..=240 dmg)",
            65..=260,
        ));
}

#[test]
fn primal_beast_trample_stomps_immediately_on_cast_without_moving() {
    // Live Dota 7029: casting Trample fires an immediate stomp at t=0 before PB moves 1 unit!
    // L15 PB avg dmg = 131 -> R4 Trample raw = 60 + 131*0.35 = 105.85 * 0.728 = ~77 dmg vs L1 Lion.
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::TRAMPLE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m0 = s.checkpoint();
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    s.advance(200.ms());
    // Positive control: Trample buff is active while PB stands still.
    s.observe(pb).has_effect(Ef::TRAMPLE).assert_true();
    s.observe(pb).pos.assert_eq(ARENA_WEST);
    // Live Dota 7029 deals 1 immediate stomp (~77 dmg) at t=0 without walking!
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::TRAMPLE)
        .assert_in(Interval::data(
            "Immediate t=0 Trample stomp on cast (~77 dmg vs L1 Lion)",
            70..=85,
        ));
}

#[test]
fn primal_beast_rock_throw_shard_min_range_clamp_exact_str_damage_bkb_ally_and_forward_fragment() {
    // Build 7029 Rock Throw (Shard):
    //   mana = 85, CD = 20s, min_range = 550, max_range = 1800, impact_radius = 225,
    //   base_damage = 300 + 100% STR Physical, stun = 1.4s, forward fragment lands +525u past impact.
    //   - Short aim (<550u) clamps outward to 550u (hits foe at 700u inside 225u radius!).
    //   - Against BKB'd enemy: deals Physical damage (~330 at L15), NO stun.
    //   - Allied hero inside impact radius takes 0 damage and is NOT stunned.
    //   - Forward fragment at impact + 525u deals full Physical damage + 1.4s stun.
    let (mut s, [pb, ally, primary, bkb_foe, fwd]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .offset(700, 90)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(700)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(700, -90)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1225)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Short aim (300u < 550u) clamps outward to 550u -> hits primary at 700u (150u <= 225u)!
    let m_short = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, arena_east(300))
        .until_damage_on(primary);
    // L15 PB STR = 86 (26 + 14*4.3 = 86.2) -> 300 + 86 = 386 raw * 0.8475 (3 armor) = 327 dmg!
    s.observe_damage_since(m_short, primary)
        .by_ability(Ab::ROCK_THROW)
        .assert_in(Interval::data(
            "Rock Throw (300 + 86 STR)*0.8475 = 327",
            320..=335,
        ));
    s.observe(primary).stunned.assert_true();

    // 2. Full cast at 700u: hits primary, damages BKB'd foe (no stun), spares ally, and forward
    //    fragment hits fwd at 700 + 525 = 1225u!
    s.advance(1.7.s());
    s.hero(pb).refresh_hero(true, true);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m2 = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, arena_east(700))
        .until_damage_on(primary);
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(m2, bkb_foe)
        .by_ability(Ab::ROCK_THROW)
        .assert_in(Interval::data(
            "Rock Throw Physical damage pierces BKB",
            320..=335,
        ));
    s.observe_damage_since(m2, ally).assert_eq(0);
    s.observe(ally).stunned.assert_false();
    s.wait_status(fwd, StatusFlags::STUNNED);
    s.observe_damage_since(m2, fwd)
        .by_ability(Ab::ROCK_THROW)
        .assert_in(Interval::data(
            "Forward Rock Throw fragment deals 327 dmg",
            320..=335,
        ));
    s.observe(fwd).stunned.assert_true();
}

#[test]
fn primal_beast_rock_throw_grants_one_uproar_stack_per_hero_hit() {
    // Live Dota 7029: hitting 1 enemy hero with Rock Throw grants 1 Uproar stack (activating R4
    // Uproar then adds +40 dmg and +5 armor).
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::UPROAR, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(650)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: base attack damage at L15 = 128..=131 (no Uproar buff yet).
    s.observe(pb).has_effect(Ef::UPROAR_ROAR).assert_false();
    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, arena_east(650))
        .until_damage_on(foe);
    s.observe(pb).has_effect(Ef::UPROAR_STACKS).assert_true();

    // Cast Uproar consuming the stacks granted by hitting 1 hero:
    // L15 PB base avg dmg = 128, base armor = 6.83333 -> 1 stack R4 Uproar = +40 dmg (168) / +5 armor (11.83333).
    // (2 stacks would give +80 dmg = 208 and +10 armor = 16.83333.)
    s.hero(pb).cast(Ab::UPROAR).until_cast();
    s.observe(pb).has_effect(Ef::UPROAR_ROAR).assert_true();
    s.observe(pb).attack_damage.assert_in(Interval::data(
        "1 Uproar stack from Rock Throw gives +40 dmg (168), not +80 (208)",
        165..=173,
    ));
    s.observe(pb).armor.assert_in(Interval::data(
        "1 Uproar stack from Rock Throw gives +5 armor (~11.83), not +10 (~16.83)",
        fx(11)..=fx(13),
    ));
}

#[test]
fn primal_beast_rock_throw_fragments_land_in_forward_30_deg_cone_not_90_deg() {
    // Live Dota 7029: Rock Throw splits into 3 forward-cone fragments at 0, +25, and -25 deg
    // (525u from primary impact):
    //   - Control: 0 deg (impact + 525, 0) is HIT.
    //   - +40 deg (impact + 402, +337) is HIT (within fragment radius of the +25 deg one).
    //   - +90 deg (impact + 0, +525) is MISSED (0 dmg).
    let (mut s, [pb, l_0, l_40, l_90]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(650 + 525, 0)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(650 + 402, 337)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(650, 525)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, arena_east(650))
        .until_cast();
    s.advance(1.8.s());
    // Positive control: 0 deg forward fragment hits.
    s.observe_damage_since(m, l_0)
        .by_ability(Ab::ROCK_THROW)
        .assert_in(Interval::data("0 deg forward fragment hits", 280..=345));
    // +40 deg HIT, +90 deg MISSED.
    s.observe_damage_since(m, l_40)
        .by_ability(Ab::ROCK_THROW)
        .assert_in(Interval::data(
            "+40 deg fragment cone hits on live Dota",
            280..=345,
        ));
    s.observe_damage_since(m, l_90)
        .by_ability(Ab::ROCK_THROW)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Trample adds the lowest attack damage instead of the average: one stomp live \
            71, Rust 69"]
fn primal_beast_trample_stomps_with_his_average_attack_damage() {
    // Level 10: 36..=48 at level 1 and 60 strength over the levels make 100..=112, shown as 106.
    // Rank 4: 60 + 35% of 106 = 97.1, and Lion's 27.2% magic resistance leaves 70.7. With the least
    // roll of 100 it would be 95 and 69.
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(10)
            .learn(Ab::TRAMPLE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(150, 100)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.observe(pb).attack_damage.assert_eq(106);
    s.hero(pb).cast(Ab::TRAMPLE).until_cast();
    let m = s.checkpoint();
    s.hero(pb).move_to(arena_east(600));
    s.advance(300.ms());
    // Control: no stomp before the first 140 units.
    s.observe_damage_since(m, foe).assert_eq(0);
    s.advance(350.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::TRAMPLE)
        .assert_eq(71);
}

#[test]
#[ignore = "pv3 RED: Rock Throw evaluates Primal Beast's Strength dynamically on impact in live Dota 7029 (3x Reaver kept=402, backpacked mid-flight=339), whereas dotaoss snapshots Strength at cast time (SOFT backpacked=402)"]
fn primal_beast_rock_throw_reads_strength_dynamically_on_impact() {
    // Rock Throw (Shard): Physical damage = 300 + 100% of Primal Beast's Strength.
    // Level 18 PB (base STR 99 -> with 3x Reaver = 174 STR) throws rock at 1500u (~1.5s flight)
    // vs Axe L1 (2.75 armor -> 0.8584 phys mult):
    //   - Control (3x Reaver kept): (300 + 174) * 0.8584 = 406.9 (~404..412).
    //   - Backpacking 3x Reaver mid-flight (-75 STR -> 99 STR):
    //     live Dota 7029 reads STR dynamically on impact -> (300 + 99) * 0.8584 = 342.5 (~339..347);
    //     dotaoss snapshots STR at cast time -> 407!
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(18)
            .shard()
            .items(["item_reaver", "item_reaver", "item_reaver"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(1500)
            .items(["item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: 3x Reaver kept -> ~407 damage.
    let m_ctrl = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, arena_east(1500))
        .until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::ROCK_THROW)
        .assert_in(Interval::data(
            "Rock Throw with 3x Reaver kept: (300 + 174) * 0.8584 = 407",
            401..=415,
        ));

    // Repeat and backpack all 3 Reavers 100ms after cast while the rock is mid-flight!
    s.hero(pb).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ROCK_THROW, arena_east(1500))
        .until_cast();
    s.advance(100.ms());
    s.hero(pb)
        .backpack("item_reaver", 0)
        .backpack("item_reaver", 1)
        .backpack("item_reaver", 2);
    s.advance(2.1.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::ROCK_THROW)
        .assert_in(Interval::data(
            "Rock Throw with 3x Reaver backpacked mid-flight reads STR on impact: (300 + 99) * 0.8584 = 342.5",
            337..=350,
        ));
}

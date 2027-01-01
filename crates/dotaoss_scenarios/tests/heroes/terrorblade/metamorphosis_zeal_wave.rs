//! Metamorphosis (`terrorblade_metamorphosis`), Demon Zeal Shard (`terrorblade_demon_zeal`),
//! and Terror Wave Scepter (`terrorblade_terror_wave`) scenarios for Terrorblade.
//!
//! Note on headless `vscript_oracle`: `ensure_seat_owner` removes the bot hero so `AssignedHero` is
//! nil; Dota's self-aura filter on `modifier_terrorblade_metamorphosis_transform_aura_applier` and
//! `modifier_terrorblade_demon_zeal_aura` skips `rad_0` itself while still buffing Terrorblade's
//! owned illusions (`unit_0`/`unit_1`). Hero-self Metamorphosis & Demon Zeal checks therefore stay
//! in `legacy_non_vscript.rs`, while every oracle-verifiable contract (mana, CD, talents, illusion
//! Metamorphosis & Demon Zeal auras, Gleipnir widening, 20% HP cost, 1 HP non-lethal floor, Terror
//! Wave delay/damage/fear/creeps/BKB/dispel/Kaya drop) is verified live against Dota 7029 here!

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, pudge_l1_magic};

#[test]
fn metamorphosis_ranks_1_to_4_cd_mana_talents_and_illusion_aura_gleipnir() {
    // KV 7029 `terrorblade_metamorphosis`:
    //   mana: 100, CD: 145/140/135/130s (-10s L15L `special_bonus_unique_terrorblade_metamorphosis_cooldown` -> 120s)
    //   duration: 35/40/45/50s (+30s L25R `special_bonus_unique_terrorblade_3` -> 80s)
    //   bonus_range: 300/350/400/450, bonus_damage: 20/40/60/80, aura radius: 1200 (+75 Gleipnir -> 1275)
    // Use L30 Lion so Lion's armor never changes if Lion kills TB to clear R1 Meta!
    let (mut s, [tb, lion]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(25)
            .skills(&[(Ab::METAMORPHOSIS, 1), (Ab::CONJURE_IMAGE, 4)])
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION)
            .level(30)
            .east(650)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // R1: 100 mana, 145s CD! Kill & respawn TB afterward so R1 Meta is cleared cleanly before R4 test!
    s.hero(tb).cast(Ab::METAMORPHOSIS).until_cast();
    s.observe(tb)
        .ability(Ab::METAMORPHOSIS)
        .cooldown
        .assert_in(Interval::data(
            "R1 Metamorphosis 145s CD",
            144.5.s()..=145.0.s(),
        ));
    s.advance(500.ms());
    s.hero(lion).hit(tb, 9999, dotaoss_proto::DamageKind::Pure);
    s.advance(150.ms());
    s.hero(tb).respawn();
    s.hero(tb).at(ARENA_WEST).hold();
    s.advance(100.ms());

    // R4 + L15L (-10s -> 120s CD) + L25R (+30s -> 80s duration):
    // Conjure Image & Manta illusions inside 1200u receive ranged Metamorphosis (+450 range, +80 base dmg)!
    s.hero(tb)
        .learn(Ab::METAMORPHOSIS, 3)
        .talent("special_bonus_unique_terrorblade_metamorphosis_cooldown")
        .talent("special_bonus_unique_terrorblade_3")
        .refresh_hero(true, true);
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(150.ms());
    let conj = s.illusion(tb, 0);
    s.unit(conj).at(offset(ARENA_WEST, 120, -140)).hold();
    s.hero(tb).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let manta = s.illusion(tb, 1);
    s.unit(manta).at(offset(ARENA_WEST, 120, 140)).hold();
    s.advance(100.ms());

    s.hero(tb).cast(Ab::METAMORPHOSIS).until_cast();
    s.observe(tb)
        .ability(Ab::METAMORPHOSIS)
        .cooldown
        .assert_in(Interval::data(
            "R4+L15L Metamorphosis 120s CD",
            119.5.s()..=120.0.s(),
        ));
    s.advance(550.ms());
    // Behavioral ranged check on Conjure & Manta illusions: both hit Lion at 650u (~548u away) without moving!
    s.unit(conj).attack(lion).until_hit_on(lion);
    s.unit(conj).stop();
    s.observe_unit(conj).pos.assert_within(
        offset(ARENA_WEST, 120, -140),
        Interval::data(
            "R4 Meta Conjure illusion attacks 548u target without moving",
            fx(0)..=fx(20),
        ),
    );
    s.unit(manta).attack(lion).until_hit_on(lion);
    s.unit(manta).stop();
    s.observe_unit(manta).pos.assert_within(
        offset(ARENA_WEST, 120, 140),
        Interval::data(
            "R4 Meta Manta illusion attacks 548u target without moving",
            fx(0)..=fx(20),
        ),
    );

    // Gleipnir widens Metamorphosis + Dark Unity aura 1200 -> 1275:
    // Park Lion at east(1050) so conj at east(950) stays at exact 1240u from TB at east(-290)!
    // L30 Lion AGI = 15 + 29*1.5 = 58.5 -> armor = 9.75 -> phys mult = 1 - 0.585/1.585 = 0.6309!
    //   - Outside 1200u bare: 174 * 0.40 * 0.6309 = 43.9 (~40..48)!
    //   - Inside 1275u with Gleipnir (recast Meta WITH Gleipnir so cast-time radius is 1275u!):
    //     254 * 0.40 * 1.60 * 0.6309 = 102.6 (~95..112)!
    s.hero(lion).at(arena_east(1050)).hold();
    s.hero(tb).at(arena_east(-290)).hold();
    s.unit(conj).at(arena_east(950)).hold();
    s.advance(0.8.s());
    let m_out = s.checkpoint();
    s.unit(conj).attack(lion).until_hit_on(lion);
    s.unit(conj).stop();
    s.observe_damage_since(m_out, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Conjure illusion at 1240u bare loses Meta + Dark Unity (~44 on L30 Lion)",
            39..=50,
        ));
    s.unit(conj).at(arena_east(950)).hold();
    s.hero(tb).item("item_gungir").refresh_hero(true, true);
    s.hero(tb).cast(Ab::METAMORPHOSIS).until_cast();
    s.advance(0.6.s());
    let m_gl = s.checkpoint();
    s.unit(conj).attack(lion).until_hit_on(lion);
    s.unit(conj).stop();
    s.observe_damage_since(m_gl, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Gleipnir widens Meta + Dark Unity aura to 1275u -> 1240u illusion hits for ~103",
            94..=114,
        ));
}

#[test]
fn demon_zeal_shard_hp_cost_one_hp_floor_cd_and_illusion_aura_gleipnir() {
    // KV 7029 `terrorblade_demon_zeal`:
    //   0 mana, 45s CD, 20% current HP cost (non-lethal -> 1 HP floor!),
    //   1200u aura (+75 Gleipnir -> 1275) buffs existing & newly created illusions!
    let (mut s, [tb, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(10)
            .learn(Ab::CONJURE_IMAGE, 4)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(1150).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Existing illusion before Demon Zeal:
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let ill_before = s.illusion(tb, 0);
    s.unit(ill_before).hold();

    // L10 TB max_hp = 920 -> 20% HP cost = 184 -> drops to 736, 45s CD, existing illusion gets DEMON_ZEAL!
    s.observe(tb).hp.assert_eq(920);
    s.hero(tb).cast(Ab::DEMON_ZEAL).until_cast();
    s.advance(100.ms());
    s.observe(tb).hp.assert_in(Interval::data(
        "Demon Zeal 20% current HP cost (920 * 0.8 = 736 + regen)",
        734..=746,
    ));
    s.observe(tb)
        .ability(Ab::DEMON_ZEAL)
        .cooldown
        .assert_in(Interval::data("Demon Zeal 45s CD", 44.5.s()..=45.0.s()));
    s.observe_unit(ill_before)
        .has_effect(Ef::DEMON_ZEAL)
        .assert_true();

    // Newly created illusion AFTER Demon Zeal cast ALSO receives Demon Zeal!
    s.hero(tb).refresh_hero(true, true);
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(250.ms());
    let ill_after = s.illusion(tb, 1);
    s.unit(ill_after).hold();
    s.observe_unit(ill_after)
        .has_effect(Ef::DEMON_ZEAL)
        .assert_true();

    // Moving illusion outside 1200u (1240u bare) drops Demon Zeal after linger!
    s.hero(tb).at(arena_east(-290)).hold();
    s.unit(ill_after).at(arena_east(950)).hold();
    s.advance(0.8.s());
    s.observe_unit(ill_after)
        .has_effect(Ef::DEMON_ZEAL)
        .assert_false();

    // Non-lethal 1 HP floor: reduce TB to 1% HP via set_pools, cast Demon Zeal -> stays alive!
    s.hero(tb).refresh_hero(true, true).set_pools(1, 100);
    s.advance(50.ms());
    s.hero(tb).cast(Ab::DEMON_ZEAL).until_cast();
    s.advance(100.ms());
    s.observe(tb).alive.assert_true();
}

#[test]
fn demon_zeal_grants_plus_60_move_speed_to_owned_illusions() {
    // TB casts Demon Zeal -> owned Conjure Image illusion receives `modifier_terrorblade_demon_zeal`
    // and gains +60 move_speed (315 -> 375), matching live Dota 7029.
    let (mut s, [tb, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(10)
            .learn(Ab::CONJURE_IMAGE, 4)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tb, 0);
    s.unit(ill).hold();
    s.observe_unit(ill).move_speed.assert_eq(fx(315));

    s.hero(tb).cast(Ab::DEMON_ZEAL).until_cast();
    s.advance(150.ms());
    s.observe_unit(ill).has_effect(Ef::DEMON_ZEAL).assert_true();
    s.observe_unit(ill).move_speed.assert_eq(fx(375));
}

#[test]
fn demon_zeal_aura_radius_snapshots_gleipnir_at_cast_time() {
    // Live Dota 7029 snapshots Demon Zeal's 1200u (+75 Gleipnir) aura radius when Demon Zeal is cast:
    //   - Control 1: cast Demon Zeal bare -> illusion at 1100u gets `DEMON_ZEAL`, at 1240u loses it (BOTH).
    //   - Mid-buff Gleipnir: equip Gleipnir while bare Demon Zeal is active -> illusion at 1240u STILL
    //     has `DEMON_ZEAL == false` on live Dota 7029, whereas dotaoss (`terrorblade.rs:367`) re-reads
    //     `widened_of` every tick (`true`)!
    //   - Control 2: after bare Demon Zeal expires (25.5s), casting fresh Demon Zeal WITH Gleipnir
    //     equipped widens the aura to 1275u -> illusion at 1240u receives `DEMON_ZEAL == true` (BOTH)!
    let (mut s, [tb, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .east(-290)
            .level(10)
            .learn(Ab::CONJURE_IMAGE, 4)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(1150),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tb, 0);
    // Control 1: bare Demon Zeal reaches 1100u (east(810)) and misses 1240u (east(950)) in BOTH!
    s.unit(ill).at(arena_east(810)).hold();
    s.hero(tb).cast(Ab::DEMON_ZEAL).until_cast();
    s.advance(300.ms());
    s.observe_unit(ill).has_effect(Ef::DEMON_ZEAL).assert_true();

    s.unit(ill).at(arena_east(950)).hold();
    s.advance(0.8.s());
    s.observe_unit(ill)
        .has_effect(Ef::DEMON_ZEAL)
        .assert_false();

    // Equip Gleipnir mid-buff: existing bare Demon Zeal stays 1200u on live (`false`), dotaoss widens (`true`)!
    s.hero(tb).item("item_gungir");
    s.advance(0.4.s());
    s.observe_unit(ill)
        .has_effect(Ef::DEMON_ZEAL)
        .assert_false();

    // Control 2: let bare Demon Zeal expire (25.0s), cast fresh Demon Zeal WITH Gleipnir -> hits 1240u (`true`)!
    s.advance(25.0.s());
    s.hero(tb).refresh_hero(true, true);
    s.hero(tb).cast(Ab::DEMON_ZEAL).until_cast();
    s.advance(0.4.s());
    s.observe_unit(ill).has_effect(Ef::DEMON_ZEAL).assert_true();
}

#[test]
fn terror_wave_scepter_delay_ring_damage_fear_bkb_and_basic_dispel() {
    // KV 7029 `terrorblade_terror_wave`:
    //   mana: 75, CD: 85s, delay: 0.6s, speed: 1000 u/s, radius: 1600 (+75 Gleipnir -> 1675)
    //   damage: 250 Magical (`by_ability(TERROR_WAVE)`), fear: 2.0s (Basic dispellable),
    //   BKB'd enemy takes 40% Magical damage (~73 bare) & dormant `modifier_terrorblade_fear`!
    let (mut s, [tb, pudge, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(10)
            .learn(Ab::METAMORPHOSIS, 4)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .at(offset(ARENA_WEST, 450, 150))
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(tb, Team::Dire, arena_east(300));
    s.advance(100.ms());
    s.unit(creep).hold();

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(tb).cast(Ab::TERROR_WAVE).until_cast();
    s.observe(tb)
        .ability(Ab::TERROR_WAVE)
        .cooldown
        .assert_in(Interval::data("Terror Wave 85s CD", 84.5.s()..=85.0.s()));
    // At +0.45s (< 0.6s spawn delay): 0 damage on creep!
    s.advance(450.ms());
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::TERROR_WAVE)
        .assert_eq(0);
    // At +1.25s: creep takes exact 250 Magical, Pudge takes ~183 + Fear, BKB Axe takes ~73!
    s.advance(800.ms());
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::TERROR_WAVE)
        .assert_eq(250);
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::TERROR_WAVE)
        .assert_eq(pudge_l1_magic(250));
    s.observe(pudge)
        .has_effect(Ef::TERROR_WAVE_FEAR)
        .assert_true();
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::TERROR_WAVE)
        .assert_in(Interval::data(
            "Terror Wave 250 Magical vs BKB L1 Axe (keep 0.291 -> 72.75 -> 73)",
            73..=73,
        ));
    // Basic dispel clears TERROR_WAVE_FEAR cleanly!
    s.dispel(pudge, false, false);
    s.advance(50.ms());
    s.observe(pudge)
        .has_effect(Ef::TERROR_WAVE_FEAR)
        .assert_false();
}

#[test]
fn terror_wave_fears_enemy_creeps_in_addition_to_heroes() {
    // Control: Terror Wave deals 250 damage to enemy melee creep AND fears enemy hero Pudge in BOTH.
    // Live Dota 7029 ALSO applies `modifier_terrorblade_fear` to enemy creeps (matching KV
    // `DOTA_UNIT_TARGET_HERO | DOTA_UNIT_TARGET_BASIC`), whereas dotaoss (`terrorblade.rs:703`)
    // skips fear on non-heroes!
    let (mut s, [tb, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(10)
            .learn(Ab::METAMORPHOSIS, 4)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(450).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(tb, Team::Dire, arena_east(300));
    s.advance(100.ms());
    s.unit(creep).hold();

    let m = s.checkpoint();
    s.hero(tb).cast(Ab::TERROR_WAVE).until_cast();
    s.advance(1.25.s());
    s.observe_damage_since(m, creep)
        .by_ability(Ab::TERROR_WAVE)
        .assert_eq(250);
    s.observe(pudge)
        .has_effect(Ef::TERROR_WAVE_FEAR)
        .assert_true();
    s.observe_unit(creep)
        .has_effect(Ef::TERROR_WAVE_FEAR)
        .assert_true();
}

#[test]
fn terror_wave_spell_amp_is_evaluated_dynamically_when_kaya_dropped_mid_delay() {
    // Control: keeping Kaya & Sange (+10%) deals 201 Magical damage on L1 Pudge in BOTH engines.
    // Dropping Kaya & Sange immediately after cast (during the 0.6s spawn delay, verified via max_mana):
    // live Dota 7029 deals bare 183.
    let (mut s, [tb, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(10)
            .learn(Ab::METAMORPHOSIS, 4)
            .scepter()
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: keep Kaya & Sange -> amplified 201 in BOTH engines.
    let m_kept = s.checkpoint();
    s.hero(tb).cast(Ab::TERROR_WAVE).until_cast();
    s.advance(1.25.s());
    s.observe_damage_since(m_kept, pudge)
        .by_ability(Ab::TERROR_WAVE)
        .assert_in(Interval::data(
            "control: Terror Wave keeping Kaya & Sange (+10% = 201)",
            198..=205,
        ));

    // Wait out Fear (2.5s), reposition Pudge to east(450), cast Terror Wave & drop Kaya during 0.6s delay:
    s.advance(2.5.s());
    s.hero(pudge).at(arena_east(450)).hold();
    s.hero(tb).refresh_hero(true, true);
    s.advance(100.ms());
    let m_drop = s.checkpoint();
    s.hero(tb).cast(Ab::TERROR_WAVE).until_cast();
    s.hero(tb).drop_item("item_kaya_and_sange", ARENA_WEST);
    s.advance(1.5.s());
    s.observe(tb).max_mana.assert_eq(471);
    s.observe_damage_since(m_drop, pudge)
        .by_ability(Ab::TERROR_WAVE)
        .assert_in(Interval::data(
            "Terror Wave after dropping Kaya mid-delay: bare 183",
            180..=186,
        ));
}

/// Live 7029: casting Scepter Terror Wave while Metamorphosis is unlearned (level 0)
/// does NOT grant Rank-1 Metamorphosis (`terrorblade.rs:449` clamps `.max(1) - 1`).
#[test]
fn terror_wave_with_unlearned_metamorphosis_does_not_grant_r1_metamorphosis() {
    let (mut s, [tb, _foe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE).level(10).scepter(),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    s.observe(tb).ability(Ab::METAMORPHOSIS).level.assert_eq(0);
    s.hero(tb).cast(Ab::TERROR_WAVE).until_cast();
    s.advance(200.ms());
    s.observe(tb).has_effect(Ef::METAMORPHOSIS).assert_false();
}

#[test]
#[ignore = "pv3 RED: Terrorblade walks and fights through his transformation"]
fn metamorphosis_stuns_terrorblade_while_he_transforms() {
    let (mut s, [terrorblade, _lion]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::METAMORPHOSIS, 3),
        Seat::dire(HeroId::LION).east(1300),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(terrorblade).cast(Ab::METAMORPHOSIS).until_cast();
    // The transformation takes 0.35 s.
    s.advance(200.ms());
    s.observe(terrorblade).stunned.assert_true();
    s.advance(400.ms());
    // Control: past it he is free.
    s.observe(terrorblade).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: Terror Wave replaces what is left of Metamorphosis, or adds nothing to it"]
fn terror_wave_adds_its_fifteen_seconds_to_a_running_metamorphosis() {
    let (mut s, [terrorblade, _lion]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::METAMORPHOSIS, 1)
            .scepter(),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(terrorblade).cast(Ab::METAMORPHOSIS).until_cast();
    s.advance(2.s());
    s.hero(terrorblade).cast(Ab::TERROR_WAVE).until_cast();
    // 35 s of rank 1 and the 15 of Terror Wave, some 2 s of them gone.
    s.advance(31.s());
    // Control: rank 1 alone still runs.
    s.observe(terrorblade)
        .has_effect(Ef::METAMORPHOSIS)
        .assert_true();
    s.advance(14.s());
    s.observe(terrorblade)
        .has_effect(Ef::METAMORPHOSIS)
        .assert_true();
    s.advance(5.s());
    s.observe(terrorblade)
        .has_effect(Ef::METAMORPHOSIS)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Metamorphosis lingers half a second on an illusion that left its aura"]
fn metamorphosis_leaves_an_illusion_as_soon_as_it_is_out_of_reach() {
    let (mut s, [terrorblade, _lion]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .skills(&[(Ab::METAMORPHOSIS, 3), (Ab::CONJURE_IMAGE, 4)]),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(terrorblade).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let image = s.illusion(terrorblade, 0);
    s.unit(image).hold();
    s.hero(terrorblade).cast(Ab::METAMORPHOSIS).until_cast();
    s.advance(1.s());
    // Control: beside him it has his form.
    s.observe(image).has_effect(Ef::METAMORPHOSIS).assert_true();
    s.unit(image).at(arena_east(1350)).hold();
    s.advance(133.ms());
    s.observe(image)
        .has_effect(Ef::METAMORPHOSIS)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Demon Zeal lingers half a second on an illusion that left its aura"]
fn demon_zeal_leaves_an_illusion_as_soon_as_it_is_out_of_reach() {
    let (mut s, [terrorblade, _lion]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::CONJURE_IMAGE, 4)
            .shard(),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(terrorblade).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let image = s.illusion(terrorblade, 0);
    s.unit(image).hold();
    s.hero(terrorblade).cast(Ab::DEMON_ZEAL).until_cast();
    s.advance(1.s());
    // Control: beside him it is zealous.
    s.observe(image).has_effect(Ef::DEMON_ZEAL).assert_true();
    s.unit(image).at(arena_east(1350)).hold();
    s.advance(133.ms());
    s.observe(image).has_effect(Ef::DEMON_ZEAL).assert_false();
}

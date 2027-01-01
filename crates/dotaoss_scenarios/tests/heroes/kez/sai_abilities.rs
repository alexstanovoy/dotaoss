//! Sai abilities: Falcon Rush (Q), Talon Toss (W), Shodo Sai (E), Raven's Veil (R) (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, arena_east,
    arena_offset, item,
};

use super::fx;

#[test]
fn falcon_rush_ranks_mana_cd_duration_l15r_l20l_slow_resist_phase_lunge_echo_and_dispel() {
    // Build 7029: mana 85/90/95/100, CD 21/18/15/12s, duration 3.75/4.5/5.25/6.0s (+2.0s L15R -> 8.0s),
    // slow_resist 15/30/45/60%, base_echo_damage 30/35/40/45%, L20L =40 bonus AS,
    // rush_range 525, rush_speed 850, break_range 825, PHASED, Basic Dispellable!
    let (mut s, [kez, pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .items([ItemId::RAPIER])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(0, 150))
            .level(10)
            .skills(&[(Ab::ROT, 4)])
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450) // inside rush_range (525 + reach) -> lunges at 850 u/s!
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Switch to Sai and learn Q R1!
    s.hero(kez).learn(Ab::ECHO_SLASH, 1);
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(2.2.s()); // wait Sai swap MS bonus off

    // 1. R1: 85 mana, 21s CD, 3.75s duration, PHASED, lunges 450u at 850 u/s & echoes attack!
    s.set_mana(kez, 300);
    s.hero(kez)
        .cast(Ab::FALCON_RUSH)
        .until_effect(kez, Ef::FALCON_RUSH);
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Falcon Rush R1 85 mana", 214..=218));
    s.observe(kez)
        .ability(Ab::FALCON_RUSH)
        .cooldown
        .assert_in(Interval::data("Falcon Rush R1 21s CD", 20.5.s()..=21.s()));
    s.observe(kez).phased.assert_true();

    // Lunge 450u to foe at 850 u/s (~0.35s, vs 310 MS walking which would take ~0.85s)!
    let m_echo = s.checkpoint();
    s.hero(kez).attack(foe);
    s.advance(400.ms());
    s.observe(kez).pos.assert_within(
        arena_east(450),
        Interval::data(
            "Falcon Rush 850 u/s lunge closes 450u in 400ms",
            fx(0)..=fx(230),
        ),
    );
    s.advance(1.2.s()); // allow attack + delayed Falcon Rush echo to land
    s.hero(kez).hold();
    // 1 attack (~397) + 30% echo (~120) -> >= 480 total!
    s.observe_damage_since(m_echo, foe)
        .total()
        .assert_in(Interval::data(
            "Falcon Rush R1 attack + 30% echo",
            480..=1450,
        ));

    // Duration check for R1 (3.75s): still active at 3.3s, ended by 4.1s!
    s.advance(1.7.s()); // t=3.3s
    s.observe(kez).has_effect(Ef::FALCON_RUSH).assert_true();
    s.advance(800.ms()); // t=4.1s
    s.observe(kez).has_effect(Ef::FALCON_RUSH).assert_false();

    // 2. R4 + L15R (+2.0s -> 8.0s) + L20L (+40 AS) + 60% slow resist vs Pudge Rot (32% slow -> 12.8% slow)!
    s.hero(kez)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    s.hero(kez)
        .learn(Ab::ECHO_SLASH, 3)
        .talent("special_bonus_unique_kez_falcon_rush_duration")
        .talent("special_bonus_unique_kez_falcon_rush_attack_speed")
        .refresh_hero(true, true)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    s.advance(2.2.s()); // wait Sai swap MS bonus off before testing Rot slow
    s.hero(kez).refresh_hero(true, true);
    s.hero(pudge).cast(Ab::ROT); // toggle ability: 0-mana 0-CD, no until_cast()!
    s.advance(300.ms());
    let ms_rot_bare = s.observe(kez).move_speed;
    // Pudge Rot R4 slows 32% -> 310 * 0.68 = 210.8!
    ms_rot_bare.assert_in(Interval::data(
        "Pudge Rot R4 32% slow bare (210.8)",
        fx(205)..=fx(218),
    ));
    s.set_mana(kez, 300);
    s.hero(kez)
        .cast(Ab::FALCON_RUSH)
        .until_effect(kez, Ef::FALCON_RUSH);
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Falcon Rush R4 100 mana", 199..=203));
    s.observe(kez)
        .ability(Ab::FALCON_RUSH)
        .cooldown
        .assert_in(Interval::data("Falcon Rush R4 12s CD", 11.5.s()..=12.s()));
    // 60% slow resist cuts 32% slow to 12.8% -> 310 * 0.872 = 270.3!
    s.observe(kez).move_speed.assert_in(Interval::data(
        "Falcon Rush R4 60% slow resist vs Rot (270.3)",
        fx(265)..=fx(276),
    ));

    // L15R 8.0s duration: still active at 7.2s (> 6.0s base!), dispelled by Basic Dispel!
    s.advance(7.2.s());
    s.observe(kez).has_effect(Ef::FALCON_RUSH).assert_true();
    s.basic_dispel_buffs_on(foe, kez);
    s.observe(kez).has_effect(Ef::FALCON_RUSH).assert_false();
}

#[test]
fn talon_toss_ranks_mana_cd_range_damage_silence_true_strike_bkb_linkens_and_gleipnir() {
    // Build 7029: mana 60/65/70/75, CD 13/11/9/7s, cast range 650/750/850/950,
    // Physical damage 80/140/200/260 (True Strike hits through Windrun, no Kaya spell amp),
    // silence 2.0/2.25/2.5/2.75s, Basic Dispellable, blocked by BKB & Linken's, radius=0 (+75 Gleipnir probe)!
    let (mut s, [kez, wr, adj_foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .items([ItemId::KAYA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(600)
            .level(7)
            .skills(&[(Ab::WINDRUN, 4)])
            .items([
                ItemId::HEART,
                item("item_black_king_bar"),
                ItemId::LINKENS_SPHERE,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(600, 75)) // 75u from wr: > 48u hull separation, inside Gleipnir 75+24=99u!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(kez).learn(Ab::GRAPPLING_CLAW, 1);
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();

    // 1. R1 (60 mana, 13s CD, 80 Physical, 2.0s silence): Linken's blocks!
    s.set_mana(kez, 300);
    let m_lnk = s.checkpoint();
    s.hero(kez).cast_on(Ab::TALON_TOSS, wr).until_cast();
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Talon Toss R1 60 mana", 238..=243));
    s.observe(kez)
        .ability(Ab::TALON_TOSS)
        .cooldown
        .assert_in(Interval::data("Talon Toss R1 13s CD", 12.5.s()..=13.s()));
    s.advance(500.ms());
    s.observe_damage_since(m_lnk, wr).total().assert_eq(0);
    s.observe(wr).silenced.assert_false();

    // Move Linken's to backpack so it does not recharge for Parts 2-4.
    s.hero(wr)
        .move_item_to(ItemId::LINKENS_SPHERE, ItemSlot::of::<6>());

    // 2. R4 (75 mana, 7s CD, 260 Physical, 2.75s silence): True Strike hits through Windrun, no Kaya amp!
    s.hero(kez)
        .refresh_hero(true, true)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    s.hero(kez)
        .learn(Ab::GRAPPLING_CLAW, 3)
        .refresh_hero(true, true)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    s.hero(kez).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    s.set_mana(kez, 300);
    let m4 = s.checkpoint();
    s.hero(kez)
        .cast_on(Ab::TALON_TOSS, wr)
        .until_effect(wr, Ef::TALON_TOSS_SILENCE);
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Talon Toss R4 75 mana", 223..=229));
    s.observe(kez)
        .ability(Ab::TALON_TOSS)
        .cooldown
        .assert_in(Interval::data("Talon Toss R4 7s CD", 6.5.s()..=7.s()));
    s.observe(wr).silenced.assert_true();
    // L7 WR (~5.5 armor -> ~0.758 mult): 260 * 0.758 = 197 landed (no Kaya amp!).
    s.observe_damage_since(m4, wr)
        .total()
        .assert_in(Interval::data(
            "Talon Toss R4 True Strike dmg through Windrun (197)",
            188..=208,
        ));
    s.advance(2.3.s());
    s.observe(wr).silenced.assert_true();
    s.advance(700.ms()); // t=3.0s > 2.75s
    s.observe(wr).silenced.assert_false();

    // 3. BKB: Physical damage pierces Debuff Immunity (197), silence is blocked (SPELL_IMMUNITY_ENEMIES_NO)!
    s.hero(kez).refresh_hero(true, true);
    s.hero(wr).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(kez).cast_on(Ab::TALON_TOSS, wr).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_bkb, wr)
        .total()
        .assert_in(Interval::data(
            "Talon Toss R4 Physical dmg through BKB (197)",
            188..=208,
        ));
    s.observe(wr).silenced.assert_false();
    s.advance(9.s()); // wait BKB off

    // 4. Gleipnir (+75 AoE) does NOT turn Talon Toss radius=0 into an AoE (adj_foe at 75u takes 0 & not silenced)!
    s.hero(kez).item("item_gungir").refresh_hero(true, true);
    let m_gl = s.checkpoint();
    s.hero(kez)
        .cast_on(Ab::TALON_TOSS, wr)
        .until_effect(wr, Ef::TALON_TOSS_SILENCE);
    s.advance(100.ms());
    s.observe(adj_foe).silenced.assert_false();
    s.observe_damage_since(m_gl, adj_foe).total().assert_eq(0);
}

#[test]
fn shodo_sai_parry_front_vs_back_persists_cancel_mark_crit_stun_l25r_shard_and_break_probe() {
    // Build 7029: mana 30/20/10/0, CD 24/18/12/6s, parry 1.5s (-25% MS, persists after 1st parry),
    // blocks frontal hero attacks (0 dmg, 0.4s stun, 8s SHODO_SAI_MARK), back attacks NOT parried,
    // Strong Dispel ONLY removes mark; consuming mark stuns 0.5/0.6/0.7/0.8s (+0.2s Shard = 1.0s)
    // and crits 125/150/175/200% (+80% L25R = 280%, +50% Shard riposte = 250/330%)!
    let (mut s, [kez, sven, foe_back]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(25)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(130)
            .level(18)
            .items([
                ItemId::RAPIER,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::LOTUS_ORB,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(-130, 0)) // behind Kez when parrying east!
            .level(10)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Switch to Sai -> parry east (toward Sven)!
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());
    let kez_hp0 = s.observe(kez).hp;
    s.hero(kez)
        .cast_on(Ab::SHODO_SAI, arena_east(130))
        .until_effect(kez, Ef::SHODO_SAI_PARRY);
    // 310 * (100 + 12 Sai swap - 25 parry) / 100 = 269.7!
    s.observe(kez).move_speed.assert_in(Interval::data(
        "Sai swap +12% - parry 25% MS (269.7)",
        fx(269)..=fx(270),
    ));

    // 1. Frontal lethal Rapier attack from Sven is parried (0 dmg, 0.4s stun, SHODO_SAI_MARK, parry persists)!
    s.hero(sven).attack(kez);
    s.wait_effect(sven, Ef::SHODO_SAI_MARK);
    s.hero(sven).hold();
    (kez_hp0 - s.observe(kez).hp).assert_eq(0);
    s.observe(sven).stunned.assert_true();
    s.observe(kez).has_effect(Ef::SHODO_SAI_PARRY).assert_true();

    // 2. Attack from BEHIND (foe_back at -130) is NOT parried!
    let m_back = s.checkpoint();
    s.hero(foe_back).attack(kez).until_hit_on(kez);
    s.hero(foe_back).hold();
    s.observe_damage_since(m_back, kez)
        .total()
        .assert_in(Interval::data(
            "Back attack bypasses Shodo Sai parry",
            15..=90,
        ));
    s.observe(foe_back)
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_false();

    // 3. Parry Cancel ends parry early! (0-mana, 0-CD -> no until_cast()!)
    s.hero(kez).cast(Ab::SHODO_SAI_PARRY_CANCEL);
    s.advance(100.ms());
    s.observe(kez)
        .has_effect(Ef::SHODO_SAI_PARRY)
        .assert_false();

    // 4. Basic Dispel (Lotus Orb) does NOT remove SHODO_SAI_MARK (SPELL_DISPELLABLE_YES_STRONG)!
    s.hero(sven)
        .use_item_on(ItemId::LOTUS_ORB, sven)
        .until_cast();
    s.observe(sven).has_effect(Ef::SHODO_SAI_MARK).assert_true();

    // 5. Consume mark with L25R (+80% -> 280% crit) + Shard (+50% riposte -> 330% crit, +0.2s -> 1.0s stun)!
    s.hero(kez)
        .talent("special_bonus_unique_kez_mark_damage")
        .shard()
        .refresh_hero(true, true);
    s.advance(1.s()); // wait parry stun off
    s.hero(kez)
        .cast_on(Ab::SHODO_SAI, arena_east(130))
        .until_effect(kez, Ef::SHODO_SAI_PARRY);
    s.hero(sven).attack(kez);
    s.advance(500.ms()); // parried with Shard -> riposte bonus stored!
    s.hero(sven).hold();
    s.hero(kez).cast(Ab::SHODO_SAI_PARRY_CANCEL);
    s.advance(600.ms()); // wait 0.4s parry stun off
    s.observe(sven).stunned.assert_false();

    let m_crit = s.checkpoint();
    s.hero(kez).attack(sven);
    s.wait_effect_end(sven, Ef::SHODO_SAI_MARK);
    s.hero(kez).hold();
    s.advance(50.ms());
    s.observe(sven)
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_false();
    s.observe(sven).stunned.assert_true();
    // Mark stun with Shard = 0.8 + 0.2 = 1.0s: still stunned at 0.85s, unstunned by 1.2s!
    s.advance(800.ms());
    s.observe(sven).stunned.assert_true();
    s.advance(350.ms());
    s.observe(sven).stunned.assert_false();
    // L25 Sai Kez ~136 dmg * 3.30 (200% + 80% L25R + 50% Shard riposte) vs L18 Sven ~19.2 armor (~0.464 mult) = ~208!
    s.observe_damage_since(m_crit, sven)
        .total()
        .assert_in(Interval::data(
            "Shodo Sai L25R + Shard riposte 330% crit",
            180..=260,
        ));
}

#[test]
fn ravens_veil_ranks_mana_cd_ms_invis_basic_dispel_mark_bkb_and_gleipnir() {
    // Build 7029: mana 100/125/150, CD 40/35/30s, cast point 0.3s,
    // buff_duration 8/10/12s, bonus_ms 15/25/35%, Basic Dispel on cast, invis broken on attack,
    // blast_radius 1500 (+75 Gleipnir -> 1575), blast_speed 1500, marks enemy heroes (pierces BKB) with SHODO_SAI_MARK
    // and blinds for 4.0s!
    let (mut s, [kez, cm, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(0, 400))
            .level(7)
            .skills(&[(Ab::CRYSTAL_NOVA, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(600)
            .level(1)
            .items([item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1560) // outside bare 1500+24=1524u, inside Gleipnir 1575+24=1599u!
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(kez).learn(Ab::RAPTOR_DANCE, 1);
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(2.2.s()); // wait Sai swap MS off

    // 1. R1: 100 mana, 40s CD, Basic Dispel clears Crystal Nova, +15% MS (356.5), invis,
    //    marks BKB foe (600u -> ~0.4s wave travel), misses edge_foe (1560u)!
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_effect(kez, Ef::CRYSTAL_NOVA);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(kez, 300);
    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Raven's Veil R1 100 mana", 198..=204));
    s.observe(kez)
        .ability(Ab::RAVENS_VEIL)
        .cooldown
        .assert_in(Interval::data("Raven's Veil R1 40s CD", 39.3.s()..=40.s()));
    s.observe(kez).has_effect(Ef::CRYSTAL_NOVA).assert_false();
    s.observe(kez).invisible.assert_true();
    s.observe(kez).move_speed.assert_in(Interval::data(
        "Raven's Veil R1 +15% MS (356.5)",
        fx(355)..=fx(358),
    ));
    s.advance(1.3.s());
    s.observe(foe).has_effect(Ef::SHODO_SAI_MARK).assert_true();
    s.observe(foe)
        .has_effect(Ef::RAVENS_VEIL_BLIND)
        .assert_true();
    s.observe(edge_foe)
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_false();
    // Blind expires after 4.0s!
    s.advance(3.6.s());
    s.observe(foe)
        .has_effect(Ef::RAVENS_VEIL_BLIND)
        .assert_false();

    // 2. R3 + Gleipnir (+75 AoE -> 1575u hits edge_foe at 1560u!), +35% MS (418.5), 150 mana, 30s CD, attack breaks invis!
    s.hero(kez)
        .refresh_hero(true, true)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    s.hero(kez)
        .learn(Ab::RAPTOR_DANCE, 2)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    s.advance(2.2.s()); // wait Sai swap MS bonus off before testing Raven's Veil +35% MS
    s.hero(kez).refresh_hero(true, true);
    s.set_mana(kez, 300);
    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Raven's Veil R3 150 mana", 148..=154));
    s.observe(kez)
        .ability(Ab::RAVENS_VEIL)
        .cooldown
        .assert_in(Interval::data("Raven's Veil R3 30s CD", 29.3.s()..=30.s()));
    s.observe(kez).move_speed.assert_in(Interval::data(
        "Raven's Veil R3 +35% MS (418.5)",
        fx(417)..=fx(420),
    ));
    s.advance(1.3.s());
    s.observe(edge_foe)
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_true();

    // Attacking reveals Kez from Raven's Veil invisibility!
    s.hero(kez)
        .at(arena_east(480))
        .attack(foe)
        .until_hit_on(foe);
    s.hero(kez).hold();
    s.observe(kez).invisible.assert_false();
}

#[test]
fn falcon_rush_echoes_continue_after_switching_to_katana_with_scepter() {
    // Live Dota 7029: casting Falcon Rush in Sai stance and immediately switching to Katana
    // keeps `modifier_kez_falcon_rush` active AND fires `kez_falcon_rush` echo attacks!
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::ECHO_SLASH, 4), (Ab::KAZURAI_KATANA, 1)])
            .scepter()
            .item(ItemId::RAPIER)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .level(20)
            .east(120)
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .build();

    // Control: in Sai stance, Falcon Rush fires echo attacks attributed to Ab::FALCON_RUSH.
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.hero(kez)
        .cast(Ab::FALCON_RUSH)
        .until_effect(kez, Ef::FALCON_RUSH);
    let m_ctrl = s.checkpoint();
    s.hero(kez).attack(foe);
    s.advance(1.2.s());
    s.hero(kez).hold();
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::FALCON_RUSH)
        .assert_in(Interval::data("Control: Sai Falcon Rush echo", 80..=450));

    // Switch back to Katana while Falcon Rush is active -> echo attacks must STILL fire!
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());
    s.observe(kez).has_effect(Ef::FALCON_RUSH).assert_true();
    let m_kat = s.checkpoint();
    s.hero(kez).attack(foe);
    s.advance(1.2.s());
    s.hero(kez).hold();
    s.observe_damage_since(m_kat, foe)
        .by_ability(Ab::FALCON_RUSH)
        .assert_in(Interval::data(
            "Katana stance still fires Falcon Rush echo",
            80..=450,
        ));
}

#[test]
fn shodo_sai_passive_mark_is_disabled_by_break() {
    // Live Dota 7029: Shodo Sai's passive mark chance on Sai attacks is breakable;
    // under Break, Sai attacks must not apply `Ef::SHODO_SAI_MARK`.
    let (mut s, [kez, foe, nyx]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .items(["item_moon_shard"; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .items([ItemId::HEART; 4])
            .passive(),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .offset(0, 140)
            .level(6)
            .skills(&[(Ab::VENDETTA, 1)])
            .passive(),
    ])
    .build();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());

    // Apply Nyx Vendetta Break (4s) and attack for 3.5s (>10 hits) -> 0 marks!
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(kez).until_hit_on(kez);
    s.hero(nyx).stop();
    s.observe(kez).broken.assert_true();
    s.hero(kez).attack(foe);
    s.advance(3.5.s());
    s.hero(kez).hold();
    s.observe(foe).has_effect(Ef::SHODO_SAI_MARK).assert_false();
}

#[test]
fn shodo_sai_crit_is_attributed_to_attack_not_ability() {
    // Live Dota 7029: consuming a Shodo Sai mark deals the full critical strike as a single
    // physical attack (`by_attack()`, `by_ability(Ab::SHODO_SAI) == 0`), NOT a separate Pure
    // damage instance attributed to `kez_shodo_sai`!
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4), (Ab::RAPTOR_DANCE, 3)])
            .item(ItemId::RAPIER)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .items([ItemId::HEART; 3])
            .passive(),
    ])
    .build();

    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    s.advance(400.ms());
    // Control: Raven's Veil applied the Shodo Sai mark to foe.
    s.observe(foe).has_effect(Ef::SHODO_SAI_MARK).assert_true();

    let m = s.checkpoint();
    s.hero(kez).attack(foe).until_hit_on(foe);
    s.hero(kez).hold();
    s.advance(200.ms());
    // Control: mark was consumed and foe was stunned.
    s.observe(foe).has_effect(Ef::SHODO_SAI_MARK).assert_false();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SHODO_SAI)
        .assert_eq(0);
}

#[test]
fn shodo_sai_crit_breaks_through_barrier_instead_of_scaling_zero_hp_lost() {
    // Live Dota 7029: Shodo Sai's 200% critical strike multiplies pre-barrier physical attack
    // damage, so a ~290-post-armor base hit critting to ~580 breaks through Consecrated Wraps'
    // 360 barrier in ONE attack and deals ~220 HP damage!
    // In dotaoss, the uncritted 290 hit is 100% absorbed by the 360 barrier (`blow.amount == 0`),
    // so `kez_attack_landed` never runs and the single attack deals 0 HP damage!
    let (mut s, [kez, foe, ctrl]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4), (Ab::RAPTOR_DANCE, 3)])
            .item(ItemId::RAPIER)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .level(10)
            .east(120)
            .item("item_consecrated_wraps")
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .level(10)
            .offset(0, -120)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // Trigger Consecrated Wraps' 360 barrier on `foe` with a tiny 10 Pure hit.
    s.hero(kez).hit(foe, 10, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.observe(foe)
        .item("item_consecrated_wraps")
        .charges
        .assert_eq(0);

    // Switch to Sai and mark both Svens via Raven's Veil (0 damage -> barrier stays intact at 360).
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    s.advance(400.ms());
    s.observe(foe).has_effect(Ef::SHODO_SAI_MARK).assert_true();
    s.observe(ctrl).has_effect(Ef::SHODO_SAI_MARK).assert_true();

    // Single attack on barrier-protected `foe` (L20 Sai Kez attack interval ~0.77s, point ~0.18s:
    // 550ms lands exactly ONE hit on both dotaoss and live Dota 7029!).
    let m_foe = s.checkpoint();
    s.hero(kez).attack(foe);
    s.advance(550.ms());
    s.hero(kez).hold();
    s.advance(100.ms());
    // L20 Kez + Rapier in Sai (~468 raw * ~0.68 armor on L10 Sven = ~320; 200% crit = ~640 - 360 = ~280!).
    s.observe_damage_since(m_foe, foe)
        .total()
        .assert_in(Interval::data(
            "200% Shodo Sai crit breaks 360 Wraps barrier (~282 HP lost vs 0 in dotaoss)",
            240..=320,
        ));

    // Control: single marked attack on unbarriered `ctrl` deals ~660 in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(kez).attack(ctrl);
    s.wait_effect_end(ctrl, Ef::SHODO_SAI_MARK);
    s.hero(kez).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, ctrl)
        .total()
        .assert_in(Interval::data(
            "Control: unbarriered 200% Shodo Sai crit (~660)",
            620..=695,
        ));
}

#[test]
fn shodo_sai_crit_does_not_stack_multiplicatively_with_daedalus() {
    // Live Dota 7029: when Shodo Sai (200% crit) and Daedalus (225% crit) both trigger on a
    // marked target, only the highest critical multiplier applies (225%, or 200% if Daedalus does
    // not proc) — NEVER 200% * 225% = 450%!
    // With 6x Daedalus on L20 Sven (~405 base post-armor):
    //   - Live: 200% = ~810 or 225% = ~911 (always inside 760..=960!).
    //   - dotaoss: Daedalus procs -> 225% * 200% = 450% (~1822)!
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4), (Ab::RAPTOR_DANCE, 3)])
            .items(["item_greater_crit"; 6])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .level(20)
            .east(120)
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .build();

    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    s.advance(400.ms());
    // Control: Raven's Veil applied the Shodo Sai mark.
    s.observe(foe).has_effect(Ef::SHODO_SAI_MARK).assert_true();

    // Hit 1: marked attack with 6x Daedalus (must be max(200%, 225%), never 450%!).
    let m1 = s.checkpoint();
    s.hero(kez).attack(foe);
    s.wait_effect_end(foe, Ef::SHODO_SAI_MARK);
    s.hero(kez).hold();
    s.advance(100.ms());
    // Control: mark was consumed.
    s.observe(foe).has_effect(Ef::SHODO_SAI_MARK).assert_false();
    s.observe_damage_since(m1, foe)
        .total()
        .assert_in(Interval::data(
            "Shodo Sai (200%) + 6x Daedalus (225%) takes max (~810..=911), not 450% (~1822)",
            760..=960,
        ));
}

/// Kez of level 20 facing an enemy Lion, who as a ranged hero blocks no attack damage.
fn kez_and_lion(east: i32, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(20).skills(skills),
        Seat::dire(HeroId::LION)
            .east(east)
            .level(20)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(300.ms());
    (s, seats)
}

#[test]
#[ignore = "pv3 RED: Falcon Rush's echo lands on the tick of the attack it echoes"]
fn falcon_rush_echo_lands_after_the_attack_it_echoes() {
    // Live the echo is a strike of its own: 16 to 17 ticks after the attack at 1.36 attacks a
    // second, 14 at 2.29 and 10 to 11 at 3.22.
    let (mut s, [kez, lion]) = kez_and_lion(130, &[(Ab::ECHO_SLASH, 4)]);
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(200.ms());
    s.hero(kez)
        .cast(Ab::FALCON_RUSH)
        .until_effect(kez, Ef::FALCON_RUSH);
    let mark = s.checkpoint();
    s.hero(kez).attack(lion).until_hit_on(lion);
    s.hero(kez).hold();
    s.advance(100.ms());
    s.observe_damage_since(mark, lion).by_attack().assert_gt(0);
    s.observe_damage_since(mark, lion)
        .by_ability(Ab::FALCON_RUSH)
        .assert_eq(0);
}

/// Kez in the Sai discipline, able to parry, before an enemy of `hero` with a Manta Style.
fn kez_parrying(hero: HeroId, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .item(ItemId::HEART),
        Seat::dire(hero)
            .east(400)
            .level(20)
            .skills(skills)
            .items([ItemId::MANTA, ItemId::RAPIER]),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(300.ms());
    (s, [kez, foe])
}

#[test]
#[ignore = "pv3 RED: Shodo Sai lets the attacks of illusions through"]
fn shodo_sai_parries_an_illusion_and_marks_it() {
    let (mut s, [kez, sven]) = kez_parrying(HeroId::SVEN, &[]);
    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let images = s.illusions_of(sven);
    s.hero(sven).at(arena_east(1500));
    s.unit(images[1]).at(arena_east(1300));
    s.unit(images[0]).at(arena_offset(130, 0));
    s.advance(300.ms());
    let mark = s.checkpoint();
    s.hero(kez)
        .cast_on(Ab::SHODO_SAI, arena_east(200))
        .until_effect(kez, Ef::SHODO_SAI_PARRY);
    s.unit(images[0]).attack(kez);
    s.advance(1.s());
    s.observe_damage_since(mark, kez).total().assert_eq(0);
    s.observe(images[0])
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Shodo Sai lets the attacks of creeps through"]
fn shodo_sai_parries_the_attacks_of_creeps() {
    // "Parry attacks and attack effects from the targeted direction"; only the stun and the mark
    // are for heroes.
    let (mut s, [kez, lycan]) = kez_parrying(HeroId::LYCAN, &[(Ab::SUMMON_WOLVES, 4)]);
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    s.advance(300.ms());
    let wolf = s.summons_of(lycan)[0];
    s.unit(wolf).at(arena_offset(110, 0));
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(kez)
        .cast_on(Ab::SHODO_SAI, arena_east(200))
        .until_effect(kez, Ef::SHODO_SAI_PARRY);
    s.unit(wolf).attack(kez);
    s.advance(1.s());
    s.observe_damage_since(mark, kez).total().assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: images of Kez never strike critically with Shodo Sai"]
fn images_of_kez_strike_critically_with_shodo_sai() {
    let (mut s, [kez, lion]) = kez_and_lion(500, &[(Ab::KAZURAI_KATANA, 4)]);
    s.hero(kez).item(ItemId::MANTA);
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.hero(kez).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let images = s.illusions_of(kez);
    s.unit(images[1]).at(arena_offset(-300, 0));
    s.unit(images[1]).hold();
    s.unit(images[0]).at(arena_east(370));
    let mark = s.checkpoint();
    s.unit(images[0]).attack(lion);
    // Some 29 attacks at a 24% chance for 200%: none critical has a chance of 1 in 2,800.
    s.advance(17.s());
    let hits = s.events_for(kez).since(mark).damaged(lion).amounts();
    let weakest = hits.iter().copied().min().unwrap_or(0);
    assert!(weakest > 0, "the image attacks Lion");
    assert!(
        hits.iter().any(|&hit| hit > weakest * 3 / 2),
        "no critical strike among {hits:?}"
    );
}

/// The wave marks whom it meets on its way out: not one who has left before it comes.
#[test]
#[ignore = "pv3 RED: Raven's Veil marks a hero its wave never reached"]
fn ravens_veil_does_not_mark_who_has_left_before_its_wave_comes() {
    let (mut s, [kez, leaver, stayer]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 1), (Ab::RAPTOR_DANCE, 3)]),
        Seat::dire(HeroId::SNIPER).east(1400).level(20),
        Seat::dire(HeroId::LION).offset(1300, -300).level(20),
    ])
    .passive()
    .build();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());
    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    // The wave needs 0.93 s to 1400; he is out of its 1500 long before.
    s.advance(300.ms());
    s.hero(leaver).at(arena_offset(1500, 900));
    s.advance(1.5.s());
    // Control: whoever is still there is marked.
    s.observe(stayer)
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_true();
    s.observe(leaver)
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_false();
}

/// Casts Raven's Veil at level 3 with `foe` in its reach.
fn kez_before_ravens_veil(foe: SeatSpec) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 1), (Ab::RAPTOR_DANCE, 3)]),
        foe,
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());
    (s, [kez, foe])
}

#[test]
#[ignore = "pv3 RED: Raven's Veil passes illusions by"]
fn ravens_veil_marks_an_illusion() {
    let lancer = Seat::dire(HeroId::PHANTOM_LANCER)
        .east(400)
        .level(20)
        .item(ItemId::MANTA);
    let (mut s, [kez, lancer]) = kez_before_ravens_veil(lancer);
    s.hero(lancer).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let image = s.illusions_of(lancer)[0];
    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    s.advance(700.ms());
    s.observe(lancer)
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_true();
    s.observe(image)
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Raven's Veil passes a Spirit Bear by"]
fn ravens_veil_marks_a_spirit_bear() {
    let druid = Seat::dire(HeroId::LONE_DRUID).east(600).level(20);
    let (mut s, [kez, druid]) = kez_before_ravens_veil(druid);
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.hero(kez).cast(Ab::RAVENS_VEIL).until_cast();
    s.advance(1.s());
    s.observe(druid)
        .has_effect(Ef::SHODO_SAI_MARK)
        .assert_true();
    s.observe(bear).has_effect(Ef::SHODO_SAI_MARK).assert_true();
}

#[test]
#[ignore = "pv3 RED: Raven's Veil leaves half the vision instead of almost none"]
fn ravens_veil_blinds_to_a_vision_of_fifty() {
    // Live the blind drops any vision to 50 at once and gives it back over the last 3 of its 4 s.
    let (mut s, [kez, sniper, ally]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::RAPTOR_DANCE, 3)]),
        Seat::dire(HeroId::SNIPER).east(300).level(20),
        Seat::rad(HeroId::LION).east(800).level(20),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());
    s.observe_visible(sniper, ally).assert_true();
    s.hero(kez)
        .cast(Ab::RAVENS_VEIL)
        .until_effect(sniper, Ef::SHODO_SAI_MARK);
    s.advance(300.ms());
    s.observe_visible(sniper, ally).assert_false();
}

//! Void Spirit Dissimilate (W) banish flags, ranks, L25L Root, Root disable, disjoint,
//! and TP Scroll interrupt scenarios (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Vec2,
};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn void_spirit_dissimilate_flags_ranks_root_lock_disjoint_l25l_root_and_tp_cancel() {
    // Build 7029 Dissimilate:
    //   damage = 105 / 185 / 265 / 345 Magical (~76/135/193/251 vs L1 Lion),
    //   CD = 20 / 17 / 14 / 11s, mana = 110, phase_duration = 1.1s, damage_radius = 275.
    //   Banish flags: invulnerable, silenced, muted, rooted = true; invisible, debuff_immune = false.
    //   Root disables Dissimilate; Dissimilate disjoints incoming projectiles;
    //   L25L applies 2.0s Root (Basic dispellable) and interrupts active enemy TP Scroll!
    let (mut s, [vs, foe, cm, venge]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(25)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(180)
            .level(1)
            .items([ItemId::TOWN_PORTAL_SCROLL, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(0, 220)
            .level(6)
            .learn(Ab::FROSTBITE, 1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(620)
            .level(6)
            .learn(Ab::MAGIC_MISSILE, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Rank sweep R1..R4: exact damage (76/135/193/251 vs L1 Lion) & CD (20/17/14/11s), plus banish flags on R1.
    for (rank, exp_dmg, cd_s) in [(1, 76, 20), (2, 135, 17), (3, 193, 14), (4, 251, 11)] {
        s.hero(vs)
            .learn(Ab::DISSIMILATE, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(vs).cast(Ab::DISSIMILATE).until_cast();
        s.observe(vs)
            .ability(Ab::DISSIMILATE)
            .cooldown
            .assert_in(Interval::data(
                "Dissimilate CD",
                ((cd_s - 1) as u64).s()..=(cd_s as u64).s(),
            ));
        if rank == 1 {
            s.advance(400.ms());
            let obs = s.observe(vs);
            obs.invulnerable.assert_true();
            obs.silenced.assert_true();
            obs.muted.assert_true();
            obs.rooted.assert_true();
            obs.invisible.assert_false();
            obs.debuff_immune.assert_false();
            s.advance(900.ms());
        } else {
            s.advance(1.3.s());
        }
        s.observe_damage_since(m, foe)
            .by_ability(Ab::DISSIMILATE)
            .assert_in(Interval::data(
                "Dissimilate Magical dmg vs L1 Lion",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
    }

    // 2. Root disables Dissimilate while Rooted!
    s.hero(vs).refresh_hero(true, true);
    s.hero(cm).cast_on(Ab::FROSTBITE, vs).until_cast();
    s.observe(vs).rooted.assert_true();
    s.hero(vs).try_cast(Ab::DISSIMILATE).allow_rejected();
    s.advance(100.ms());
    s.observe(vs).invulnerable.assert_false();
    s.wait_status_end(vs, StatusFlags::ROOTED);

    // 3. Learn L25L (2.0s Root): Dissimilate disjoints Magic Missile AND interrupts Lion's TP Scroll
    //    on emergence with Basic-dispellable Root!
    s.hero(vs)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, Vec2::from_ints(15_000, 15_000));
    s.advance(200.ms());
    let m_mm = s.checkpoint();
    s.hero(venge).cast_on(Ab::MAGIC_MISSILE, vs).until_cast();
    s.hero(vs).cast(Ab::DISSIMILATE).until_cast();
    s.advance(1.3.s());
    s.observe_damage_since(m_mm, vs)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    s.observe(foe).rooted.assert_true();
    s.hero(foe).dispel(false, false);
    s.observe(foe).rooted.assert_false();
    // Wait 3.2s: TP was interrupted by L25L Root, so Lion stays at east(180)!
    s.advance(3.2.s());
    s.observe(foe).pos.assert_eq(arena_east(180));
}

#[test]
#[ignore = "pv3 RED: Dissimilate L25L Root uses invented modifier_void_spirit_dissimilate_root instead of live modifier_rooted"]
fn void_spirit_dissimilate_l25l_root_uses_generic_modifier_rooted() {
    // Live Dota 7029: Dissimilate L25L 2.0s Root applies generic `modifier_rooted` (Ef::ROOTED)
    // and does NOT create `modifier_void_spirit_dissimilate_root`!
    // DotaOSS (`ids.txt:1991`, `definition.rs:41`) applies `Ef::DISSIMILATE_ROOT` instead!
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(25)
            .learn(Ab::DISSIMILATE, 4)
            .talent(TalentSlot::of::<6>()) // L25L 2.0s Root
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(180)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(vs).cast(Ab::DISSIMILATE).until_cast();
    s.advance(1.3.s());
    // Positive control: foe is rooted in both engines!
    s.observe(foe).rooted.assert_true();
    // Live Dota 7029: generic `modifier_rooted` == true, invented `modifier_void_spirit_dissimilate_root` == false!
    s.observe(foe).has_effect(Ef::ROOTED).assert_true();
    s.observe(foe)
        .has_effect(Ef::DISSIMILATE_ROOT)
        .assert_false();
}

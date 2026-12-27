//! Legacy non-VScript-exportable Queen of Pain tests preserved in full
//! (ally <25% HP Shadow Strike deny flag, Invisibility rune + fog Scream projectile redaction, Timeless Relic neutral).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, EventKind, HeroId, Inflictor, ItemId, RuneKind, StatusFlags,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::passive_arena;
use dotaoss_testkit::{ARENA_WEST, DurationExt, IntoItem, Seat, TestServer, arena_east};

#[test]
fn qop_legacy_shadow_strike_deny_scream_fog_redaction_and_timeless_relic() {
    // 1. Shadow Strike < 25% HP allows ally deny (30% cannot deny, 20% can deny).
    let (mut s, [qop, foe, foe2]) = passive_arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(15)
            .skills(&[(Ab::SHADOW_STRIKE, 4)]),
        Seat::dire(HeroId::PUDGE).east(400).level(25),
        Seat::dire(HeroId::SVEN).east(550).level(25),
    ]);
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, foe).until_hit();
    s.expect_effect(foe, Ef::QOP_SHADOW_STRIKE);
    s.hero(foe).set_pools(30, 100);
    assert!(s.view_of(foe2).seat_hero(foe).unwrap().deny().is_none());
    s.hero(foe).set_pools(20, 100);
    assert!(s.view_of(foe2).seat_hero(foe).unwrap().deny().is_some());

    // 2. Scream of Pain hits invisible enemy in fog without leaking projectile or Landed event to QoP.
    let (mut sf, [qf, ff]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(20)
            .learn(Ab::SCREAM_OF_PAIN, 4)
            .talent("special_bonus_unique_queen_of_pain_2"),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .with_fog()
    .day()
    .passive()
    .build();
    sf.grant_rune(ff, RuneKind::Invisibility);
    sf.wait_status(ff, StatusFlags::INVISIBLE);
    sf.hero(ff).at(arena_east(400));
    sf.advance(50.ms());
    assert!(!sf.can_see(qf, ff));
    let m = sf.checkpoint();
    let hp0 = sf.view(ff).hp;
    sf.hero(qf).cast(Ab::SCREAM_OF_PAIN).until_cast();
    assert!(sf.view_of(qf).projectiles.is_empty());
    sf.advance(0.8.s());
    assert!(hp0 - sf.view(ff).hp >= 250);
    let landed = |seat| {
        sf.events_for(seat).since(m).all().any(|ev| {
            matches!(
                ev.kind,
                EventKind::Landed {
                    inflictor: Inflictor::Ability(Ab::SCREAM_OF_PAIN),
                    ..
                }
            )
        })
    };
    assert!(!landed(qf) && landed(ff));

    // 3. Timeless Relic debuff amp extends Sonic Wave ticks to 15.
    let timeless = "item_enhancement_timeless".resolve_item();
    let (mut st, [qt, ft]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .learn(Ab::SONIC_WAVE, 3),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(25)
            .no_auto_attack(),
    ])
    .neutral_items(true)
    .seed(1)
    .build();
    st.hero(qt)
        .equip_neutral(4, ItemId(219), Some(timeless), false)
        .at(ARENA_WEST);
    st.hero(ft).at(arena_east(300));
    let count = st
        .measure(qt, |s| {
            s.hero(qt)
                .cast_on(Ab::SONIC_WAVE, arena_east(300))
                .until_cast();
            s.advance(2.5.s());
        })
        .damaged(ft)
        .by(Ab::SONIC_WAVE)
        .count();
    assert_eq!(count, 15);
}

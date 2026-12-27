//! What the client is told of Zeus beside live Dota 7.42a build 7029: view fields are not
//! `observe()` properties, so each expected value was read off live by script and is quoted.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Heavenly Jump forced view reports Crystal Clone instead of Heavenly Jump (live Dota 7029: modifier_zuus_heavenly_jump / AbilityId(211); dotaoss: AbilityId(185) CRYSTAL_CLONE)"]
fn heavenly_jump_forced_view_names_heavenly_jump() {
    let (mut s, [zeus, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(7).learn(Ab::HEAVENLY_JUMP, 4),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    // Control: standing Zeus has no forced motion.
    assert!(s.view(zeus).forced.is_none(), "standing");

    s.hero(zeus).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.advance(200.ms());
    let forced = s
        .view(zeus)
        .forced
        .expect("mid-hop Heavenly Jump sets forced motion");
    assert_eq!(forced.ability, Ab::HEAVENLY_JUMP);
    assert_eq!(
        forced.inflictor,
        Some(Inflictor::Ability(Ab::HEAVENLY_JUMP))
    );
}

#[test]
#[ignore = "pv3 RED: Heavenly Jump forced view height caps at Crystal Clone's 50 instead of KV hop_height 250 (live Dota 7029: peak dz=248.9; dotaoss: peak=49.77777)"]
fn heavenly_jump_forced_view_reaches_250_height() {
    let (mut s, [zeus, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(7).learn(Ab::HEAVENLY_JUMP, 4),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    assert!(s.view(zeus).forced.is_none(), "standing");

    s.hero(zeus).cast(Ab::HEAVENLY_JUMP).until_cast();
    let mut peak = Fixed::ZERO;
    for _ in 0..16 {
        if let Some(forced) = s.view(zeus).forced
            && forced.height > peak
        {
            peak = forced.height;
        }
        s.advance(34.ms());
    }
    assert!(
        peak >= Fixed::from_int(230) && peak <= Fixed::from_int(260),
        "live Dota 7029 peak dz=248.9 (KV hop_height=250), got peak={peak}"
    );
}

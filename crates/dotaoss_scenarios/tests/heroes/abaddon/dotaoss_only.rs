//! What the client is told of Abaddon beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the icon of Aphotic Shield counts what its barrier holds, which live Dota 7029 shows on the health bar alone: live tells no count (0), dotaoss 210"]
fn aphotic_shield_shows_no_count_beside_its_barrier() {
    let (mut s, [abaddon, sven]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(12)
            .learn(Ab::APHOTIC_SHIELD, 4),
        Seat::rad(HeroId::SVEN).east(300),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, sven)
        .until_cast();
    s.advance(200.ms());
    s.observe(sven).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    // Control: the barrier itself.
    assert_eq!(s.view(sven).barrier_remaining(Ef::APHOTIC_SHIELD), 210);
    assert_eq!(
        s.view(sven).effect(Ef::APHOTIC_SHIELD).unwrap().stacks,
        None
    );
}

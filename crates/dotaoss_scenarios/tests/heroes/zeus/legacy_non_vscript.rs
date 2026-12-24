//! Zeus checks that live cannot answer through `observe()`.

use super::*;

/// Dota 7.42a build 7029 (`npc_dota_zeus_cloud`): `BountyGoldMin` and `BountyGoldMax` are 125.
#[test]
fn nimbus_kill_grants_125_gold() {
    let (mut s, [z, axe]) = duel(
        me().level(12).scepter().east(-800),
        target_axe(200)
            .item("item_moon_shard")
            .item("item_moon_shard"),
    );
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(300)).until_cast();
    let cloud = s.summoned(z, Ab::NIMBUS, "npc_dota_zeus_cloud", 0);
    let before = s.player(axe).gold();
    let _ = s.hero(axe).attack(cloud);
    s.wait_for_death(cloud, 3.s());
    assert_eq!(s.player(axe).gold() - before, 125);
}

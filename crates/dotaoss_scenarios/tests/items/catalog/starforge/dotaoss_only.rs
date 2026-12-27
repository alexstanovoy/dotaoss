//! What the client is told about Starforge, read off live Dota 7.42a (build 7029) with
//! `GetEffectiveCastRange` and `FindAllModifiers`.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, ability};

#[test]
#[ignore = "pv3 RED: Starforge's told reach leaves out Aether Lens: live Dota 7029 reads 800 \
            (600 + 200), dotaoss reads 600"]
fn starforge_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_starforge")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_starforge").range().unwrap();
    assert_eq!(reach(&s), 600);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 800);
}

/// Starforge passive Frostfire applies its visible burn debuff (`modifier_item_starforge_frostfire_burn`,
/// whose tooltip renders both DPS and slow) and slows the victim; live's tooltip-less
/// `modifier_item_starforge_frostfire_slow` is an internal split helper.
#[test]
fn starforge_frostfire_applies_visible_burn_modifier_and_slows_victim() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .learn(ability("lion_voodoo"), 1)
            .item("item_starforge"),
        Seat::dire(HeroId::PUDGE).east(350).item("item_heart"),
    ])
    .passive()
    .build();
    let base_ms = s.view(foe).move_speed;
    s.hero(lion)
        .cast_on(ability("lion_voodoo"), foe)
        .until_cast();
    s.advance(2.3.s());
    let keys: Vec<&'static str> = s
        .view(foe)
        .effects
        .iter()
        .filter_map(|e| e.id.key())
        .collect();
    assert!(
        keys.contains(&"modifier_item_starforge_frostfire_burn"),
        "visible burn modifier must be present, got {keys:?}"
    );
    assert!(
        s.view(foe).move_speed < base_ms,
        "Frostfire must slow Pudge below {base_ms:?}, got {:?}",
        s.view(foe).move_speed
    );
}

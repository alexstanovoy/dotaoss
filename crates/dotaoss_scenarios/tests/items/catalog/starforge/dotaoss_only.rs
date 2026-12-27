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
    let reach = |s: &TestServer| s.view(lion).item("item_starforge").range();
    assert_eq!(reach(&s), 600);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 800);
}

#[test]
#[ignore = "pv3 RED: Starforge passive Frostfire omits its separate slow modifier: live Dota 7029 \
            applies both modifier_item_starforge_frostfire_slow and \
            modifier_item_starforge_frostfire_burn, dotaoss applies only the burn"]
fn starforge_frostfire_applies_both_slow_and_burn_modifiers() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .learn(ability("lion_voodoo"), 1)
            .item("item_starforge"),
        Seat::dire(HeroId::PUDGE).east(350).item("item_heart"),
    ])
    .passive()
    .build();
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
        "control: burn modifier is present, got {keys:?}"
    );
    assert!(
        keys.contains(&"modifier_item_starforge_frostfire_slow"),
        "expected modifier_item_starforge_frostfire_slow alongside burn, got {keys:?}"
    );
}

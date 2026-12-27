//! What the client is told about Silver Edge: the modifier name of its Break debuff and the stat
//! row of its Shadow Walk buff. Every value below was read off live Dota 7.42a (build 7029).

use dotaoss_core::{Laying, effect_def, effect_stat};
use dotaoss_proto::{EffectId as Ef, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
#[ignore = "pv3 RED: Silver Edge Break uses generic modifier_break instead of Dota's name (live 7029: modifier_silver_edge_debuff; dotaoss: modifier_break)"]
fn silver_edge_break_has_the_name_of_dota() {
    let (mut s, [am, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).item("item_silver_edge"),
        Seat::dire(HeroId::AXE).east(150).item("item_heart"),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(am).attack(axe).until_hit_on(axe);
    s.hero(am).stop();
    let told = s
        .view(axe)
        .effect_from(Inflictor::Item(item("item_silver_edge")))
        .and_then(|row| effect_def(row.id))
        .map(|def| def.key);
    assert_eq!(told, Some("modifier_silver_edge_debuff"));
}

#[test]
#[ignore = "pv3 RED: Silver Edge Shadow Walk buff has no stat row for its +18% move speed (live 7029: 1800 bp; dotaoss: None)"]
fn silver_edge_shadow_walk_has_a_stat_row_for_its_speed() {
    let row = effect_stat(
        Ef::SILVER_EDGE_INVIS,
        &Laying::unbonused(0).with_item(item("item_silver_edge"), 1, 0),
    );
    assert_eq!(row.map(|s| s.delta.move_speed_bp), Some(1800));
}

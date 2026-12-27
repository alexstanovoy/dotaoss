//! Tower-targeted Voodoo Mask spell lifesteal parity check (Dota 7.42a build 7029).
//!
//! Uses `s.tower(...)`, which the VScript exporter does not emit; live Dota 7029 was measured
//! directly (`pugna_nether_blast` dealing 208 damage to `dota_badguys_tower1_mid` heals Pugna
//! for 0 HP from `item_voodoo_mask`).

use dotaoss_proto::{AbilityId as Ab, HeroId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Live Dota 7029: Pugna with Voodoo Mask casting Nether Blast onto an enemy T1 tower heals 0 HP
/// from spell lifesteal (`steal_spell_life` must exclude structures/buildings).
#[test]
fn voodoo_mask_does_not_spell_lifesteal_off_buildings() {
    let (mut s, [pugna, _]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(18)
            .learn(Ab::NETHER_BLAST, 4)
            .item("item_voodoo_mask"),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .immortal_structures(false)
    .passive()
    .build();

    let tower = s.tower(pugna, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    // Place Pugna just outside tower 700u attack range? No, Nether Blast has 400 cast range + 400 radius,
    // so place Pugna at -650u and aim at -250u from tower (hits tower with 400u blast radius, outside tower attack if passive).
    let cast_pos = tpos + Vec2::from_ints(-250, -250);
    s.hero(pugna)
        .at(tpos + Vec2::from_ints(-500, -500))
        .set_vitals(Some(500), None);
    s.advance(100.ms());
    let hp_tower_before = s.unit_view(tower).hp;
    let hp_before = s.view(pugna).hp;
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, cast_pos)
        .until_cast();
    s.advance(1.1.s());
    // Control: Nether Blast damaged the tower (~200+ dmg).
    assert!(
        s.unit_view(tower).hp < hp_tower_before - 100,
        "Nether Blast must hit tower"
    );
    // Pugna L18 regen over 1.1s is ~3-4 HP; 3% of ~208 building damage would add +6 HP (>= 9 HP total).
    let gained = s.view(pugna).hp - hp_before;
    assert!(
        gained <= 5,
        "Voodoo Mask must not spell-lifesteal off buildings (gained {gained} HP over 1.1s)"
    );
}

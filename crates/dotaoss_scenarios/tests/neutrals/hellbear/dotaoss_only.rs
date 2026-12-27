//! What the client is told of the Hellbear (`npc_dota_neutral_polar_furbolg_champion`) beside
//! live Dota 7.42a (`build 7029`).

use dotaoss_core::{Laying, NeutralAbility, effect_stat};

use dotaoss_scenarios::helpers::spell_fx;

/// Live Dota 7029: Swiftness Aura gives +15 attack speed at rank 1 and Death Throe: Rush gives
/// +120 attack speed; `effect_stat` should report both rows for tooltips.
#[test]
#[ignore = "pv3 RED: neutral Swiftness Aura and Death Throe: Rush effects have no effect_stat rows (live +15 AS and +120 AS; dotaoss None)"]
fn hellbear_effects_have_stat_rows_for_attack_speed() {
    let aura_laying = Laying::unbonused(0).with_neutral(NeutralAbility::SwiftnessAura, 1);
    let aura = effect_stat(spell_fx(NeutralAbility::SwiftnessAura), &aura_laying);
    let rush_laying = Laying::unbonused(0).with_neutral(NeutralAbility::DeathThroeRush, 1);
    let rush = effect_stat(spell_fx(NeutralAbility::DeathThroeRush), &rush_laying);
    assert_eq!(aura.map(|s| s.delta.attack_speed), Some(15));
    assert_eq!(rush.map(|s| s.delta.attack_speed), Some(120));
}

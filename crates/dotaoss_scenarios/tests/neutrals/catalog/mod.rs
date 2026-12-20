//! Per-item Dota 7.42a (`build 7029`) oracle-verified parity suites for neutral artifacts and
//! enchantments (alphabetical by canonical slug).

mod ash_legion_shield;
mod balmhook;
mod brick;
mod ceremonial_robe;
mod chipped_vest;
mod conjurers_catalyst;
mod crippling_crossbow;
mod dandelion_amulet;
mod defiant_shell;
mod demonicon;
mod dezun_bloodrite;
mod divine_regalia;
mod dormant_curio;
mod enchanters_bauble;
mod enhancement_alert;
mod enhancement_audacious;
mod enhancement_brawny;
mod enhancement_crude;
mod enhancement_evolved;
mod enhancement_feverish;
mod enhancement_fleetfooted;
mod enhancement_greedy;
mod enhancement_hulking;
mod enhancement_keen_eyed;
mod enhancement_manic;
mod enhancement_mystical;
mod enhancement_nimble;
mod enhancement_quickened;
mod enhancement_timeless;
mod enhancement_titanic;
mod enhancement_tough;
mod enhancement_vampiric;
mod enhancement_vital;
mod fallen_sky;
mod flicker;
mod foragers_kit;
mod giants_ring;
mod gunpowder_gauntlets;
mod harmonizer;
mod heavy_blade;
mod helm_of_the_hivemind;
mod idol_of_screeauk;
mod imp_claw;
mod jidi_pollen_bag;
mod kobold_cup;
mod mana_draught;
mod metamorphic_mandible;
mod mind_breaker;
mod minotaur_horn;
mod partisans_brand;
mod pogo_stick;
mod polliwog_charm;
mod possessed_mask;
mod prophets_pendulum;
mod psychic_headband;
mod rattlecage;
mod red_ledger;
mod revenants_brooch;
mod riftshadow_prism;
mod safety_bubble;
mod seeds_of_serenity;
mod serrated_shiv;
mod spellslinger;
mod stonefeather_satchel;
mod stormcrafter;
mod vile_phial;
mod weighted_dice;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{arena_offset, fixed};

/// A TP Scroll destination far from both `ARENA_WEST` and the Radiant fountain, so a later TP to
/// the fountain takes no multi-TP penalty.
pub(crate) const FAR_TP: Vec2 = arena_offset(-6000, -4000);

/// In-test control of the mid-TP Scroll REDs: Phase Boots (`IMMEDIATE | IGNORE_CHANNEL`) ordered
/// `0.6s` into a TP Scroll channel to `FAR_TP` phase the hero at once (`+0.2s`) and the TP still
/// lands (`+3.4s`) in both engines (live Dota 7029: `phased == true`, landed). The hero then
/// stands at `ARENA_WEST` again with a fresh TP Scroll and refreshed cooldowns.
pub(crate) fn phase_boots_keep_tp_channel(s: &mut TestServer, hero: SeatHandle) {
    s.hero(hero)
        .item("item_phase_boots")
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(hero).use_item_on("item_tpscroll", FAR_TP);
    s.advance(0.6.s());
    s.hero(hero)
        .try_use_item("item_phase_boots")
        .allow_rejected();
    s.advance(0.2.s());
    s.observe(hero).phased.assert_true();
    s.advance(3.2.s());
    s.observe(hero).pos.assert_outside(ARENA_WEST, fixed!(1000));
    s.hero(hero)
        .at(ARENA_WEST)
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(0.1.s());
}

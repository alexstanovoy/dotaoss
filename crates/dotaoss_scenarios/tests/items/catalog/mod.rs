//! Per-item Dota 7.42a (`build 7029`) oracle-verified parity suites (alphabetical by canonical slug).

mod abyssal_blade;
mod aegis;
mod aeon_disk;
mod aether_lens;
mod aghanims_shard;
mod aghanims_shard_roshan;
mod ancient_janggo;
mod arcane_blink;
mod arcane_boots;
mod assault;
mod basher;
mod belt_of_strength;
mod berserkers_sabatons;
mod bfury;
mod black_king_bar;
mod blade_mail;
mod blade_of_alacrity;
mod blades_of_attack;
mod blight_stone;
mod blink;
mod blitz_knuckles;
mod bloodslinger;
mod bloodstone;
mod boots;
mod boots_of_bearing;
mod boots_of_elves;
mod bottle;
mod bracer;
mod branches;
mod broadsword;
mod caduceus;
mod chainmail;
mod chasm_stone;
mod cheese;
mod circlet;
mod clarity;
mod claymore;
mod consecrated_wraps;
mod crellas_crozier;
mod crimson_guard;
mod crown;
mod dagon;
mod dagon_2;
mod dagon_3;
mod dagon_4;
mod dagon_5;
mod demon_edge;
mod desolator;
mod devastator;
mod diffusal_blade;
mod disperser;
mod dragon_lance;
mod dust;
mod eagle;
mod echo_sabre;
mod enchanted_mango;
mod energy_booster;
mod ethereal_blade;
mod faerie_fire;
mod falcon_blade;
mod flask;
mod fluffy_hat;
mod foragers_health;
mod foragers_mana;
mod force_staff;
mod gauntlets;
mod gem;
mod ghost;
mod glimmer_cape;
mod gloves;
mod greater_famango;
mod grisgris;
mod guardian_greaves;
mod gungir;
mod hand_of_midas;
mod harpoon;
mod headdress;
mod heart;
mod heavens_halberd;
mod helm_of_iron_will;
mod helm_of_the_overlord;
mod holy_locket;
mod horn_of_battle_greater;
mod hurricane_pike;
mod hyperstone;
mod infused_raindrop;
mod invis_sword;
mod javelin;
mod kaya_and_sange;
mod lesser_crit;
mod lifesteal;
mod lotus_orb;
mod madstone_bundle;
mod maelstrom;
mod mage_slayer;
mod magic_stick;
mod magic_wand;
mod manta;
mod mantle;
mod mask_of_madness;
mod mekansm;
mod meteor_hammer;
mod mithril_hammer;
mod mjollnir;
mod monkey_king_bar;
mod mystic_staff;
mod null_talisman;
mod nullifier;
mod oblivion_staff;
mod octarine_core;
mod orb_of_corrosion;
mod orb_of_frost;
mod orb_of_venom;
mod orchid;
mod overwhelming_blink;
mod pavise;
mod pers;
mod phase_boots;
mod phylactery;
mod pipe;
mod platemail;
mod point_booster;
mod power_treads;
mod quarterstaff;
mod quelling_blade;
mod radiance;
mod reaver;
mod refresher;
mod refresher_shard;
mod relic;
mod ring_of_basilius;
mod ring_of_health;
mod ring_of_protection;
mod ring_of_regen;
mod ring_of_tarrasque;
mod ristuls_devotion;
mod robe;
mod rod_of_atos;
mod roshans_banner;
mod royale_with_cheese;
mod sange_and_yasha;
mod shadow_amulet;
mod shawl;
mod sheepstick;
mod silver_edge;
mod skadi;
mod skypiercer;
mod slippers;
mod smoke_of_deceit;
mod sobi_mask;
mod solar_crest;
mod soul_booster;
mod soul_ring;
mod specialists_array;
mod sphere;
mod spirit_vessel;
mod splintmail;
mod staff_of_wizardry;
mod starforge;
mod stout_shield;
mod swift_blink;
mod talisman_of_evasion;
mod tango;
mod tango_single;
mod tiara_of_selemene;
mod tranquil_boots;
mod travel_boots;
mod travel_boots_2;
mod ultimate_scepter;
mod ultimate_scepter_2;
mod vanguard;
mod veil_of_discord;
mod vitality_booster;
mod vladmir;
mod voodoo_mask;
mod ward_sentry;
mod wind_lace;
mod wind_waker;
mod witch_blade;
mod wizard_hat;
mod wraith_band;
mod yasha;
mod yasha_and_kaya;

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

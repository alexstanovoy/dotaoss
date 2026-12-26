//! Cross-entity N×M interaction engines: spell block/reflection, status resistance,
//! debuff immunity/dispels, death prevention/restoration, two-hero collisions, the damage
//! pipeline, forced motion, orders through control, channels and inventory.

mod damage_pipeline;
mod death_prevention_and_restoration;
mod debuff_immunity_and_dispels;
mod dotaoss_only;
mod forced_motion;
mod hero_vs_hero;
mod inventory_and_channels;
mod leaps_and_interrupts;
mod orders_through_control;
mod spell_block_and_reflection;
mod status_resistance;
mod summons_and_copies;
mod vision_and_aggro;

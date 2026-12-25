//! Game modes: Solo Mid, Ability Draft, Hero Demo, Cheats, Draft/Pick clocks, Pause & Leave.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

mod ability_draft;
mod ability_draft_clock;
mod captains_mode;
mod cheats;
mod draft_and_picks;
mod draft_parity;
mod hero_demo;
mod hero_demo_choices;
mod pause_and_leave;
mod solo_mid;

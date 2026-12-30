//! The Dota 2 7.42a bot API that Workshop packs call and the host did not define: unit facts, ability facts,
//! map queries, avoidance zones, callback registration and the Push/Queue forms of the movement orders.
//!
//! Each function answers what the audit's Dota runs answered (`tests.rs` names the observation behind every
//! expected value). What the host cannot know stays at the answer Dota gives for a unit with nothing of the
//! kind, and `API.md` lists it.

mod ability_facts;
pub(crate) mod avoidance;
pub(crate) mod callbacks;
mod map_queries;
mod qangle;
#[cfg(test)]
mod tests;
mod unit_actions;
mod unit_facts;

use super::context::ApiContext;
use crate::BindingError;
use crate::engine::Lua;

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    unit_actions::install(lua, context)?;
    unit_facts::install(lua, context)?;
    ability_facts::install(lua, context)?;
    map_queries::install(lua, context)?;
    avoidance::install(lua, context)?;
    qangle::install(lua)?;
    callbacks::install(lua, context)
}

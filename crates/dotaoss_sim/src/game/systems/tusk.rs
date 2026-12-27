//! Tusk (`npc_dota_hero_tusk`) abilities: Ice Shards, Snowball (+ Launch Snowball), Tag Team,
//! Drinking Buddies (Shard), Walrus Kick (Scepter), Walrus PUNCH!, and Bitter Chill (innate).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

use crate::engine::Entity;
use crate::game::World;

/// Collision radius of each semicircular Ice Shards barrier segment.
pub const ICE_SHARD_WALL_RADIUS: i32 = 48;

impl World {
    /// The critical strike Walrus PUNCH! is to give an attack that begins now: the one it was
    /// cast for, or a plain one it would go off with by itself. 0 if none. Pays nothing and rolls
    /// nothing.
    pub fn walrus_punch_due(
        &self,
        attacker: Entity,
        target: Entity,
        orb_ability: Option<Ab>,
    ) -> i32 {
        let Some(level) = self.walrus_punch_level(attacker, target) else {
            return 0;
        };
        match orb_ability {
            Some(Ab::WALRUS_PUNCH) => return self.walrus_punch_crit(attacker, level),
            Some(_) => return 0,
            None => {}
        }
        // A shot of Lil' Shredder leaves no room for it.
        if self.has_effect(attacker, Ef::SNAPFIRE_LIL_SHREDDER_BUFF) {
            return 0;
        }
        self.walrus_punch_autocast_ready(attacker)
            .filter(|&ability| !self.short_of_mana_for_cast(attacker, ability))
            .map_or(0, |_| self.walrus_punch_crit(attacker, level))
    }
}

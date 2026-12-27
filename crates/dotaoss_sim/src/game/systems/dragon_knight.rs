//! Dragon Knight (`npc_dota_hero_dragon_knight`):
//! - Q — Breathe Fire (`dragon_knight_breathe_fire`)
//! - W — Dragon Tail (`dragon_knight_dragon_tail`)
//! - E — Wyrm's Wrath (`dragon_knight_wyrms_wrath`)
//! - D (Shard) — Fireball (`dragon_knight_fireball`)
//! - Innate — Dragon Blood (`dragon_knight_dragon_blood`)
//! - R — Elder Dragon Form (`dragon_knight_elder_dragon_form`)

use dotaoss_proto::EffectId as Ef;

use crate::engine::Entity;
use crate::game::World;

impl World {
    /// Whether `u` is currently transformed by Elder Dragon Form.
    pub fn has_elder_dragon_form(&self, u: Entity) -> bool {
        self.modifiers.get(u).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::ELDER_DRAGON_FORM)
        })
    }
    /// Effective 0-based Elder Dragon Form level index (`0` = Green, `1` = Red, `2` = Blue,
    /// `3` = Black Dragon with Aghanim's Scepter): the one `u` took the form with for as long as it
    /// holds, whatever becomes of the Scepter, and the one a cast would take now otherwise.
    pub fn elder_dragon_form_level(&self, u: Entity) -> usize {
        let taken = self.modifiers.get(u).and_then(|worn| {
            let form = worn
                .active()
                .find(|held| held.effect_id() == Ef::ELDER_DRAGON_FORM)?;
            usize::try_from(self.modifiers.cached_radius(form)?).ok()
        });
        taken.unwrap_or_else(|| self.elder_dragon_form_rank(u))
    }
}

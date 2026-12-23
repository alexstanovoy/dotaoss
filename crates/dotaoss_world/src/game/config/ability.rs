//! What every hero's and courier's ability does at each moment of its life:
//! a hook table with one row to each of their entries of
//! [`dotaoss_core::ABILITIES`]. A neutral's ability is data its mechanics read
//! ([`World::cast_spell`](crate::game::World::cast_spell)).

use dotaoss_core::{ABILITY_COUNT, NeutralAbility};
use dotaoss_proto::{AbilityId, Target};

use crate::game::{Entity, World};

/// Post-cast cooldown adjustment returned by an ability cast (`None`: cast refused).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CooldownAdjust {
    None,
    Reduce(u32),
    Halve,
    Set(u32),
    Skip,
}

impl CooldownAdjust {
    pub const fn apply(self, cooldown: u32) -> Option<u32> {
        match self {
            Self::None => Some(cooldown),
            Self::Reduce(ticks) => Some(cooldown.saturating_sub(ticks)),
            Self::Halve => Some(cooldown / 2),
            Self::Set(ticks) => Some(ticks),
            Self::Skip => None,
        }
    }
}

/// Cast hook returning `None` if refused or `Some(adjust)` on success.
pub type CastHook = fn(&mut World, Entity, Target) -> Option<CooldownAdjust>;

/// Per-tick channel hook (`false`: breaks off).
pub type DuringHook = fn(&mut World, Entity, Target) -> bool;

/// What an ability does when it ends.
pub type EndHook = fn(&mut World, Entity, Target);

/// Wraps a plain boolean cast into `Option<CooldownAdjust>`.
#[inline]
pub(crate) fn plain(went: bool) -> Option<CooldownAdjust> {
    went.then_some(CooldownAdjust::None)
}

/// Which level of an ability its caster has learned, counted from zero,
/// clamped to the last rank, the Scepter's extra ranks included.
pub(crate) fn level_of(world: &World, caster: Entity, id: AbilityId) -> usize {
    let level = world.carried_level(caster, id);
    if level == 5
        && world.item_wave_c.reflecting
        && dotaoss_core::heroes::winter_wyvern::edda_can_upgrade(id)
    {
        return 4;
    }
    let book_cap = world
        .abilities
        .get(caster)
        .map_or(0, |book| book.max_level(id));
    // The Scepter's extra ranks sit above the book's last learnable rank.
    let cap = (book_cap + world.scepter_ability_levels(caster, id)).max(1);
    usize::from(level.clamp(1, cap) - 1)
}

/// Registers a unit- or point-targeted active ability hook (`fn(&mut World, Entity, usize, Target) -> bool`,
/// or `no_level:` for `fn(&mut World, Entity, Target) -> bool`). `blocked:` names what is left of the
/// cast when the target's spell block stops it (`fn(&mut World, Entity, usize, Target)`).
macro_rules! cast_targeted {
    ($id:expr, $method:ident) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: |world, caster, target| {
                    $crate::game::plain(world.$method(
                        caster,
                        $crate::game::level_of(world, caster, $id),
                        target,
                    ))
                },
                ..$crate::game::INERT
            },
        )
    };
    ($id:expr, $method:ident, blocked: $past_block:ident) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: |world, caster, target| {
                    $crate::game::plain(world.$method(
                        caster,
                        $crate::game::level_of(world, caster, $id),
                        target,
                    ))
                },
                on_blocked: |world, caster, target| {
                    let level = $crate::game::level_of(world, caster, $id);
                    world.$past_block(caster, level, target);
                },
                ..$crate::game::INERT
            },
        )
    };
    (no_level: $id:expr, $method:ident) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: |world, caster, target| $crate::game::plain(world.$method(caster, target)),
                ..$crate::game::INERT
            },
        )
    };
}

/// Registers a self/no-target/toggle active ability hook (`fn(&mut World, Entity, usize) -> bool`,
/// or `no_level:` for `fn(&mut World, Entity) -> bool`).
macro_rules! cast_self {
    ($id:expr, $method:ident) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: |world, caster, _| {
                    $crate::game::plain(
                        world.$method(caster, $crate::game::level_of(world, caster, $id)),
                    )
                },
                ..$crate::game::INERT
            },
        )
    };
    (no_level: $id:expr, $method:ident) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: |world, caster, _| $crate::game::plain(world.$method(caster)),
                ..$crate::game::INERT
            },
        )
    };
}

/// Registers an active ability hook returning `Option<CooldownAdjust>` directly
/// (`fn(&mut World, Entity, usize, Target) -> Option<CooldownAdjust>`, or `self:` for
/// `fn(&mut World, Entity, usize) -> Option<CooldownAdjust>`).
macro_rules! cast_adjust {
    ($id:expr, $method:ident) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: |world, caster, target| {
                    world.$method(caster, $crate::game::level_of(world, caster, $id), target)
                },
                ..$crate::game::INERT
            },
        )
    };
    (self: $id:expr, $method:ident) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: |world, caster, _| {
                    world.$method(caster, $crate::game::level_of(world, caster, $id))
                },
                ..$crate::game::INERT
            },
        )
    };
}

macro_rules! courier_cast {
    ($id:expr, $method:ident) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: |world, courier, _| $crate::game::plain(world.$method(courier)),
                ..$crate::game::INERT
            },
        )
    };
}

/// Registers a channeled ability hook (`on_cast`, `on_during`, `on_cancel`, `on_complete`).
macro_rules! cast_channeled {
    ($id:expr, $on_cast:expr, $on_during:expr, $on_end:expr) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: $on_cast,
                on_during: $on_during,
                on_cancel: $on_end,
                on_complete: $on_end,
                ..$crate::game::INERT
            },
        )
    };
    ($id:expr, $on_cast:expr, $on_during:expr, $on_cancel:expr, $on_complete:expr) => {
        (
            $id,
            $crate::game::AbilityHooks {
                on_cast: $on_cast,
                on_during: $on_during,
                on_cancel: $on_cancel,
                on_complete: $on_complete,
                ..$crate::game::INERT
            },
        )
    };
}

#[cfg(test)]
pub(crate) use {cast_adjust, cast_channeled, cast_self, cast_targeted};

/// What one ability does at each moment of its life.
#[derive(Clone, Copy)]
pub struct AbilityHooks {
    /// At the cast point. `None`: nothing happened and nothing is spent.
    pub on_cast: CastHook,
    /// Every tick it runs on. `false`: it breaks off.
    pub on_during: DuringHook,
    /// Broken off by an order, a stun, the caster falling, or its own
    /// `false`.
    pub on_cancel: EndHook,
    /// Run to the end of its duration.
    pub on_complete: EndHook,
    /// Caster-side effect that still runs when a target's spell block absorbs the cast.
    pub on_blocked: EndHook,
    /// When the cast-point windup begins (`ActionPhase::Before`).
    pub on_windup_start: EndHook,
    /// When a cast-point windup is cancelled or interrupted before the cast point completes.
    pub on_windup_cancel: EndHook,
}

/// Does nothing at all, so a row names only the moments that do something.
pub const INERT: AbilityHooks = AbilityHooks {
    on_cast: |_, _, _| None,
    on_during: |_, _, _| true,
    on_cancel: |_, _, _| {},
    on_complete: |_, _, _| {},
    on_blocked: |_, _, _| {},
    on_windup_start: |_, _, _| {},
    on_windup_cancel: |_, _, _| {},
};

/// The hooks of every hero's and courier's ability, each by its id.
const HOOKS: &[(AbilityId, AbilityHooks)] = &[
    cast_targeted!(AbilityId::MEAT_HOOK, cast_hook),
    cast_self!(AbilityId::ROT, toggle_rot),
    // An innate.
    (AbilityId::FLESH_HEAP, INERT),
    (
        AbilityId::DISMEMBER,
        AbilityHooks {
            on_cast: World::dismember_takes_hold,
            on_during: World::dismember_holds,
            on_cancel: World::dismember_lets_go,
            on_complete: World::dismember_lets_go,
            ..INERT
        },
    ),
    cast_self!(AbilityId::MEAT_SHIELD, cast_meat_shield),
    (
        AbilityId::CAPTURE,
        AbilityHooks {
            on_cast: |world, caster, target| plain(world.capture_begins(caster, target)),
            on_during: World::capture_goes_on,
            on_cancel: World::capture_breaks_off,
            on_complete: World::capture_completes,
            ..INERT
        },
    ),
    (
        AbilityId::LAMP_USE,
        AbilityHooks {
            on_cast: |world, caster, target| plain(world.lamp_begins(caster, target)),
            on_during: World::lamp_goes_on,
            on_complete: World::lamp_completes,
            ..INERT
        },
    ),
    (
        AbilityId::TWIN_GATE_WARP,
        AbilityHooks {
            on_cast: |world, caster, target| plain(world.warp_begins(caster, target)),
            on_during: World::warp_goes_on,
            on_cancel: World::warp_breaks_off,
            on_complete: World::warp_completes,
            ..INERT
        },
    ),
    courier_cast!(AbilityId::BURST, courier_burst),
    courier_cast!(AbilityId::RETURN_ITEMS, courier_return_items),
    courier_cast!(AbilityId::TAKE_STASH, courier_take_stash),
    courier_cast!(AbilityId::DELIVER, courier_deliver),
    courier_cast!(AbilityId::SHIELD, courier_shield),
    (
        AbilityId::RAZE_NEAR,
        AbilityHooks {
            on_cast: |world, caster, _| {
                world
                    .cast_raze_hits(caster, level_of(world, caster, AbilityId::RAZE_NEAR), 0)
                    .map(CooldownAdjust::Reduce)
            },
            ..INERT
        },
    ),
    (
        AbilityId::RAZE_MID,
        AbilityHooks {
            on_cast: |world, caster, _| {
                world
                    .cast_raze_hits(caster, level_of(world, caster, AbilityId::RAZE_MID), 1)
                    .map(CooldownAdjust::Reduce)
            },
            ..INERT
        },
    ),
    (
        AbilityId::RAZE_FAR,
        AbilityHooks {
            on_cast: |world, caster, _| {
                world
                    .cast_raze_hits(caster, level_of(world, caster, AbilityId::RAZE_FAR), 2)
                    .map(CooldownAdjust::Reduce)
            },
            ..INERT
        },
    ),
    (
        AbilityId::REQUIEM,
        AbilityHooks {
            on_cast: |world, caster, _| {
                let level = level_of(world, caster, AbilityId::REQUIEM).min(2);
                plain(world.cast_requiem(caster, level))
            },
            ..INERT
        },
    ),
    // Passives.
    (AbilityId::NECROMASTERY, INERT),
    (AbilityId::PRESENCE, INERT),
    cast_self!(AbilityId::FEAST_OF_SOULS, cast_feast),
    // Retired: Throw Grenade.
    (AbilityId(16), INERT),
    cast_targeted!(AbilityId::STORM_BOLT, cast_storm_bolt),
    (AbilityId::GREAT_CLEAVE, INERT),
    (
        AbilityId::WARCRY,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_warcry(caster, level_of(world, caster, AbilityId::WARCRY)))
            },
            ..INERT
        },
    ),
    (
        AbilityId::GODS_STRENGTH,
        AbilityHooks {
            on_cast: |world, caster, _| {
                let level = level_of(world, caster, AbilityId::GODS_STRENGTH).min(2);
                plain(world.cast_gods_strength(caster, level))
            },
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::WRATH_OF_GOD, INERT),
    (
        AbilityId::EARTH_SPIKE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_earth_spike(
                    caster,
                    level_of(world, caster, AbilityId::EARTH_SPIKE),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::HEX,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_hex(caster, level_of(world, caster, AbilityId::HEX), target))
            },
            ..INERT
        },
    ),
    (
        AbilityId::MANA_DRAIN,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_mana_drain(
                    caster,
                    level_of(world, caster, AbilityId::MANA_DRAIN),
                    target,
                ))
            },
            on_during: World::mana_drain_holds,
            on_cancel: World::mana_drain_ends,
            on_complete: World::mana_drain_ends,
            ..INERT
        },
    ),
    (
        AbilityId::FINGER_OF_DEATH,
        AbilityHooks {
            on_cast: |world, caster, target| {
                let level = level_of(world, caster, AbilityId::FINGER_OF_DEATH).min(2);
                plain(world.cast_finger_of_death(caster, level, target))
            },
            on_blocked: World::on_blocked_finger_of_death,
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::TO_HELL_AND_BACK, INERT),
    (
        AbilityId::SHADOW_STRIKE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_shadow_strike(
                    caster,
                    level_of(world, caster, AbilityId::SHADOW_STRIKE),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::QOP_BLINK,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_qop_blink(
                    caster,
                    level_of(world, caster, AbilityId::QOP_BLINK),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::SCREAM_OF_PAIN,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_scream_of_pain(
                    caster,
                    level_of(world, caster, AbilityId::SCREAM_OF_PAIN),
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::SONIC_WAVE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                let level = level_of(world, caster, AbilityId::SONIC_WAVE).min(2);
                plain(world.cast_sonic_wave(caster, level, target))
            },
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::SUCCUBUS, INERT),
    (
        AbilityId::BERSERKERS_CALL,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_berserkers_call(
                    caster,
                    level_of(world, caster, AbilityId::BERSERKERS_CALL),
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::BATTLE_HUNGER,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_battle_hunger(
                    caster,
                    level_of(world, caster, AbilityId::BATTLE_HUNGER),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (AbilityId::COUNTER_HELIX, INERT),
    (
        AbilityId::CULLING_BLADE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                let level = level_of(world, caster, AbilityId::CULLING_BLADE).min(2);
                world.cast_culling_blade(caster, level, target)
            },
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::ONE_MAN_ARMY, INERT),
    (
        AbilityId::PARALYZING_CASK,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_paralyzing_cask(
                    caster,
                    level_of(world, caster, AbilityId::PARALYZING_CASK),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::VOODOO_RESTORATION,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.toggle_voodoo_restoration(
                    caster,
                    level_of(world, caster, AbilityId::VOODOO_RESTORATION),
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::MALEDICT,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_maledict(
                    caster,
                    level_of(world, caster, AbilityId::MALEDICT),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::VOODOO_SWITCHEROO,
        AbilityHooks {
            on_cast: |world, caster, _| plain(world.cast_voodoo_switcheroo(caster)),
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::GRIS_GRIS, INERT),
    (
        AbilityId::DEATH_WARD,
        AbilityHooks {
            on_cast: World::death_ward_begins,
            on_during: World::death_ward_holds,
            on_cancel: World::death_ward_ends,
            on_complete: World::death_ward_ends,
            ..INERT
        },
    ),
    (
        AbilityId::FISSURE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_fissure(
                    caster,
                    level_of(world, caster, AbilityId::FISSURE),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::ENCHANT_TOTEM,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_enchant_totem(
                    caster,
                    level_of(world, caster, AbilityId::ENCHANT_TOTEM),
                    target,
                ))
            },
            ..INERT
        },
    ),
    // Passive.
    (AbilityId::AFTERSHOCK, INERT),
    (
        AbilityId::ECHO_SLAM,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_echo_slam(caster, level_of(world, caster, AbilityId::ECHO_SLAM)))
            },
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::SLUGGER, INERT),
    (
        AbilityId::DEATH_PULSE,
        AbilityHooks {
            on_cast: |world, caster, _| {
                let origin = world.alive(caster).then(|| world.pos(caster)).flatten()?;
                plain(world.emit_death_pulse(
                    caster,
                    level_of(world, caster, AbilityId::DEATH_PULSE),
                    origin,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::GHOST_SHROUD,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(
                    world.cast_ghost_shroud(
                        caster,
                        level_of(world, caster, AbilityId::GHOST_SHROUD),
                    ),
                )
            },
            ..INERT
        },
    ),
    (AbilityId::HEARTSTOPPER_AURA, INERT),
    (
        AbilityId::DEATH_SEEKER,
        AbilityHooks {
            on_cast: |world, caster, target| plain(world.cast_death_seeker(caster, target)),
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::SADIST, INERT),
    (
        AbilityId::REAPERS_SCYTHE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                let level = level_of(world, caster, AbilityId::REAPERS_SCYTHE).min(2);
                plain(world.cast_reapers_scythe(caster, level, target))
            },
            ..INERT
        },
    ),
    (
        AbilityId::SHRAPNEL,
        AbilityHooks {
            on_cast: |world, caster, target| {
                world.cast_shrapnel(caster, level_of(world, caster, AbilityId::SHRAPNEL), target)
            },
            ..INERT
        },
    ),
    (AbilityId::HEADSHOT, INERT),
    (
        AbilityId::TAKE_AIM,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_take_aim(caster, level_of(world, caster, AbilityId::TAKE_AIM)))
            },
            ..INERT
        },
    ),
    (
        AbilityId::CONCUSSIVE_GRENADE,
        AbilityHooks {
            on_cast: |world, caster, target| plain(world.cast_concussive_grenade(caster, target)),
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::KEEN_SCOPE, INERT),
    (
        AbilityId::ASSASSINATE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_assassinate(
                    caster,
                    level_of(world, caster, AbilityId::ASSASSINATE),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::GUSH,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_gush(caster, level_of(world, caster, AbilityId::GUSH), target))
            },
            ..INERT
        },
    ),
    (
        AbilityId::KRAKEN_SHELL,
        AbilityHooks {
            on_cast: |world, caster, _| plain(world.cast_kraken_shell(caster)),
            ..INERT
        },
    ),
    (
        AbilityId::ANCHOR_SMASH,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(
                    world.cast_anchor_smash(
                        caster,
                        level_of(world, caster, AbilityId::ANCHOR_SMASH),
                    ),
                )
            },
            ..INERT
        },
    ),
    (
        AbilityId::DEAD_IN_THE_WATER,
        AbilityHooks {
            on_cast: |world, caster, target| plain(world.cast_dead_in_the_water(caster, target)),
            ..INERT
        },
    ),
    (
        AbilityId::RAVAGE,
        AbilityHooks {
            on_cast: |world, caster, _| {
                let level = level_of(world, caster, AbilityId::RAVAGE).min(2);
                plain(world.cast_ravage(caster, level))
            },
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::LEVIATHANS_CATCH, INERT),
    (
        AbilityId::POISON_ATTACK,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_poison_attack(
                    caster,
                    level_of(world, caster, AbilityId::POISON_ATTACK),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::NETHERTOXIN,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_nethertoxin(
                    caster,
                    level_of(world, caster, AbilityId::NETHERTOXIN),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (AbilityId::CORROSIVE_SKIN, INERT),
    (
        AbilityId::NOSE_DIVE,
        AbilityHooks {
            on_cast: |world, caster, target| plain(world.cast_nose_dive(caster, target)),
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::PREDATOR, INERT),
    (
        AbilityId::VIPER_STRIKE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                let level = level_of(world, caster, AbilityId::VIPER_STRIKE).min(2);
                plain(world.cast_viper_strike(caster, level, target))
            },
            ..INERT
        },
    ),
    cast_adjust!(AbilityId::CRYPT_SWARM, cast_crypt_swarm),
    cast_targeted!(AbilityId::SILENCE, cast_silence),
    cast_adjust!(AbilityId::SPIRIT_SIPHON, cast_spirit_siphon),
    // Innate.
    (AbilityId::WITCHCRAFT, INERT),
    (
        AbilityId::EXORCISM,
        AbilityHooks {
            on_cast: |world, caster, _| {
                let level = level_of(world, caster, AbilityId::EXORCISM).min(2);
                plain(world.cast_exorcism(caster, level))
            },
            ..INERT
        },
    ),
    (
        AbilityId::SMOKE_SCREEN,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_smoke_screen(
                    caster,
                    level_of(world, caster, AbilityId::SMOKE_SCREEN),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::BLINK_STRIKE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_blink_strike(
                    caster,
                    level_of(world, caster, AbilityId::BLINK_STRIKE),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::TRICKS_OF_THE_TRADE,
        AbilityHooks {
            on_cast: World::tricks_begins,
            on_during: World::tricks_during,
            on_cancel: World::tricks_ends,
            on_complete: World::tricks_ends,
            ..INERT
        },
    ),
    // Innate and passive ultimate.
    (AbilityId::RIKI_INNATE_BACKSTAB, INERT),
    (AbilityId::CLOAK_AND_DAGGER, INERT),
    (
        AbilityId::DARK_PACT,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_dark_pact(caster, level_of(world, caster, AbilityId::DARK_PACT)))
            },
            ..INERT
        },
    ),
    (
        AbilityId::POUNCE,
        AbilityHooks {
            on_cast: |world, caster, _| {
                world.cast_pounce(caster, level_of(world, caster, AbilityId::POUNCE))
            },
            ..INERT
        },
    ),
    (
        AbilityId::SALTWATER_SHIV,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_saltwater_shiv(
                    caster,
                    level_of(world, caster, AbilityId::SALTWATER_SHIV),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::DEPTH_SHROUD,
        AbilityHooks {
            on_cast: |world, caster, target| plain(world.cast_depth_shroud(caster, target)),
            ..INERT
        },
    ),
    // Innate.
    (AbilityId::ESSENCE_SHIFT, INERT),
    (
        AbilityId::SHADOW_DANCE,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(
                    world.cast_shadow_dance(
                        caster,
                        level_of(world, caster, AbilityId::SHADOW_DANCE),
                    ),
                )
            },
            ..INERT
        },
    ),
    (
        AbilityId::ROCKET_BARRAGE,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_rocket_barrage(
                    caster,
                    level_of(world, caster, AbilityId::ROCKET_BARRAGE),
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::HOMING_MISSILE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_homing_missile(
                    caster,
                    level_of(world, caster, AbilityId::HOMING_MISSILE),
                    target,
                ))
            },
            ..INERT
        },
    ),
    (
        AbilityId::FLAK_CANNON,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(
                    world.cast_flak_cannon(caster, level_of(world, caster, AbilityId::FLAK_CANNON)),
                )
            },
            ..INERT
        },
    ),
    // Innate & Scepter passive.
    (AbilityId::AFTERBURNER, INERT),
    (AbilityId::SIDE_GUNNER, INERT),
    (
        AbilityId::CALL_DOWN,
        AbilityHooks {
            on_cast: |world, caster, target| {
                let level = level_of(world, caster, AbilityId::CALL_DOWN).min(2);
                plain(world.cast_call_down(caster, level, target))
            },
            ..INERT
        },
    ),
    (
        AbilityId::PLASMA_FIELD,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(
                    world.cast_plasma_field(
                        caster,
                        level_of(world, caster, AbilityId::PLASMA_FIELD),
                    ),
                )
            },
            ..INERT
        },
    ),
    (
        AbilityId::STATIC_LINK,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_static_link(
                    caster,
                    level_of(world, caster, AbilityId::STATIC_LINK),
                    target,
                ))
            },
            ..INERT
        },
    ),
    // Passives.
    (AbilityId::STORM_SURGE, INERT),
    (AbilityId::UNSTABLE_CURRENT, INERT),
    (
        AbilityId::EYE_OF_THE_STORM,
        AbilityHooks {
            on_cast: |world, caster, _| {
                let level = level_of(world, caster, AbilityId::EYE_OF_THE_STORM).min(2);
                plain(world.cast_eye_of_the_storm(caster, level))
            },
            ..INERT
        },
    ),
    cast_targeted!(AbilityId::CRYSTAL_NOVA, cast_crystal_nova),
    cast_targeted!(AbilityId::FROSTBITE, cast_frostbite),
    (AbilityId::BRILLIANCE_AURA, INERT),
    cast_targeted!(no_level: AbilityId::CRYSTAL_CLONE, cast_crystal_clone),
    (AbilityId::GLACIAL_GUARD, INERT),
    cast_channeled!(
        AbilityId::FREEZING_FIELD,
        World::freezing_field_begins,
        |world, caster, _| world.alive(caster) && world.has_freezing_field(caster),
        World::freezing_field_ends
    ),
    cast_self!(no_level: AbilityId::FREEZING_FIELD_STOP, cast_freezing_field_stop),
    cast_targeted!(AbilityId::ARCANE_BOLT, cast_arcane_bolt),
    cast_self!(AbilityId::CONCUSSIVE_SHOT, cast_concussive_shot),
    cast_targeted!(AbilityId::ANCIENT_SEAL, cast_ancient_seal),
    cast_targeted!(AbilityId::MYSTIC_FLARE, cast_mystic_flare),
    cast_targeted!(AbilityId::LUCENT_BEAM, cast_lucent_beam),
    cast_self!(AbilityId::LUNAR_ORBIT, cast_lunar_orbit),
    cast_targeted!(AbilityId::ECLIPSE, cast_eclipse),
    cast_targeted!(AbilityId::WRAITHFIRE_BLAST, cast_wraithfire_blast),
    cast_self!(AbilityId::BONE_GUARD, cast_bone_guard),
    cast_targeted!(AbilityId::REINCARNATION, cast_reincarnation),
    cast_self!(AbilityId::BLADE_FURY, cast_blade_fury),
    cast_targeted!(AbilityId::HEALING_WARD, cast_healing_ward),
    (
        AbilityId::OMNISLASH,
        AbilityHooks {
            on_cast: World::on_cast_omnislash,
            on_blocked: World::on_blocked_omnislash,
            ..INERT
        },
    ),
    cast_targeted!(
        AbilityId::ARC_LIGHTNING,
        cast_arc_lightning,
        blocked: bounce_blocked_arc_lightning
    ),
    cast_targeted!(AbilityId::LIGHTNING_BOLT, cast_lightning_bolt),
    cast_adjust!(self: AbilityId::HEAVENLY_JUMP, cast_heavenly_jump),
    cast_targeted!(AbilityId::NIMBUS, cast_nimbus),
    cast_self!(AbilityId::LIGHTNING_HANDS, toggle_lightning_hands),
    cast_self!(AbilityId::THUNDERGODS_WRATH, cast_thundergods_wrath),
    cast_targeted!(AbilityId::FROST_BLAST, cast_frost_blast),
    cast_adjust!(AbilityId::FROST_SHIELD, cast_frost_shield),
    cast_channeled!(
        AbilityId::SINISTER_GAZE,
        World::sinister_gaze_begins,
        World::sinister_gaze_holds,
        World::sinister_gaze_ends
    ),
    cast_targeted!(AbilityId::ICE_SPIRE, cast_ice_spire),
    cast_adjust!(AbilityId::DEATH_CHARGE, cast_death_charge),
    cast_targeted!(AbilityId::CHAIN_FROST, cast_chain_frost),
    cast_targeted!(AbilityId::ANTIMAGE_BLINK, cast_antimage_blink),
    cast_self!(AbilityId::COUNTERSPELL, cast_counterspell),
    cast_targeted!(AbilityId::MANA_VOID, cast_mana_void),
    cast_targeted!(AbilityId::STIFLING_DAGGER, cast_stifling_dagger),
    cast_adjust!(AbilityId::PHANTOM_STRIKE, cast_phantom_strike),
    cast_self!(AbilityId::BLUR, cast_blur),
    cast_self!(AbilityId::FAN_OF_KNIVES, cast_fan_of_knives),
    cast_targeted!(AbilityId::ETHER_SHOCK, cast_ether_shock),
    cast_targeted!(AbilityId::SHADOW_SHAMAN_VOODOO, cast_shadow_shaman_voodoo),
    cast_channeled!(
        AbilityId::SHACKLES,
        World::shackles_begins,
        World::shackles_during,
        World::shackles_ends
    ),
    cast_targeted!(no_level: AbilityId::URNACONDA, cast_urnaconda),
    cast_targeted!(AbilityId::MASS_SERPENT_WARD, cast_mass_serpent_ward),
    cast_targeted!(AbilityId::MARS_SPEAR, cast_mars_spear),
    cast_targeted!(AbilityId::GODS_REBUKE, cast_gods_rebuke),
    cast_targeted!(AbilityId::BULWARK, toggle_bulwark),
    cast_targeted!(AbilityId::ARENA_OF_BLOOD, cast_arena_of_blood),
    cast_self!(AbilityId::OVERWHELMING_ODDS, cast_overwhelming_odds),
    cast_targeted!(AbilityId::PRESS_THE_ATTACK, cast_press_the_attack),
    cast_targeted!(AbilityId::DUEL, cast_duel),
    cast_adjust!(self: AbilityId::EARTHSHOCK, cast_earthshock),
    cast_self!(AbilityId::OVERPOWER, cast_overpower),
    cast_self!(AbilityId::URSA_ENRAGE, cast_ursa_enrage),
    cast_adjust!(AbilityId::CHARGE_OF_DARKNESS, cast_charge_of_darkness),
    cast_self!(AbilityId::BULLDOZE, cast_bulldoze),
    cast_targeted!(AbilityId::PLANAR_POCKET, cast_planar_pocket),
    cast_targeted!(AbilityId::NETHER_STRIKE, cast_nether_strike),
    cast_targeted!(AbilityId::POISON_TOUCH, cast_poison_touch, blocked: poison_touch_past_block),
    cast_targeted!(AbilityId::SHALLOW_GRAVE, cast_shallow_grave),
    cast_adjust!(AbilityId::SHADOW_WAVE, cast_shadow_wave),
    cast_self!(no_level: AbilityId::THROUGH_THE_REALM, cast_through_the_realm),
    cast_targeted!(AbilityId::NOTHL_PROJECTION, cast_nothl_projection),
    cast_self!(no_level: AbilityId::NOTHL_PROJECTION_END, cast_nothl_projection_end),
    cast_targeted!(AbilityId::BREATHE_FIRE, cast_breathe_fire),
    cast_targeted!(AbilityId::DRAGON_TAIL, cast_dragon_tail),
    cast_targeted!(AbilityId::FIREBALL, cast_fireball),
    cast_self!(AbilityId::ELDER_DRAGON_FORM, cast_elder_dragon_form),
    cast_targeted!(AbilityId::DECAY, cast_decay),
    cast_targeted!(AbilityId::SOUL_RIP, cast_soul_rip),
    cast_targeted!(AbilityId::TOMBSTONE, cast_tombstone),
    cast_targeted!(AbilityId::UNDYING_BITE, cast_undying_bite),
    cast_self!(AbilityId::FLESH_GOLEM, cast_flesh_golem),
    cast_targeted!(AbilityId::VOID, cast_void, blocked: void_past_block),
    cast_self!(AbilityId::CRIPPLING_FEAR, cast_crippling_fear),
    cast_targeted!(AbilityId::MIDNIGHT_FEAST, cast_midnight_feast),
    (AbilityId::HUNTER_IN_THE_NIGHT, INERT),
    cast_self!(AbilityId::DARK_ASCENSION, cast_dark_ascension),
    cast_targeted!(AbilityId::FATAL_BONDS, cast_fatal_bonds),
    cast_targeted!(AbilityId::SHADOW_WORD, cast_shadow_word),
    cast_channeled!(
        AbilityId::UPHEAVAL,
        World::upheaval_begins,
        World::upheaval_holds,
        World::upheaval_ends
    ),
    (AbilityId::ELDRITCH_SUMMONING, INERT),
    cast_targeted!(AbilityId::CHAOTIC_OFFERING, cast_chaotic_offering),
    cast_targeted!(AbilityId::CHAOS_BOLT, cast_chaos_bolt),
    cast_targeted!(AbilityId::REALITY_RIFT, cast_reality_rift),
    cast_targeted!(AbilityId::ARMAGEDDON, cast_armageddon),
    cast_self!(AbilityId::PHANTASM, cast_phantasm),
    cast_self!(no_level: AbilityId::ARMAGEDDON_END, cast_armageddon_end),
    cast_targeted!(AbilityId::FIREBLAST, cast_fireblast),
    cast_targeted!(AbilityId::IGNITE, cast_ignite),
    cast_targeted!(AbilityId::BLOODLUST, cast_bloodlust),
    cast_targeted!(no_level: AbilityId::UNREFINED_FIREBLAST, cast_unrefined_fireblast),
    cast_targeted!(no_level: AbilityId::FIRE_SHIELD, cast_fire_shield),
    cast_targeted!(AbilityId::VENOMOUS_GALE, cast_venomous_gale),
    cast_targeted!(AbilityId::SNAKEBITE, cast_snakebite),
    cast_targeted!(AbilityId::PLAGUE_WARD, cast_plague_ward),
    cast_targeted!(AbilityId::NOXIOUS_PLAGUE, cast_noxious_plague),
    cast_targeted!(AbilityId::SHURIKEN_TOSS, cast_shuriken_toss),
    cast_targeted!(AbilityId::JINADA, cast_jinada),
    cast_self!(AbilityId::SHADOW_WALK, cast_shadow_walk),
    cast_targeted!(no_level: AbilityId::FRIENDLY_SHADOW, cast_friendly_shadow),
    cast_targeted!(AbilityId::TRACK, cast_track),
    cast_targeted!(AbilityId::MIST_COIL, cast_mist_coil),
    cast_adjust!(AbilityId::APHOTIC_SHIELD, cast_aphotic_shield),
    cast_self!(AbilityId::BORROWED_TIME, cast_borrowed_time),
    cast_targeted!(AbilityId::FROST_ARROWS, cast_frost_arrows),
    cast_targeted!(AbilityId::GUST, cast_gust),
    cast_channeled!(
        AbilityId::MULTISHOT,
        World::multishot_begins,
        World::multishot_during,
        World::multishot_ends
    ),
    cast_self!(no_level: AbilityId::GLACIER, cast_glacier),
    cast_targeted!(AbilityId::DRAGON_SLAVE, cast_dragon_slave),
    cast_targeted!(AbilityId::LIGHT_STRIKE_ARRAY, cast_light_strike_array),
    cast_self!(AbilityId::FLAME_CLOAK, cast_flame_cloak),
    cast_targeted!(AbilityId::LAGUNA_BLADE, cast_laguna_blade),
    cast_targeted!(AbilityId::PURIFICATION, cast_purification),
    cast_targeted!(AbilityId::REPEL, cast_repel),
    cast_adjust!(AbilityId::HAMMER_OF_PURITY, cast_hammer_of_purity),
    cast_self!(AbilityId::GUARDIAN_ANGEL, cast_guardian_angel),
    cast_targeted!(AbilityId::MAGIC_MISSILE, cast_magic_missile),
    cast_targeted!(AbilityId::WAVE_OF_TERROR, cast_wave_of_terror),
    cast_targeted!(AbilityId::NETHER_SWAP, cast_nether_swap),
    cast_targeted!(AbilityId::DUAL_BREATH, cast_dual_breath),
    cast_targeted!(AbilityId::ICE_PATH, cast_ice_path),
    cast_targeted!(AbilityId::LIQUID_FIRE, cast_liquid_fire),
    cast_targeted!(AbilityId::LIQUID_ICE, cast_liquid_ice),
    cast_targeted!(AbilityId::MACROPYRE, cast_macropyre),
    cast_targeted!(AbilityId::ICE_SHARDS, cast_ice_shards),
    cast_targeted!(AbilityId::SNOWBALL, cast_snowball),
    cast_self!(AbilityId::TAG_TEAM, cast_tag_team),
    cast_targeted!(no_level: AbilityId::DRINKING_BUDDIES, cast_drinking_buddies),
    cast_adjust!(AbilityId::WALRUS_KICK, cast_walrus_kick),
    cast_targeted!(AbilityId::WALRUS_PUNCH, cast_walrus_punch),
    cast_self!(no_level: AbilityId::LAUNCH_SNOWBALL, cast_launch_snowball),
    cast_targeted!(AbilityId::SCATTERBLAST, cast_scatterblast),
    cast_targeted!(AbilityId::FIRESNAP_COOKIE, cast_firesnap_cookie),
    cast_self!(AbilityId::LIL_SHREDDER, cast_lil_shredder),
    cast_targeted!(no_level: AbilityId::GOBBLE_UP, cast_gobble_up),
    cast_targeted!(no_level: AbilityId::SPIT_CREEP, cast_spit_creep),
    cast_channeled!(
        AbilityId::MORTIMER_KISSES,
        World::mortimer_kisses_begins,
        World::mortimer_kisses_during,
        World::mortimer_kisses_ends
    ),
    cast_targeted!(AbilityId::STARBREAKER, cast_starbreaker),
    cast_targeted!(AbilityId::CELESTIAL_HAMMER, cast_celestial_hammer),
    cast_self!(no_level: AbilityId::CONVERGE, cast_converge),
    cast_channeled!(
        AbilityId::SOLAR_GUARDIAN,
        World::solar_guardian_start,
        World::solar_guardian_during,
        World::solar_guardian_cancel,
        World::solar_guardian_complete
    ),
    cast_self!(no_level: AbilityId::DAWNBREAKER_LAND, cast_dawnbreaker_land),
    cast_targeted!(AbilityId::ONSLAUGHT, cast_onslaught),
    cast_self!(AbilityId::TRAMPLE, cast_trample),
    cast_adjust!(self: AbilityId::UPROAR, cast_uproar),
    cast_targeted!(no_level: AbilityId::ROCK_THROW, cast_rock_throw),
    cast_self!(no_level: AbilityId::ONSLAUGHT_RELEASE, cast_onslaught_release),
    cast_channeled!(
        AbilityId::PULVERIZE,
        World::pulverize_start,
        World::pulverize_during,
        World::pulverize_end
    ),
    cast_targeted!(AbilityId::VACUUM, cast_vacuum),
    cast_adjust!(AbilityId::ION_SHELL, cast_ion_shell),
    cast_targeted!(AbilityId::SURGE, cast_surge),
    cast_targeted!(AbilityId::WALL_OF_REPLICA, cast_wall_of_replica),
    cast_self!(AbilityId::INNER_FIRE, cast_inner_fire),
    cast_targeted!(AbilityId::BURNING_SPEAR, cast_burning_spear),
    cast_adjust!(self: AbilityId::BERSERKERS_BLOOD, cast_berserkers_blood),
    cast_targeted!(AbilityId::LIFE_BREAK, cast_life_break),
    cast_self!(AbilityId::SPLIT_SHOT, toggle_split_shot),
    cast_targeted!(AbilityId::MYSTIC_SNAKE, cast_mystic_snake),
    cast_targeted!(AbilityId::GORGON_GRASP, cast_gorgon_grasp),
    cast_self!(AbilityId::STONE_GAZE, cast_stone_gaze),
    cast_self!(AbilityId::HOOF_STOMP, cast_hoof_stomp),
    cast_targeted!(AbilityId::DOUBLE_EDGE, cast_double_edge),
    cast_self!(no_level: AbilityId::WORK_HORSE, cast_work_horse),
    cast_targeted!(no_level: AbilityId::CENTAUR_MOUNT, cast_centaur_mount),
    cast_self!(AbilityId::STAMPEDE, cast_stampede),
    cast_self!(AbilityId::BLOODRAGE, cast_bloodrage),
    cast_targeted!(AbilityId::BLOOD_RITE, cast_blood_rite),
    cast_adjust!(AbilityId::RUPTURE, cast_rupture),
    cast_self!(AbilityId::GUARDIAN_SPRINT, cast_guardian_sprint),
    cast_self!(AbilityId::SLITHEREEN_CRUSH, cast_slithereen_crush),
    cast_targeted!(AbilityId::CORROSIVE_HAZE, cast_corrosive_haze),
    cast_targeted!(AbilityId::SPLIT_EARTH, cast_split_earth),
    cast_self!(AbilityId::DIABOLIC_EDICT, cast_diabolic_edict),
    (
        AbilityId::LIGHTNING_STORM,
        AbilityHooks {
            on_cast: World::on_cast_lightning_storm,
            on_blocked: World::on_blocked_lightning_storm,
            ..INERT
        },
    ),
    cast_self!(no_level: AbilityId::GREATER_LIGHTNING_STORM, cast_nihilism),
    cast_adjust!(self: AbilityId::PULSE_NOVA, toggle_pulse_nova),
    cast_targeted!(AbilityId::VISCOUS_NASAL_GOO, cast_viscous_nasal_goo),
    cast_self!(AbilityId::QUILL_SPRAY, cast_quill_spray),
    cast_targeted!(AbilityId::BRISTLEBACK, cast_bristleback_scepter),
    cast_targeted!(no_level: AbilityId::HAIRBALL, cast_hairball),
    cast_adjust!(AbilityId::DEAD_SHOT, cast_dead_shot),
    cast_targeted!(AbilityId::THE_CALLING, cast_the_calling),
    cast_self!(no_level: AbilityId::GUNSLINGER, toggle_gunslinger),
    (
        AbilityId::SPECTRAL_SLUG,
        AbilityHooks {
            on_cast: |world, caster, target| world.cast_spectral_slug(caster, target),
            ..INERT
        },
    ),
    cast_self!(AbilityId::PIERCE_THE_VEIL, cast_pierce_the_veil),
    cast_targeted!(AbilityId::ACID_SPRAY, cast_acid_spray),
    cast_self!(AbilityId::UNSTABLE_CONCOCTION, cast_unstable_concoction),
    cast_targeted!(no_level: AbilityId::UNSTABLE_CONCOCTION_THROW, cast_unstable_concoction_throw),
    cast_targeted!(no_level: AbilityId::BERSERK_POTION, cast_berserk_potion),
    cast_targeted!(no_level: AbilityId::LIQUID_COURAGE, cast_liquid_courage),
    cast_self!(AbilityId::CHEMICAL_RAGE, cast_chemical_rage),
    cast_targeted!(AbilityId::SHACKLESHOT, cast_shackleshot),
    cast_channeled!(
        AbilityId::POWERSHOT,
        |world, caster, target| {
            plain(world.powershot_begins(
                caster,
                level_of(world, caster, AbilityId::POWERSHOT),
                target,
            ))
        },
        World::powershot_during,
        World::powershot_fires
    ),
    cast_self!(AbilityId::WINDRUN, cast_windrun),
    cast_targeted!(AbilityId::GALE_FORCE, cast_gale_force),
    // Its button is hidden, and does nothing for whoever orders it all the same.
    (AbilityId::FOCUSFIRE_CANCEL, INERT),
    cast_targeted!(AbilityId::FOCUSFIRE, cast_focusfire),
    cast_self!(AbilityId::RAGE, cast_rage),
    cast_targeted!(AbilityId::OPEN_WOUNDS, cast_open_wounds),
    cast_targeted!(AbilityId::INFEST, cast_infest),
    cast_self!(no_level: AbilityId::CONSUME, cast_consume),
    cast_targeted!(AbilityId::SHOCKWAVE, cast_shockwave),
    cast_targeted!(AbilityId::EMPOWER, cast_empower),
    cast_targeted!(AbilityId::SKEWER, cast_skewer),
    cast_self!(AbilityId::HORN_TOSS, cast_horn_toss),
    cast_self!(AbilityId::REVERSE_POLARITY, cast_reverse_polarity),
    cast_targeted!(AbilityId::NYX_IMPALE, cast_nyx_impale),
    cast_targeted!(AbilityId::MIND_FLARE, cast_mind_flare),
    cast_self!(AbilityId::SPIKED_CARAPACE, cast_spiked_carapace),
    cast_self!(AbilityId::BURROW, cast_burrow),
    cast_self!(AbilityId::UNBURROW, cast_unburrow),
    cast_self!(AbilityId::VENDETTA, cast_vendetta),
    cast_targeted!(AbilityId::COLD_FEET, cast_cold_feet),
    cast_targeted!(AbilityId::ICE_VORTEX, cast_ice_vortex),
    cast_targeted!(AbilityId::CHILLING_TOUCH, cast_chilling_touch),
    cast_targeted!(AbilityId::ICE_BLAST, cast_ice_blast),
    cast_self!(no_level: AbilityId::ICE_BLAST_RELEASE, cast_ice_blast_release),
    cast_targeted!(AbilityId::THUNDER_STRIKE, cast_thunder_strike),
    cast_adjust!(AbilityId::GLIMPSE, cast_glimpse),
    cast_targeted!(AbilityId::KINETIC_FIELD, cast_kinetic_field),
    cast_targeted!(no_level: AbilityId::KINETIC_FENCE, cast_kinetic_fence),
    cast_targeted!(AbilityId::STATIC_STORM, cast_static_storm),
    cast_targeted!(AbilityId::TINY_AVALANCHE, cast_tiny_avalanche),
    cast_adjust!(AbilityId::TINY_TOSS, cast_tiny_toss),
    cast_targeted!(AbilityId::TINY_TREE_GRAB, cast_tiny_tree_grab),
    cast_targeted!(AbilityId::TINY_TOSS_TREE, cast_tiny_toss_tree),
    cast_channeled!(
        AbilityId::TINY_TREE_CHANNEL,
        World::tiny_tree_channel_begins,
        World::tiny_tree_channel_holds,
        World::tiny_tree_channel_ends
    ),
    cast_adjust!(AbilityId::HOODWINK_ACORN_SHOT, cast_acorn_shot),
    cast_targeted!(AbilityId::HOODWINK_BUSHWHACK, cast_bushwhack),
    cast_adjust!(self: AbilityId::HOODWINK_SCURRY, cast_scurry),
    cast_self!(no_level: AbilityId::HOODWINK_DECOY, cast_decoy),
    cast_targeted!(no_level: AbilityId::HOODWINK_HUNTERS_BOOMERANG, cast_hunters_boomerang),
    cast_targeted!(AbilityId::HOODWINK_SHARPSHOOTER, cast_sharpshooter),
    cast_self!(no_level: AbilityId::HOODWINK_SHARPSHOOTER_RELEASE, cast_sharpshooter_release),
    cast_targeted!(AbilityId::TORRENT, cast_torrent),
    cast_adjust!(AbilityId::TIDEBRINGER, cast_tidebringer),
    cast_targeted!(AbilityId::X_MARKS_THE_SPOT, cast_x_marks_the_spot),
    cast_targeted!(no_level: AbilityId::TIDAL_WAVE, cast_tidal_wave),
    cast_targeted!(AbilityId::GHOSTSHIP, cast_ghostship),
    cast_self!(no_level: AbilityId::KUNKKA_RETURN, cast_kunkka_return),
    cast_targeted!(AbilityId::BURROWSTRIKE, cast_burrowstrike),
    cast_self!(AbilityId::SAND_STORM, cast_sand_storm),
    cast_targeted!(AbilityId::SCORPION_STRIKE, cast_scorpion_strike),
    cast_self!(AbilityId::EPICENTER, cast_epicenter),
    cast_targeted!(AbilityId::NETHER_BLAST, cast_nether_blast),
    cast_targeted!(AbilityId::DECREPIFY, cast_decrepify),
    cast_targeted!(AbilityId::NETHER_WARD, cast_nether_ward),
    (
        AbilityId::LIFE_DRAIN,
        AbilityHooks {
            on_cast: World::life_drain_begins,
            on_during: World::life_drain_during,
            on_cancel: World::life_drain_ends,
            on_complete: World::life_drain_ends,
            ..INERT
        },
    ),
    cast_targeted!(AbilityId::BRAMBLE_MAZE, cast_bramble_maze),
    cast_self!(AbilityId::SHADOW_REALM, cast_shadow_realm),
    cast_targeted!(AbilityId::CURSED_CROWN, cast_cursed_crown),
    cast_self!(AbilityId::BEDLAM, cast_bedlam),
    cast_targeted!(AbilityId::TERRORIZE, cast_terrorize),
    cast_targeted!(AbilityId::STATIC_REMNANT, cast_static_remnant),
    cast_targeted!(AbilityId::ELECTRIC_VORTEX, cast_electric_vortex),
    cast_self!(AbilityId::OVERLOAD, cast_overload_shard),
    cast_targeted!(AbilityId::BALL_LIGHTNING, cast_ball_lightning),
    cast_adjust!(AbilityId::DEVOUR, cast_devour),
    cast_self!(AbilityId::SCORCHED_EARTH, cast_scorched_earth),
    cast_targeted!(AbilityId::INFERNAL_BLADE, cast_infernal_blade),
    cast_targeted!(AbilityId::DOOM, cast_doom),
    cast_self!(AbilityId::STARFALL, cast_starfall),
    cast_targeted!(AbilityId::SACRED_ARROW, cast_sacred_arrow),
    cast_adjust!(self: AbilityId::LEAP, cast_leap),
    cast_targeted!(no_level: AbilityId::CELESTIAL_QUIVER, cast_celestial_quiver),
    cast_self!(AbilityId::MOONLIGHT_SHADOW, cast_moonlight_shadow),
    cast_targeted!(AbilityId::MALEFICE, cast_malefice),
    cast_targeted!(AbilityId::DEMONIC_CONVERSION, cast_demonic_conversion),
    cast_targeted!(AbilityId::MIDNIGHT_PULSE, cast_midnight_pulse),
    cast_channeled!(
        AbilityId::BLACK_HOLE,
        World::black_hole_begins,
        World::black_hole_during,
        World::black_hole_ends
    ),
    cast_self!(AbilityId::WHIRLING_DEATH, cast_whirling_death),
    cast_targeted!(AbilityId::TIMBER_CHAIN, cast_timber_chain),
    cast_self!(AbilityId::REACTIVE_ARMOR, cast_reactive_armor),
    cast_self!(no_level: AbilityId::FLAMETHROWER, cast_flamethrower),
    cast_targeted!(AbilityId::CHAKRAM, cast_chakram),
    cast_self!(no_level: AbilityId::RETURN_CHAKRAM, cast_return_chakram),
    cast_targeted!(AbilityId::ARCANE_CURSE, cast_arcane_curse),
    cast_targeted!(AbilityId::GLAIVES_OF_WISDOM, cast_glaives_of_wisdom),
    cast_targeted!(AbilityId::LAST_WORD, cast_last_word),
    cast_self!(AbilityId::GLOBAL_SILENCE, cast_global_silence),
    cast_targeted!(AbilityId::ARCANE_ORB, cast_arcane_orb),
    cast_targeted!(AbilityId::ASTRAL_IMPRISONMENT, cast_astral_imprisonment),
    cast_self!(AbilityId::OBJURGATION, cast_objurgation),
    cast_targeted!(AbilityId::SANITY_ECLIPSE, cast_sanity_eclipse),
    cast_adjust!(self: AbilityId::ARCTIC_BURN, cast_arctic_burn),
    cast_targeted!(AbilityId::SPLINTER_BLAST, cast_splinter_blast),
    cast_targeted!(AbilityId::COLD_EMBRACE, cast_cold_embrace),
    cast_targeted!(AbilityId::WINTERS_CURSE, cast_winters_curse),
    cast_targeted!(AbilityId::THE_SWARM, cast_the_swarm),
    cast_self!(AbilityId::SHUKUCHI, cast_shukuchi),
    cast_targeted!(AbilityId::GEMINATE_ATTACK, cast_geminate_attack),
    cast_adjust!(AbilityId::TIME_LAPSE_ALLY, cast_time_lapse_ally),
    cast_adjust!(self: AbilityId::TIME_LAPSE, cast_time_lapse),
    cast_adjust!(AbilityId::DISRUPTION, cast_disruption),
    cast_targeted!(AbilityId::DISSEMINATE, cast_disseminate),
    cast_targeted!(AbilityId::SHADOW_POISON, cast_shadow_poison),
    cast_self!(no_level: AbilityId::SHADOW_POISON_RELEASE, cast_shadow_poison_release),
    (
        AbilityId::DEMONIC_CLEANSE,
        AbilityHooks {
            on_cast: |world, caster, target| world.cast_demonic_cleanse(caster, target),
            ..INERT
        },
    ),
    cast_adjust!(AbilityId::DEMONIC_PURGE, cast_demonic_purge),
    cast_targeted!(AbilityId::TIME_WALK, cast_time_walk),
    cast_self!(AbilityId::TIME_DILATION, cast_time_dilation),
    cast_self!(no_level: AbilityId::TIME_WALK_REVERSE, cast_time_walk_reverse),
    cast_targeted!(AbilityId::CHRONOSPHERE, cast_chronosphere),
    cast_targeted!(AbilityId::SPROUT, cast_sprout),
    cast_targeted!(AbilityId::TELEPORTATION, cast_teleportation),
    cast_targeted!(AbilityId::FORCE_OF_NATURE, cast_force_of_nature),
    cast_targeted!(AbilityId::WRATH_OF_NATURE, cast_wrath_of_nature),
    cast_self!(AbilityId::STRAFE, cast_strafe),
    cast_targeted!(AbilityId::SEARING_ARROWS, cast_searing_arrows),
    cast_adjust!(AbilityId::DEATH_PACT, cast_death_pact),
    (
        AbilityId::BURNING_BARRAGE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_burning_barrage(
                    caster,
                    level_of(world, caster, AbilityId::BURNING_BARRAGE),
                    target,
                ))
            },
            on_during: World::burning_barrage_holds,
            on_cancel: World::burning_barrage_ends,
            on_complete: World::burning_barrage_ends,
            ..INERT
        },
    ),
    cast_targeted!(AbilityId::BURNING_ARMY, cast_burning_army),
    cast_self!(AbilityId::SKELETON_WALK, cast_skeleton_walk),
    cast_self!(AbilityId::BATTERY_ASSAULT, cast_battery_assault),
    cast_self!(AbilityId::POWER_COGS, cast_power_cogs),
    cast_adjust!(AbilityId::ROCKET_FLARE, cast_rocket_flare),
    cast_self!(no_level: AbilityId::OVERCLOCKING, cast_overclocking),
    cast_self!(no_level: AbilityId::JETPACK, cast_jetpack),
    cast_targeted!(AbilityId::HOOKSHOT, cast_hookshot),
    cast_self!(no_level: AbilityId::JETPACK_TOGGLE, cast_jetpack_toggle),
    cast_targeted!(AbilityId::ENFEEBLE, cast_enfeeble),
    cast_targeted!(AbilityId::BRAIN_SAP, cast_brain_sap),
    cast_targeted!(AbilityId::NIGHTMARE, cast_nightmare),
    cast_self!(no_level: AbilityId::NIGHTMARE_END, cast_nightmare_end),
    cast_channeled!(
        AbilityId::FIENDS_GRIP,
        World::fiends_grip_begins,
        World::fiends_grip_during,
        World::fiends_grip_ends
    ),
    cast_targeted!(AbilityId::SPECTRAL_DAGGER, cast_spectral_dagger),
    cast_targeted!(AbilityId::SHADOW_STEP, cast_shadow_step),
    cast_self!(AbilityId::DISPERSION, cast_dispersion),
    cast_targeted!(no_level: AbilityId::REALITY, cast_reality),
    cast_self!(AbilityId::HAUNT, cast_haunt),
    cast_self!(AbilityId::REFRACTION, cast_refraction),
    cast_self!(AbilityId::MELD, cast_meld),
    cast_targeted!(no_level: AbilityId::PSIONIC_TRAP_SPRING, cast_psionic_trap_spring),
    cast_channeled!(
        AbilityId::PSIONIC_PROJECTION,
        World::psionic_projection_begins,
        World::psionic_projection_holds,
        World::psionic_projection_cancels,
        World::psionic_projection_completes
    ),
    cast_targeted!(AbilityId::PSIONIC_TRAP, cast_psionic_trap),
    cast_targeted!(AbilityId::ILLUSORY_ORB, cast_illusory_orb),
    cast_targeted!(AbilityId::WANING_RIFT, cast_waning_rift),
    cast_channeled!(
        AbilityId::PHASE_SHIFT,
        World::phase_shift_begins,
        World::phase_shift_holds,
        World::phase_shift_ends
    ),
    cast_self!(no_level: AbilityId::ETHEREAL_JAUNT, cast_ethereal_jaunt),
    cast_targeted!(AbilityId::DREAM_COIL, cast_dream_coil),
    cast_targeted!(AbilityId::STICKY_NAPALM, cast_sticky_napalm),
    cast_targeted!(AbilityId::FLAMEBREAK, cast_flamebreak),
    cast_self!(AbilityId::FIREFLY, cast_firefly),
    cast_targeted!(AbilityId::FLAMING_LASSO, cast_flaming_lasso),
    cast_targeted!(AbilityId::NATURES_GRASP, cast_natures_grasp),
    cast_targeted!(AbilityId::LEECH_SEED, cast_leech_seed),
    cast_targeted!(AbilityId::LIVING_ARMOR, cast_living_armor),
    cast_adjust!(AbilityId::EYES_IN_THE_FOREST, cast_eyes_in_the_forest),
    (
        AbilityId::NATURES_GUISE,
        AbilityHooks {
            on_cast: |world, unit, _| world.cast_natures_guise(unit),
            ..INERT
        },
    ),
    cast_self!(AbilityId::OVERGROWTH, cast_overgrowth),
    (AbilityId::IMPETUS, INERT),
    cast_targeted!(AbilityId::ENCHANT, cast_enchant),
    cast_self!(AbilityId::NATURES_ATTENDANTS, cast_natures_attendants),
    cast_self!(no_level: AbilityId::BUNNY_HOP, cast_bunny_hop),
    cast_targeted!(no_level: AbilityId::LITTLE_FRIENDS, cast_little_friends),
    cast_targeted!(AbilityId::FIRESTORM, cast_firestorm),
    cast_targeted!(AbilityId::PIT_OF_MALICE, cast_pit_of_malice),
    cast_targeted!(AbilityId::DARK_PORTAL, cast_dark_portal),
    cast_self!(AbilityId::SEARING_CHAINS, cast_searing_chains),
    cast_adjust!(AbilityId::SLEIGHT_OF_FIST, cast_sleight_of_fist),
    cast_self!(AbilityId::FLAME_GUARD, cast_flame_guard),
    cast_targeted!(AbilityId::ACTIVATE_FIRE_REMNANT, cast_activate_fire_remnant),
    cast_adjust!(AbilityId::FIRE_REMNANT, cast_fire_remnant),
    cast_targeted!(AbilityId::AETHER_REMNANT, cast_aether_remnant),
    cast_self!(AbilityId::DISSIMILATE, cast_dissimilate),
    cast_adjust!(self: AbilityId::RESONANT_PULSE, cast_resonant_pulse),
    cast_adjust!(AbilityId::ASTRAL_STEP, cast_astral_step),
    cast_targeted!(AbilityId::ICARUS_DIVE, cast_icarus_dive),
    cast_self!(no_level: AbilityId::ICARUS_DIVE_STOP, cast_icarus_dive_stop),
    cast_self!(AbilityId::FIRE_SPIRITS, cast_fire_spirits),
    cast_targeted!(AbilityId::LAUNCH_FIRE_SPIRIT, cast_launch_fire_spirit),
    cast_targeted!(AbilityId::SUN_RAY, cast_sun_ray),
    cast_self!(no_level: AbilityId::SUN_RAY_TOGGLE_MOVE, cast_sun_ray_toggle_move),
    cast_self!(no_level: AbilityId::SUN_RAY_STOP, cast_sun_ray_stop),
    cast_targeted!(AbilityId::SUPERNOVA, cast_supernova),
    cast_adjust!(AbilityId::SWASHBUCKLE, cast_swashbuckle),
    cast_adjust!(self: AbilityId::SHIELD_CRASH, cast_shield_crash),
    cast_self!(AbilityId::ROLLUP, cast_rollup),
    cast_self!(no_level: AbilityId::ROLLUP_STOP, cast_rollup_stop),
    cast_adjust!(self: AbilityId::GYROSHELL, cast_gyroshell),
    cast_self!(no_level: AbilityId::GYROSHELL_STOP, cast_gyroshell_stop),
    cast_targeted!(AbilityId::MARCI_DISPOSE, cast_marci_dispose),
    cast_targeted!(AbilityId::MARCI_REBOUND, cast_marci_rebound),
    cast_targeted!(AbilityId::MARCI_BODYGUARD, cast_marci_bodyguard),
    cast_adjust!(self: AbilityId::MARCI_SPECIAL_DELIVERY, cast_marci_special_delivery),
    cast_self!(AbilityId::MARCI_UNLEASH, cast_marci_unleash),
    cast_targeted!(AbilityId::STROKE_OF_FATE, cast_stroke_of_fate),
    cast_targeted!(AbilityId::PHANTOMS_EMBRACE, cast_phantoms_embrace),
    cast_targeted!(AbilityId::INK_SWELL, cast_ink_swell),
    cast_targeted!(AbilityId::DARK_PORTRAIT, cast_dark_portrait),
    cast_targeted!(AbilityId::SOULBIND, cast_soulbind),
    cast_targeted!(AbilityId::BOUNDLESS_STRIKE, cast_boundless_strike),
    (
        AbilityId::TREE_DANCE,
        AbilityHooks {
            on_cast: World::cast_tree_dance,
            ..INERT
        },
    ),
    cast_channeled!(
        AbilityId::PRIMAL_SPRING,
        World::primal_spring_begins,
        World::primal_spring_holds,
        World::primal_spring_ends
    ),
    cast_self!(no_level: AbilityId::PRIMAL_SPRING_EARLY, cast_primal_spring_early),
    (AbilityId::JINGU_MASTERY, INERT),
    cast_self!(no_level: AbilityId::MISCHIEF, cast_mischief),
    cast_self!(no_level: AbilityId::UNTRANSFORM, cast_untransform),
    cast_targeted!(AbilityId::WUKONGS_COMMAND, cast_wukongs_command),
    cast_targeted!(no_level: AbilityId::TRANSFIGURATION, cast_transfiguration),
    cast_self!(no_level: AbilityId::SWITCH_STANCE, cast_switch_stance),
    cast_targeted!(AbilityId::WHIRLING_AXES_RANGED, cast_whirling_axes_ranged),
    cast_self!(AbilityId::WHIRLING_AXES_MELEE, cast_whirling_axes_melee),
    (AbilityId::FERVOR, INERT),
    (AbilityId::BERSERKERS_RAGE, INERT),
    cast_self!(AbilityId::BATTLE_TRANCE, cast_battle_trance),
    cast_targeted!(AbilityId::SPIRIT_LANCE, cast_spirit_lance),
    cast_targeted!(AbilityId::DOPPELGANGER, cast_doppelganger),
    cast_self!(no_level: AbilityId::PHANTOM_RUSH, toggle_phantom_rush),
    (AbilityId::ILLUSORY_ARMAMENTS, INERT),
    cast_self!(AbilityId::JUXTAPOSE, cast_juxtapose),
    cast_targeted!(AbilityId::REFLECTION, cast_reflection),
    cast_self!(AbilityId::CONJURE_IMAGE, cast_conjure_image),
    cast_self!(AbilityId::METAMORPHOSIS, cast_metamorphosis),
    cast_self!(no_level: AbilityId::DEMON_ZEAL, cast_demon_zeal),
    cast_self!(no_level: AbilityId::TERROR_WAVE, cast_terror_wave),
    cast_targeted!(AbilityId::SUNDER, cast_sunder),
    (AbilityId::DARK_UNITY, INERT),
    cast_self!(AbilityId::MIRROR_IMAGE, cast_mirror_image),
    cast_targeted!(AbilityId::ENSNARE, cast_ensnare),
    (AbilityId::RIP_TIDE, INERT),
    cast_channeled!(
        AbilityId::REEL_IN,
        World::reel_in_begins,
        World::reel_in_holds,
        World::reel_in_ends
    ),
    cast_channeled!(
        AbilityId::REEL_IN_AD,
        World::reel_in_begins,
        World::reel_in_holds,
        World::reel_in_ends
    ),
    (AbilityId::EELSKIN, INERT),
    cast_self!(AbilityId::SONG_OF_THE_SIREN, cast_song_of_the_siren),
    cast_self!(no_level: AbilityId::SONG_OF_THE_SIREN_CANCEL, cast_song_of_the_siren_cancel),
    cast_self!(AbilityId::SUMMON_WOLVES, cast_summon_wolves),
    cast_self!(AbilityId::HOWL, cast_howl),
    (AbilityId::FERAL_IMPULSE, INERT),
    cast_adjust!(AbilityId::WOLF_BITE, cast_wolf_bite),
    (AbilityId::PACK_HUNTER, INERT),
    cast_self!(AbilityId::SHAPESHIFT, cast_shapeshift),
    cast_self!(AbilityId::LYCAN_WOLF_HIGHTAIL, cast_wolf_hightail),
    (AbilityId::LYCAN_WOLF_INVISIBILITY, INERT),
    (AbilityId::LYCAN_WOLF_CRIPPLE, INERT),
    cast_targeted!(AbilityId::WILD_AXES, cast_wild_axes),
    cast_self!(AbilityId::SUMMON_RAZORBACK, cast_summon_razorback),
    cast_self!(AbilityId::SUMMON_RAPTOR, cast_summon_raptor),
    (AbilityId::INNER_BEAST, INERT),
    cast_self!(AbilityId::SUMMON_THUNDERHIDE, cast_summon_thunderhide),
    cast_targeted!(AbilityId::PRIMAL_ROAR, cast_primal_roar),
    cast_self!(AbilityId::INSATIABLE_HUNGER, cast_insatiable_hunger),
    cast_adjust!(AbilityId::SPIN_WEB, cast_spin_web),
    cast_self!(AbilityId::DESTROY_SPIN_WEB, cast_destroy_spin_web),
    (AbilityId::INCAPACITATING_BITE, INERT),
    cast_adjust!(AbilityId::STICKY_SNARE, cast_sticky_snare),
    (AbilityId::SPIDERS_MILK, INERT),
    cast_targeted!(AbilityId::SPAWN_SPIDERLINGS, cast_spawn_spiderlings),
    cast_targeted!(AbilityId::STICKY_BOMB, cast_sticky_bomb),
    cast_targeted!(AbilityId::REACTIVE_TAZER, cast_reactive_tazer),
    cast_targeted!(AbilityId::BLAST_OFF, cast_blast_off),
    cast_targeted!(no_level: AbilityId::MINEFIELD_SIGN, cast_minefield_sign),
    cast_adjust!(AbilityId::PROXIMITY_MINES, cast_proximity_mines),
    cast_self!(no_level: AbilityId::REACTIVE_TAZER_STOP, cast_reactive_tazer_stop),
    cast_self!(no_level: AbilityId::FOCUSED_DETONATE, cast_focused_detonate),
    cast_targeted!(no_level: AbilityId::MUTUALLY_ASSURED_DESTRUCTION, cast_mutually_assured_destruction),
    cast_targeted!(AbilityId::LASER, cast_laser),
    cast_targeted!(AbilityId::MARCH_OF_THE_MACHINES, cast_march_of_the_machines),
    cast_targeted!(AbilityId::DEPLOY_TURRETS, cast_deploy_turrets),
    cast_targeted!(AbilityId::WARP_GRENADE, cast_warp_grenade),
    (
        AbilityId::KEEN_TELEPORT,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.keen_teleport_begins(
                    caster,
                    level_of(world, caster, AbilityId::KEEN_TELEPORT),
                    target,
                ))
            },
            on_during: World::keen_teleport_holds,
            on_cancel: World::keen_teleport_cancels,
            on_complete: World::keen_teleport_completes,
            ..INERT
        },
    ),
    (
        AbilityId::REARM,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.rearm_begins(caster, level_of(world, caster, AbilityId::REARM)))
            },
            on_during: World::rearm_holds,
            on_cancel: World::rearm_cancels,
            on_complete: World::rearm_completes,
            ..INERT
        },
    ),
    (AbilityId::EUREKA, INERT),
    (
        AbilityId::ILLUMINATE,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_illuminate(
                    caster,
                    level_of(world, caster, AbilityId::ILLUMINATE),
                    target,
                ))
            },
            on_during: World::illuminate_during,
            on_cancel: World::illuminate_release_channel,
            on_complete: World::illuminate_release_channel,
            ..INERT
        },
    ),
    cast_targeted!(AbilityId::BLINDING_LIGHT, cast_blinding_light),
    cast_targeted!(AbilityId::CHAKRA_MAGIC, cast_chakra_magic),
    (
        AbilityId::SOLAR_BIND,
        AbilityHooks {
            on_cast: |world, caster, target| {
                plain(world.cast_solar_bind(
                    caster,
                    world.carried_level(caster, AbilityId::SPIRIT_FORM),
                    target,
                ))
            },
            ..INERT
        },
    ),
    cast_targeted!(AbilityId::WILL_O_WISP, cast_will_o_wisp),
    cast_self!(AbilityId::SPIRIT_FORM, cast_spirit_form),
    cast_self!(no_level: AbilityId::ILLUMINATE_END, cast_illuminate_end),
    (AbilityId::BRIGHT_SPEED, INERT),
    (
        AbilityId::ECHO_STOMP,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_echo_stomp(caster, level_of(world, caster, AbilityId::ECHO_STOMP)))
            },
            on_during: |_, _, _| true,
            on_cancel: World::echo_stomp_cancel,
            on_complete: World::echo_stomp_complete,
            ..INERT
        },
    ),
    cast_targeted!(AbilityId::ANCESTRAL_SPIRIT, cast_ancestral_spirit),
    (AbilityId::NATURAL_ORDER, INERT),
    (
        AbilityId::MOVE_SPIRIT,
        AbilityHooks {
            on_cast: |world, caster, target| plain(world.cast_move_spirit(caster, target)),
            ..INERT
        },
    ),
    (AbilityId::MOMENTUM, INERT),
    cast_targeted!(AbilityId::EARTH_SPLITTER, cast_earth_splitter),
    cast_self!(no_level: AbilityId::RETURN_SPIRIT, cast_return_spirit),
    (AbilityId::TALENT_CLEAVE_40, INERT),
    cast_channeled!(
        AbilityId::TAME_THE_BEASTS,
        World::tame_the_beasts_begins,
        World::tame_the_beasts_holds,
        World::tame_the_beasts_ends,
        World::tame_the_beasts_completes
    ),
    cast_self!(no_level: AbilityId::TAME_THE_BEASTS_CRACK, cast_tame_the_beasts_crack),
    cast_adjust!(AbilityId::ESCAPE_ACT, cast_escape_act),
    cast_adjust!(AbilityId::IMPALEMENT_ARTS, cast_impalement_arts),
    (AbilityId::EMPTY_SOUVENIR, INERT),
    cast_targeted!(no_level: AbilityId::SPOTLIGHT, cast_spotlight),
    cast_targeted!(AbilityId::WHEEL_OF_WONDER, cast_wheel_of_wonder),
    (AbilityId::DARK_CARNIVAL_SOUVENIRS, INERT),
    cast_self!(no_level: AbilityId::FUNHOUSE_MIRROR, cast_funhouse_mirror),
    cast_targeted!(no_level: AbilityId::STRONGMAN_TONIC, cast_strongman_tonic),
    cast_self!(no_level: AbilityId::WHOOPEE_CUSHION, cast_whoopee_cushion),
    cast_self!(no_level: AbilityId::SUMMON_UNICYCLE, cast_summon_unicycle),
    cast_adjust!(AbilityId::CATCHY_LICK, cast_catchy_lick),
    cast_targeted!(AbilityId::FROGSTOMP, cast_frogstomp),
    cast_targeted!(AbilityId::CROAK_OF_GENIUS, cast_croak_of_genius),
    (AbilityId::ENCORE, INERT),
    cast_self!(AbilityId::AMPHIBIAN_RHAPSODY, toggle_amphibian_rhapsody),
    (
        AbilityId::LARGO_SONG_FIGHT_SONG,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_largo_song(caster, AbilityId::LARGO_SONG_FIGHT_SONG))
            },
            ..INERT
        },
    ),
    (
        AbilityId::LARGO_SONG_DOUBLE_TIME,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_largo_song(caster, AbilityId::LARGO_SONG_DOUBLE_TIME))
            },
            ..INERT
        },
    ),
    (
        AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
        AbilityHooks {
            on_cast: |world, caster, _| {
                plain(world.cast_largo_song(caster, AbilityId::LARGO_SONG_GOOD_VIBRATIONS))
            },
            ..INERT
        },
    ),
    cast_targeted!(AbilityId::BEX_COSMIC_HORRORS, cast_bex_cosmic_horrors),
    cast_targeted!(AbilityId::BEX_ELDRITCH_GRASP, cast_bex_eldritch_grasp),
    cast_targeted!(AbilityId::BEX_SHRIEK, cast_bex_shriek),
    cast_self!(no_level: AbilityId::BEX_SHRIEK_STOP, cast_bex_shriek_stop),
    cast_targeted!(no_level: AbilityId::BEX_TENDRIL, cast_bex_tendril),
    cast_self!(AbilityId::BEX_HOWLING_MASS, cast_bex_howling_mass),
    cast_self!(no_level: AbilityId::BEX_ENGORGE, cast_bex_engorge),
    (AbilityId::BEX_MADNESS, INERT),
    cast_targeted!(no_level: AbilityId::BEX_TENDRIL_STRIKE, cast_bex_tendril_strike),
    cast_channeled!(
        AbilityId::FORTUNES_END,
        World::fortunes_end_begins,
        World::fortunes_end_holds,
        World::fortunes_end_release
    ),
    cast_targeted!(AbilityId::FATES_EDICT, cast_fates_edict),
    cast_targeted!(AbilityId::PURIFYING_FLAMES, cast_purifying_flames),
    cast_targeted!(no_level: AbilityId::RAIN_OF_DESTINY, cast_rain_of_destiny),
    (AbilityId::DIVINERS_DECK, INERT),
    cast_targeted!(AbilityId::FALSE_PROMISE, cast_false_promise),
    (AbilityId::PROGNOSTICATE, INERT),
    cast_targeted!(AbilityId::WISP_TETHER, cast_wisp_tether),
    cast_self!(AbilityId::WISP_SPIRITS, cast_wisp_spirits),
    cast_self!(AbilityId::WISP_OVERCHARGE, cast_wisp_overcharge),
    cast_self!(no_level: AbilityId::WISP_SPIRITS_IN, toggle_wisp_spirits_in),
    cast_self!(no_level: AbilityId::WISP_SPIRITS_OUT, toggle_wisp_spirits_out),
    cast_targeted!(AbilityId::WISP_RELOCATE, cast_wisp_relocate),
    cast_self!(no_level: AbilityId::WISP_TETHER_BREAK, cast_wisp_tether_break),
    (AbilityId::WISP_EQUILIBRIUM, INERT),
    cast_targeted!(AbilityId::BOULDER_SMASH, cast_boulder_smash),
    cast_targeted!(AbilityId::ROLLING_BOULDER, cast_rolling_boulder),
    cast_targeted!(AbilityId::GEOMAGNETIC_GRIP, cast_geomagnetic_grip),
    cast_targeted!(AbilityId::STONE_CALLER, cast_stone_caller),
    cast_adjust!(AbilityId::PETRIFY, cast_petrify),
    cast_self!(AbilityId::MAGNETIZE, cast_magnetize),
    cast_self!(no_level: AbilityId::QUAS, cast_quas),
    cast_self!(no_level: AbilityId::WEX, cast_wex),
    cast_self!(no_level: AbilityId::EXORT, cast_exort),
    cast_adjust!(self: AbilityId::INVOKE, cast_invoke),
    cast_targeted!(no_level: AbilityId::COLD_SNAP, cast_cold_snap),
    cast_self!(no_level: AbilityId::GHOST_WALK, cast_ghost_walk),
    cast_targeted!(no_level: AbilityId::TORNADO, cast_tornado),
    cast_targeted!(no_level: AbilityId::EMP, cast_emp),
    cast_targeted!(no_level: AbilityId::ALACRITY, cast_alacrity),
    cast_targeted!(no_level: AbilityId::CHAOS_METEOR, cast_chaos_meteor),
    cast_adjust!(AbilityId::SUN_STRIKE, cast_sun_strike),
    cast_self!(no_level: AbilityId::FORGE_SPIRIT, cast_forge_spirit),
    cast_targeted!(no_level: AbilityId::ICE_WALL, cast_ice_wall),
    cast_targeted!(no_level: AbilityId::DEAFENING_BLAST, cast_deafening_blast),
    (AbilityId::FORGED_SPIRIT_MELTING_STRIKE, INERT),
    cast_self!(AbilityId::ECHO_SLASH, cast_echo_slash),
    cast_targeted!(AbilityId::GRAPPLING_CLAW, cast_grappling_claw),
    cast_targeted!(AbilityId::KAZURAI_KATANA, cast_kazurai_katana),
    cast_adjust!(self: AbilityId::SWITCH_DISCIPLINE, cast_switch_discipline),
    (
        AbilityId::RAPTOR_DANCE,
        AbilityHooks {
            on_cast: World::on_cast_raptor_dance,
            on_windup_start: World::begin_raptor_dance_windup,
            on_windup_cancel: World::cancel_raptor_dance_windup,
            ..INERT
        },
    ),
    cast_self!(AbilityId::FALCON_RUSH, cast_falcon_rush),
    cast_targeted!(AbilityId::TALON_TOSS, cast_talon_toss),
    cast_targeted!(AbilityId::SHODO_SAI, cast_shodo_sai),
    cast_self!(AbilityId::RAVENS_VEIL, cast_ravens_veil),
    cast_self!(no_level: AbilityId::SHODO_SAI_PARRY_CANCEL, cast_parry_cancel),
    cast_targeted!(AbilityId::WAVEFORM, cast_waveform),
    cast_targeted!(AbilityId::ADAPTIVE_STRIKE, cast_adaptive_strike),
    cast_self!(AbilityId::ATTRIBUTE_SHIFT_AGI, cast_shift_agility),
    cast_self!(AbilityId::ATTRIBUTE_SHIFT_STR, cast_shift_strength),
    cast_targeted!(AbilityId::MORPH, cast_morph),
    cast_self!(no_level: AbilityId::MORPH_REPLICATE, cast_morph_replicate),
    // Ebb and Flow is a passive the stats read (`apply_ebb_and_flow`).
    (AbilityId::EBB_AND_FLOW, INERT),
    cast_targeted!(AbilityId::GRAVE_CHILL, cast_grave_chill),
    cast_targeted!(AbilityId::SOUL_ASSUMPTION, cast_soul_assumption),
    cast_self!(AbilityId::GRAVEKEEPERS_CLOAK, cast_cloak_stone_form),
    cast_self!(AbilityId::CLOAK_STONE_FORM, cast_cloak_stone_form),
    cast_targeted!(AbilityId::STONE_FORM_SELF_CAST, cast_stone_form_self_cast),
    cast_self!(AbilityId::SUMMON_FAMILIARS_RECALL, cast_familiar_recall),
    cast_self!(AbilityId::SILENT_AS_THE_GRAVE, cast_silent_as_the_grave),
    cast_adjust!(self: AbilityId::SUMMON_FAMILIARS, cast_summon_or_recall_familiars),
    cast_self!(
        AbilityId::SUMMON_FAMILIARS_STONE_FORM,
        cast_summon_familiars_stone_form
    ),
    cast_targeted!(AbilityId::TELEKINESIS, cast_telekinesis),
    cast_targeted!(no_level: AbilityId::TELEKINESIS_LAND, cast_telekinesis_land),
    cast_targeted!(
        no_level: AbilityId::TELEKINESIS_LAND_SELF,
        cast_telekinesis_land_self
    ),
    cast_targeted!(
        AbilityId::FADE_BOLT,
        cast_fade_bolt,
        blocked: bounce_blocked_fade_bolt
    ),
    cast_targeted!(AbilityId::SPELL_STEAL, cast_spell_steal),
    cast_targeted!(AbilityId::FLUX, cast_flux),
    cast_adjust!(AbilityId::MAGNETIC_FIELD, cast_magnetic_field),
    cast_targeted!(AbilityId::SPARK_WRAITH, cast_spark_wraith),
    cast_targeted!(AbilityId::TEMPEST_DOUBLE, cast_tempest_double),
    cast_targeted!(AbilityId::LONE_DRUID_ENTANGLE, cast_entangle),
    cast_self!(AbilityId::LONE_DRUID_SAVAGE_ROAR, cast_savage_roar),
    cast_self!(AbilityId::SPIRIT_BEAR, cast_spirit_bear),
    cast_self!(AbilityId::LONE_DRUID_TRUE_FORM, cast_true_form),
    cast_channeled!(
        AbilityId::SPIRIT_BEAR_RETURN,
        |world, caster, target| plain(world.begin_bear_return(caster, target)),
        World::bear_return_holds,
        |_, _, _| {},
        World::bear_returns
    ),
    cast_self!(
        no_level: dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_SUMMON_DRUID.id,
        cast_summon_lone_druid
    ),
    cast_targeted!(
        dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_FETCH.id,
        cast_spirit_bear_fetch
    ),
    cast_self!(AbilityId::SAVAGE_ROAR_BEAR, cast_savage_roar_bear),
    cast_targeted!(AbilityId::PENITENCE, cast_penitence),
    cast_adjust!(AbilityId::HOLY_PERSUASION, cast_holy_persuasion),
    cast_targeted!(AbilityId::DIVINE_FAVOR, cast_divine_favor),
    cast_adjust!(self: AbilityId::ZEALOT, cast_zealot),
    cast_channeled!(
        AbilityId::HAND_OF_GOD,
        World::hand_of_god_begins,
        World::hand_of_god_holds,
        World::hand_of_god_ends
    ),
    cast_self!(AbilityId::ANOINT, cast_anoint),
    cast_targeted!(dotaoss_core::heroes::chen::MARTYRDOM.id, cast_martyrdom),
    cast_self!(AbilityId::THUNDER_CLAP, cast_thunder_clap),
    cast_targeted!(AbilityId::CINDER_BREW, cast_cinder_brew),
    cast_self!(AbilityId::DRUNKEN_BRAWLER, cast_drunken_brawler),
    cast_self!(AbilityId::PRIMAL_SPLIT, cast_primal_split),
    cast_targeted!(AbilityId::HURL_BOULDER, cast_hurl_boulder),
    cast_targeted!(AbilityId::DISPEL_MAGIC, cast_dispel_magic),
    cast_targeted!(AbilityId::STORM_CYCLONE, cast_storm_cyclone),
    cast_self!(AbilityId::WIND_WALK, cast_wind_walk),
    cast_targeted!(AbilityId::CINDER_DASH, cast_cinder_dash),
    cast_self!(AbilityId::PRIMAL_SPLIT_CANCEL, cast_primal_split_cancel),
    cast_targeted!(AbilityId::EARTHBIND, cast_earthbind),
    cast_targeted!(AbilityId::POOF, cast_poof),
    cast_self!(AbilityId::MEEPO_PETRIFY, cast_meepo_petrify),
    cast_targeted!(AbilityId::DIVIDED_WE_STAND, cast_divided_we_stand),
    courier_cast!(
        AbilityId::COURIER_GO_TO_SECRET_SHOP,
        courier_go_to_secret_shop
    ),
    courier_cast!(AbilityId::COURIER_AUTODELIVER, courier_toggle_autodeliver),
    courier_cast!(
        AbilityId::COURIER_TAKE_STASH_AND_TRANSFER,
        courier_take_stash
    ),
    courier_cast!(AbilityId::COURIER_RETURN_STASH, courier_return_items),
    cast_targeted!(
        no_level: AbilityId::COURIER_TRANSFER_TO_OTHER,
        courier_transfer_to_other
    ),
    cast_targeted!(AbilityId::FLING_RELEASE, cast_fling_release),
    cast_targeted!(
        no_level: dotaoss_core::NECRONOMICON_ARCHER_PURGE,
        cast_necronomicon_archer_purge
    ),
];

/// Builds the full `[AbilityHooks; ABILITY_COUNT]` lookup table from `hooks`, verifying that
/// no ability has duplicate rows, no neutral ability is in `hooks`, and every active
/// (non-passive, non-innate, non-retired) hero/courier/objective ability has a hook while
/// passive, innate, and retired abilities default to [`INERT`].
pub(crate) const fn build_ability_hooks(
    hooks: &[(AbilityId, AbilityHooks)],
) -> [AbilityHooks; ABILITY_COUNT] {
    let mut every = [INERT; ABILITY_COUNT];
    let mut hooked = [false; ABILITY_COUNT];
    let mut at = 0;
    while at < hooks.len() {
        let id = hooks[at].0.0 as usize;
        assert!(id < ABILITY_COUNT && !hooked[id], "one row an ability");
        hooked[id] = true;
        every[id] = hooks[at].1;
        at += 1;
    }
    let mut id = 0;
    while id < ABILITY_COUNT {
        let neutral = NeutralAbility::of(AbilityId(id as u16)).is_some();
        let def = &dotaoss_core::ABILITIES[id];
        let default_inert = def.passive || def.innate || def.retired;
        if neutral {
            assert!(!hooked[id], "a neutral ability uses no HOOKS row");
        } else if !default_inert {
            assert!(hooked[id], "a row for every active ability but a neutral's");
        }
        id += 1;
    }
    every
}

/// Every ability's hooks, indexed by [`AbilityId`] like
/// [`dotaoss_core::ABILITIES`]: a hero's or courier's from [`HOOKS`] (with
/// passives and innates defaulting to [`INERT`]), a neutral's inert.
static ABILITY_HOOKS: [AbilityHooks; ABILITY_COUNT] = build_ability_hooks(HOOKS);

/// What one ability does, or nothing if no such ability exists. A neutral's
/// goes off through its mechanics, before any hook: what is left to a hook
/// is to run on and end, which none of them does.
pub fn ability_hooks(id: AbilityId) -> Option<&'static AbilityHooks> {
    ABILITY_HOOKS.get(usize::from(id.0))
}

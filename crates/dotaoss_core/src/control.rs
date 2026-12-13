//! Action permissions from resolved or observed control states.

use dotaoss_proto::{EffectId, Order, StatusFlags, UnitView};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Walk,
    Attack,
    Cast,
    Item,
    Toggle,
    Interact,
    Transfer,
    Learn,
    SeatOrder,
}

impl Act {
    pub const fn of(order: &Order) -> Self {
        match order {
            Order::Move { .. } | Order::MoveDirection { .. } | Order::Patrol { .. } => Self::Walk,
            Order::Attack { .. } => Self::Attack,
            Order::Cast { .. } => Self::Cast,
            Order::Use { .. } | Order::SwitchWard { .. } | Order::ConsumeEdda { .. } => Self::Item,
            Order::ToggleAuto { .. } => Self::Toggle,
            Order::Put { .. } | Order::Take { .. } => Self::Transfer,
            Order::Learn { .. } | Order::LearnTalent { .. } | Order::LearnAttributeBonus => {
                Self::Learn
            }
            Order::Buy { .. }
            | Order::Sell { .. }
            | Order::EjectFromStash { .. }
            | Order::ChooseUpgrade { .. }
            | Order::Swap { .. }
            | Order::Disassemble { .. }
            | Order::SetCombineLock { .. }
            | Order::Cheat { .. }
            | Order::Glyph
            | Order::DebugPause
            | Order::Scan { .. }
            | Order::Buyback
            | Order::CraftNeutral { .. } => Self::SeatOrder,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActionControl {
    pub dead: bool,
    pub held: bool,
    pub feared: bool,
    pub taunted: bool,
    pub hexed: bool,
    pub rooted: bool,
    pub leashed: bool,
    pub disarmed: bool,
    pub silenced: bool,
    pub muted: bool,
}

impl ActionControl {
    pub const fn allows(self, act: Act) -> bool {
        let free = !self.held && !self.feared;
        let body = !self.dead && !self.taunted;
        match act {
            Act::Walk => body && free && !self.rooted,
            Act::Attack => body && free && !self.disarmed && !self.hexed,
            Act::Cast => body && free && !self.silenced && !self.hexed,
            Act::Item => body && free && !self.muted && !self.hexed,
            Act::Interact => body && free && !self.hexed,
            Act::Toggle | Act::Transfer => body,
            Act::Learn | Act::SeatOrder => true,
        }
    }

    /// What these controls, which hold for certain, and the `possible` ones that may hold
    /// unseen say of `act`. The server knows every control and passes the same facts twice.
    pub const fn admission(self, possible: Self, act: Act) -> Admission {
        if !self.allows(act) {
            Admission::Barred
        } else if !possible.allows(act) {
            Admission::Undecided
        } else {
            Admission::Allowed
        }
    }

    /// Controls that suspend a unit's orders instead of refusing them: stunned, feared or
    /// taunted, the unit takes none up. An order queued for it, or held behind a cast point,
    /// waits for them to end and is checked then.
    pub const fn suspends_orders(self) -> bool {
        self.held || self.feared || self.taunted
    }

    /// Stationary controls specific to starting a teleport, including a gate's channel.
    pub const fn allows_teleport(self) -> bool {
        !self.dead && !self.rooted && !self.leashed
    }

    /// Stationary controls that allow an already-running teleport channel to continue
    /// (root interrupts a running TP; leash does not).
    pub const fn allows_running_teleport(self) -> bool {
        !self.dead && !self.rooted
    }

    /// Controls that permit Io's delayed Relocate outbound countdown to continue
    /// (stuns, hexes, fears, taunts, and roots cancel it; silence and leash are
    /// checked at the teleport completion moment in Dota 7.42a).
    pub const fn allows_relocate_delay(self) -> bool {
        !self.dead && !self.held && !self.feared && !self.taunted && !self.hexed && !self.rooted
    }

    /// Hard controls that interrupt an active channel (distinct from silence and leash).
    /// Item channels (e.g. Town Portal Scroll, Meteor Hammer) use this check.
    pub const fn interrupts_channel(self) -> bool {
        self.dead || self.held || self.feared || self.taunted || self.hexed
    }

    /// Controls that interrupt a channeled hero or creep ability: hard controls plus silence
    /// (Dota 7.42a: silence interrupts channeled abilities, but not channeled items).
    pub const fn interrupts_ability_channel(self) -> bool {
        self.interrupts_channel() || self.silenced
    }

    /// A movement channel also ends when its caster is rooted.
    pub const fn interrupts_movement_channel(self) -> bool {
        self.rooted || self.interrupts_channel()
    }

    /// A movement ability channel ends on root, silence, or any hard interrupting control.
    pub const fn interrupts_movement_ability_channel(self) -> bool {
        self.rooted || self.interrupts_ability_channel()
    }
}

/// What controls say of an act when some are known and others may hold unseen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    /// No control that holds, or that may hold, bars it.
    Allowed,
    /// A control known to hold bars it.
    Barred,
    /// Only a control that may hold, hidden from the observer, bars it.
    Undecided,
}

/// The registered effect IDs that hold their bearer in place though their modifier is none of the
/// stuns: a Hookshot's grip.
pub const fn is_grip_effect(effect: EffectId) -> bool {
    matches!(effect, EffectId::HOOKSHOT)
}

/// The registered effect IDs that force their bearer to attack a taunter.
pub const fn is_taunt_effect(effect: EffectId) -> bool {
    matches!(
        effect,
        EffectId::BERSERKERS_CALL
            | EffectId::DUEL
            | EffectId::WINTERS_CURSE_TAUNT
            | EffectId::RINGMASTER_WHEEL_MESMERIZE
            | EffectId::HUSKAR_LIFE_BREAK_TAUNT
    )
}

/// Whether a leash effect proves its bearer leashed. Soulbind pierces Debuff Immunity
/// (`pierces_immunity` in its data). Pounce and Dream Coil do not, and lie dormant under
/// it: they prove a leash only while `MAGIC_IMMUNE`, which every Debuff Immunity sets, is
/// clear. Under it the leash may or may not hold (a Scepter's Dream Coil can pierce), which
/// callers read as a possible leash through [`crate::projected_order_controls`].
pub const fn proves_leash(effect: EffectId, immune: bool) -> bool {
    match effect {
        EffectId::SOULBIND => true,
        EffectId::POUNCE_LEASH | EffectId::DREAM_COIL | EffectId::TIDEHUNTER_DEAD_IN_THE_WATER => {
            !immune
        }
        _ => false,
    }
}

/// Control facts visible in the current unit projection: each one proven, never one an
/// immunity the view shows might suppress.
pub fn observed_control(unit: &UnitView) -> ActionControl {
    let has = |flag| unit.statuses.bits & flag != 0;
    ActionControl {
        dead: unit.hp <= 0,
        held: has(StatusFlags::STUNNED),
        feared: has(StatusFlags::FEARED),
        rooted: has(StatusFlags::ROOTED),
        disarmed: has(StatusFlags::DISARMED),
        silenced: has(StatusFlags::SILENCED),
        taunted: has(StatusFlags::TAUNTED),
        leashed: has(StatusFlags::LEASHED),
        hexed: has(StatusFlags::HEXED),
        muted: has(StatusFlags::MUTED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Walk, Attack, Cast, Item, Toggle, Interact, Transfer, Learn, SeatOrder
    const ACTS: [Act; 9] = [
        Act::Walk,
        Act::Attack,
        Act::Cast,
        Act::Item,
        Act::Toggle,
        Act::Interact,
        Act::Transfer,
        Act::Learn,
        Act::SeatOrder,
    ];

    const CLEAR: ActionControl = ActionControl {
        dead: false,
        held: false,
        feared: false,
        taunted: false,
        hexed: false,
        rooted: false,
        leashed: false,
        disarmed: false,
        silenced: false,
        muted: false,
    };
    // One ASCII cell per action, followed by the independent teleport check.
    const ROWS: [(&str, ActionControl, &str, bool); 11] = [
        ("unrestricted", CLEAR, "111111111", true),
        (
            "dead",
            ActionControl {
                dead: true,
                ..CLEAR
            },
            "000000011",
            false,
        ),
        (
            "held",
            ActionControl {
                held: true,
                ..CLEAR
            },
            "000010111",
            true,
        ),
        (
            "feared",
            ActionControl {
                feared: true,
                ..CLEAR
            },
            "000010111",
            true,
        ),
        (
            "taunted",
            ActionControl {
                taunted: true,
                ..CLEAR
            },
            "000000011",
            true,
        ),
        (
            "hexed",
            ActionControl {
                hexed: true,
                ..CLEAR
            },
            "100010111",
            true,
        ),
        (
            "rooted",
            ActionControl {
                rooted: true,
                ..CLEAR
            },
            "011111111",
            false,
        ),
        (
            "leashed",
            ActionControl {
                leashed: true,
                ..CLEAR
            },
            "111111111",
            false,
        ),
        (
            "disarmed",
            ActionControl {
                disarmed: true,
                ..CLEAR
            },
            "101111111",
            true,
        ),
        (
            "silenced",
            ActionControl {
                silenced: true,
                ..CLEAR
            },
            "110111111",
            true,
        ),
        (
            "muted",
            ActionControl {
                muted: true,
                ..CLEAR
            },
            "111011111",
            true,
        ),
    ];

    #[test]
    fn order_legality_control_matrix_pins_every_action_for_every_control() {
        for (row, control, expected, teleport) in ROWS {
            assert_eq!(expected.len(), ACTS.len());
            for (act, cell) in ACTS.into_iter().zip(expected.bytes()) {
                assert_eq!(control.allows(act), cell == b'1', "{row}: {act:?}");
            }
            assert_eq!(control.allows_teleport(), teleport, "{row}: teleport");
        }
    }

    #[test]
    fn channel_interruption_distinguishes_hard_controls_from_silence_and_leash() {
        assert!(!CLEAR.interrupts_channel());
        for interrupting in [
            ActionControl {
                dead: true,
                ..CLEAR
            },
            ActionControl {
                held: true,
                ..CLEAR
            },
            ActionControl {
                feared: true,
                ..CLEAR
            },
            ActionControl {
                taunted: true,
                ..CLEAR
            },
            ActionControl {
                hexed: true,
                ..CLEAR
            },
        ] {
            assert!(interrupting.interrupts_channel());
        }
        for non_interrupting in [
            ActionControl {
                silenced: true,
                ..CLEAR
            },
            ActionControl {
                leashed: true,
                ..CLEAR
            },
            ActionControl {
                rooted: true,
                ..CLEAR
            },
            ActionControl {
                disarmed: true,
                ..CLEAR
            },
            ActionControl {
                muted: true,
                ..CLEAR
            },
        ] {
            assert!(!non_interrupting.interrupts_channel());
        }
        let silenced = ActionControl {
            silenced: true,
            ..CLEAR
        };
        assert!(silenced.interrupts_ability_channel());
        assert!(silenced.interrupts_movement_ability_channel());
        for non_ability_interrupting in [
            ActionControl {
                leashed: true,
                ..CLEAR
            },
            ActionControl {
                rooted: true,
                ..CLEAR
            },
            ActionControl {
                disarmed: true,
                ..CLEAR
            },
            ActionControl {
                muted: true,
                ..CLEAR
            },
        ] {
            assert!(!non_ability_interrupting.interrupts_ability_channel());
        }
    }

    #[test]
    fn running_teleport_and_relocate_delay_separate_root_leash_and_silence() {
        let rooted = ActionControl {
            rooted: true,
            ..CLEAR
        };
        let leashed = ActionControl {
            leashed: true,
            ..CLEAR
        };
        let silenced = ActionControl {
            silenced: true,
            ..CLEAR
        };
        assert!(!rooted.allows_teleport());
        assert!(!rooted.allows_running_teleport());
        assert!(!rooted.allows_relocate_delay());

        assert!(!leashed.allows_teleport());
        assert!(leashed.allows_running_teleport());
        assert!(leashed.allows_relocate_delay());

        assert!(silenced.allows_teleport());
        assert!(silenced.allows_running_teleport());
        assert!(silenced.allows_relocate_delay());
        assert!(!silenced.interrupts_channel());
        assert!(silenced.interrupts_ability_channel());
    }

    #[test]
    fn a_possible_control_leaves_an_act_undecided_unless_a_known_one_bars_it() {
        let taunted = ActionControl {
            taunted: true,
            ..CLEAR
        };
        let silenced = ActionControl {
            silenced: true,
            ..CLEAR
        };
        for act in ACTS {
            assert_eq!(CLEAR.admission(CLEAR, act), Admission::Allowed, "{act:?}");
            assert_eq!(
                taunted.admission(CLEAR, act),
                if taunted.allows(act) {
                    Admission::Allowed
                } else {
                    Admission::Barred
                },
                "{act:?}: known taunt"
            );
            assert_eq!(
                CLEAR.admission(taunted, act),
                if taunted.allows(act) {
                    Admission::Allowed
                } else {
                    Admission::Undecided
                },
                "{act:?}: hidden taunt"
            );
            assert_eq!(
                taunted.admission(silenced, act),
                taunted.admission(CLEAR, act),
                "{act:?}: a known bar is not softened by a hidden control"
            );
        }
        assert_eq!(
            CLEAR.admission(taunted, Act::Walk),
            Admission::Undecided,
            "a hidden taunt may bar a walk"
        );
        assert_eq!(
            CLEAR.admission(silenced, Act::Walk),
            Admission::Allowed,
            "a hidden silence cannot bar a walk"
        );
    }

    #[test]
    fn stun_fear_and_taunt_suspend_orders_but_silence_hex_and_root_do_not() {
        assert!(!CLEAR.suspends_orders());
        for (control, suspends) in [
            (
                ActionControl {
                    held: true,
                    ..CLEAR
                },
                true,
            ),
            (
                ActionControl {
                    feared: true,
                    ..CLEAR
                },
                true,
            ),
            (
                ActionControl {
                    taunted: true,
                    ..CLEAR
                },
                true,
            ),
            (
                ActionControl {
                    silenced: true,
                    ..CLEAR
                },
                false,
            ),
            (
                ActionControl {
                    hexed: true,
                    ..CLEAR
                },
                false,
            ),
            (
                ActionControl {
                    rooted: true,
                    ..CLEAR
                },
                false,
            ),
            (
                ActionControl {
                    muted: true,
                    ..CLEAR
                },
                false,
            ),
        ] {
            assert_eq!(control.suspends_orders(), suspends, "{control:?}");
        }
    }

    #[test]
    fn only_soulbind_proves_a_leash_under_debuff_immunity() {
        for (effect, immune, leashed) in [
            (EffectId::SOULBIND, false, true),
            (EffectId::SOULBIND, true, true),
            (EffectId::DREAM_COIL, false, true),
            (EffectId::DREAM_COIL, true, false),
            (EffectId::POUNCE_LEASH, false, true),
            (EffectId::POUNCE_LEASH, true, false),
            (EffectId::TIDEHUNTER_DEAD_IN_THE_WATER, false, true),
            (EffectId::TIDEHUNTER_DEAD_IN_THE_WATER, true, false),
            (EffectId::DUEL, false, false),
        ] {
            assert_eq!(
                proves_leash(effect, immune),
                leashed,
                "{effect:?} immune {immune}"
            );
        }
    }
}

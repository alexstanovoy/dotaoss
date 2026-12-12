use std::collections::BTreeMap;
use std::path::Path;

use bota_proto::StatusFlags;
use syn::visit_mut::VisitMut;

use super::*;
use crate::{ABILITIES, Control, effect_def};

#[test]
fn control_catalogue_covers_items_and_caster_modifiers() {
    for item in ITEMS.iter().filter(|item| !item.retired) {
        if let UseSpec::Cyclone { ally_castable, .. } = item.effect {
            assert_controls(cyclone_effect(ally_castable), ModFlags::STUNNED);
        }
        for template in item.modifiers {
            if template.hex_movespeed.is_some() {
                assert_controls(template.effect, ModFlags::HEXED.and(ModFlags::MUTED));
            }
            if template.debuff_immune {
                assert_controls(template.effect, ModFlags::DEBUFF_IMMUNE);
            }
        }
    }
    for ability in ABILITIES.iter().filter(|def| !def.retired) {
        for &(kind, _) in ability.caster_modifiers {
            if kind.mutes() {
                assert_controls(kind.effect_id(), ModFlags::MUTED);
            }
            if kind.controls(Control::Stun) && kind.statuses() & StatusFlags::STUNNED == 0 {
                assert_controls(kind.effect_id(), ModFlags::STUNNED);
            }
        }
    }
}

fn assert_controls(effect: EffectId, flags: ModFlags) {
    assert!(
        effect_def(effect).is_some(),
        "missing live effect {effect:?}"
    );
    assert!(
        projected_order_controls(effect).has(flags),
        "{effect:?} lacks {flags:?}"
    );
}

// Match producer sites in source so adding a new control or factory call requires an audit.
type ControlSource = (
    &'static str,
    &'static str,
    usize,
    &'static [(EffectId, ModFlags)],
);

macro_rules! control_sources {
    ($($path:literal => $marker:ident $count:literal $(, $effect:ident : $flags:expr)*;)*) => {
        &[$(($path, stringify!($marker), $count, &[$((EffectId::$effect, $flags)),*])),*]
    };
}

use ModFlags as F;
const SOURCES: &[ControlSource] = control_sources! {
    "components/slark.rs" => PounceLeash 1, POUNCE_LEASH: F::LEASHED;
    "systems/ancient_apparition.rs" => ColdFeet 1, COLD_FEET: F::LEASHED;
    "systems/axe.rs" => apply_taunt 1, BERSERKERS_CALL: F::TAUNTED;
    "systems/brewlings.rs" => Cyclone 1, STORM_CYCLONE: F::STUNNED;
    "systems/brewmaster.rs" => Feared 1, FEARED: F::FEARED;
    "systems/dark_willow.rs" => FEARED 1, DARK_WILLOW_FEAR: F::FEARED;
    "systems/dazzle.rs" => MUTED 1, NOTHL_PROJECTION_BODY: F::MUTED;
    "systems/dazzle.rs" => apply_hex 1, POISON_TOUCH_HEX: F::HEXED.and(F::MUTED);
    "systems/disruptor.rs" => MUTED 1, STATIC_STORM: F::MUTED;
    "systems/doom_bringer.rs" => MUTED 1, DOOM: F::MUTED;
    "systems/fiend.rs" => Feared 1, FEARED: F::FEARED;
    "systems/grimstroke.rs" => LEASHED 1, SOULBIND: F::LEASHED;
    "systems/huskar.rs" => Taunted 1, HUSKAR_LIFE_BREAK_TAUNT: F::TAUNTED;
    "systems/invoker_ticks.rs" => Cyclone 1, INVOKER_TORNADO: F::STUNNED;
    "systems/item_runtime/movement.rs" => Cyclone 1, CYCLONE: F::STUNNED, WIND_WAKER: F::STUNNED;
    "systems/keeper_of_the_light.rs" => MUTED 1, WILL_O_WISP: F::MUTED;
    "systems/kez_ticks.rs" => MUTED 1, RAPTOR_DANCE: F::MUTED;
    "systems/legion_commander.rs" => MUTED 1, DUEL: F::MUTED;
    "systems/legion_commander.rs" => TAUNTED 1, DUEL: F::TAUNTED;
    "systems/lion.rs" => apply_hex 1, LION_VOODOO: F::HEXED.and(F::MUTED);
    "systems/lone_druid.rs" => FEARED 1, LONE_DRUID_SAVAGE_ROAR_FEAR: F::FEARED;
    // Feared comparisons and generic hex/taunt factories. The callers supply the effect.
    "systems/modifiers/mod.rs" => Hexed 1;
    "systems/modifiers/mod.rs" => Taunted 1;
    "systems/modifiers/mod.rs" => apply_hex_kind 1;
    "systems/monkey_king.rs" => MUTED 1, WUKONGS_COMMAND_SOLDIER: F::MUTED;
    "systems/muerta.rs" => FEARED 1, DEAD_SHOT_FEAR: F::FEARED;
    "systems/obsidian_destroyer.rs" => MUTED 1, ASTRAL_IMPRISONMENT_PRISON: F::MUTED;
    "systems/phoenix.rs" => MUTED 1, SUPERNOVA_HIDING: F::MUTED;
    "systems/puck.rs" => LEASHED 1, DREAM_COIL: F::LEASHED;
    "systems/ringmaster.rs" => FEARED 1, RINGMASTER_WHIP_FEAR: F::FEARED;
    "systems/ringmaster.rs" => MUTED 2, RINGMASTER_ESCAPE_ACT: F::MUTED, RINGMASTER_WHEEL_MESMERIZE: F::MUTED;
    "systems/shadow_shaman.rs" => Hexed 1, SHADOW_SHAMAN_VOODOO: F::HEXED.and(F::MUTED);
    "systems/shadow_shaman.rs" => apply_hex_kind 1;
    "systems/shadow_shaman.rs" => HEXED 1, FOWL_PLAY_CHICKEN: F::HEXED;
    "systems/shadow_shaman.rs" => MUTED 1, FOWL_PLAY_CHICKEN: F::MUTED;
    "systems/spectre.rs" => FEARED 1, HAUNT_FEAR: F::FEARED;
    "systems/support.rs" => apply_hex 1;
    "systems/terrorblade.rs" => FEARED 1, TERROR_WAVE_FEAR: F::FEARED;
    "systems/winter_wyvern.rs" => TAUNTED 1, WINTERS_CURSE_TAUNT: F::TAUNTED;
};

#[test]
fn projected_controls_cover_server_producers() {
    // Data-driven producers are visible in the compiled rows, including the hero declarations.
    for effect in crate::EFFECTS.iter().filter(|row| !row.retired) {
        let projected = crate::State::from(projected_order_controls(effect.id));
        for phase in [
            crate::Phase::Windup,
            crate::Phase::Fading,
            crate::Phase::Held,
        ] {
            let states = effect.states.at(phase).with_implied();
            assert!(
                !states.without(projected).intersects(crate::State::CONTROLS),
                "{:?} lacks controls for {phase:?}",
                effect.id
            );
        }
    }
    let stored = EffectId::LONE_DRUID_STORED_SPIRIT;
    assert_controls(stored, F::MUTED.and(F::DISARMED).and(F::ROOTED));
    assert!(!projected_order_controls(stored).has(F::STUNNED));

    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bota_server/src/game");
    let mut actual = BTreeMap::new();
    for path in source_files(&game) {
        let source = std::fs::read_to_string(&path).unwrap();
        let mut file = syn::parse_file(&source).unwrap();
        let mut markers = Markers::default();
        markers.visit_file_mut(&mut file);
        let relative = path.strip_prefix(&game).unwrap().to_str().unwrap();
        for (marker, count) in markers.0 {
            actual.insert((relative.to_owned(), marker), count);
        }
    }
    let expected = SOURCES
        .iter()
        .map(|&(path, name, count, effects)| {
            for &(effect, flags) in effects {
                assert_controls(effect, flags);
            }
            ((path.to_owned(), name.to_owned()), count)
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(actual, expected);
    assert_controls(EffectId::HOOKSHOT, ModFlags::STUNNED);
}

fn source_files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut pending = vec![root.to_owned()];
    let mut files = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() && entry.file_name() != "tests" {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && !matches!(
                    path.file_stem().and_then(|name| name.to_str()),
                    Some("tests" | "hash")
                )
            {
                files.push(path);
            }
        }
    }
    files
}

#[derive(Default)]
struct Markers(BTreeMap<String, usize>);

impl Markers {
    fn track(&mut self, leaf: String) {
        *self.0.entry(leaf).or_default() += 1;
    }
}

impl VisitMut for Markers {
    fn visit_pat_mut(&mut self, _: &mut syn::Pat) {}

    fn visit_item_mod_mut(&mut self, item: &mut syn::ItemMod) {
        if item.ident != "tests" {
            syn::visit_mut::visit_item_mod_mut(self, item);
        }
    }

    fn visit_expr_method_call_mut(&mut self, call: &mut syn::ExprMethodCall) {
        match call.method.to_string().as_str() {
            "has" => {
                self.visit_expr_mut(&mut call.receiver);
                return;
            }
            "apply_hex" | "apply_hex_kind" | "apply_taunt" => self.track(call.method.to_string()),
            _ => (),
        }
        syn::visit_mut::visit_expr_method_call_mut(self, call);
    }

    fn visit_expr_path_mut(&mut self, expr: &mut syn::ExprPath) {
        let (parent, leaf) = path_tail(&expr.path);
        if parent == "ModFlags"
            && matches!(
                leaf.as_str(),
                "FEARED" | "HEXED" | "LEASHED" | "MUTED" | "TAUNTED"
            )
            || matches!(parent.as_str(), "Mk" | "ModifierKind")
                && matches!(leaf.as_str(), "Feared" | "HookFollowthrough")
        {
            self.track(leaf);
        }
    }

    fn visit_expr_struct_mut(&mut self, expr: &mut syn::ExprStruct) {
        let (parent, leaf) = path_tail(&expr.path);
        if matches!(parent.as_str(), "Mk" | "ModifierKind")
            && matches!(
                leaf.as_str(),
                "Cyclone" | "Hexed" | "PounceLeash" | "Taunted" | "ColdFeet"
            )
        {
            self.track(leaf);
        }
        syn::visit_mut::visit_expr_struct_mut(self, expr);
    }
}

fn path_tail(path: &syn::Path) -> (String, String) {
    let mut pieces = path
        .segments
        .iter()
        .rev()
        .map(|segment| segment.ident.to_string());
    let leaf = pieces.next().unwrap_or_default();
    let parent = pieces.next().unwrap_or_default();
    (parent, leaf)
}

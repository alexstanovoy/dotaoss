#!/usr/bin/env python3
"""Forbid new numeric gameplay constants, numeric `const fn`s, inline numeric radius/unit/ms
literals, and manual `Dec(...)` / `Lv::new(...)` value construction in `dotaoss_core`,
`dotaoss_world`, `dotaoss_sim`, and hero kit crates (`crates/kits/*`, `crates/dotaoss_kits_*`).

Gameplay numbers in rules, simulation, and hero/item/objective systems must flow from
`dotaoss_data` (generated `*_V` structs, `rules_data`, `measured!`, `engine_constants`) — never
added as bare numeric `const`/`static` declarations (regardless of name suffix, preventing
rename laundering), mixed expressions like `FOO_V.x + 150`, numeric `const fn` bodies, inline
`Radius::*(N)` / `r::units(N)` / `ticks_of_ms(N)` literals, or `Dec(...)` / `Lv::new(...)` calls.

Allowlists (all strictly zero-growth / monotonic-shrink):
- `VERIFIED_MATH_OR_INTERNAL_CONSTS`: pure math/trig identities, HUD slot indices, PRD stream
  IDs, enum discriminants, and structural hash/buffer layout constants in `systems/`.
- `LEGACY_UNVERIFIED_CONSTS`: pre-existing unverified numeric `const`/`static` gameplay values
  in `systems/` tracked under a strict monotonic-shrink ratchet (NEVER add new entries here).
- `LEGACY_NUMERIC_CONST_FNS`: pre-existing `const fn` items in `systems/` whose body contains
  numeric literals (shrink-only).
- `LEGACY_INLINE_LITERAL_CAPS`: exact per-file counts of pre-existing inline `Radius::*(N)`,
  `r::units(N)` / `rules::units(N)`, and `ticks_of_ms(N)` literals in `systems/` (shrink-only).
- `tools/legacy_gameplay_consts.tsv`: shrink-only baseline for pre-existing numeric consts,
  numeric `const fn`s, inline literals outside `systems/` (`dotaoss_core` and non-`systems`
  `dotaoss_world`), and pre-existing `Dec(...)` / `Lv::new(...)` value constructor calls outside
  `dotaoss_data`.
"""

from pathlib import Path
import re
import sys

TOOLS = Path(__file__).resolve().parent
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import baseline_guard  # noqa: E402
from debug_assert_audit import strip_non_code
from no_hand_unitdefs import is_test_only_path, strip_cfg_test

ROOT = TOOLS.parent
SYSTEMS_DIR = Path("crates/dotaoss_sim/src/game/systems")
EXTRA_BASELINE_REL = "tools/legacy_gameplay_consts.tsv"
EXTRA_BASELINE_PATH = Path(EXTRA_BASELINE_REL)

# Reviewed bootstrap pin for `tools/legacy_gameplay_consts.tsv` while absent on `origin/main`.
BOOTSTRAP_LEGACY_COUNT = 1362
BOOTSTRAP_LEGACY_SHA256 = "680df18fa67c0b99b46718cccbf45f197b76a02327f1c9cb68689a51a2695c67"
LEGACY_MILLI_BRIDGE_FILE = "crates/dotaoss_core/src/item_data.rs"

# Generated bridge files in `dotaoss_core` that only forward `dotaoss_data` rows/bytes.
SKIPPED_GENERATED_PATHS = frozenset(
    {
        "crates/dotaoss_core/src/unit_data.rs",
        "crates/dotaoss_core/src/data_watch.rs",
    }
)

# Structural non-gameplay types exempted by type (never by identifier name).
NON_GAMEPLAY_TYPES = frozenset(
    {
        "ItemId",
        "dotaoss_proto::ItemId",
        "UnitDef",
        "dotaoss_core::UnitDef",
        "Stats",
        "Self",
        "StatPanel",
        "dotaoss_core::StatPanel",
        "&[FallHook]",
        "&[dotaoss_sim::game::FallHook]",
    }
)

INT_SUFFIX = r"(?:[iu](?:8|16|32|64|128|size))"
NUM_SUFFIX = r"(?:[iu](?:8|16|32|64|128|size)|f(?:32|64))"

# Match `const`, `static`, and `static mut`, allowing `;` inside array types `[T; N]`.
DECL_RE = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const|static)(?:\s+mut)?\s+([A-Z][A-Z0-9_]*)\s*:\s*([^=]+?)\s*=\s*([^;]+);",
    re.M,
)
CONST_FN_HEAD_RE = re.compile(
    r"\bconst\s+fn\s+([a-zA-Z_][a-zA-Z0-9_]*)\s*(?:<[^>]*>)?\s*\("
)
INLINE_LITERAL_RE = re.compile(
    r"(?:"
    rf"Radius::(?:aoe|widened|Widened|exact|Exact)\s*\(\s*(?:0x[0-9a-fA-F_]+|[1-9][\d_]*){INT_SUFFIX}?\s*\)"
    rf"|(?<![A-Za-z0-9_.])(?:(?:dotaoss_core::rules|rules|r)::)?units\s*\(\s*-?(?:0x[0-9a-fA-F_]+|[1-9][\d_]*){INT_SUFFIX}?\s*\)"
    rf"|(?:dotaoss_core::)?ticks_of_ms\s*\(\s*(?:0x[0-9a-fA-F_]+|[1-9][\d_]*){INT_SUFFIX}?\s*\)"
    rf"|(?:dotaoss_proto::)?Fixed::from_int\s*\(\s*-?(?:0x[0-9a-fA-F_]+|[1-9][\d_]*){INT_SUFFIX}?\s*\)"
    rf"|(?:dotaoss_proto::)?GameSpan::from_millis\s*\(\s*(?:0x[0-9a-fA-F_]+|[1-9][\d_]*){INT_SUFFIX}?\s*\)"
    r")"
)
NUM_LITERAL_RE = re.compile(rf"\b(?:0x[0-9a-fA-F_]+|\d[\d_]*){NUM_SUFFIX}?\b")
BITMASK_RE = re.compile(rf"^\s*1{INT_SUFFIX}?\s*<<\s*\d+{INT_SUFFIX}?\s*$")
DATA_SOURCE_RE = re.compile(
    r"(?:_V\.|_DATA\.|unit_data::|item_data::|neutral_data::|roshan_data::|"
    r"creep_data::|map_data::|engine_constants::|NPC_DOTA_HERO_|ITEM_[A-Z0-9_]+|_RAW\b|"
    r"dotaoss_data::|rules_data::|measured::|data::[A-Z0-9_]+|dotaoss_proto::|TickRate::|"
    r"rules::[A-Z0-9_]+|r::[A-Z0-9_]+|dotaoss_core::rules::[A-Z0-9_]+|"
    r"[A-Z][A-Z0-9_]+\.cast_range\b)"
)
VALUE_CTOR_RE = re.compile(
    r"\b(?:(?:dotaoss_data|dotaoss_core)::)?Dec\s*\(|\b(?:(?:dotaoss_data|dotaoss_core)::)?Lv::new\s*\("
)
LEGACY_MILLI_RE = re.compile(r"\bfrom_legacy_milli\b")
DEC_ALIAS_RE = re.compile(r"\buse\b[^;]*\b(?:Dec|Lv)\s+as\s+[A-Za-z_][A-Za-z0-9_]*")
# Only pure array/level indexing and trivial `.max(0|1)` floor guards on VPK sources are benign;
# mixed arithmetic (`FOO_V.x + 150`) and arbitrary clamps (`FOO_V.x.min(1200)`) are flagged!
BENIGN_DATA_INDEX_RE = re.compile(
    r"(?:\.at\(\s*\d+\s*\)|\.max\(\s*[01]\s*\)|\[\s*\d+\s*\]|\.0\b)"
)

# Pure mathematical/geometric identities, HUD slot layouts, PRD stream IDs, enum discriminants,
# and structural buffer capacities (never game balance numbers).
VERIFIED_MATH_OR_INTERNAL_CONSTS: dict[tuple[str, str], str] = {
    ("crates/dotaoss_core/src/effect_stat.rs", "MAX_SLOW_RESIST_BUCKETS"): "fixed-capacity sorted slow-resist factor array length (32)",
    ("crates/dotaoss_core/src/effect_stat.rs", "SLOW_RESIST_SCALE"): "fixed-point precision scale 10^18 for overflow-free slow-resist product",
    ("crates/dotaoss_core/src/heroes/beastmaster/mod.rs", "THUNDERHIDE_DRUM"): "wire registry AbilityId(913) for beastmaster_thunderhide_drum from ids.txt",
    ("crates/dotaoss_sim/src/game/components/centaur.rs", "MAX_RETALIATE_AURAS"): "bounded DoS cap on lingering L25L Retaliate Aura entries (32)",
    ("crates/dotaoss_sim/src/game/components/crystal_maiden.rs", "MAX_GLACIAL_GUARD_CHUNKS"): "bounded DoS cap on Glacial Guard barrier chunks (128)",
    ("crates/dotaoss_sim/src/game/components/item_actives.rs", "MAX_PENDING_METEORS"): "bounded DoS cap on pending Meteor Hammer drops (64)",
    ("crates/dotaoss_sim/src/game/systems/luna.rs", "MAX_MOON_GLAIVES"): "bounded DoS cap on active Moon Glaive chains (64)",
    ("crates/dotaoss_sim/src/game/systems/batrider.rs", "MAX_FIREFLY_PATH"): "ring-buffer capacity (15s * 30Hz + 1)",
    ("crates/dotaoss_sim/src/game/systems/beastmaster.rs", "SIN16"): "16-point unit-circle sine table * 1000",
    ("crates/dotaoss_sim/src/game/systems/brewmaster.rs", "FIRE_STANCE"): "Drunken Brawler Fire stance discriminant (2)",
    ("crates/dotaoss_sim/src/game/systems/broodmother.rs", "MAX_SPIDERLING_MARKS_PER_VICTIM"): "bounded per-victim cap on independent Spawn Spiderlings marks (16)",
    ("crates/dotaoss_sim/src/game/systems/dazzle.rs", "MAX_WEAVE_STACKS_PER_UNIT"): "bounded per-unit cap on independent Innate Weave stack rows (64)",
    ("crates/dotaoss_sim/src/game/systems/disruptor.rs", "GLIMPSE_HISTORY_LEN"): "ring-buffer capacity derived from DISRUPTOR_GLIMPSE_V.backtrack_time",
    ("crates/dotaoss_sim/src/game/systems/faceless_void.rs", "TIME_LOCK_PRD_PLACE"): "internal PRD stream slot index",
    ("crates/dotaoss_sim/src/game/systems/gear.rs", "INCOMING_SLOT"): "internal inventory buffer slot offset",
    ("crates/dotaoss_sim/src/game/systems/gear.rs", "POOL_STRIDE"): "internal inventory pool stride",
    ("crates/dotaoss_sim/src/game/systems/invoker.rs", "INVOKED_HUD"): "Invoker HUD slot indices [3, 4]",
    ("crates/dotaoss_sim/src/game/systems/invoker.rs", "INVOKE_HUD"): "Invoker Invoke HUD slot index 5",
    ("crates/dotaoss_sim/src/game/systems/invoker.rs", "NATIVE_HUD"): "Invoker native HUD slot indices [0, 1, 2, 6, 7]",
    ("crates/dotaoss_sim/src/game/systems/item_runtime/neutral.rs", "BUBBLE_SCALE"): "percentage divisor 100",
    ("crates/dotaoss_sim/src/game/systems/meepo.rs", "MEEPO_GROUP"): "internal deterministic group ID bit prefix",
    ("crates/dotaoss_sim/src/game/systems/morphling.rs", "FORM_COMPANION_HUD"): "Morph HUD slot indices [3, 4, 6, 7]",
    ("crates/dotaoss_sim/src/game/systems/morphling.rs", "MAX_MORPH_ECHOES"): "bounded buffer cap 4 * MAX_MORPHLINGS",
    ("crates/dotaoss_sim/src/game/systems/morphling.rs", "OTHER_HUD"): "Morph HUD slot indices [0, 1, 2, 6, 7]",
    ("crates/dotaoss_sim/src/game/systems/naga_siren.rs", "SONG_PERCENT_DENOMINATOR"): "per-beat percent divisor 100 * (TPS / beat)",
    ("crates/dotaoss_sim/src/game/systems/oracle.rs", "CARD_DEATH"): "Diviner's Deck card enum discriminant 0",
    ("crates/dotaoss_sim/src/game/systems/oracle.rs", "CARD_THE_FOOL"): "Diviner's Deck card enum discriminant 1",
    ("crates/dotaoss_sim/src/game/systems/oracle.rs", "CARD_THE_LOVERS"): "Diviner's Deck card enum discriminant 3",
    ("crates/dotaoss_sim/src/game/systems/oracle.rs", "CARD_THE_TOWER"): "Diviner's Deck card enum discriminant 4",
    ("crates/dotaoss_sim/src/game/systems/oracle.rs", "CARD_THE_WORLD"): "Diviner's Deck card enum discriminant 2",
    ("crates/dotaoss_sim/src/game/systems/phoenix.rs", "PERCENT_MILLI"): "100% in milli-percent (100_000)",
    ("crates/dotaoss_sim/src/game/systems/rattletrap.rs", "OVERCLOCKED_ROCKET_OFFSETS"): "90 deg / 270 deg in brads",
    ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "RADIAL_8_MILLI"): "8 compass unit vectors * 1000",
    ("crates/dotaoss_sim/src/game/systems/searing_swoop.rs", "QUARTER_TURN"): "90 deg = 65536 / 4 brads",
    ("crates/dotaoss_sim/src/game/systems/sniper.rs", "HEADSHOT_PRD_STREAM"): "internal PRD stream slot index",
    ("crates/dotaoss_sim/src/game/systems/spirit_breaker.rs", "GREATER_BASH_PRD_PLACE"): "internal PRD stream slot index",
    ("crates/dotaoss_sim/src/game/systems/stats/mod.rs", "ABILITY_BUCKETS"): "internal hash-table bucket count",
    ("crates/dotaoss_sim/src/game/systems/stats/mod.rs", "EFFECT_BUCKETS"): "internal hash-table bucket count",
    ("crates/dotaoss_sim/src/game/systems/stats/mod.rs", "INLINE_MODIFIERS"): "SmallVec inline storage capacity",
    ("crates/dotaoss_sim/src/game/systems/strike.rs", "CARRIED_STRIKE_SLOTS"): "INVENTORY_SLOTS + 1 (neutral slot)",
    ("crates/dotaoss_sim/src/game/systems/strike.rs", "ITEM_PLACE"): "internal PRD stream slot base offset",
    ("crates/dotaoss_sim/src/game/systems/teleport.rs", "DIAGONAL_RAW"): "Fixed::ONE / sqrt(2) = 46341",
    ("crates/kits/dotaoss_kit09/src/tinker.rs", "OFFSETS"): "3 equilateral 120-deg unit vectors * 1000",
    ("crates/dotaoss_sim/src/game/systems/troll_warlord.rs", "MAX_TRANCE_UNITS"): "internal fixed-size buffer capacity",
    ("crates/dotaoss_sim/src/game/systems/witch_doctor.rs", "THIRD_MS_PER_TICK"): "exact ms/tick * 3 scaling (3000 / 30 = 100)",
}

# Pre-existing unverified numeric `const`/`static` gameplay values in `systems/` tracked under
# a strict monotonic-shrink ratchet (suffix-independent; NEVER add new entries here).
LEGACY_UNVERIFIED_CONSTS: frozenset[tuple[str, str]] = frozenset(
    {
        ("crates/dotaoss_sim/src/game/systems/abyssal_underlord.rs", "MAX_ATROPHY_STACKS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/abyssal_underlord.rs", "MAX_FIRESTORMS"),
        ("crates/dotaoss_sim/src/game/systems/abyssal_underlord.rs", "MAX_FIRESTORMS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/abyssal_underlord.rs", "MAX_PITS"),
        ("crates/dotaoss_sim/src/game/systems/abyssal_underlord.rs", "MAX_PITS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/alchemist.rs", "MAX_ACID_SPRAYS"),
        ("crates/dotaoss_sim/src/game/systems/alchemist.rs", "MAX_BREWS"),
        ("crates/dotaoss_sim/src/game/systems/ancient_apparition.rs", "BONE_CHILL_MAX_STACKS"),
        ("crates/dotaoss_sim/src/game/systems/ancient_apparition.rs", "COLD_FEET_OUTLASTS_DURATION_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/ancient_apparition.rs", "COLD_FEET_TICK_INTERVAL"),
        ("crates/dotaoss_sim/src/game/systems/ancient_apparition.rs", "MAX_ICE_BLASTS"),
        ("crates/dotaoss_sim/src/game/systems/ancient_apparition.rs", "MAX_ICE_VORTICES"),
        ("crates/dotaoss_sim/src/game/systems/antimage.rs", "MAX_COUNTERSPELL_ILLUSIONS"),
        ("crates/dotaoss_sim/src/game/systems/arc_warden.rs", "FIELD_LINGER_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/area_wave.rs", "MAX_AREA_WAVES"),
        ("crates/dotaoss_sim/src/game/systems/area_wave.rs", "MAX_AREA_WAVE_TARGETS"),
        ("crates/dotaoss_sim/src/game/systems/bane.rs", "MAX_FIENDS_GRIPS"),
        ("crates/dotaoss_sim/src/game/systems/bane.rs", "MAX_FIENDS_GRIP_ILLUSIONS"),
        ("crates/dotaoss_sim/src/game/systems/batrider.rs", "FIREFLY_FIRST_PULSE_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/batrider.rs", "MAX_FIREFLY_CASTS"),
        ("crates/dotaoss_sim/src/game/systems/batrider.rs", "MAX_LASSOS"),
        ("crates/dotaoss_sim/src/game/systems/beastmaster.rs", "MAX_AXES_AMP"),
        ("crates/dotaoss_sim/src/game/systems/beastmaster.rs", "MAX_THUNDERHIDES_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/beastmaster.rs", "MAX_WILD_AXES"),
        ("crates/dotaoss_sim/src/game/systems/beastmaster.rs", "RESUMMON_LOCK"),
        ("crates/dotaoss_sim/src/game/systems/beastmaster.rs", "SLAM_INTERVAL"),
        ("crates/dotaoss_sim/src/game/systems/beastmaster.rs", "SLAM_RADII"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_ENGORGES"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_ENGORGE_VICTIMS"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_GRASPS"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_GRASP_PULLS"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_GRASP_VICTIMS"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_HORRORS"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_HOWLING_MASSES"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_MADNESS"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_PENDING"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_SHRIEKS"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_SHRIEK_WAVES"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_TENDRILS"),
        ("crates/dotaoss_sim/src/game/systems/bex.rs", "MAX_WAVE_HITS"),
        ("crates/dotaoss_sim/src/game/systems/bloodseeker.rs", "RUPTURE_BEAT_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/bloodseeker.rs", "RUPTURE_MAX_STEP_UNITS"),
        ("crates/dotaoss_sim/src/game/systems/brewmaster.rs", "BREWLING_OFFSETS"),
        ("crates/dotaoss_sim/src/game/systems/bristleback.rs", "MAX_QUILL_STACKS_PER_VICTIM"),
        ("crates/dotaoss_sim/src/game/systems/broodmother.rs", "MAX_SNARES_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/broodmother.rs", "MAX_WEBS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/broodmother.rs", "SNARE_TRIGGER_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/chaos_knight.rs", "MAX_PHANTASM_ILLUSIONS"),
        ("crates/dotaoss_sim/src/game/systems/chaos_knight.rs", "REALITY_RIFT_ILLUSION_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/cheats.rs", "MAX_SEATS_WITH_CHEATS"),
        ("crates/dotaoss_sim/src/game/systems/chen.rs", "ZEALOT_OFFSET"),
        ("crates/dotaoss_sim/src/game/systems/clinkz.rs", "MAX_BARRAGE_WAVES"),
        ("crates/dotaoss_sim/src/game/systems/clinkz.rs", "MAX_BURNING_ARMIES"),
        ("crates/dotaoss_sim/src/game/systems/dark_seer.rs", "WALL_HALF_THICKNESS"),
        ("crates/dotaoss_sim/src/game/systems/dark_willow.rs", "MAX_BEDLAMS"),
        ("crates/dotaoss_sim/src/game/systems/dark_willow.rs", "MAX_BRAMBLES"),
        ("crates/dotaoss_sim/src/game/systems/dark_willow.rs", "MAX_CURSED_CROWNS"),
        ("crates/dotaoss_sim/src/game/systems/dark_willow.rs", "MAX_TERRORIZES"),
        ("crates/dotaoss_sim/src/game/systems/dazzle.rs", "MAX_NOTHL_PROJECTIONS"),
        ("crates/dotaoss_sim/src/game/systems/dazzle.rs", "POISON_TOUCH_HEX_MOVESPEED"),
        ("crates/dotaoss_sim/src/game/systems/death_prophet.rs", "HIT_DIST"),
        ("crates/dotaoss_sim/src/game/systems/death_prophet.rs", "RETURN_DIST"),
        ("crates/dotaoss_sim/src/game/systems/disassemble.rs", "DROP_OFFSETS"),
        ("crates/dotaoss_sim/src/game/systems/disruptor.rs", "GLIMPSE_SAMPLE_INTERVAL"),
        ("crates/dotaoss_sim/src/game/systems/disruptor.rs", "KINETIC_WALL_MARGIN"),
        ("crates/dotaoss_sim/src/game/systems/disruptor.rs", "MAX_GLIMPSES"),
        ("crates/dotaoss_sim/src/game/systems/disruptor.rs", "MAX_KINETIC_FENCES"),
        ("crates/dotaoss_sim/src/game/systems/disruptor.rs", "MAX_KINETIC_FIELDS"),
        ("crates/dotaoss_sim/src/game/systems/disruptor.rs", "MAX_STATIC_STORMS"),
        ("crates/dotaoss_sim/src/game/systems/doom_bringer.rs", "MAX_DEVOUR_STOLEN_SLOTS"),
        ("crates/dotaoss_sim/src/game/systems/earthshaker.rs", "FISSURE_START_OFFSET"),
        ("crates/dotaoss_sim/src/game/systems/earthshaker.rs", "MAX_ECHO_PROJECTILES"),
        ("crates/dotaoss_sim/src/game/systems/elder_titan.rs", "MAX_ET_RECORDS"),
        ("crates/dotaoss_sim/src/game/systems/elder_titan.rs", "MAX_SPIRIT_TOUCHED"),
        ("crates/dotaoss_sim/src/game/systems/ember_spirit.rs", "MAX_FIRE_REMNANTS"),
        ("crates/dotaoss_sim/src/game/systems/ember_spirit.rs", "MAX_FIRE_REMNANTS_PER_HERO"),
        ("crates/dotaoss_sim/src/game/systems/enchantress.rs", "MAX_ATTENDANTS_CLOUDS"),
        ("crates/dotaoss_sim/src/game/systems/enchantress.rs", "MAX_ENCHANTED_CREEPS"),
        ("crates/dotaoss_sim/src/game/systems/enchantress.rs", "MAX_LITTLE_FRIENDS"),
        ("crates/dotaoss_sim/src/game/systems/enigma.rs", "MAX_BLACK_HOLES"),
        ("crates/dotaoss_sim/src/game/systems/enigma.rs", "MAX_EIDOLONS_GLOBAL"),
        ("crates/dotaoss_sim/src/game/systems/enigma.rs", "MAX_EIDOLONS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/faceless_void.rs", "MAX_BACKTRACK_WINDOW_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/faceless_void.rs", "MAX_CHRONOSPHERES"),
        ("crates/dotaoss_sim/src/game/systems/faceless_void.rs", "MAX_DAMAGE_HISTORY"),
        ("crates/dotaoss_sim/src/game/systems/faceless_void.rs", "MAX_DELAYED_TIME_LOCKS"),
        ("crates/dotaoss_sim/src/game/systems/faceless_void.rs", "MAX_REVERSE_ANCHORS"),
        ("crates/dotaoss_sim/src/game/systems/faceless_void.rs", "MAX_TIME_LOCK_CHAIN_DEPTH"),
        ("crates/dotaoss_sim/src/game/systems/faceless_void.rs", "MAX_TIME_WALK_DASHES"),
        ("crates/dotaoss_sim/src/game/systems/faceless_void.rs", "REVERSE_WINDOW_TICKS"),
        ("crates/kits/dotaoss_kit08/src/fiend.rs", "MAX_RETURN_UNITS"),
        ("crates/dotaoss_sim/src/game/systems/furion.rs", "MAX_WRATH_CHAINS"),
        ("crates/dotaoss_sim/src/game/systems/furion.rs", "SPROUT_RING_OFFSETS"),
        ("crates/dotaoss_sim/src/game/systems/furion.rs", "SPROUT_RING_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/grimstroke.rs", "MAX_GRIMSTROKE_WAVES"),
        ("crates/dotaoss_sim/src/game/systems/grimstroke.rs", "MAX_PHANTOMS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/grimstroke.rs", "MAX_PORTRAITS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/gyrocopter.rs", "MAX_AFTERBURNER"),
        ("crates/dotaoss_sim/src/game/systems/gyrocopter.rs", "MISSILE_VIS_RAD"),
        ("crates/dotaoss_sim/src/game/systems/hoodwink.rs", "ACORN_TREE_DURATION_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/hoodwink.rs", "MAX_ACORNS"),
        ("crates/dotaoss_sim/src/game/systems/hoodwink.rs", "MAX_BOLTS"),
        ("crates/dotaoss_sim/src/game/systems/hoodwink.rs", "MAX_BOOMERANGS"),
        ("crates/dotaoss_sim/src/game/systems/hoodwink.rs", "MAX_DECOYS"),
        ("crates/dotaoss_sim/src/game/systems/hoodwink.rs", "MAX_NETS"),
        ("crates/dotaoss_sim/src/game/systems/hoodwink.rs", "MAX_RECOILS"),
        ("crates/dotaoss_sim/src/game/systems/hoodwink.rs", "MAX_SHARPSHOOTERS"),
        ("crates/dotaoss_sim/src/game/systems/hoodwink.rs", "MAX_TRAPS"),
        ("crates/dotaoss_sim/src/game/systems/huskar.rs", "LIFE_BREAK_BREAK_DISTANCE"),
        ("crates/dotaoss_sim/src/game/systems/huskar.rs", "LIFE_BREAK_IMPACT_DISTANCE"),
        ("crates/dotaoss_sim/src/game/systems/huskar.rs", "LIFE_BREAK_MAX_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/invoker_spells.rs", "MAX_FORGED_SPIRITS"),
        ("crates/dotaoss_sim/src/game/systems/invoker_ticks.rs", "GHOST_WALK_PULSE"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/charges.rs", "MAX_GROUND_DISTILLERS"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/neutral.rs", "FLICKER_DAMAGE_WINDOW"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/neutral.rs", "MAX_FALLEN_SKIES"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/neutral.rs", "MAX_PENDULUMS"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/neutral.rs", "MAX_SPELLSLINGERS"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/neutral.rs", "MAX_TARGETS_PER_CASTER"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/special.rs", "STATIC_CHARGE_MIN_DAMAGE"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/spell_shields.rs", "MAX_CAST_INSTANCES"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/spell_shields.rs", "MAX_RUNNING_CASTS"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/vision.rs", "DROPPED_GEM_VISION_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/vision.rs", "MAX_DUST_ZONES"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/vision.rs", "MAX_SMOKE_SPREADS"),
        ("crates/dotaoss_sim/src/game/systems/juggernaut.rs", "OMNISLASH_GRACE_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/keeper_of_the_light.rs", "BLINDING_LIGHT_LANDING_TREE_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/keeper_of_the_light.rs", "MAX_KOTL_RECORDS"),
        ("crates/dotaoss_sim/src/game/systems/keeper_of_the_light.rs", "MAX_KOTL_WISPS"),
        ("crates/dotaoss_sim/src/game/systems/kez.rs", "RAVENS_VEIL_VISION_PCT"),
        ("crates/dotaoss_sim/src/game/systems/kunkka.rs", "MAX_CANNONBALLS"),
        ("crates/dotaoss_sim/src/game/systems/kunkka.rs", "MAX_GHOSTSHIPS"),
        ("crates/dotaoss_sim/src/game/systems/kunkka.rs", "MAX_RUM_POOLS"),
        ("crates/dotaoss_sim/src/game/systems/kunkka.rs", "MAX_TIDAL_WAVES"),
        ("crates/dotaoss_sim/src/game/systems/kunkka.rs", "MAX_TORRENTS"),
        ("crates/dotaoss_sim/src/game/systems/kunkka.rs", "MAX_X_MARKS"),
        ("crates/dotaoss_sim/src/game/systems/largo.rs", "MAX_LARGO_FROGSTOMPS"),
        ("crates/dotaoss_sim/src/game/systems/largo.rs", "MAX_LARGO_RHAPSODIES"),
        ("crates/dotaoss_sim/src/game/systems/largo.rs", "MAX_LARGO_RUNE_PULLS"),
        ("crates/dotaoss_sim/src/game/systems/legion_commander.rs", "DUEL_BREAK_DISTANCE"),
        ("crates/dotaoss_sim/src/game/systems/lich.rs", "CHAIN_FROST_BOUNCE_DELAY_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/lich.rs", "FROST_SHIELD_FIRST_PULSE_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/life_stealer.rs", "MAX_INFESTS"),
        ("crates/dotaoss_sim/src/game/systems/lina.rs", "MAX_SLOW_BURN_PER_TARGET"),
        ("crates/dotaoss_sim/src/game/systems/lion.rs", "EARTH_SPIKE_CONE_TAN_MILLI"),
        ("crates/dotaoss_sim/src/game/systems/lone_druid.rs", "ROOT_BEAT_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/lone_druid.rs", "TRUE_FORM_ATTACK_RANGE"),
        ("crates/dotaoss_sim/src/game/systems/lycan.rs", "MAX_LYCAN_WOLVES_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/magnataur.rs", "MAX_HORN_TOSSES"),
        ("crates/dotaoss_sim/src/game/systems/magnataur.rs", "MAX_SHOCKWAVES"),
        ("crates/dotaoss_sim/src/game/systems/magnataur.rs", "MAX_SHOCKWAVE_PULLS"),
        ("crates/dotaoss_sim/src/game/systems/magnataur.rs", "MAX_SKEWERS"),
        ("crates/dotaoss_sim/src/game/systems/magnataur.rs", "RP_PULL_FRONT_OFFSET"),
        ("crates/dotaoss_sim/src/game/systems/marci.rs", "MAX_MARCI_RECORDS"),
        ("crates/dotaoss_sim/src/game/systems/mars.rs", "ARENA_WALL_MARGIN"),
        ("crates/dotaoss_sim/src/game/systems/medusa.rs", "COLD_BLOODED_RANGE"),
        ("crates/dotaoss_sim/src/game/systems/meepo.rs", "CLONE_OFFSETS"),
        ("crates/dotaoss_sim/src/game/systems/mirana.rs", "MAX_MIRANA_LEAPS"),
        ("crates/dotaoss_sim/src/game/systems/mirana.rs", "MAX_MIRANA_SLOTS"),
        ("crates/dotaoss_sim/src/game/systems/mirana.rs", "MAX_MOONLIGHT_BUFFS"),
        ("crates/dotaoss_sim/src/game/systems/mirana.rs", "MAX_SACRED_ARROWS"),
        ("crates/dotaoss_sim/src/game/systems/mirana.rs", "MAX_SCEPTER_HITS_PER_ARROW"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "MAX_MK_CHANNELS"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "MAX_MONKEY_KING_LEAPS"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "MAX_SCEPTER_SOLDIERS"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "MAX_SCEPTER_SOLDIERS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "MAX_SCEPTER_TIMERS"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "MAX_TREE_PERCHES"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "MAX_WUKONG_ARENAS"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "MAX_WUKONG_ARENAS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "MAX_WUKONG_SOLDIERS"),
        ("crates/dotaoss_sim/src/game/systems/monkey_king.rs", "TREE_DANCE_TREE_SNAP"),
        ("crates/dotaoss_sim/src/game/systems/muerta.rs", "MAX_CALLING_ZONES"),
        ("crates/dotaoss_sim/src/game/systems/muerta.rs", "MAX_REVENANT_COOLDOWNS"),
        ("crates/dotaoss_sim/src/game/systems/muerta.rs", "MAX_RICOCHETS"),
        ("crates/dotaoss_sim/src/game/systems/muerta.rs", "MAX_RICOCHET_HITS"),
        ("crates/dotaoss_sim/src/game/systems/muerta.rs", "REVENANT_HIT_COOLDOWN_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/naga_siren.rs", "MAX_MIRROR_IMAGE_ILLUSIONS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/naga_siren.rs", "SONG_HEAL_BEAT_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/naga_siren.rs", "SONG_LINGER_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/night_stalker.rs", "VOID_NIGHT_MINISTUN_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/nyx_assassin.rs", "MAX_CARAPACE_TRACKS"),
        ("crates/dotaoss_sim/src/game/systems/nyx_assassin.rs", "MAX_NYX_IMPALES"),
        ("crates/dotaoss_sim/src/game/systems/nyx_assassin.rs", "MAX_SCARAB_TRACKS"),
        ("crates/dotaoss_sim/src/game/systems/obsidian_destroyer.rs", "MAX_ASTRAL_PRISONS"),
        ("crates/dotaoss_sim/src/game/systems/obsidian_destroyer.rs", "MAX_ASTRAL_STEALS"),
        ("crates/dotaoss_sim/src/game/systems/obsidian_destroyer.rs", "MAX_OD_SCEPTER_CDS"),
        ("crates/dotaoss_sim/src/game/systems/oracle.rs", "CARD_COUNT"),
        ("crates/dotaoss_sim/src/game/systems/oracle.rs", "MAX_CONSTANT_PURGE_TARGETS"),
        ("crates/dotaoss_sim/src/game/systems/oracle.rs", "MAX_DIVINERS_DECKS"),
        ("crates/dotaoss_sim/src/game/systems/oracle.rs", "MAX_ORACLE_CHANNELS"),
        ("crates/dotaoss_sim/src/game/systems/oracle.rs", "MAX_RAIN_ZONES"),
        ("crates/dotaoss_sim/src/game/systems/pangolier.rs", "MAX_PANGOLIER_HOPS"),
        ("crates/dotaoss_sim/src/game/systems/pangolier.rs", "MAX_PANGOLIER_ROLLS"),
        ("crates/dotaoss_sim/src/game/systems/pangolier.rs", "MAX_PANGOLIER_ROLLUPS"),
        ("crates/dotaoss_sim/src/game/systems/pangolier.rs", "MAX_PANGOLIER_SWASH"),
        ("crates/dotaoss_sim/src/game/systems/phantom_assassin.rs", "MAX_FAN_OF_KNIVES_HITS"),
        ("crates/dotaoss_sim/src/game/systems/phantom_assassin.rs", "MAX_FAN_OF_KNIVES_RINGS"),
        ("crates/dotaoss_sim/src/game/systems/phantom_lancer.rs", "MAX_DOPPEL_BANISHES"),
        ("crates/dotaoss_sim/src/game/systems/phantom_lancer.rs", "MAX_ILLUSION_LANCES"),
        ("crates/dotaoss_sim/src/game/systems/phantom_lancer.rs", "MAX_RUSH_TRACKERS"),
        ("crates/dotaoss_sim/src/game/systems/phantom_lancer.rs", "PHANTOM_RUSH_BOOST_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/phoenix.rs", "MAX_DIVE_HITS"),
        ("crates/dotaoss_sim/src/game/systems/phoenix.rs", "MAX_PHOENIX_DIVES"),
        ("crates/dotaoss_sim/src/game/systems/phoenix.rs", "MAX_PHOENIX_NOVAS"),
        ("crates/dotaoss_sim/src/game/systems/phoenix.rs", "MAX_PHOENIX_RAYS"),
        ("crates/dotaoss_sim/src/game/systems/phoenix.rs", "MAX_PHOENIX_SPIRIT_BUFFS"),
        ("crates/dotaoss_sim/src/game/systems/phoenix.rs", "MAX_PHOENIX_SPIRIT_PROJS"),
        ("crates/dotaoss_sim/src/game/systems/puck.rs", "MAX_DREAM_COILS"),
        ("crates/dotaoss_sim/src/game/systems/pugna.rs", "MAX_LIFE_DRAINS"),
        ("crates/dotaoss_sim/src/game/systems/pugna.rs", "MAX_NETHER_BLASTS"),
        ("crates/dotaoss_sim/src/game/systems/rattletrap.rs", "COG_COUNT"),
        ("crates/dotaoss_sim/src/game/systems/rattletrap.rs", "MAX_COGS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/rattletrap.rs", "MAX_ROCKET_FLARES"),
        ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "MAX_ESCAPE_BOXES"),
        ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "MAX_IMPALEMENT_DAGGERS"),
        ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "MAX_RINGMASTER_CHANNELS"),
        ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "MAX_RINGMASTER_CHARGES"),
        ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "MAX_SPOTLIGHTS"),
        ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "MAX_SPOTLIGHT_CONTACTS"),
        ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "MAX_WHEELS"),
        ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "MAX_WHEEL_CONTACTS"),
        ("crates/dotaoss_sim/src/game/systems/ringmaster.rs", "SCALE"),
        ("crates/dotaoss_sim/src/game/systems/sand_king.rs", "MAX_BURROWSTRIKES"),
        ("crates/dotaoss_sim/src/game/systems/sand_king.rs", "MAX_EPICENTERS"),
        ("crates/dotaoss_sim/src/game/systems/sand_king.rs", "MAX_SAND_STORMS"),
        ("crates/dotaoss_sim/src/game/systems/sand_king.rs", "MAX_SHARD_TIMERS"),
        ("crates/dotaoss_sim/src/game/systems/sand_king.rs", "STINGER_ITEM_POTENCY"),
        ("crates/dotaoss_sim/src/game/systems/shadow_demon.rs", "MAX_DEMONIC_PURGES"),
        ("crates/dotaoss_sim/src/game/systems/shadow_demon.rs", "MAX_DISRUPTIONS"),
        ("crates/dotaoss_sim/src/game/systems/shadow_demon.rs", "MAX_DISSEMINATES"),
        ("crates/dotaoss_sim/src/game/systems/shadow_demon.rs", "MAX_POISON_TRACKS"),
        ("crates/dotaoss_sim/src/game/systems/shredder.rs", "MAX_CHAKRAMS"),
        ("crates/dotaoss_sim/src/game/systems/shredder.rs", "MAX_FLAMETHROWERS"),
        ("crates/dotaoss_sim/src/game/systems/shredder.rs", "MAX_REACTIVE_BOMBS"),
        ("crates/dotaoss_sim/src/game/systems/shredder.rs", "MAX_TIMBER_CHAINS"),
        ("crates/kits/dotaoss_kit08/src/slark.rs", "POUNCE_LEASH_BREAK_MARGIN"),
        ("crates/dotaoss_sim/src/game/systems/sniper.rs", "ASSASSINATE_MARK_MAX_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/spectre.rs", "MAX_DAGGER_FLIGHT_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/spectre.rs", "MAX_DAGGER_HITS"),
        ("crates/dotaoss_sim/src/game/systems/spectre.rs", "MAX_SPECTRAL_DAGGERS"),
        ("crates/dotaoss_sim/src/game/systems/spectre.rs", "MAX_SPECTRAL_PATHS"),
        ("crates/dotaoss_sim/src/game/systems/spectre.rs", "MAX_SPECTRAL_TRACKED"),
        ("crates/dotaoss_sim/src/game/systems/spectre.rs", "MAX_SPECTRE_ILLUSIONS"),
        ("crates/dotaoss_sim/src/game/systems/spectre.rs", "SPECTRE_ILLUSION_VISION"),
        ("crates/dotaoss_sim/src/game/systems/spell_call.rs", "SUMMON_RING"),
        ("crates/dotaoss_sim/src/game/systems/spell_call.rs", "TORNADO_LINGER_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/spirit_breaker.rs", "CHARGE_ARRIVAL_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/spirit_breaker.rs", "CHARGE_RETARGET_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/spirit_breaker.rs", "NETHER_STRIKE_OFFSET"),
        ("crates/dotaoss_sim/src/game/systems/storm_spirit.rs", "MAX_STATIC_REMNANTS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/strike.rs", "PETRIFY_BEAT"),
        ("crates/dotaoss_sim/src/game/systems/techies.rs", "MAX_MAD_DEATH_BARRELS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/techies.rs", "MAX_PROXIMITY_MINES_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/techies.rs", "MAX_STICKY_BOMBS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/teleport.rs", "LANDING_MARGIN"),
        ("crates/dotaoss_sim/src/game/systems/teleport.rs", "OUTPOST_SCROLL_MAX_DISTANCE"),
        ("crates/dotaoss_sim/src/game/systems/templar_assassin.rs", "MAX_PSIONIC_TRAPS"),
        ("crates/dotaoss_sim/src/game/systems/terrorblade.rs", "MAX_REFLECTION_ILLUSIONS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/terrorblade.rs", "MAX_TERROR_WAVES_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/tinker.rs", "MAX_MARCH_ZONES_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/tinker.rs", "MAX_TURRETS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/tinker.rs", "MAX_TURRET_DROPS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/tinker.rs", "MAX_TURRET_MISSILES_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/tinker.rs", "SHRINK_RAY_DURATION_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/tinker.rs", "SHRINK_RAY_MAX_STACKS"),
        ("crates/dotaoss_sim/src/game/systems/tinker.rs", "WARP_FLARE_PROJECTILE_SPEED"),
        ("crates/dotaoss_sim/src/game/systems/tiny.rs", "MAX_AVALANCHES"),
        ("crates/dotaoss_sim/src/game/systems/tiny.rs", "MAX_TOSSES"),
        ("crates/dotaoss_sim/src/game/systems/tiny.rs", "MAX_TREE_CHANNELS"),
        ("crates/dotaoss_sim/src/game/systems/tiny.rs", "MAX_TREE_THROWS"),
        ("crates/dotaoss_sim/src/game/systems/treant.rs", "MAX_ENCHANTED_TREES"),
        ("crates/dotaoss_sim/src/game/systems/treant.rs", "MAX_LEECH_PULSES"),
        ("crates/dotaoss_sim/src/game/systems/treant.rs", "MAX_LIVING_ARMORS"),
        ("crates/dotaoss_sim/src/game/systems/treant.rs", "MAX_VINE_CASTS"),
        ("crates/dotaoss_sim/src/game/systems/treant.rs", "MAX_VINE_PER_CAST"),
        ("crates/dotaoss_sim/src/game/systems/troll_warlord.rs", "MAX_AXE_CASTS"),
        ("crates/dotaoss_sim/src/game/systems/troll_warlord.rs", "MAX_FERVOR_TRACKERS"),
        ("crates/dotaoss_sim/src/game/systems/tusk.rs", "ICE_SHARD_WALL_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/vengefulspirit.rs", "NETHER_SWAP_TREE_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/visibility.rs", "MAX_FOW_VIEWERS"),
        ("crates/dotaoss_sim/src/game/systems/void_spirit.rs", "MAX_AETHER_REMNANTS"),
        ("crates/dotaoss_sim/src/game/systems/void_spirit.rs", "MAX_AETHER_REMNANTS_PER_HERO"),
        ("crates/dotaoss_sim/src/game/systems/void_spirit.rs", "MAX_RESONANT_PULSES"),
        ("crates/dotaoss_sim/src/game/systems/walk.rs", "FOLLOW_RANGE"),
        ("crates/dotaoss_sim/src/game/systems/walk.rs", "TRACE_HEADINGS"),
        ("crates/dotaoss_sim/src/game/systems/walk.rs", "TRACE_TURN_BRADS"),
        ("crates/dotaoss_sim/src/game/systems/ward.rs", "WARD_DOUBLE_CLICK_RADIUS"),
        ("crates/dotaoss_sim/src/game/systems/warlock.rs", "MAX_WARLOCK_GOLEMS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/warlock.rs", "MAX_WARLOCK_IMPS_PER_OWNER"),
        ("crates/dotaoss_sim/src/game/systems/weaver.rs", "MAX_GEMINATE_QUEUE"),
        ("crates/dotaoss_sim/src/game/systems/weaver.rs", "MAX_SHUKUCHI_CASTS"),
        ("crates/dotaoss_sim/src/game/systems/weaver.rs", "MAX_SHUKUCHI_HITS"),
        ("crates/dotaoss_sim/src/game/systems/weaver.rs", "MAX_SWARM_BEETLES"),
        ("crates/dotaoss_sim/src/game/systems/weaver.rs", "MAX_WEAVER_THREADS"),
        ("crates/dotaoss_sim/src/game/systems/weaver.rs", "TIME_LAPSE_HISTORY_TICKS"),
        ("crates/dotaoss_sim/src/game/systems/windrunner.rs", "MAX_FOCUS_FIRES"),
        ("crates/dotaoss_sim/src/game/systems/windrunner.rs", "MAX_GALE_ZONES"),
        ("crates/dotaoss_sim/src/game/systems/windrunner.rs", "MAX_POWERSHOT_ARROWS"),
        ("crates/dotaoss_sim/src/game/systems/windrunner.rs", "MAX_SHACKLE_ORIGINS"),
        ("crates/dotaoss_sim/src/game/systems/windrunner.rs", "MAX_TAILWIND_STACKS"),
        ("crates/dotaoss_sim/src/game/systems/windrunner.rs", "SHACKLE_COS_MILLI"),
        ("crates/dotaoss_sim/src/game/systems/winter_wyvern.rs", "MAX_CURSE_ENTRANTS"),
        ("crates/dotaoss_sim/src/game/systems/winter_wyvern.rs", "MAX_EDDA_GRANTED"),
        ("crates/dotaoss_sim/src/game/systems/winter_wyvern.rs", "MAX_WINTERS_CURSES"),
        ("crates/dotaoss_sim/src/game/systems/wisp.rs", "MAX_SPIRIT_CREEP_TOUCHES"),
        ("crates/dotaoss_sim/src/game/systems/wisp.rs", "MAX_WISP_SPIRITS"),
        ("crates/dotaoss_sim/src/game/systems/wisp.rs", "MAX_WISP_TETHERS"),
        ("crates/dotaoss_sim/src/game/systems/wisp.rs", "SPIRIT_CREEP_TOUCH_COOLDOWN"),
        ("crates/dotaoss_sim/src/game/systems/wisp.rs", "TETHER_LATCH_STOP_DIST"),
    }
)

ALLOWED_CONSTS: frozenset[tuple[str, str]] = (
    frozenset(VERIFIED_MATH_OR_INTERNAL_CONSTS.keys()) | LEGACY_UNVERIFIED_CONSTS
)

# Pre-existing `const fn` items in `systems/` containing numeric literals (shrink-only).
LEGACY_NUMERIC_CONST_FNS: frozenset[tuple[str, str]] = frozenset(
    {
        ("crates/dotaoss_sim/src/game/systems/bristleback.rs", "opposite_facing"),
        ("crates/dotaoss_sim/src/game/systems/gear_clock.rs", "step"),
        ("crates/dotaoss_sim/src/game/systems/item_runtime/attacks.rs", "passive_attack_cooldown"),
        ("crates/dotaoss_sim/src/game/systems/stats/mod.rs", "effect_bucket"),
        ("crates/dotaoss_sim/src/game/systems/stats/mod.rs", "new"),
        ("crates/dotaoss_sim/src/game/systems/strike.rs", "level"),
        ("crates/dotaoss_sim/src/game/systems/strike.rs", "new"),
        ("crates/dotaoss_sim/src/game/systems/strike.rs", "with_procs"),
    }
)

# Pure mathematical/structural/hash const fn helpers (never game balance numbers).
VERIFIED_INTERNAL_CONST_FNS: dict[tuple[str, str], str] = {
    ("crates/dotaoss_world/src/lib.rs", "hex_nibble"): "ASCII hex digit decoder for build-time SIM_ID",
}

ALLOWED_CONST_FNS: frozenset[tuple[str, str]] = (
    frozenset(VERIFIED_INTERNAL_CONST_FNS.keys()) | LEGACY_NUMERIC_CONST_FNS
)

# Exact per-file counts of pre-existing inline `Radius::*(N)`, `r::units(N)` / `rules::units(N)`,
# `ticks_of_ms(N)`, `Fixed::from_int(N)`, and `GameSpan::from_millis(N)` literals in `systems/`
# (strict monotonic-shrink ratchet).
LEGACY_INLINE_LITERAL_CAPS: dict[str, int] = {
    "crates/kits/dotaoss_kit01/src/abyssal_underlord.rs": 1,
    "crates/kits/dotaoss_kit01/src/antimage.rs": 1,
    "crates/kits/dotaoss_kit01/src/bane.rs": 1,
    "crates/kits/dotaoss_kit01/src/beastmaster.rs": 2,
    "crates/kits/dotaoss_kit01/src/bex.rs": 5,
    "crates/kits/dotaoss_kit02/src/chaos_knight.rs": 3,
    "crates/kits/dotaoss_kit02/src/dark_seer.rs": 1,
    "crates/dotaoss_sim/src/game/systems/dawnbreaker.rs": 1,
    "crates/dotaoss_sim/src/game/systems/death_prophet.rs": 2,
    "crates/dotaoss_sim/src/game/systems/demo.rs": 3,
    "crates/kits/dotaoss_kit03/src/doom_bringer.rs": 1,
    "crates/kits/dotaoss_kit03/src/drow_ranger.rs": 1,
    "crates/kits/dotaoss_kit03/src/enchantress.rs": 1,
    "crates/kits/dotaoss_kit03/src/enigma.rs": 2,
    "crates/kits/dotaoss_kit04/src/grimstroke.rs": 1,
    "crates/dotaoss_sim/src/game/systems/ground_wave.rs": 1,
    "crates/kits/dotaoss_kit04/src/gyrocopter.rs": 1,
    "crates/dotaoss_sim/src/game/systems/item_runtime/movement.rs": 1,
    "crates/dotaoss_sim/src/game/systems/item_runtime/neutral.rs": 2,
    "crates/dotaoss_sim/src/game/systems/item_runtime/special.rs": 2,
    "crates/kits/dotaoss_kit04/src/juggernaut.rs": 1,
    "crates/kits/dotaoss_kit04/src/keeper_of_the_light.rs": 2,
    "crates/dotaoss_sim/src/game/systems/kez.rs": 1,
    "crates/kits/dotaoss_kit05/src/lycan.rs": 1,
    "crates/kits/dotaoss_kit05/src/magnataur.rs": 1,
    "crates/kits/dotaoss_kit05/src/mars.rs": 3,
    "crates/dotaoss_sim/src/game/systems/migration.rs": 1,
    "crates/kits/dotaoss_kit06/src/mirana.rs": 2,
    "crates/kits/dotaoss_kit06/src/monkey_king.rs": 1,
    "crates/kits/dotaoss_kit06/src/muerta.rs": 1,
    "crates/dotaoss_sim/src/game/systems/neutral_crafting.rs": 2,
    "crates/kits/dotaoss_kit07/src/phantom_lancer.rs": 1,
    "crates/kits/dotaoss_kit07/src/primal_beast.rs": 1,
    "crates/kits/dotaoss_kit07/src/rattletrap.rs": 2,
    "crates/kits/dotaoss_kit07/src/ringmaster.rs": 1,
    "crates/kits/dotaoss_kit08/src/silencer.rs": 1,
    "crates/kits/dotaoss_kit08/src/spectre.rs": 2,
    "crates/dotaoss_sim/src/game/systems/spell.rs": 1,
    "crates/kits/dotaoss_kit08/src/spirit_breaker.rs": 1,
    "crates/dotaoss_sim/src/game/systems/stats/fold.rs": 2,
    "crates/dotaoss_sim/src/game/systems/stats/mod.rs": 1,
    "crates/dotaoss_sim/src/game/systems/strike.rs": 5,
    "crates/kits/dotaoss_kit09/src/terrorblade.rs": 2,
    "crates/kits/dotaoss_kit09/src/tusk.rs": 1,
    "crates/dotaoss_sim/src/game/systems/undying.rs": 1,
    "crates/kits/dotaoss_kit09/src/ursa.rs": 1,
    "crates/kits/dotaoss_kit10/src/venomancer.rs": 1,
    "crates/dotaoss_sim/src/game/systems/walk.rs": 3,
    "crates/kits/dotaoss_kit10/src/warlock.rs": 1,
    "crates/kits/dotaoss_kit10/src/wraith_king.rs": 1,
}


def has_hardcoded_number(expr: str) -> bool:
    """Whether `expr` embeds a hardcoded numeric literal outside pure VPK indexing/clamping.

    Pure VPK reads like `ABYSSAL_UNDERLORD_PORTAL_WARP.cast_range[0]` or
    `half_degrees_to_brads(FOO_V.angle.first().int())` return False, while mixed expressions
    like `FOO_V.x.first().int() + 150` return True.
    """
    if DATA_SOURCE_RE.search(expr):
        stripped = BENIGN_DATA_INDEX_RE.sub("", expr)
        return bool(NUM_LITERAL_RE.search(stripped))
    return bool(NUM_LITERAL_RE.search(expr))


def find_bare_gameplay_consts(text: str) -> list[tuple[int, str, str]]:
    """Return `(line, name, rhs)` for every numeric `const`/`static` in `text` (suffix-independent)."""
    cleaned = strip_cfg_test(strip_non_code(text), text)
    found: list[tuple[int, str, str]] = []
    for match in DECL_RE.finditer(cleaned):
        name = match.group(1)
        ty = " ".join(match.group(2).split())
        rhs = " ".join(match.group(3).split())
        if ty in NON_GAMEPLAY_TYPES or BITMASK_RE.match(rhs):
            continue
        if has_hardcoded_number(rhs):
            line = cleaned.count("\n", 0, match.start()) + 1
            found.append((line, name, rhs))
    return found


def find_numeric_const_fns(text: str) -> list[tuple[int, str]]:
    """Return `(line, name)` for every `const fn` whose body contains a hardcoded number.

    Balances parentheses in the signature so tuple and fn-pointer parameters are scanned too.
    """
    cleaned = strip_cfg_test(strip_non_code(text), text)
    found: list[tuple[int, str]] = []
    n = len(cleaned)
    for match in CONST_FN_HEAD_RE.finditer(cleaned):
        name = match.group(1)
        i = match.end()
        paren_depth = 1
        while i < n and paren_depth > 0:
            if cleaned[i] == "(":
                paren_depth += 1
            elif cleaned[i] == ")":
                paren_depth -= 1
            i += 1
        if paren_depth != 0:
            continue
        while i < n and cleaned[i] not in "{;":
            i += 1
        if i >= n or cleaned[i] != "{":
            continue
        body_start = i + 1
        i = body_start
        depth = 1
        while i < n and depth > 0:
            if cleaned[i] == "{":
                depth += 1
            elif cleaned[i] == "}":
                depth -= 1
            i += 1
        body = cleaned[body_start : i - 1]
        if has_hardcoded_number(body):
            line = cleaned.count("\n", 0, match.start()) + 1
            found.append((line, name))
    return found


def find_inline_gameplay_literals(text: str) -> list[tuple[int, str]]:
    """Return `(line, snippet)` for inline `Radius::*(N)`, `r::units(N)`, `ticks_of_ms(N)` literals."""
    cleaned = strip_cfg_test(strip_non_code(text), text)
    return [
        (cleaned.count("\n", 0, m.start()) + 1, " ".join(m.group(0).split()))
        for m in INLINE_LITERAL_RE.finditer(cleaned)
    ]


def find_value_ctor_calls(text: str) -> list[tuple[int, str]]:
    """Return `(line, snippet)` for manual `Dec(...)` or `Lv::new(...)` calls in production code."""
    cleaned = strip_cfg_test(strip_non_code(text), text)
    hits: list[tuple[int, str]] = []
    for m in VALUE_CTOR_RE.finditer(cleaned):
        prefix = cleaned[max(0, m.start() - 16) : m.start()]
        if re.search(r"\bfn\s+$", prefix):
            continue
        hits.append((cleaned.count("\n", 0, m.start()) + 1, " ".join(m.group(0).split())))
    return hits


def find_dec_escapes(text: str, rel: str) -> list[tuple[int, str]]:
    """Flag any `from_legacy_milli` escape or `use ... Dec as ...` aliasing in production code."""
    cleaned = strip_cfg_test(strip_non_code(text), text)
    hits: list[tuple[int, str]] = []
    milli_matches = list(LEGACY_MILLI_RE.finditer(cleaned))
    allowed_milli = 1 if rel == LEGACY_MILLI_BRIDGE_FILE else 0
    if len(milli_matches) > allowed_milli:
        for m in milli_matches[allowed_milli:]:
            hits.append((cleaned.count("\n", 0, m.start()) + 1, "from_legacy_milli"))
    for m in DEC_ALIAS_RE.finditer(cleaned):
        hits.append((cleaned.count("\n", 0, m.start()) + 1, " ".join(m.group(0).split())))
    return hits


def all_non_data_production_roots(root: Path) -> list[Path]:
    """Return every non-`dotaoss_data` production crate source tree for value constructor checks."""
    roots: list[Path] = []
    crates_dir = root / "crates"
    if not crates_dir.is_dir():
        return roots
    for cand in sorted(crates_dir.glob("*/src")):
        if not cand.is_dir():
            continue
        crate_name = cand.parent.name
        if crate_name in ("dotaoss_data", "dotaoss_scenarios", "dotaoss_testkit"):
            continue
        roots.append(cand)
    kits_dir = crates_dir / "kits"
    if kits_dir.is_dir():
        for cand in sorted(kits_dir.glob("*/src")):
            if cand.is_dir():
                roots.append(cand)
    return roots


def production_source_roots(root: Path) -> list[Path]:
    """Return all production source roots guarded by this gate (`core`, `world`, `sim`, kits)."""
    roots: list[Path] = []
    for rel in (
        "crates/dotaoss_core/src",
        "crates/dotaoss_world/src",
        "crates/dotaoss_sim/src",
    ):
        cand = root / rel
        if cand.is_dir():
            roots.append(cand)
    crates_dir = root / "crates"
    if crates_dir.is_dir():
        for cand in sorted(crates_dir.glob("dotaoss_kits_*/src")):
            if cand.is_dir():
                roots.append(cand)
        kits_dir = crates_dir / "kits"
        if kits_dir.is_dir():
            for cand in sorted(kits_dir.glob("*/src")):
                if cand.is_dir():
                    roots.append(cand)
    return roots


def parse_extra_baseline_text(
    text: str, label: str = EXTRA_BASELINE_REL
) -> tuple[
    frozenset[tuple[str, str]],
    frozenset[tuple[str, str]],
    dict[str, int],
    dict[str, int],
    list[str],
]:
    """Parse shrink-only baseline text (`kind<TAB>rel<TAB>val`)."""
    consts: set[tuple[str, str]] = set()
    const_fns: set[tuple[str, str]] = set()
    inline_caps: dict[str, int] = {}
    value_ctor_caps: dict[str, int] = {}
    errors: list[str] = []
    for lineno, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split("\t")
        if len(parts) != 3:
            errors.append(f"{label}:{lineno}: malformed baseline line {raw!r}")
            continue
        kind, rel, val = parts
        if kind == "const":
            if (rel, val) in consts:
                errors.append(f"{label}:{lineno}: duplicate const {(rel, val)!r}")
            consts.add((rel, val))
        elif kind == "const_fn":
            if (rel, val) in const_fns:
                errors.append(f"{label}:{lineno}: duplicate const_fn {(rel, val)!r}")
            const_fns.add((rel, val))
        elif kind == "inline_cap":
            if rel in inline_caps:
                errors.append(f"{label}:{lineno}: duplicate inline_cap {rel!r}")
            inline_caps[rel] = int(val)
        elif kind == "value_ctor_cap":
            if rel in value_ctor_caps:
                errors.append(f"{label}:{lineno}: duplicate value_ctor_cap {rel!r}")
            value_ctor_caps[rel] = int(val)
        else:
            errors.append(f"{label}:{lineno}: unknown baseline kind {kind!r}")
    return frozenset(consts), frozenset(const_fns), inline_caps, value_ctor_caps, errors


def load_extra_baseline(
    path: Path,
) -> tuple[
    frozenset[tuple[str, str]],
    frozenset[tuple[str, str]],
    dict[str, int],
    dict[str, int],
]:
    """Load shrink-only non-systems baseline from `tools/legacy_gameplay_consts.tsv`."""
    if not path.is_file():
        return frozenset(), frozenset(), {}, {}
    consts, const_fns, inline_caps, value_ctor_caps, errors = parse_extra_baseline_text(
        path.read_text(encoding="utf-8"), str(path)
    )
    if errors:
        raise ValueError("; ".join(errors))
    return consts, const_fns, inline_caps, value_ctor_caps


def _hero_kit_map(root: Path) -> dict[str, str]:
    """Map `<hero>.rs` filename -> `crates/kits/dotaoss_kitXX/src/<hero>.rs` when split."""
    kits_dir = root / "crates/kits"
    if not kits_dir.is_dir():
        return {}
    out: dict[str, str] = {}
    for kit in sorted(kits_dir.iterdir()):
        src = kit / "src"
        if not src.is_dir():
            continue
        for p in sorted(src.glob("*.rs")):
            if p.name != "lib.rs":
                out[p.name] = p.relative_to(root).as_posix()
    return out


def _relocate_reviewed_base_path(root: Path, rel: str, *, kit_map: dict[str, str]) -> list[str]:
    """Map an audited pre-cut `origin/main` path to its post-cut destination(s) without permitting growth."""
    if not rel.startswith("crates/dotaoss_world/") or rel == "crates/dotaoss_world/src/lib.rs":
        return [rel]
    if (root / rel).is_file():
        return [rel]
    if rel == "crates/dotaoss_world/src/game/project.rs":
        proj_ability = "crates/dotaoss_sim/src/game/project/ability.rs"
        if (root / proj_ability).is_file():
            return [proj_ability]
        world_ability = "crates/dotaoss_world/src/game/project/ability.rs"
        if (root / world_ability).is_file():
            return [world_ability]
        return [rel]
    sub = rel.removeprefix("crates/dotaoss_world/")
    sim_rel = f"crates/dotaoss_sim/{sub}"
    dests: list[str] = []
    if (root / sim_rel).is_file():
        dests.append(sim_rel)
    if sub.startswith("src/game/systems/"):
        kit_rel = kit_map.get(Path(sub).name)
        if kit_rel and (root / kit_rel).is_file():
            dests.append(kit_rel)
    return dests or [rel]


def _relocate_reviewed_base(
    root: Path,
    b_consts: frozenset[tuple[str, str]],
    b_fns: frozenset[tuple[str, str]],
    b_inline: dict[str, int],
    b_ctors: dict[str, int],
) -> tuple[frozenset[tuple[str, str]], frozenset[tuple[str, str]], dict[str, int], dict[str, int]]:
    """Relocate pre-cut `origin/main` baseline entries across the `dotaoss_world -> dotaoss_sim + kits` split."""
    if not (root / "crates/dotaoss_sim").is_dir():
        return b_consts, b_fns, b_inline, b_ctors
    kit_map = _hero_kit_map(root)

    def relocate_syms(syms: frozenset[tuple[str, str]]) -> frozenset[tuple[str, str]]:
        out: set[tuple[str, str]] = set()
        for rel, name in syms:
            for dst in _relocate_reviewed_base_path(root, rel, kit_map=kit_map):
                out.add((dst, name))
        return frozenset(out)

    def relocate_caps(caps: dict[str, int]) -> dict[str, int]:
        out: dict[str, int] = {}
        for rel, cap in caps.items():
            for dst in _relocate_reviewed_base_path(root, rel, kit_map=kit_map):
                out[dst] = cap
        return out

    return (
        relocate_syms(b_consts),
        relocate_syms(b_fns),
        relocate_caps(b_inline),
        relocate_caps(b_ctors),
    )


def canonical_baseline_lines(
    consts: frozenset[tuple[str, str]],
    const_fns: frozenset[tuple[str, str]],
    inline_caps: dict[str, int],
    value_ctor_caps: dict[str, int],
) -> list[str]:
    lines: list[str] = []
    for rel, name in sorted(consts):
        lines.append(f"const\t{rel}\t{name}")
    for rel, name in sorted(const_fns):
        lines.append(f"const_fn\t{rel}\t{name}")
    for rel, cap in sorted(inline_caps.items()):
        lines.append(f"inline_cap\t{rel}\t{cap}")
    for rel, cap in sorted(value_ctor_caps.items()):
        lines.append(f"value_ctor_cap\t{rel}\t{cap}")
    return lines


def check(
    root: Path = ROOT,
    allowlist: frozenset[tuple[str, str]] = ALLOWED_CONSTS,
    const_fn_allowlist: frozenset[tuple[str, str]] = ALLOWED_CONST_FNS,
    inline_caps: dict[str, int] = LEGACY_INLINE_LITERAL_CAPS,
    extra_baseline_path: Path | None = None,
    *,
    base_file: Path | None = None,
    enforce_base: bool | None = None,
    bootstrap_pin: tuple[int, str] | None = None,
    git_ref: str | None = None,
) -> list[str]:
    problems: list[str] = []
    roots = production_source_roots(root)
    value_ctor_roots = all_non_data_production_roots(root)
    if not roots and not value_ctor_roots:
        return problems

    overlap = set(VERIFIED_MATH_OR_INTERNAL_CONSTS.keys()) & set(LEGACY_UNVERIFIED_CONSTS)
    for rel, name in sorted(overlap):
        problems.append(
            f"{rel}: `{name}` listed in both VERIFIED_MATH_OR_INTERNAL_CONSTS and LEGACY_UNVERIFIED_CONSTS"
        )

    baseline_file = (
        extra_baseline_path
        if extra_baseline_path is not None
        else (root / EXTRA_BASELINE_PATH)
    )
    extra_consts, extra_fns, extra_inline, value_ctor_caps = load_extra_baseline(baseline_file)

    for rel in sorted(set(inline_caps) & set(extra_inline)):
        problems.append(
            f"{rel}: listed in both LEGACY_INLINE_LITERAL_CAPS and {EXTRA_BASELINE_REL}"
        )

    should_check_base = (
        enforce_base
        if enforce_base is not None
        else (
            root.resolve() == ROOT.resolve()
            or base_file is not None
            or bootstrap_pin is not None
            or git_ref is not None
            or (root / ".git").exists()
        )
    )
    if should_check_base and baseline_file.is_file():
        base_text, _ = baseline_guard.load_reviewed_base(
            root,
            EXTRA_BASELINE_REL,
            base_file=base_file,
            base_file_env="DOTAOSS_LEGACY_CONSTS_BASE_FILE",
            git_ref=git_ref,
        )
        if base_text is not None:
            b_consts, b_fns, b_inline, b_ctors, b_errs = parse_extra_baseline_text(
                base_text, "reviewed base"
            )
            orig_const_count = len(b_consts)
            orig_fn_count = len(b_fns)
            orig_inline_total = sum(b_inline.values())
            orig_ctor_total = sum(b_ctors.values())
            b_consts, b_fns, b_inline, b_ctors = _relocate_reviewed_base(
                root, b_consts, b_fns, b_inline, b_ctors
            )
            problems.extend(b_errs)
            if len(extra_consts) > orig_const_count:
                problems.append(
                    f"{EXTRA_BASELINE_REL}: total const entries ({len(extra_consts)}) exceeds reviewed base ({orig_const_count})"
                )
            if len(extra_fns) > orig_fn_count:
                problems.append(
                    f"{EXTRA_BASELINE_REL}: total const_fn entries ({len(extra_fns)}) exceeds reviewed base ({orig_fn_count})"
                )
            if sum(extra_inline.values()) > orig_inline_total:
                problems.append(
                    f"{EXTRA_BASELINE_REL}: total inline_cap ({sum(extra_inline.values())}) exceeds reviewed base ({orig_inline_total})"
                )
            if sum(value_ctor_caps.values()) > orig_ctor_total:
                problems.append(
                    f"{EXTRA_BASELINE_REL}: total value_ctor_cap ({sum(value_ctor_caps.values())}) exceeds reviewed base ({orig_ctor_total})"
                )
            for rel, name in sorted(extra_consts - b_consts):
                problems.append(
                    f"{EXTRA_BASELINE_REL}: const `{rel} {name}` is not in the reviewed base; "
                    "growing or swapping legacy gameplay consts is forbidden"
                )
            for rel, name in sorted(extra_fns - b_fns):
                problems.append(
                    f"{EXTRA_BASELINE_REL}: const_fn `{rel} {name}` is not in the reviewed base; "
                    "growing or swapping legacy numeric const_fns is forbidden"
                )
            for rel, cap in sorted(extra_inline.items()):
                base_cap = b_inline.get(rel)
                if base_cap is None or cap > base_cap:
                    problems.append(
                        f"{EXTRA_BASELINE_REL}: inline_cap `{rel} = {cap}` exceeds reviewed base "
                        f"({base_cap}); growing inline literal caps is forbidden"
                    )
            for rel, cap in sorted(value_ctor_caps.items()):
                base_cap = b_ctors.get(rel)
                if base_cap is None or cap > base_cap:
                    problems.append(
                        f"{EXTRA_BASELINE_REL}: value_ctor_cap `{rel} = {cap}` exceeds reviewed base "
                        f"({base_cap}); growing value constructor caps is forbidden"
                    )
        else:
            pin_count, pin_sha = (
                bootstrap_pin
                if bootstrap_pin is not None
                else (BOOTSTRAP_LEGACY_COUNT, BOOTSTRAP_LEGACY_SHA256)
            )
            err = baseline_guard.verify_bootstrap_pin(
                canonical_baseline_lines(extra_consts, extra_fns, extra_inline, value_ctor_caps),
                expected_count=pin_count,
                expected_sha256=pin_sha,
                label=EXTRA_BASELINE_REL,
                approve_env="DOTAOSS_LEGACY_CONSTS_APPROVE_BOOTSTRAP",
                base_file_env="DOTAOSS_LEGACY_CONSTS_BASE_FILE",
            )
            if err:
                problems.append(err)

    all_allowed_consts = allowlist | extra_consts
    all_allowed_fns = const_fn_allowlist | extra_fns
    all_inline_caps = {**inline_caps, **extra_inline}

    seen_consts: set[tuple[str, str]] = set()
    seen_fns: set[tuple[str, str]] = set()
    seen_inline: dict[str, int] = {}
    seen_value_ctors: dict[str, int] = {}

    for base in roots:
        for path in sorted(base.rglob("*.rs")):
            rel = path.relative_to(root).as_posix()
            if is_test_only_path(rel) or rel in SKIPPED_GENERATED_PATHS:
                continue
            text = path.read_text(encoding="utf-8")

            for line, name, rhs in find_bare_gameplay_consts(text):
                key = (rel, name)
                seen_consts.add(key)
                if key not in all_allowed_consts:
                    problems.append(
                        f"{rel}:{line}: hardcoded numeric const/static `{name} = {rhs}`; "
                        "read from `dotaoss_data` (`*_V`, `rules_data`, `measured!`, or "
                        "`engine_constants`) instead"
                    )

            for line, fn_name in find_numeric_const_fns(text):
                key = (rel, fn_name)
                seen_fns.add(key)
                if key not in all_allowed_fns:
                    problems.append(
                        f"{rel}:{line}: numeric `const fn {fn_name}` hardcodes numbers; "
                        "read from `dotaoss_data` (`*_V`, `rules_data`, `measured!`, or "
                        "`engine_constants`) instead"
                    )

            inline_hits = find_inline_gameplay_literals(text)
            if inline_hits:
                seen_inline[rel] = len(inline_hits)
                cap = all_inline_caps.get(rel, 0)
                if len(inline_hits) > cap:
                    sample = ", ".join(f"L{ln}:{snip}" for ln, snip in inline_hits[:5])
                    problems.append(
                        f"{rel}: found {len(inline_hits)} inline numeric Radius/units/ticks_of_ms/"
                        f"Fixed::from_int/GameSpan::from_millis literal(s) ({sample}); allowed cap is {cap}"
                    )

    for base in value_ctor_roots:
        for path in sorted(base.rglob("*.rs")):
            rel = path.relative_to(root).as_posix()
            if is_test_only_path(rel) or rel in SKIPPED_GENERATED_PATHS:
                continue
            text = path.read_text(encoding="utf-8")

            for line, escape in find_dec_escapes(text, rel):
                problems.append(
                    f"{rel}:{line}: forbidden `Dec` escape `{escape}`; "
                    "read script values from `dotaoss_data` instead"
                )

            ctor_hits = find_value_ctor_calls(text)
            if ctor_hits:
                seen_value_ctors[rel] = len(ctor_hits)
                cap = value_ctor_caps.get(rel, 0)
                if len(ctor_hits) > cap:
                    sample = ", ".join(f"L{ln}:{snip}" for ln, snip in ctor_hits[:5])
                    problems.append(
                        f"{rel}: found {len(ctor_hits)} manual `Dec(...)` / `Lv::new(...)` value "
                        f"constructor call(s) ({sample}); allowed cap is {cap} — import values "
                        "from `dotaoss_data` instead"
                    )

    for rel, name in sorted(all_allowed_consts - seen_consts):
        where = (
            "tools/legacy_gameplay_consts.tsv"
            if (rel, name) in extra_consts
            else "VERIFIED_MATH_OR_INTERNAL_CONSTS / LEGACY_UNVERIFIED_CONSTS in tools/no_systems_gameplay_consts.py"
        )
        problems.append(
            f"{rel}: allowlisted const `{name}` no longer exists; shrink {where}"
        )
    for rel, fn_name in sorted(all_allowed_fns - seen_fns):
        where = (
            "tools/legacy_gameplay_consts.tsv"
            if (rel, fn_name) in extra_fns
            else "LEGACY_NUMERIC_CONST_FNS in tools/no_systems_gameplay_consts.py"
        )
        problems.append(
            f"{rel}: allowlisted `const fn {fn_name}` no longer exists; shrink {where}"
        )
    for rel, cap in sorted(all_inline_caps.items()):
        actual = seen_inline.get(rel, 0)
        if actual < cap:
            where = (
                "tools/legacy_gameplay_consts.tsv"
                if rel in extra_inline
                else "LEGACY_INLINE_LITERAL_CAPS in tools/no_systems_gameplay_consts.py"
            )
            problems.append(
                f"{rel}: inline literal cap is {cap} but only {actual} remain; shrink {where}"
            )
    for rel, cap in sorted(value_ctor_caps.items()):
        actual = seen_value_ctors.get(rel, 0)
        if actual < cap:
            problems.append(
                f"{rel}: value constructor cap is {cap} but only {actual} remain; "
                "shrink tools/legacy_gameplay_consts.tsv"
            )
    return problems


if __name__ == "__main__":
    issues = check(ROOT, enforce_base=True)
    if issues:
        sys.exit("no_systems_gameplay_consts:\n" + "\n".join(issues))
    print("no_systems_gameplay_consts: ok")

"""What a change calls for in `tools/gate pregate`: the rules of every step, and of the tests that no name or place leads to.

A step runs when a changed file fits one of its rules in STEPS. TESTS names tests of one crate that a change of another breaks.
tools/gate_targets.py finds the other tests, by where they lie and by the names that they use.

When another tier finds what `pregate` let pass:
  1. `tools/gate pregate --plan --base REV` tells every step and test with the reason that it runs or does not;
  2. find the seam that the break went through: who writes a thing, who reads it, and why neither a name nor a place led from one to the
     other. Teach that to what reads names and places here and in tools/gate_targets.py, or add a rule for the whole seam. A rule that
     names the one file that broke and the one test that told does not find the next break, and runs that test for nothing;
  3. add the change and what it broke to MISSES in tools/test_gate_rules.py, and replay a change that the rule was not written for.
"""

from collections.abc import Callable, Iterable, Iterator
from dataclasses import dataclass
from functools import cached_property
from pathlib import Path
import re
import subprocess

from no_wall_clock_tests import TIMING
from test_groups import IDENTIFIER, ROOT, Failure, cfg_holds, closing, items_of, tokens_of

# --- a changed file ------------------------------------------------------------------------------------------------------------

# Words of the language, of its libraries and of nearly every file: that a source uses one says nothing of what it builds on.
COMMON = frozenset("Add AddAssign Arc AsRef Box Clone Copy Debug Default Deref DerefMut Deserialize Display Div Drop Eq Err Error Fn FnMut FnOnce From FromStr "
                   "Hash Into IntoIterator Iterator Mul Neg None Not Ok Option Ord PartialEq PartialOrd Rc Read Result Self Send Serialize Some Sub SubAssign Sync "
                   "TryFrom Vec Write bool break cfg clone const continue crate default derive drop else enum false for from impl into let match mut must_use "
                   "pub self static struct super test trait true type unsafe usize use where while".split())

BODIES = {"fn", "struct", "enum", "union", "trait", "macro_rules"}  # the items that end with their braces
ITEMS = BODIES | {"const", "static", "type", "use"}
ROOTS = ("lib", "main")  # the files that no module declares
BEFORE_FN = {"fn", "unsafe", "async", "extern"}
MEMBERS = {"struct", "enum", "union", "trait", "macro"}  # what they hold has names as well


def tells(word: str) -> bool:
    """Whether a word says what a source is about. A short one does not, unless it is the name of a type or a constant."""
    return word not in COMMON and (len(word) > 3 or len(word) > 1 and word[0].isupper())


@dataclass
class Item:
    """An item of a source: what other crates see of it, if they see any, and all of it."""

    shown: tuple[str, ...] = ()
    whole: tuple[str, ...] = ()


def end_of(tokens: list[str], index: int, kind: str) -> tuple[int, int]:
    """Where the braces of the item at `index` open (its end, if it has none) and its last token."""
    while index < len(tokens) and tokens[index] != ";":
        if tokens[index] == "{" and kind in BODIES:
            return index, closing(tokens, index)
        index = closing(tokens, index) + 1 if tokens[index] in "([{" else index + 1
    return index, index


def levels(tokens: Iterable[str]) -> Iterator[tuple[str, int]]:
    """Each token with the number of brackets that it lies in, those around what a type is generic over among them."""
    depth, before = 0, ""
    for token in tokens:
        depth -= token in (")", "]", "}") or token == ">" and before not in ("-", "=")
        yield token, depth
        depth += token in ("(", "[", "{", "<")
        before = token


def implemented(header: Iterable[str]) -> list[str]:
    """The trait, if it is one's, and the type that the head of an `impl` names, without what they are generic over."""
    names = [""]
    for token, depth in levels(header):
        if depth == 0 and token == "where":
            break
        if depth == 0 and token == "for":
            names.append("")
        elif depth == 0 and token != "impl" and IDENTIFIER.fullmatch(token):
            names[-1] = token
    return names


def imported(tokens: list[str]) -> list[str]:
    """Each path that a `use` names, its groups taken apart."""
    found, path, groups, named = [], [], [], False
    for token in [*tokens, ","]:
        if token == "{":
            groups.append(len(path))
        elif token in (",", "}"):
            if named:
                found.append(" ".join(path))
            del path[groups[-1] if groups else 0:]
            groups = groups[:-1] if token == "}" else groups
        elif token != ":":
            path.append(token)
        named = named and token == ":" or token not in ("{", ",", "}", ":")
    return found


def declared(tokens: list[str]) -> dict[tuple[str, str, str], Item]:
    """The items of a source by kind, the type that they are of, and name: of an `impl` its head, of a `use` a path. Tests are left out."""
    found: dict[tuple[str, str, str], Item] = {}
    owners: list[str] = []
    index = start = 0
    public = test = False

    def add(kind: str, name: str, shown: Iterable[str], last: int) -> None:
        item = found.setdefault((kind, owners[-1] if owners else "", name), Item())
        item.shown += tuple(shown) if public else ()
        item.whole += tuple(tokens[start:last + 1])

    while index < len(tokens):
        token, after = tokens[index], tokens[index + 1] if index + 1 < len(tokens) else ""
        last = None
        if token == "#":
            opened = index + 1 + (after == "!")
            index = closing(tokens, opened) + 1
            test |= tokens[opened + 1:index - 1] in (["test"], ["cfg", "(", "test", ")"])
            public |= tokens[opened + 1:opened + 2] == ["macro_export"]
            continue
        if token == "pub":
            public = after != "("
            index = index + 1 if public else closing(tokens, index + 1) + 1
            continue
        if token in ("mod", "impl"):
            opened = next((at for at in range(index, len(tokens)) if tokens[at] in "{;"), len(tokens))
            braces = tokens[opened:opened + 1] == ["{"]
            if test:
                last = closing(tokens, opened) if braces else opened
            else:
                header = tokens[index:opened]
                names = [after] if token == "mod" else implemented(header)
                public |= len(names) > 1  # a trait's implementation is seen where both are
                add(token, " ".join(header), header, opened - 1)
                last = None if braces else opened
            if last is None:
                owners.append(names[-1] if token == "impl" else owners[-1] if owners else "")
                index = start = opened + 1
                public = test = False
                continue
        elif token == "use":
            last = tokens.index(";", index) if ";" in tokens[index:] else len(tokens)
            for path in imported(tokens[index + 1:last]) if not test else ():
                add(token, path, [path], last)
        elif token in ITEMS and not (token == "const" and after in BEFORE_FN):
            opened, last = end_of(tokens, index, token)
            name = tokens[index + 2] if token == "macro_rules" else after
            if not test:
                value = tokens.index("=", index, last) if token in ("const", "static") and "=" in tokens[index:last] else last + 1
                add(token, name, tokens[start:{"fn": opened}.get(token, value)], last)
        elif after == "!" and IDENTIFIER.fullmatch(token):  # a macro that may write items
            last = closing(tokens, index + 2)
            inside = declared(tokens[index + 3:last]) if tokens[index + 3:index + 4] and tokens[index + 3] in ITEMS | {"pub", "#"} else {}
            if inside and not test:  # it takes items as they are written
                for key, inner in inside.items():
                    item = found.setdefault(key, Item())
                    item.shown, item.whole = item.shown + inner.shown, item.whole + inner.whole
            elif not test:
                public = "pub" in tokens[index:last]
                add("macro", token, tokens[index:last + 1], last)
        elif token == "}" and owners:
            owners.pop()
            last = index
        if last is None:
            index += 1
            continue
        index = start = last + 1
        public = test = False
    return found


def words_for(kind: str, owner: str, name: str) -> set[str]:
    """The words by which another source uses an item: a method with a short or a common name by its type."""
    if kind == "impl":
        return set(implemented(name.split())) - COMMON - {""}
    if kind == "use":
        return {next((word for word in reversed(name.split()) if word not in ("self", "*")), "")}
    if kind == "mod":
        return {name.split()[-1]}
    return {owner} if kind == "fn" and owner and not tells(name) else {name}


def fields(tokens: tuple[str, ...]) -> dict[str, tuple[str, ...]]:
    """The fields of a type, each as it is declared. Who uses one need not have named the type."""
    found, field, name = {}, [], ""
    for token, depth in (*levels(tokens[tokens.index("{") + 1:-1] if "{" in tokens else ()), (",", 0)):
        if token == "," and depth == 0:
            found |= {name: tuple(field)} if name else {}
            field, name = [], ""
            continue
        if token == ":" and depth == 0 and not name:
            name = field[-1] if field else ""
        field.append(token)
    return found


@dataclass(frozen=True)
class Changed:
    """A changed file: its path, its text before and after, none where there is no such file, and which lines before it changed."""

    path: str
    old: str | None
    new: str | None
    lines: tuple[tuple[int, int], ...] = ()

    @property
    def is_rust(self) -> bool:
        return self.path.endswith(".rs")

    @property
    def came_or_went(self) -> bool:
        return self.old is None or self.new is None

    @cached_property
    def tokens(self) -> tuple[list[str], list[str]]:
        return tokens_of(self.old or ""), tokens_of(self.new or "")

    @cached_property
    def code(self) -> bool:
        """Whether more than comments and spaces of it changed."""
        return not self.is_rust or self.came_or_went or self.tokens[0] != self.tokens[1]

    @cached_property
    def lists(self) -> bool:
        """Whether its tests, modules, macros or features are others now."""
        return self.is_rust and self.code and (self.came_or_went or items_of(self.tokens[0]) != items_of(self.tokens[1]))

    @cached_property
    def declared(self) -> tuple[dict[tuple[str, str, str], Item], dict[tuple[str, str, str], Item]]:
        return declared(self.tokens[0]), declared(self.tokens[1])

    @cached_property
    def items(self) -> list[tuple[str, str, str, Item, Item]]:
        """The kind, the type and the name of each item of a source that changed, with the item as it was and as it is."""
        before, after = self.declared
        both = ((*key, before.get(key, Item()), after.get(key, Item())) for key in before.keys() | after.keys())
        return [each for each in both if each[3].whole != each[4].whole]

    @cached_property
    def names(self) -> tuple[frozenset[str], frozenset[str], frozenset[str]]:
        """The names of the items that other crates see changed, of all that changed, and the words that changed in types and tables."""
        return self.named(self.items)

    @cached_property
    def used(self) -> tuple[frozenset[str], frozenset[str], frozenset[str]]:
        """Those of `names` that another file can use already. What nobody saw before, nobody uses."""
        shown, _, _ = self.named([each for each in self.items if each[3].shown])
        return shown, *self.named([each for each in self.items if each[3].whole])[1:]

    def named(self, changed_items: list[tuple[str, str, str, Item, Item]]) -> tuple[frozenset[str], frozenset[str], frozenset[str]]:
        if not self.is_rust:
            lines = set() if self.path.endswith(".toml") else set((self.old or "").splitlines()) ^ set((self.new or "").splitlines())
            return frozenset(), frozenset(), frozenset(word for line in lines if line.isprintable() for word in IDENTIFIER.findall(line) if tells(word))
        shown, items, words = set(), set(), set()
        for kind, owner, name, was, now in changed_items:
            if kind in ("use", "mod") and was.shown == now.shown:
                continue
            changed = {word for word in set(was.whole) ^ set(now.whole) if IDENTIFIER.fullmatch(word) and tells(word)}
            words |= changed if kind in MEMBERS else set()
            if was.shown == now.shown:
                items |= changed if kind == "macro" else set(filter(tells, words_for(kind, owner, name) if kind == "impl" else {name}))
                continue
            shown |= changed if kind == "macro" else words_for(kind, owner, name) - COMMON
            if kind in ("struct", "union"):
                old, new = fields(was.whole), fields(now.whole)
                shown |= {field for field in old if old[field] != new.get(field) and tells(field)}
        return frozenset(shown), frozenset(items | shown), frozenset(words)

    @cached_property
    def reached(self) -> frozenset[str]:
        """The names of the changed items, and of the functions of the file that build on one, by way of others too."""
        words = {name: set(item.whole) for (kind, _, name), item in self.declared[1].items() if kind == "fn" and tells(name)} if self.is_rust else {}
        found, more = set(), set(self.used[1])
        while more:  # each round adds a function of the file
            found |= more
            more = {name for name in words.keys() - found if words[name] & more}
        return frozenset(found)

    @cached_property
    def gates(self) -> tuple[tuple[str, ...], ...]:
        """The cfgs on the modules that the file is in, written where each is declared."""
        found, file = (), ROOT / self.path
        while self.is_rust and file.stem not in ROOTS:
            own = file.parent if file.stem == "mod" else file.with_suffix("")
            places = (*(own.parent / f"{root}.rs" for root in ("mod", *ROOTS)), own.parent.with_suffix(".rs"))
            above = next((place for place in places if place.is_file() and place != file), None)
            if above is None:
                break
            found += tuple(cfg for _, name, _, cfgs in items_of(tokens_of(above.read_text())).modules if name == own.name for cfg in cfgs)
            file = above
        return found

    def holds(self, pattern: str) -> bool:
        return any(re.search(pattern, text) for text in (self.old, self.new) if text)


def changed_lines(base: str) -> dict[str, tuple[tuple[int, int], ...]]:
    """The first and the last line of each change since the commit `base`, as that has them."""
    found: dict[str, tuple[tuple[int, int], ...]] = {}
    path = ""
    for line in subprocess.run(["git", "diff", "-U0", "--no-renames", "--no-ext-diff", "--no-prefix", base], cwd=ROOT, capture_output=True, check=True).stdout.splitlines():
        if line.startswith(b"--- "):
            path = line[4:].decode()
        elif hunk := re.match(rb"@@ -(\d+)(?:,(\d+))? ", line):
            first = int(hunk[1])
            found[path] = (*found.get(path, ()), (first, first + int(hunk[2] or 1)))
    return found


def read_changes(base: str, paths: Iterable[str]) -> list[Changed]:
    """The changed files with their text at the commit `base` and now."""
    paths, lines = list(paths), changed_lines(base)
    asked = "".join(f"{base}:{path}\n" for path in paths).encode()
    told = subprocess.run(["git", "cat-file", "--batch"], cwd=ROOT, input=asked, capture_output=True, check=True).stdout
    changes, at = [], 0
    for path in paths:
        end = told.index(b"\n", at)
        head, at = told[at:end].split(), end + 1
        old = None
        if head[-1] != b"missing":
            size = int(head[-1])
            old, at = told[at:at + size].decode(errors="replace"), at + size + 1
        file = ROOT / path
        changes.append(Changed(path, old, file.read_text(errors="replace") if file.is_file() else None, lines.get(path, ())))
    return changes


# --- the rules ------------------------------------------------------------------------------------------------------------------


@dataclass(frozen=True)
class On:
    """A rule: a changed file whose whole path fits `files`, and for which `when` holds."""

    files: str
    when: Callable[[Changed], bool] = lambda _: True
    runs: str = ""  # in TESTS: CRATE TARGET [BEGINNING OF THE NAMES]
    reading: str = ""  # in TESTS: only the tests in files that hold this

    def fits(self, change: Changed) -> bool:
        return re.fullmatch(self.files, change.path) is not None and not change.path.endswith(".md") and self.when(change)


def holding(pattern: str) -> Callable[[Changed], bool]:
    return lambda change: change.holds(pattern)


def code(change: Changed) -> bool:
    return change.code


def source(change: Changed) -> bool:
    """Whether code changed that is no test."""
    return change.code and not is_test(change.path)


def featured(change: Changed) -> bool:
    """Whether what a feature turns on or off changed, so that a build without it runs something else now."""
    return change.path.endswith(".toml") or any("feature" in cfg for cfg in change.gates) or any("feature" in item.whole for *_, was, now in change.items for item in (was, now))


def browser(change: Changed) -> bool:
    """Whether the browser may compile what changed otherwise than this machine does: an item that asks what it is built for or how
    large something is, or any of a file that has a part for the browser alone."""
    if not change.is_rust:
        return change.holds(TARGET)
    return (any(re.search(TARGET + r"|\bsize_of\b", " ".join(item.whole)) for *_, was, now in change.items for item in (was, now))
            or any(map(is_for_browser, change.gates)) or any(map(for_browser, change.tokens)))


def reads_imported_tables(change: Changed) -> bool:
    """Whether a changed production item reads the imported data tables checked by `wiring_all_tables`."""
    if not source(change):
        return False
    for _, owner, _, was, now in change.items:
        if TABLE_WIRING_READ.match(owner):
            return True
        for item in (was, now):
            if any(TABLE_WIRING_READ.match(token) for token in item.whole):
                return True
            if any(token in NEUTRAL_TABLE_MACROS and after == "!" for token, after in zip(item.whole, item.whole[1:])):
                return True
    return False


def affects_attack_form(change: Changed) -> bool:
    """Whether a production change touches attack-form, carried-strike, or melee/ranged item dispatch."""
    if not source(change):
        return False
    if re.fullmatch(ATTACK_FORM, change.path):
        return True
    return any(ITEM_FORM_TOKENS.match(token) for *_, was, now in change.items for item in (was, now) for token in item.whole)


def lists(change: Changed) -> bool:
    return change.lists


def came_or_went(change: Changed) -> bool:
    return change.came_or_went


RUST = r"(?:crates|fuzz|tools)/.*\.rs"
SOURCES = r"crates/(?:dotaoss_(?:core|sim|world)|kits/\w+)/src/.*\.rs"
# What cargo resolves the workspace from.
RESOLVED = r"(?:.*/)?(?:Cargo\.(?:toml|lock)|clippy\.toml|rust-toolchain\.toml)|\.cargo/.*|tools/test_groups\.toml"
# What a match is played by, and with it every pinned hash of one. A change of the wire, a client, a tool or a converter is none.
PLAYED = r"crates/(?:dotaoss_(?:core|data|sim)|kits/\w+)/(?!tests/|benches/|examples/)(?!.*(?:/tests\.rs|/tests/|proofs\.rs)).*"
# Where matches are pinned: a change of one tells that the matches moved, and the slower pins with them.
PINS = r"tools/(?:coverage|workshop)_determinism_pins?\.json|crates/dotaoss_world/(?:src/game/tests/determinism|tests/coverage_determinism)\.rs"
TARGET = r'target_(?:arch|family|os|pointer_width)|feature = "web"|wasm'
# The sources that are no tests, as tools/no_hand_unitdefs.py tells them apart.
UNTESTED = r"crates/(?!dotaoss_(?:scenarios|testkit)/|.*/tests/|.*(?:/|_)tests\.rs)"

STEPS: dict[str, tuple[On, ...]] = {
    # The static checks: the files that each of them reads.
    "import-fmt": (On(r"tools/import_items/.*\.rs"),),
    "import-map-fmt": (On(r"tools/import_map/.*\.rs"),),
    "panic-audit-fmt": (On(r"tools/panic_audit/.*\.rs"),),
    "ignored-audit": (On(RUST, holding(r"#\[ignore")), On(r"tools/ignored_audit\.sh")),
    "scenarios-layout": (On(r"crates/dotaoss_scenarios/tests/.*|tools/scenarios_layout\.py"), On(r"crates/(?:dotaoss_core/src/heroes|kits)/.*", came_or_went)),
    "intervals": (On(r"crates/dotaoss_(?:scenarios|testkit)/.*\.rs|tools/test_intervals\.py"),),
    "debug-assert-audit": (On(r"crates/.*\.rs", holding("debug_assert")), On(r"tools/debug_assert_audit\.py")),
    "check-allow-reasons": (On(r"crates/.*\.rs", holding(r"\[\s*(?:cfg_attr|allow|expect)\b|\bptr\b|\*\s*(?:const|mut)\b")), On(r"tools/check_allow_reasons\.py|(?:.*/)?Cargo\.toml")),
    "no-hand-unitdefs": (On(UNTESTED + r".*\.rs", holding(r"UnitDef|BARE_UNIT|\.with_(?:hull|bound)")), On(r"crates/dotaoss_core/src/unit_data\.rs|tools/no_hand_unitdefs\.py")),
    # The constants, the files that hold them alone, and the tests that they name.
    "check-measured": (On(r"crates/.*\.rs", holding(r"measured!")), On(r"crates/dotaoss_(?:scenarios|core)/tests/.*\.rs", holding(r"\bfn ")),
                       On(r"crates/dotaoss_data/src/(?:rules_data|engine_constants|measured)\.rs|tools/(?:check_measured\.py|measured_file_only\.tsv)")),
    "check-effect-modifiers": (On(r"crates/dotaoss_proto/registry/ids\.txt|tools/(?:check_effect_modifiers\.py|verified_effect_modifiers\.tsv|non_libserver_effects\.tsv)"),),
    "no-systems-gameplay-consts": (On(SOURCES + r"|tools/(?:no_systems_gameplay_consts\.py|legacy_gameplay_consts\.tsv)"), On(r"crates/.*/src/.*\.rs", holding(r"\b(?:Dec|Lv)\b"))),
    "no-amp-snapshot": (On(SOURCES + r"|tools/no_amp_snapshot\.py"),),
    "no-wall-clock-tests": (On(RUST, holding(TIMING.pattern)), On(r"(?:fuzz|tools)/.*\.py|tools/wall_clock_escapes\.json")),
    "red-ledger": (On(r"crates/.*\.rs", holding(r"#\[(?:test|ignore)|expect_dota_bug")), On(r"tools/(?:red_ledger\.(?:py|tsv)|valve_quirks\.tsv)")),
    "registries": (On(r"crates/dotaoss_proto/(?:registry/.*|src/preamble\.rs)|tools/red_ledger\.py"),),
    "crate-graph": (On(RESOLVED + r"|tools/crate_graph\.py"),),
    "feature-forks": (On(RESOLVED + r"|tools/feature_forks\.py"),),
    "tcb-audit": (On(r"crates/.*\.rs", holding(r"\bunsafe\b|\binclude!|#!?\[\s*path|\bextern\b|no_mangle|export_name|link_section|_asm!|\basm!")), On(r"(?:.*/)?Cargo\.(?:toml|lock)|tools/tcb.*")),
    "test-groups": (On(r"(?:crates|tools)/.*\.rs", lists), On(r".*", came_or_went), On(r"(?:.*/)?Cargo\.toml|tools/test_groups\.(?:py|toml)")),
    "deny": (On(r"(?:.*/)?Cargo\.(?:toml|lock)|deny\.toml"),),
    # A link to a name that is gone breaks in a comment too.
    "doc-proto": (On(r"crates/dotaoss_proto/.*\.rs"),),
    # That these builds compile, clippy tells. A change below them that they use selects them as well (MINIMAL).
    "test-client-default": (On(r"crates/dotaoss_client_sdk/(?:Cargo\.toml|src/.*)", featured),),
    "test-dem-convert-minimal": (On(r"crates/dotaoss_dem_convert/.*(?:\.rs|\.toml)", featured),),
    "test-stream-minimal": (On(r"crates/dotaoss_delta_stream/.*(?:\.rs|\.toml)", featured),),
    # The matches that take a build of their own to replay: once the pins that are quick to check were recorded anew.
    "bench-pins": (On(PINS), On(r"crates/dotaoss_(?:world/benches/.*|sim/src/bench_support\.rs)")),
    "bench-pins-lua": (On(PINS), On(r"crates/dotaoss_(?:lua/(?:benches|tests/support)|world/benches/support)/.*")),
    "workshop-pin-prefix": (On(PINS),),
    "sohai-pin-prefix": (On(PINS), On(r"crates/dotaoss_(?:lua/(?:benches|tests/support)|world/benches/support)/.*")),
    "panic-audit": (On(r"crates/dotaoss_(?:proto|wire|delta_stream)/(?:src/.*|registry/.*|build\.rs|id_codegen\.rs|Cargo\.toml)", code), On(r"tools/panic_audit.*")),
    "kani-gate": (On(r"tools/kani.*"),),
    "panic-audit-clippy": (On(r"tools/panic_audit/.*"),),
    "import-clippy": (On(r"tools/import_(?:items|common)/.*"),),
    "import-map-clippy": (On(r"tools/import_(?:map|common)/.*"),),
    "fuzz-smoke": (On(r"(?:crates/\w+/)?fuzz/.*|tools/fuzz_smoke\.py"),),
    # What the browser alone compiles selects them too, by the names that it uses (BROWSER_BUILDS).
    "wasm": (On(r"crates/dotaoss_(?:bridge|client_sdk|core|data|proto)/(?:src/.*|Cargo\.toml|build\.rs)", browser),),
    "wasm-world": (On(r"crates/(?:dotaoss_(?:world|sim|derive)|kits/\w+)/(?:src/.*|Cargo\.toml|build\.rs)", browser),),
    "wasm-bot-sdk": (On(r"crates/dotaoss_bot_sdk/(?:src/.*|Cargo\.toml)", browser),),
    "wasm-bot": (On(r"crates/dotaoss_bot/(?:src/.*|Cargo\.toml)", browser),),
    "wasm-lua": (On(r"crates/dotaoss_(?:lua|replay)/(?:src/.*|Cargo\.toml)", browser),),
    "wasm-web": (On(r"crates/dotaoss_(?:client_sdk|wire)/(?:src/.*|Cargo\.toml)", browser),),
    "wasm-stream": (On(r"crates/dotaoss_delta_stream/(?:src/.*|Cargo\.toml)", browser),),
    "wasm-stream-wasi": (On(r"crates/dotaoss_delta_stream/(?:src/.*|Cargo\.toml)", browser),),
    "macos-lua": (On(r"crates/dotaoss_lua/(?:src/.*|tests/.*|benches/.*|examples/.*|Cargo\.toml)", code), On(r"tools/check_macos\.py")),
    "macos-unix": (On(r"crates/dotaoss_(?:wire|gym|server|bot_sdk|testkit)/(?:src/.*|tests/.*|examples/.*|Cargo\.toml)", code), On(r"tools/check_macos\.py")),
}

# The tests of a crate whose build has fewer features, and the one that compiles what a crate has for the browser alone: each is needed
# when something changed below that this part uses.
MINIMAL = {"dotaoss_client_sdk": "test-client-default", "dotaoss_dem_convert": "test-dem-convert-minimal", "dotaoss_delta_stream": "test-stream-minimal"}
BROWSER_BUILDS = {"dotaoss_client_sdk": "wasm-web", "dotaoss_wire": "wasm-web", "dotaoss_delta_stream": "wasm-stream"}

# The projection writes the types of these files, and what plays a match reads them, on the far side of the wire.
PROJECTION = r"crates/dotaoss_sim/src/game/project/.*\.rs"
VIEWS = ("crates/dotaoss_proto/src/view.rs", "crates/dotaoss_proto/src/event.rs")
VIEW_READERS = ("dotaoss_bot_sdk", "dotaoss_lua", "dotaoss_world")
WHOLE_VIEWS = {"UnitView", "WorldView"}  # every reader names those that hold all others

# Production sources and inventory files scanned by `import_items::wiring_all_tables`.
TABLE_WIRING_SOURCES = r"crates/(?:dotaoss_(?:sim|world|server|client_sdk|core|data|bridge|bot|bot_sdk|lua|dem_convert)|kits/\w+)/src/.*\.rs"
TABLE_WIRING_INVENTORY = r"crates/dotaoss_data/src/(?:values|items|neutral_data|heroes/.*)\.rs|tools/import_items/unwired_tables\.txt"
TABLE_WIRING_READ = re.compile(
    r"^(?:dotaoss_data|ItemData|ItemLimits|StockData|HeroData|AbilityData|AbilityValue|NeutralUnitData|ItemDef|Laying"
    r"|ITEMS|ITEM_DEFS|PLAIN|UNIT_ROWS|CAST_ROWS|SHARED_TALENT_ROWS|IMPORTED_ROWS"
    r"|item_def(?:_by_key|_by_id|_in)?|item_in_use|any_item|sold|hero_data|ability_data|primary_damage_value"
    r"|value_int|value_ticks|curio_value(?:_bp)?|curio_scaled|neutral_value|neutral_ticks"
    r"|ITEM_[A-Z0-9_]+|NPC_DOTA_(?:HERO|NEUTRAL)_[A-Z0-9_]+|[A-Z][A-Z0-9_]+_V)$"
)
NEUTRAL_TABLE_MACROS = frozenset(("ab", "passive_ab", "uncast_ab", "cast_ab", "allies_aura"))

# Shared combat pipeline (attacks, damage, strikes, projectiles, aggro, and illusions) tested black-box in `test:combat`.
COMBAT_PIPELINE = r"crates/dotaoss_(?:core/src/unit_kind|sim/src/game/(?:components/hit|systems/(?:actions|fight|hitting|hooks|illusion|missile|spell_strike|strike|target)))\.rs"

# Shared attack-form and carried-strike/block dispatch, read black-box by item and hero scenarios using form-split combat items.
ATTACK_FORM = r"crates/dotaoss_(?:core/src/unit_kind|sim/src/game/(?:components/stats|systems/(?:hitting|strike|stats/(?:mod|fold))))\.rs"
ITEM_FORM_DISPATCH = r"crates/dotaoss_core/src/(?:item|data/item_mechanics)\.rs"
ITEM_FORM_TOKENS = re.compile(r"^(?:AttackForm|Strike|ActiveBlock|carried_strikes|carried_by|ranged|melee_range|ranged_range|damage_block|ranged_penalty)$")
FORM_SPLIT_ITEMS = (
    r"\b(?:BATTLE_FURY|SKULL_BASHER|ABYSSAL_BLADE|ECHO_SABRE|HARPOON|QUELLING_BLADE"
    r"|DRAGON_LANCE|HURRICANE_PIKE|STOUT_SHIELD|VANGUARD|CRIMSON_GUARD|SPECIALISTS_ARRAY)\b"
    r"|item_(?:bfury|basher|abyssal_blade|echo_sabre|harpoon|quelling_blade"
    r"|dragon_lance|hurricane_pike|stout_shield|vanguard|crimson_guard|specialists_array)"
)
HERO_TARGETS = tuple(f"dotaoss_scenarios test:{path.stem}" for path in sorted((ROOT / "crates/dotaoss_scenarios/tests/_targets").glob("heroes_k*.rs")))


def hero_targets_reading(pattern: str) -> tuple[str, ...]:
    """Hero scenario targets containing at least one test file matching `pattern`."""
    regex = re.compile(pattern)
    found = []
    for target in sorted((ROOT / "crates/dotaoss_scenarios/tests/_targets").glob("heroes_k*.rs")):
        heroes = re.findall(r"\.\./heroes/([^/]+)/mod\.rs", target.read_text())
        if any(
            regex.search(file.read_text(errors="replace"))
            for hero in heroes
            for file in (ROOT / "crates/dotaoss_scenarios/tests/heroes" / hero).rglob("*.rs")
        ):
            found.append(f"dotaoss_scenarios test:{target.stem}")
    return tuple(found)


# Tracking-projectile fog and landing visibility (`hides_fogged_target`, `EventKind::Landed`), read black-box by contract, vision, item, and hero scenarios.
TRACKING_LANDED = r"crates/dotaoss_sim/src/game/(?:(?:components|systems)/tracking|project/missile)\.rs"
LANDED_EVENT = r"\bEventKind::Landed\b"
LANDED_SCENARIO_TARGETS = (
    "dotaoss_scenarios test:contracts",
    "dotaoss_scenarios test:vision",
    "dotaoss_scenarios test:items",
    *hero_targets_reading(LANDED_EVENT),
)

TESTS = (
    # Every pinned match, and what else a match is held against.
    On(PLAYED, source, "dotaoss_world test:coverage_determinism"),
    On(PINS, code, "dotaoss_world lib game::tests::determinism::"),
    On(PLAYED, source, "dotaoss_world lib game::tests::owned_effects::migrated_effects_replay_to_pinned_gameplay_streams"),
    On(PLAYED, source, "dotaoss_bot test:contract stock_bot_solo_mid_and_5v5_digests_are_pinned"),
    On(SOURCES, source, "dotaoss_world test:steady_state_alloc"),
    # They read the sources of the simulation and the kits.
    On(r"crates/(?:dotaoss_sim|kits/\w+)/src/.*\.rs", source, "dotaoss_world lib game::tests::kit_leak_ratchet::"),
    On(r"crates/(?:dotaoss_sim|kits/\w+)/src/.*\.rs", source, "dotaoss_world lib game::tests::position_write_ratchet::"),
    # Its codemods hold these sources, tests too, to the form that they once gave them.
    On(r"crates/(?:dotaoss_core/src/(?:effect|heroes/\w+/definition)|dotaoss_(?:sim|world)/src/(?!.*/project/).*|kits/.*)\.rs", code, "tools/test_seam_codemods.py"),
    On(r"crates/dotaoss_data/(?:data/unit_facing\.tsv|src/facing_policy_data\.rs)|tools/generate_unit_facing\.py", code, "tools/test_unit_facing.py"),
    On(r"crates/dotaoss_data/src/.*\.rs", holding(r"measured!"), "tools/test_check_measured.py"),
    # They read the live red ledger (and quirks table) when their tests run.
    On(r"tools/red_ledger\.tsv", code, "tools/test_gate_rules.py"),
    On(r"tools/(?:red_ledger|valve_quirks)\.tsv", code, "tools/test_red_ledger.py"),
    On(r"tools/build_pgo\.sh", code, "tools/test_build_pgo.py"),
    # The importer pins the functions that read a value by a name they compute, and enforces shrink-only wiring across all imported tables.
    On(r"crates/dotaoss_(?:sim/src/game/systems/applied|core/src/(?:ability|hero_data|talent)|data/src/values)\.rs", code, "import_items bin:import_items wiring::"),
    On(TABLE_WIRING_INVENTORY, code, "import_items bin:import_items wiring::"),
    On(TABLE_WIRING_INVENTORY, code, "import_items bin:import_items wiring_all_tables::"),
    On(TABLE_WIRING_SOURCES, reads_imported_tables, "import_items bin:import_items wiring::"),
    On(TABLE_WIRING_SOURCES, reads_imported_tables, "import_items bin:import_items wiring_all_tables::"),
    # Modifier name aliases and live effect registry entries are fed through converter integration tests.
    On(r"crates/dotaoss_bridge/src/names\.rs|crates/dotaoss_proto/registry/ids\.txt", code, "dotaoss_dem_convert test:audit_redteam", r"add_modifier_name\("),
    On(r"crates/dotaoss_bridge/src/names\.rs|crates/dotaoss_proto/registry/ids\.txt", code, "dotaoss_dem_convert test:converter_hunt", r"add_modifier_name\("),
    # The proofs draw every order and cheat by the tags of the wire.
    On(r"crates/dotaoss_proto/registry/wire\.txt|crates/dotaoss_\w+/src/(?:.*/)?\w*proofs\.rs", code, "tools/test_kani_gate.py WireTagTableTest"),
    On(r"Cargo\.(?:toml|lock)", code, "tools/test_panic_audit.py"),
    # What a view may tell, and to whom.
    On(PROJECTION + r"|crates/dotaoss_core/src/(?:contextual_swap|disclosure|order_rules|visibility|projection/.*)\.rs", source, "dotaoss_scenarios test:contracts"),
    # What a body holds from its spawn on is shown to both sides.
    On(r"crates/dotaoss_(?:core/src/unit|sim/src/game/systems/spawn)\.rs", source, "dotaoss_scenarios test:contracts"),
    # Neutral ability catalog changes affect Lua bot tests that query `NeutralAbility` metadata or estimates.
    *(
        On(r"crates/dotaoss_core/src/ability_neutral\.rs", source, target, r"\bNeutralAbility\b")
        for target in ("dotaoss_lua test:actions", "dotaoss_lua test:api", "dotaoss_lua test:combat_items")
    ),
    # Measured-constant baseline and checker edits are also verified by check_measured's unit suite.
    On(r"tools/(?:check_measured\.py|measured_file_only\.tsv)", code, "tools/test_check_measured.py"),
    # A client refuses what the server would, by a copy of its rules and by the view that it has.
    On(PROJECTION + r"|crates/dotaoss_(?:core/src/admission|sim/src/game/admission/).*", source, "dotaoss_world lib game::tests::candidate_legality::"),
    # Shared combat pipeline sources are checked black-box by the combat scenario suite and Lua runtime_sandbox TestServer fixtures.
    On(COMBAT_PIPELINE, source, "dotaoss_scenarios test:combat"),
    On(COMBAT_PIPELINE, source, "dotaoss_lua test:runtime_sandbox", r"TestServer"),
    # Attack-form and carried-strike/block dispatch affects item and hero scenarios using form-split combat items.
    On(ATTACK_FORM + "|" + ITEM_FORM_DISPATCH, affects_attack_form, "dotaoss_scenarios test:items", FORM_SPLIT_ITEMS),
    *(On(ATTACK_FORM + "|" + ITEM_FORM_DISPATCH, affects_attack_form, target, FORM_SPLIT_ITEMS) for target in HERO_TARGETS),
    # Tracking-projectile fog and landing visibility is asserted black-box by scenarios reading `EventKind::Landed`.
    *(On(TRACKING_LANDED, source, target, LANDED_EVENT) for target in LANDED_SCENARIO_TARGETS),
    # The server writes a replay of a whole match, and these read it back.
    On(r"crates/dotaoss_replay/src/meta.*", source, "dotaoss_server test:match_lifecycle", r"dotaoss_replay|replay_records"),
)


def decide(step: str, changes: list[Changed]) -> tuple[bool, str]:
    """Whether the rules select a step, and why or why not."""
    fitting = [change.path for change in changes if any(rule.fits(change) for rule in STEPS[step])]
    if fitting:
        return True, told(fitting)
    near = [change.path for change in changes if any(re.fullmatch(rule.files, change.path) for rule in STEPS[step])]
    return False, f"{told(near)}: nothing in it that this step looks at" if near else f"no change of {' or '.join(rule.files for rule in STEPS[step])}"


def told(paths: list[str]) -> str:
    return paths[0] + (f" and {len(paths) - 1} more" if len(paths) > 1 else "")


NAMES_AT_ONCE = 1000  # a pattern has a longest length
NO_CODE = re.compile(r"""'(?:[^'\\]|\\.)'|"(?:[^"\\]|\\.)*(?:"|$)|//.*""")
OWN = re.compile(r"\b(?:fn|for|let|mut)\s+$")  # what a source declares itself
CALL = re.compile(r"\(|:|!\s*[(\[{]")
LIST = re.compile(r"[\w\s,:{}*;]*")


def refers(line: str, found: re.Match) -> bool:
    """Whether a name in a line of code may be that of an item. A variable is written in small letters too, but nothing leads to it, it
    is no call, and it does not stand in a list of names as in a `use`."""
    before, after = line[:found.start()], line[found.end():]
    if not found.group().islower():
        return True
    if OWN.search(before):
        return False
    return before.endswith((".", ":")) or CALL.match(after) is not None or LIST.fullmatch(line) is not None and ("," in line or "{" in line)


def uses(names: Iterable[str], files: str = "*.rs") -> dict[str, set[str]]:
    """The Rust files whose code uses each of the names."""
    found: dict[str, set[str]] = {name: set() for name in sorted(names)}
    ordered = list(found)
    for some in (ordered[start:start + NAMES_AT_ONCE] for start in range(0, len(ordered), NAMES_AT_ONCE)):
        pattern = rf"\b(?:{'|'.join(some)})\b"
        listed = subprocess.run(["git", "grep", "--untracked", "--null", "-P", "-e", pattern, "--", files], cwd=ROOT, capture_output=True, encoding="utf-8", errors="replace")
        if listed.returncode > 1:  # 1: nothing uses them
            raise Failure(f"cannot look up what uses the changed names: {listed.stderr.strip()}")
        word = re.compile(pattern)
        for file, line in (row.split("\0", 1) for row in listed.stdout.split("\n") if "\0" in row):
            line = NO_CODE.sub(" ", line)
            for name in word.finditer(line):
                if file not in found[name.group()] and refers(line, name):
                    found[name.group()].add(file)
    return found


def reading(paths: Iterable[str]) -> dict[str, set[str]]:
    """The Rust files that name each of the files by its path: they read it when they run or are built."""
    found: dict[str, set[str]] = {path: set() for path in paths}
    if found:
        named = [word for path in found for word in ("-e", path)]
        listed = subprocess.run(["git", "grep", "--untracked", "-oF", *named, "--", "*.rs"], cwd=ROOT, capture_output=True, text=True)
        if listed.returncode > 1:
            raise Failure(f"cannot look up what reads the changed files: {listed.stderr.strip()}")
        for file, _, path in (line.partition(":") for line in listed.stdout.splitlines()):
            found[path].add(file)
    return found


def is_for_browser(cfg: tuple[str, ...]) -> bool:
    """Whether no build for this machine meets a cfg, whatever its features."""
    return cfg_holds((cfg,), lambda name, value: False if (name, value) in {("target_arch", "wasm32"), ("target_family", "wasm"), ("feature", "web")} else None) is False


def for_browser(tokens: list[str]) -> list[str]:
    """What of a source the browser alone compiles."""
    found, end = [], 0
    for index in (index for index, token in enumerate(tokens) if token == "cfg"):
        if index >= end and tokens[index - 2:index] == ["#", "["] and is_for_browser(tuple(tokens[index + 2:closing(tokens, index + 1)])):
            start = closing(tokens, index - 1) + 1
            end = end_of(tokens, start, "fn")[1] + 1
            found += tokens[start:end]
    return found


def browser_words() -> dict[str, set[str]]:
    """The words of what each crate has for the browser alone."""
    listed = subprocess.run(["git", "grep", "--untracked", "-lE", r'target_arch = "wasm32"|target_family = "wasm"|feature = "web"', "--", "crates/*.rs"],
                            cwd=ROOT, capture_output=True, text=True)
    if listed.returncode > 1:
        raise Failure(f"cannot look up what the browser compiles: {listed.stderr.strip()}")
    found: dict[str, set[str]] = {}
    for file in map(Path, listed.stdout.splitlines()):
        own = for_browser(tokens_of((ROOT / file).read_text()))
        words = found.setdefault(file.parts[1], set())
        words.update(own)
        modules = file.parent if file.stem in ("mod", *ROOTS) else file.with_suffix("")
        for name in (name for kind, name, end in zip(own, own[1:], own[2:]) if (kind, end) == ("mod", ";")):
            for module in ((ROOT / modules / f"{name}.rs"), *(ROOT / modules / name).rglob("*.rs")):
                words.update(tokens_of(module.read_text()) if module.is_file() else ())
    return {crate: words for crate, words in found.items() if words}


def views() -> dict[str, set[str]]:
    """The types that the wire tells the state of a match in, each with the fields that hold one."""
    types = {name: item for path in VIEWS for (kind, _, name), item in declared(tokens_of((ROOT / path).read_text())).items() if kind in ("struct", "enum")}
    holding: dict[str, set[str]] = {name: set() for name in types}
    for item in types.values():
        for name, field in fields(item.whole).items():
            for word in set(field) & types.keys():
                holding[word].add(name)
    return holding


def is_test(path: str) -> bool:
    """Whether a source holds tests alone."""
    return re.search(r"/(?:tests|benches|examples|fuzz_targets)/|(?:/|_)tests\.rs$", path) is not None


#!/usr/bin/env python3
"""Proves on linked x86_64 code that nothing a peer sends can make DotaOSS panic.

    tools/panic_audit.py                             build tools/panic_audit and audit it
    tools/panic_audit.py --binary FILE --lists DIR   audit a program already built, against the lists in DIR

tools/panic_audit is a program with one `audit_*` function for each entrypoint that takes a peer's bytes or acts on them. It
is compiled as a release is and linked with fat LTO, so that one file holds all an entrypoint can run: this repository's
code, its dependencies, std, and every generic as it was instantiated. The optimizer deletes only code it proved cannot run.
So when no path from an entrypoint leads to a panic any more, no input makes it panic, as far as the compiler is right.

The audit disassembles the program and follows the code from each entrypoint along its jumps and calls. It fails, with the
calls that lead there, when a path reaches
  - a panic, or an end of the process (PANICS);
  - a call through a pointer it cannot resolve, unless tools/panic_audit/indirect.toml names the function that makes it, with
    how many such calls it makes and the reason why nothing they can lead to panics;
and when the program's entrypoints are not those that tools/panic_audit/entrypoints.toml lists: one that is missing would be
audited as nothing at all. An entry of a list that nothing needs any more fails as well.

What it takes as given:
  - RESOURCES: a process out of memory ends, a request for more than `isize::MAX` bytes panics, and as many references to one
    `Arc` end the process. What the decoders ask for is bounded far below that (dotaoss_proto::limits).
  - Code that can only go on to a panic, or runs while one unwinds, is not followed: that panic is what the audit finds.
  - Functions of other libraries (libc) neither unwind nor call back.
  - The crates an entrypoint `assumes` (entrypoints.toml): their own code, and std's where it runs for them, does not panic.
    What else they come to run is audited as it is everywhere: a callback or a `Drop` of ours, or another crate's code.
"""

import argparse
import functools
import json
import os
import re
import subprocess
import sys
import tomllib
from collections import deque
from collections.abc import Iterable
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PROGRAM = ROOT / "tools/panic_audit"
# A `match` could otherwise become a jump through a table, which the audit cannot tell from a call through a pointer.
# The processor is named too: the audit reads the instructions of the plain x86_64 every build may run on, not of this host.
RUSTFLAGS = ("-Cjump-tables=no", "-Ctarget-cpu=x86-64")

# Instructions that kill the process: `core::intrinsics::abort` is one.
TRAPS = {"ud0", "ud1", "ud2", "int3", "hlt"}
RETURNS = {"ret", "retq"}
# Where a panic begins, and what ends the process. std names functions that only panic `panic_...` or `..._fail`; it also
# counts panics, and catches them.
PANICS = re.compile(
    r"(?!std::panicking::(?:panic_count|catch_unwind)::)"
    r"(?:(?:core|std)::panicking::|(?:core|alloc|std)::(?:\w+::)*(?:panic_|(?:\w+_)?fail)"
    r"|std::process::(?:abort|exit)\b|std::sys::(?:\w+::)*abort_internal\b|__rustc::(?:rust_begin_unwind|rust_panic)\b"
    r"|(?:_Unwind_(?:RaiseException|ForcedUnwind)|abort|_?exit|_Exit|quick_exit|raise|kill|tgkill|__assert_fail"
    r"|__stack_chk_fail|ud[012]|int3|hlt)\Z)"
)
SIGNALS = {"raise", "kill", "tgkill"}  # these return when the signal is handled or blocked
RESOURCES = re.compile(r"(?:alloc::raw_vec::(?:capacity_overflow|handle_error)|alloc::alloc::handle_alloc_error)\Z")
ENTRYPOINT = re.compile(r"(?:\w+::)*(audit_\w+)")


class Failure(Exception):
    """Why the audit cannot be made, for the user."""


# ------------------------------------------------------------------------------------------------------------ the lists


# Whom a function runs for: the entrypoint itself, or a crate that the entrypoint assumes. indirect.toml has a table for each.
AUDITED, ASSUMED = "audited", "assumed"


@dataclass
class Lists:
    """What the audit expects to find, and what it lets pass."""

    entrypoints: list[str]
    assumes: dict[str, set[str]]  # entrypoint -> the crates whose code it takes as given
    indirect: dict[tuple[str, str], int]  # a function, and whom it runs for -> how many calls through a pointer it may make


def load_lists(directory: Path) -> Lists:
    try:
        entrypoints = tomllib.loads((directory / "entrypoints.toml").read_text())
        indirect = tomllib.loads((directory / "indirect.toml").read_text())
        assumes = entrypoints.get("assumes", {})
        functions = [(name, table, entry) for table, entries in indirect.items() for name, entry in entries.items()]
        lists = Lists(
            entrypoints["entrypoints"],
            {name: set(entry["crates"]) for name, entry in assumes.items()},
            {(name, table): entry.get("calls") for name, table, entry in functions},
        )
        reasons = [(name, entry.get("reason")) for name, entry in assumes.items()]
        reasons += [(name, entry.get("reason")) for name, _, entry in functions]
    except (OSError, tomllib.TOMLDecodeError, KeyError, TypeError, AttributeError) as error:
        raise Failure(f"the lists in {directory} cannot be read: {error!r}") from error
    for name, reason in reasons:
        if not isinstance(reason, str) or not reason.strip():
            raise Failure(f"no reason is given for {name}")
    for (name, _), calls in lists.indirect.items():
        if type(calls) is not int or calls < 1:
            raise Failure(f"indirect.toml does not tell in `calls` how many calls through a pointer {name} makes")
    return lists


# --------------------------------------------------------------------------------------------------------- the program


@dataclass
class Function:
    address: int
    names: list[str]  # identical functions may share their code
    instructions: dict[int, str] = field(default_factory=dict)  # by address, in order

    @property
    def name(self) -> str:
        return self.names[0]

    @functools.cached_property
    def returns(self) -> bool:
        """Whether it may return: it has a return, or a jump out of it, to a function that may."""
        for mnemonic, operands in map(split, self.instructions.values()):
            if mnemonic in RETURNS:
                return True
            if mnemonic.startswith("jmp"):
                match = ADDRESS_OPERAND.fullmatch(operands)
                if match is None or int(match["address"], 16) not in self.instructions:
                    return True
        return False

    @functools.cached_property
    def following(self) -> dict[int, int]:
        """The address after each instruction's, but for the last: only padding may follow that."""
        addresses = list(self.instructions)
        while len(addresses) > 1 and self.instructions[addresses[-1]] == "int3":
            addresses.pop()
        return dict(zip(addresses, addresses[1:]))


Target = int | str  # a function: by its address, or by name when it is another library's (or a trap)


@dataclass
class Program:
    functions: dict[int, Function]
    imports: dict[int, str]  # where the loader puts the address of another library's function -> its name

    def names(self, target: Target) -> list[str]:
        return [target] if isinstance(target, str) else self.functions[target].names

    def is_panic(self, target: Target) -> bool:
        return any(PANICS.match(name) for name in self.names(target))

    def ends(self, target: Target) -> bool:
        """Whether a function is where the audit's way ends: a panic, one of RESOURCES, or the unwinding of a panic."""
        resource = any(RESOURCES.match(name) for name in self.names(target))
        return resource or target == "_Unwind_Resume" or self.is_panic(target)

    def returns(self, target: Target) -> bool:
        """Whether code may run on after a call: after a panic as well, should a function named like one turn out to return."""
        if not self.ends(target):
            return True
        return target in SIGNALS if isinstance(target, str) else self.functions[target].returns


SYMBOL = re.compile(r"(?P<address>[0-9a-f]{16}) .{7} \S+\t[0-9a-f]{16}\s+(?:\.(?:hidden|protected|internal) )?(?P<name>\S.*)")
IMPORT = re.compile(r"(?P<slot>[0-9a-f]{16}) R_X86_64_(?:GLOB_DAT|JUMP_SLOT)\s+(?P<name>[^@\s]+)")
HEADER = re.compile(r"(?P<address>[0-9a-f]{16}) <(?P<name>.*)>:")
INSTRUCTION = re.compile(r"\s+(?P<address>[0-9a-f]+):\t(?P<text>.*\S)\s*")


def run(command: list[str], **options) -> str:
    try:
        result = subprocess.run(command, capture_output=True, text=True, env=os.environ | {"LC_ALL": "C"}, **options)
    except OSError as error:
        raise Failure(f"{command[0]} does not run: {error}") from error
    if result.returncode:
        raise Failure(f"{command[0]} fails: {result.stderr.strip()}")
    return result.stdout


def disassemble(binary: Path) -> Program:
    tables = run(["objdump", "--demangle", "--syms", "--dynamic-reloc", str(binary)]).splitlines()
    if not any(row.endswith("file format elf64-x86-64") for row in tables[:4]):
        raise Failure(f"{binary} is not an x86_64 ELF program")
    return parse(tables, run(["objdump", "--demangle", "--disassemble", "--no-show-raw-insn", str(binary)]).splitlines())


def parse(tables: list[str], code: list[str]) -> Program:
    names: dict[int, list[str]] = {}
    program = Program({}, {})
    for row in tables:
        if match := IMPORT.match(row):
            program.imports[int(match["slot"], 16)] = match["name"]
        elif match := SYMBOL.fullmatch(row):
            names.setdefault(int(match["address"], 16), []).append(match["name"])
    function = None
    for row in code:
        if function is not None and (match := INSTRUCTION.fullmatch(row)):
            function.instructions[int(match["address"], 16)] = match["text"]
        elif match := HEADER.fullmatch(row):
            address = int(match["address"], 16)
            others = [name for name in names.get(address, []) if name != match["name"]]
            function = program.functions[address] = Function(address, [match["name"], *others])
    return program


def source_lines(binary: Path, addresses: Iterable[int]) -> dict[int, list[str]]:
    """The source lines each instruction comes from, innermost first: its own, then the calls that were inlined around it."""
    lines: dict[int, list[str]] = {}
    rows = run(["addr2line", "--addresses", "--inlines", "--exe", str(binary)], input="\n".join(map(hex, sorted(addresses))))
    for row in rows.splitlines():
        if row.startswith("0x"):
            frames = lines.setdefault(int(row, 16), [])
        else:
            frames.append(row.split(" (discriminator")[0])
    return lines


STD = re.compile(r"(?:\A/rustc/\w+|/lib/rustlib/src/rust)/library/|\A/rust/deps/")
CRATE = re.compile(r"/registry/src/[^/]+/(?P<name>[^/]+?)-\d+\.\d+\.\d+[^/]*/")
OURS = "(this repository)"


def own_line(lines: list[str]) -> str | None:
    """The line that makes a call: std's code, inlined, runs for the code around it. None when std's is all there is."""
    return next((line for line in lines if not line.startswith("??") and not STD.search(line)), None)


def owner(lines: list[str]) -> str | None:
    """Whose code makes a call: a crate of crates.io, by its name, or ours. None when std's is all there is."""
    line = own_line(lines)
    if line is None:
        return None
    match = CRATE.search(line)
    return match["name"] if match else OURS


def place(lines: list[str]) -> str:
    line = (own_line(lines) or lines[0]).removeprefix(f"{ROOT}/")
    return re.sub(r".*/registry/src/[^/]+/|.*/(?=library/\w+/src/)", "", line)


# --------------------------------------------------------------------------------------------------- one function's code

REGISTERS = {
    part: whole
    for whole, parts in {
        **{f"r{x}x": (f"r{x}x", f"e{x}x", f"{x}x", f"{x}l", f"{x}h") for x in "abcd"},
        **{f"r{x}": (f"r{x}", f"e{x}", x, f"{x}l") for x in ("si", "di", "bp", "sp")},
        **{f"r{n}": (f"r{n}", f"r{n}d", f"r{n}w", f"r{n}b") for n in range(8, 16)},
    }.items()
    for part in parts
}
CALLEE_SAVED = {"rbx", "rbp", "r12", "r13", "r14", "r15"}  # the registers a call leaves as they were
PREFIXES = {"addr32", "data16", "bnd", "notrack", "lock", "rep", "repz", "repnz", "cs", "ds", "es", "fs", "gs", "ss"}
UNKNOWN_WAYS_ON = re.compile(r"loop\w*|xbegin|xabort|int[1o]?|iret\w*|sys(?:call|enter|exit|ret)\w*|l(?:call|jmp|ret)\w*|\(bad\)")
# Instructions that change no general register but the one named last, or none. One that no pattern has may change them all.
CHANGES_LAST = re.compile(
    r"mov(?!s[bwlq]?\Z)\w*|cmov\w+|lea\w?|(?:add|adc|sub|sbb|and|andn|or|xor|not|neg|inc|dec|sh[lr]d?|sa[lr]|ro[lr]|bswap)[bwlq]?"
    r"|(?:sh[lr]|sar|ror)x\w?|set\w+|bzhi\w?|bextr\w?|bls\w+|bs[fr]\w?|[lt]zcnt\w?|popcnt\w?|bt[src]?\w?|pop\w?"
    r"|(?:xor|and|andn|or|add|sub|mul|div|sqrt|min|max|shuf|unpck[lh])[ps][sd]|cvt\w+|v?p(?!cmp[ei]str|ush|refetch)\w+|vmov\w+"
)
CHANGES_NONE = re.compile(r"cmp[bwlq]?|test[bwlq]?|push\w?|nop\w?|u?comis[sd]|prefetch\w+|[lms]fence|pause|endbr64")
EXCHANGES = re.compile(r"(?:cmp)?xchg\w*|xadd\w?")  # change no other registers than they name, `rax` and `rdx`
KEEPS_FLAGS = re.compile(r"v?mov\w*|cmov\w+|lea\w?|set\w+|(?:push|pop|nop)[lqw]?|prefetch\w+|[lms]fence|pause|endbr64")
# `Arc::clone` adds to the count of references and ends the process if there were more than `isize::MAX`: with the flags of
# that addition, a branch leads to a trap when the sum is not above zero.
COUNTS_REFERENCE = re.compile(r"lock incq \S*\(.+\)")
COUNTED = "(a reference was counted)"
ADDRESS_OPERAND = re.compile(r"(?:0x)?(?P<address>[0-9a-f]+)(?: <.*>)?")
RELATIVE_OPERAND = re.compile(r"\*?-?(?:0x)?[0-9a-f]*\(%rip\)\s+# (?P<address>[0-9a-f]+)(?: <.*>)?")
REGISTER_OPERAND = re.compile(r"\*?%(?P<name>\w+)")

State = dict[str, Target]  # the registers known to hold a function's address, and whose; "flags": COUNTED when they are of that


@dataclass
class Step:
    """Where an instruction leads."""

    ways: list[tuple[int | None, State]]  # on in its function: the address (None: past the end), and what registers hold there
    target: Target | None = None  # the function it calls or jumps to
    unresolved: bool = False  # it calls or jumps through a pointer that cannot be told


@dataclass
class Body:
    """The calls a function can make, by address: the resolved ones, and those through a pointer that cannot be told."""

    calls: dict[int, Target] = field(default_factory=dict)
    unresolved: list[int] = field(default_factory=list)


def split(text: str) -> tuple[str, str]:
    """An instruction's mnemonic, without prefixes, and its operands."""
    words = text.split()
    while len(words) > 1 and words[0] in PREFIXES:
        words.pop(0)
    return words[0], " ".join(words[1:])


def held(program: Program, operand: str, state: State) -> Target | None:
    """The function whose address an operand has, None when it cannot be told."""
    if match := RELATIVE_OPERAND.fullmatch(operand):
        return program.imports.get(int(match["address"], 16))
    match = REGISTER_OPERAND.fullmatch(operand)
    return state.get(match["name"]) if match else None


def after(program: Program, mnemonic: str, operands: str, state: State) -> State:
    """What the registers hold after an instruction that neither jumps nor calls."""
    if not KEEPS_FLAGS.fullmatch(mnemonic):
        state = {register: target for register, target in state.items() if register != "flags"}
    if CHANGES_NONE.fullmatch(mnemonic):
        return state
    if EXCHANGES.fullmatch(mnemonic):
        exchanged = {REGISTERS.get(name) for name in re.findall(r"%(\w+)", operands)} | {"rax", "rdx"}
        return {register: target for register, target in state.items() if register not in exchanged}
    if not CHANGES_LAST.fullmatch(mnemonic) and not (re.fullmatch(r"imul\w?", mnemonic) and "," in operands):
        return {}
    written, mark, comment = operands.partition(" #")
    source, _, last = written.rpartition(",")
    match = REGISTER_OPERAND.fullmatch(last.strip())
    changed = REGISTERS.get(match["name"]) if match else None
    if changed is None:
        return state
    state = {register: target for register, target in state.items() if register != changed}
    target = None
    if last.strip() == f"%{changed}" and mnemonic == "mov":
        target = held(program, source + mark + comment, state)
    elif last.strip() == f"%{changed}" and mnemonic == "lea" and (match := RELATIVE_OPERAND.fullmatch(source + mark + comment)):
        address = int(match["address"], 16)
        target = address if address in program.functions else None
    return state if target is None else state | {changed: target}


def branch(function: Function, mnemonic: str, following: int | None, target: int, state: State) -> Step:
    """A jump within the function. A trap it leads to is a call made there: one that several lines share has no line itself."""
    ways = [target] if mnemonic.startswith("jmp") else [following, target]
    traps = [way for way in ways if way is not None and split(function.instructions[way])[0] in TRAPS]
    on = [(way, state) for way in ways if way not in traps]
    overflow = {"jle": [target], "jg": [following]}.get(mnemonic)
    if not traps or (state.get("flags") == COUNTED and traps == overflow):
        return Step(on)
    return Step(on, split(function.instructions[traps[0]])[0])


def step(program: Program, function: Function, at: int, state: State) -> Step:
    mnemonic, operands = split(function.instructions[at])
    following = function.following.get(at)
    if mnemonic in RETURNS:
        return Step([])
    if mnemonic in TRAPS:
        return Step([], mnemonic)
    if UNKNOWN_WAYS_ON.fullmatch(mnemonic):
        raise Failure(f"{function.name}: the audit does not know where `{mnemonic}` at {at:#x} leads")
    call = mnemonic.startswith("call")
    if not call and not mnemonic.startswith("j"):
        state = after(program, mnemonic, operands, state)
        counted = {"flags": COUNTED} if COUNTS_REFERENCE.fullmatch(function.instructions[at]) else {}
        return Step([(following, state | counted)])
    if call:
        ways = [(following, {register: target for register, target in state.items() if register in CALLEE_SAVED})]
    else:
        ways = [] if mnemonic.startswith("jmp") else [(following, state)]
    if operands.startswith("*"):
        target = held(program, operands, state)
        if target is None and call:
            return Step(ways, unresolved=True)
        if target is None:  # a table in std, which is compiled with them, leads anywhere in the function (`int3` is padding)
            return Step([(way, {}) for way, text in function.instructions.items() if text != "int3"], unresolved=True)
    else:
        match = ADDRESS_OPERAND.fullmatch(operands)
        if match is None:
            raise Failure(f"{function.name}: the audit cannot read `{function.instructions[at]}` at {at:#x}")
        target = int(match["address"], 16)
        if not call and target in function.instructions:
            return branch(function, mnemonic, following, target, state)
        if target not in program.functions:
            raise Failure(f"{function.name}: `{function.instructions[at]}` at {at:#x} leads into the middle of a function")
    return Step(ways if not call or program.returns(target) else [], target)


def walk(program: Program, function: Function) -> Body:
    """Follows every way through a function until what the registers hold at each instruction is settled."""
    states: dict[int, State] = {}
    pending: list[tuple[int, State]] = [(function.address, {})]
    while pending:
        at, state = pending.pop()
        if at in states:
            state = {register: target for register, target in states[at].items() if state.get(register) == target}
            if state == states[at]:
                continue
        states[at] = state
        for way, then in step(program, function, at, state).ways:
            if way is not None:
                pending.append((way, then))
            elif not split(function.instructions[at])[0].startswith("call"):  # the compiler knew that the call does not return
                raise Failure(f"{function.name}: the code runs on past its end")
    steps = {at: step(program, function, at, states[at]) for at in sorted(states)}
    lost = on_the_way_to_a_panic(program, steps)
    body = Body()
    for at, reached in steps.items():
        if reached.target is not None and (at not in lost or program.is_panic(reached.target)):
            body.calls[at] = reached.target
        if reached.unresolved and at not in lost:
            body.unresolved.append(at)
    return body


def on_the_way_to_a_panic(program: Program, steps: dict[int, Step]) -> set[int]:
    """The instructions from which every way leads to a panic: they put its message together, or std's before it aborts.

    What they call runs only if the panic does, and that is a call of its own: found, or assumed not to happen."""
    ways_left = {at: {way for way, _ in reached.ways} for at, reached in steps.items()}
    earlier: dict[int | None, list[int]] = {}
    for at, ways in ways_left.items():
        for way in ways:
            earlier.setdefault(way, []).append(at)
    pending = [at for at, reached in steps.items() if not reached.ways and reached.target and program.is_panic(reached.target)]
    lost = set(pending)
    while pending:
        at = pending.pop()
        for before in earlier.get(at, []):
            ways_left[before].discard(at)
            if not ways_left[before]:
                lost.add(before)
                pending.append(before)
    return lost


# ---------------------------------------------------------------------------------------------------------- the audit

POINTER = "(a call through a pointer)"
MAX_PLACES = 8  # of the places where one function makes the same call, those shown

Visit = tuple[int, str]  # a function, and whom it runs for: AUDITED or ASSUMED
Callers = dict[Visit, tuple[Visit, int] | None]  # the first call to each: the function that makes it, and where


@dataclass
class Trust:
    """What an entrypoint takes as given: the calls of the crates it assumes, and std's in a function that runs for them."""

    crates: set[str] = field(default_factory=set)
    owners: dict[int, str | None] = field(default_factory=dict)  # call -> whose code makes it

    def runs_for(self, visit: Visit, at: int) -> str:
        """Whom a call that a function makes runs for."""
        if not self.crates:
            return AUDITED
        owner = self.owners[at]
        if owner is None:
            return visit[1]
        return ASSUMED if owner in self.crates else AUDITED


@dataclass
class Finding:
    """A call no entrypoint may lead to."""

    path: list[tuple[Visit, int | None]]  # the functions from the entrypoint to the one that makes it, and where each is called
    callee: str
    places: set[int] = field(default_factory=set)
    entrypoints: list[str] = field(default_factory=list)


class Audit:
    def __init__(self, binary: Path, lists: Lists):
        self.binary = binary
        self.lists = lists
        self.program = disassemble(binary)
        self.bodies: dict[int, Body] = {}
        self.reached: dict[str, int] = {}  # entrypoint -> how many functions it leads to
        self.findings: dict[tuple[Visit, str], Finding] = {}
        self.complaints: list[str] = []  # about the lists

    def body(self, address: int) -> Body:
        if address not in self.bodies:
            self.bodies[address] = walk(self.program, self.program.functions[address])
        return self.bodies[address]

    def reach(self, entrypoint: int, trust: Trust) -> Callers:
        """The functions an entrypoint leads to."""
        first = (entrypoint, AUDITED)
        callers: Callers = {first: None}
        pending = deque([first])
        while pending:
            caller = pending.popleft()
            for at, target in self.body(caller[0]).calls.items():
                if isinstance(target, int) and not self.program.ends(target):
                    callee = (target, trust.runs_for(caller, at))
                    if callee not in callers:
                        callers[callee] = (caller, at)
                        pending.append(callee)
        return callers

    def trust(self, name: str, entrypoint: int) -> Trust:
        crates = self.lists.assumes.get(name)
        if not crates:
            return Trust()
        calls = {at: function for function, _ in self.reach(entrypoint, Trust()) for at in self.body(function).calls}
        lines = source_lines(self.binary, calls.keys() | set(calls.values()))
        # A call without a line of its own is made by the code of its function.
        owners = {at: owner([*lines[at], lines[function][-1]]) for at, function in calls.items()}
        for crate in sorted(crates - set(owners.values())):
            self.complaints.append(f"{name} assumes {crate}, whose code it does not run: take it out of entrypoints.toml")
        return Trust(crates, owners)

    def entrypoints(self) -> dict[str, int]:
        names = ((name, address) for address, function in self.program.functions.items() for name in function.names)
        found = {match[1]: address for name, address in sorted(names) if (match := ENTRYPOINT.fullmatch(name))}
        for name in sorted(self.lists.entrypoints):
            if name not in found:
                lost = "it was removed or optimized away, and nothing of it is audited"
                self.complaints.append(f"{name} is not in the program: {lost}")
        for name in sorted(found.keys() - set(self.lists.entrypoints)):
            self.complaints.append(f"{name} is not in entrypoints.toml: nothing would tell when it goes missing")
        for name in sorted(self.lists.assumes.keys() - set(self.lists.entrypoints)):
            self.complaints.append(f"{name} assumes crates in entrypoints.toml but is not listed there")
        return found

    def run(self) -> bool:
        """Audits every entrypoint; true when nothing is wrong."""
        through_pointers: dict[tuple[str, str], set[int]] = {listed: set() for listed in self.lists.indirect}
        for name, entrypoint in self.entrypoints().items():
            trust = self.trust(name, entrypoint)
            callers = self.reach(entrypoint, trust)
            self.reached[name] = len({function for function, _ in callers})
            for visit in callers:
                function, runs_for = visit
                body = self.body(function)
                for at, target in body.calls.items():
                    if self.program.is_panic(target) and trust.runs_for(visit, at) == AUDITED:
                        self.find(name, callers, visit, at, self.program.names(target)[0])
                listed = through_pointers.keys() & {(alias, runs_for) for alias in self.program.names(function)}
                for entry in listed:
                    through_pointers[entry].update(body.unresolved)
                for at in body.unresolved if not listed else ():
                    self.find(name, callers, visit, at, POINTER)
        for listed, calls in sorted(through_pointers.items()):
            self.compare(listed, calls)
        return not self.findings and not self.complaints

    def compare(self, listed: tuple[str, str], calls: set[int]) -> None:
        """Holds the calls a function makes through a pointer to how many there were when their reason was given."""
        function, expected = listed[0], self.lists.indirect[listed]
        if not calls:
            self.complaints.append(f"{function} makes no call through a pointer that is reached: take it out of indirect.toml")
        elif len(calls) != expected:
            places = self.places(source_lines(self.binary, calls).values())
            self.complaints.append(
                f"{function} makes {len(calls)} call{'s' if len(calls) > 1 else ''} through a pointer, and its reason in"
                f" indirect.toml is for {expected}: see where they can lead, then correct both\n    called at {places}"
            )

    def find(self, name: str, callers: Callers, visit: Visit, at: int, callee: str) -> None:
        finding = self.findings.get((visit, callee))
        if finding is None:
            path: list[tuple[Visit, int | None]] = []
            link: Visit | None = visit
            while link is not None:
                caller, place_of_call = callers[link] or (None, None)
                path.append((link, place_of_call))
                link = caller
            finding = self.findings[visit, callee] = Finding(path[::-1], callee)
        finding.places.add(at)
        if name not in finding.entrypoints:
            finding.entrypoints.append(name)

    @staticmethod
    def places(calls: Iterable[list[str]]) -> str:
        """Where calls are made, from the source lines of each."""
        made = sorted(set(map(place, calls)))
        more = f" and {len(made) - MAX_PLACES} more places" if len(made) > MAX_PLACES else ""
        return f"{', '.join(made[:MAX_PLACES])}{more}"

    def report(self) -> str:
        """What is wrong, for the user: for each call that must not be there, the calls that lead to it and where each is made."""
        found = self.findings.values()
        calls = {at for finding in found for at in [*finding.places, *(at for _, at in finding.path if at is not None)]}
        lines = source_lines(self.binary, calls) if calls else {}
        texts = list(self.complaints)
        for finding in found:
            names = [finding.entrypoints[0], *(self.program.names(function)[0] for (function, _), _ in finding.path[1:])]
            text = [" -> ".join([*names, finding.callee])]
            text += [f"{name}: called at {place(lines[at])}" for name, (_, at) in zip(names[1:], finding.path[1:])]
            text.append(f"{finding.callee}: called at {self.places(lines[at] for at in finding.places)}")
            if others := finding.entrypoints[1:]:
                text.append(f"also reached from {', '.join(others)}")
            if finding.callee == POINTER:
                function, runs_for = finding.path[-1][0]
                text.append("if nothing that can be called there panics, say why in indirect.toml:")
                text.append(f'[{runs_for}."{self.program.names(function)[0]}"]')
                text += [f"calls = {len(finding.places)}", 'reason = "..."']
            texts.append("\n    ".join(text))
        return "\n".join(texts)


def build() -> Path:
    """Compiles tools/panic_audit and says where the program is."""
    flags = json.dumps(list(RUSTFLAGS), separators=(",", ":"))
    command = [
        "cargo",
        "build",
        "--locked",
        "--profile",
        "audit",
        "--manifest-path",
        str(PROGRAM / "Cargo.toml"),
        "--config",
        f"target.'cfg(all())'.rustflags={flags}",
    ]
    environment = {
        name: value
        for name, value in os.environ.items()
        if name not in ("CARGO_ENCODED_RUSTFLAGS", "RUSTFLAGS")
    }
    result = subprocess.run(
        [*command, "--message-format", "json-render-diagnostics"],
        stdout=subprocess.PIPE,
        text=True,
        env=environment,
    )
    if result.returncode:
        raise Failure("tools/panic_audit does not build")
    for message in map(json.loads, result.stdout.splitlines()):
        if message.get("executable") and message["target"]["name"] == "panic_audit":
            return Path(message["executable"])
    raise Failure("cargo built no program from tools/panic_audit")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binary", type=Path, help="audit this program instead of building tools/panic_audit")
    parser.add_argument("--lists", type=Path, default=PROGRAM, help="where entrypoints.toml and indirect.toml are")
    arguments = parser.parse_args()
    try:
        audit = Audit(arguments.binary or build(), load_lists(arguments.lists))
        if not audit.run():
            print(f"panic audit: FAILED\n{audit.report()}", file=sys.stderr)
            return 1
    except Failure as failure:
        print(f"panic audit: FAILED\n{failure}", file=sys.stderr)
        return 1
    for name, count in audit.reached.items():
        assumed = audit.lists.assumes.get(name)
        given = f", {', '.join(sorted(assumed))} assumed" if assumed else ""
        print(f"{name}: no panic in {count} function{'s' if count > 1 else ''}{given}")
    print(f"panic audit: no panic within reach of {len(audit.reached)} entrypoints")
    return 0


if __name__ == "__main__":
    sys.exit(main())

"""Tests of `tools/panic_audit.py`: on small programs compiled here, on hand-written machine code, and of the audit's build."""

from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import textwrap
import tomllib
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import panic_audit

ROOT = Path(__file__).resolve().parents[1]

CHECKSUM = """
#[inline(never)]
fn weigh(sum: u32, byte: u8) -> u32 {
    INJECTED
    sum.rotate_left(5) ^ u32::from(byte)
}

#[inline(never)]
pub fn audit_checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |sum, byte| weigh(sum, *byte))
}
"""
# Allocates, counts a reference and has a `match` the compiler would make a table for: none of it is a panic.
SHARE = """
#[inline(never)]
pub fn audit_share(kind: u8, bytes: &std::sync::Arc<Vec<u8>>) -> Result<Vec<u8>, std::sync::Arc<Vec<u8>>> {
    match kind {
        0 => Ok(bytes.to_vec()),
        1 => Ok(vec![kind]),
        2 => Ok(Vec::with_capacity(bytes.len())),
        3 => Ok(bytes.iter().rev().copied().collect()),
        4 => Ok(bytes.iter().map(|byte| byte ^ 0x55).collect()),
        _ => Err(std::sync::Arc::clone(bytes)),
    }
}
"""
POINTER = """
#[inline(never)]
pub fn audit_apply(change: fn(u32) -> u32, value: u32) -> u32 {
    change(value).rotate_left(3)
}
"""
TWO_POINTERS = """
#[inline(never)]
pub fn audit_apply_both(first: fn(u32) -> u32, second: fn(u32) -> u32, value: u32) -> u32 {
    second(first(value)).rotate_left(3)
}
"""
TRAP = """
#[inline(never)]
pub fn audit_stop(value: u32) -> u32 {
    if value == 7 {
        unsafe { std::arch::asm!("ud2", options(noreturn)) }
    }
    value.rotate_left(3)
}
"""
# `helper` lies where cargo unpacks the crates of crates.io.
ASSUMED = """
#[path = "registry/src/index/helper-1.2.3/src/lib.rs"]
mod helper;

#[inline(never)]
pub fn audit_help(bytes: &[u8]) -> u8 {
    helper::first(bytes, OWN)
}
"""
HELPER = """
#[inline(never)]
pub fn first(bytes: &[u8], then: impl Fn(u8) -> u8) -> u8 {
    then(bytes[0])
}

#[inline(never)]
pub fn first_of_most(bytes: &[u8], then: impl Fn(u8) -> u8) -> u8 {
    first(&bytes[bytes.len() / 2..], then).rotate_left(1)
}

#[inline(never)]
pub fn first_kept<T>(bytes: &[u8], kept: T) -> u8 {
    let first = bytes[0];
    drop(kept);
    first
}

#[inline(never)]
pub fn first_through_pointer(bytes: &[u8], then: &dyn Fn(u8) -> u8) -> u8 {
    first(bytes, |byte| then(byte))
}
"""
# Code of ours that panics, in functions of its own, and the ways an assumed crate comes to run it.
CALLBACKS = """
#[path = "registry/src/index/helper-1.2.3/src/lib.rs"]
mod helper;

#[inline(never)]
fn pick(byte: u8) -> u8 {
    [1, 2, 3][usize::from(byte)]
}

pub struct Held(u8);

impl Drop for Held {
    #[inline(never)]
    fn drop(&mut self) {
        std::hint::black_box([1, 2, 3][usize::from(self.0)]);
    }
}

#[inline(never)]
pub fn audit_called(bytes: &[u8]) -> u8 {
    helper::first(bytes, pick)
}

#[inline(never)]
pub fn audit_called_by_its_callee(bytes: &[u8]) -> u8 {
    helper::first_of_most(bytes, pick)
}

#[inline(never)]
pub fn audit_dropped(bytes: &[u8], held: Held) -> u8 {
    helper::first_kept(bytes, held)
}

#[inline(never)]
pub fn audit_dropped_by_std(bytes: &[u8], held: std::sync::Arc<Held>) -> u8 {
    helper::first_kept(bytes, held)
}
"""
CALLED_THROUGH_POINTER = """
#[path = "registry/src/index/helper-1.2.3/src/lib.rs"]
mod helper;

#[inline(never)]
pub fn audit_called_through_pointer(bytes: &[u8], then: &dyn Fn(u8) -> u8) -> u8 {
    helper::first_through_pointer(bytes, then)
}
"""

PROGRAMS = {
    "clean": (CHECKSUM.replace("INJECTED", "") + SHARE, ["audit_checksum", "audit_share"]),
    "panicking": (
        CHECKSUM.replace("INJECTED", "std::hint::black_box(false).then(|| panic!());") + SHARE,
        ["audit_checksum", "audit_share"],
    ),
    "pointer": (POINTER, ["audit_apply"]),
    "two_pointers": (TWO_POINTERS, ["audit_apply_both"]),
    "trap": (TRAP, ["audit_stop"]),
    "assumed": (ASSUMED.replace("OWN", "|byte| byte ^ 1"), ["audit_help"]),
    "assumed_but_ours": (ASSUMED.replace("OWN", "|byte| [1, 2, 3][usize::from(byte)]"), ["audit_help"]),
    "callbacks": (
        CALLBACKS,
        ["audit_called", "audit_called_by_its_callee", "audit_dropped", "audit_dropped_by_std"],
    ),
    "called_through_pointer": (CALLED_THROUGH_POINTER, ["audit_called_through_pointer"]),
}


def compile_program(directory: Path, name: str) -> Path:
    """Compiles one of PROGRAMS as the audit's own is compiled; each entrypoint escapes, so that it is compiled for any caller."""
    code, entrypoints = PROGRAMS[name]
    folder = directory / name
    helper = folder / "registry/src/index/helper-1.2.3/src/lib.rs"
    helper.parent.mkdir(parents=True)
    helper.write_text(HELPER, encoding="utf-8")
    escapes = "\n".join(f"    std::hint::black_box({entrypoint} as *const ());" for entrypoint in entrypoints)
    (folder / "main.rs").write_text(f"{code}\nfn main() {{\n{escapes}\n}}\n", encoding="utf-8")
    options = ["-Copt-level=3", "-Clto=fat", "-Ccodegen-units=1", "-Cdebuginfo=line-tables-only", *panic_audit.RUSTFLAGS]
    subprocess.run(
        ["rustc", "--edition=2024", "--crate-name=scratch", *options, "-o", "scratch", "main.rs"],
        cwd=folder,
        check=True,
    )
    return folder / "scratch"


class CompiledProgramTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
        target.mkdir(parents=True, exist_ok=True)
        scratch = tempfile.TemporaryDirectory(prefix="panic-audit-", dir=target)
        cls.addClassCleanup(scratch.cleanup)
        cls.directory = Path(scratch.name)
        with ThreadPoolExecutor() as pool:
            built = pool.map(lambda name: compile_program(cls.directory, name), PROGRAMS)
            cls.programs = dict(zip(PROGRAMS, built))

    def audit(self, program: str, entrypoints: list[str] | None = None, assumes: str = "", indirect: str = ""):
        """Runs the tool as a user does; returns its exit code and all it printed."""
        with tempfile.TemporaryDirectory(dir=self.directory) as lists:
            names = PROGRAMS[program][1] if entrypoints is None else entrypoints
            (Path(lists) / "entrypoints.toml").write_text(f"entrypoints = {names}\n{textwrap.dedent(assumes)}", encoding="utf-8")
            (Path(lists) / "indirect.toml").write_text(textwrap.dedent(indirect), encoding="utf-8")
            command = [sys.executable, ROOT / "tools/panic_audit.py", "--binary", self.programs[program], "--lists", lists]
            result = subprocess.run(command, capture_output=True, text=True)
        return result.returncode, result.stdout + result.stderr

    def test_a_program_without_a_reachable_panic_passes(self):
        code, output = self.audit("clean")
        self.assertEqual(code, 0, output)
        self.assertIn("no panic within reach of 2 entrypoints", output)

    def test_an_injected_panic_fails_with_the_calls_and_the_lines_that_lead_to_it(self):
        code, output = self.audit("panicking")
        self.assertEqual(code, 1, output)
        self.assertRegex(output, r"audit_checksum -> scratch::weigh -> core::panicking::panic(?:_default_msg)?\n")
        self.assertRegex(output, r"\n    scratch::weigh: called at \S+/panicking/main\.rs:10\n")
        self.assertRegex(output, r"\n    core::panicking::panic(?:_default_msg)?: called at \S+/panicking/main\.rs:4\n")
        self.assertNotIn("audit_share", output)

    def listed(self, function: str, calls: int = 1, reason: str = "The caller gives a function that adds.") -> str:
        return f'[audited."{function}"]\ncalls = {calls}\nreason = "{reason}"\n'

    def test_a_call_through_a_pointer_fails_until_it_is_listed_with_a_reason(self):
        code, output = self.audit("pointer")
        self.assertEqual(code, 1, output)
        self.assertIn("audit_apply -> (a call through a pointer)\n", output)

        code, output = self.audit("pointer", indirect=self.listed("scratch::audit_apply"))
        self.assertEqual(code, 0, output)

        code, output = self.audit("pointer", indirect=self.listed("scratch::audit_apply", reason=" "))
        self.assertEqual(code, 1, output)
        self.assertIn("no reason is given for scratch::audit_apply", output)

    def test_a_listed_function_that_makes_another_number_of_calls_through_a_pointer_fails(self):
        for program, function, listed, made in (
            ("two_pointers", "scratch::audit_apply_both", 1, "2 calls"),
            ("two_pointers", "scratch::audit_apply_both", 3, "2 calls"),
            ("pointer", "scratch::audit_apply", 2, "1 call"),
        ):
            with self.subTest(function=function, listed=listed):
                code, output = self.audit(program, indirect=self.listed(function, listed))
                self.assertEqual(code, 1, output)
                told = f"{function} makes {made} through a pointer, and its reason in indirect.toml is for {listed}:"
                self.assertIn(told, output)
                self.assertRegex(output, rf"\n    called at \S+/{program}/main\.rs:4\n")
        code, output = self.audit("two_pointers", indirect=self.listed("scratch::audit_apply_both", 2))
        self.assertEqual(code, 0, output)

    def test_a_listed_function_that_calls_through_no_pointer_fails(self):
        code, output = self.audit("clean", indirect=self.listed("scratch::weigh", reason="It did once."))
        self.assertEqual(code, 1, output)
        self.assertIn("scratch::weigh makes no call through a pointer that is reached", output)

    def test_what_the_report_tells_to_list_is_let_pass_for_whom_the_function_ran_and_for_nobody_else(self):
        assume = "[assumes.audit_called_through_pointer]\ncrates = ['helper']\nreason = 'It is trusted.'\n"
        for program, assumes, table, other in (
            ("two_pointers", "", "audited", "assumed"),
            ("called_through_pointer", assume, "assumed", "audited"),
        ):
            with self.subTest(program=program):
                _, output = self.audit(program, assumes=assumes)
                entry = textwrap.dedent(re.search(r"say why in indirect\.toml:\n((?: {4}.*\n)+)", output)[1])
                self.assertTrue(entry.startswith(f"[{table}."), output)
                code, output = self.audit(program, assumes=assumes, indirect=entry)
                self.assertEqual(code, 0, output)
                code, output = self.audit(program, assumes=assumes, indirect=entry.replace(f"[{table}.", f"[{other}."))
                self.assertEqual(code, 1, output)
                self.assertIn("-> (a call through a pointer)\n", output)

    def test_an_expected_entrypoint_that_is_not_in_the_program_fails(self):
        code, output = self.audit("clean", ["audit_checksum", "audit_decode", "audit_share"])
        self.assertEqual(code, 1, output)
        self.assertIn("audit_decode is not in the program", output)

    def test_an_entrypoint_that_nothing_expects_fails(self):
        code, output = self.audit("clean", ["audit_checksum"])
        self.assertEqual(code, 1, output)
        self.assertIn("audit_share is not in entrypoints.toml", output)

    def test_an_instruction_that_kills_the_process_fails(self):
        code, output = self.audit("trap")
        self.assertEqual(code, 1, output)
        self.assertIn("audit_stop -> ud2\n", output)

    def test_an_assumed_crate_may_panic_and_one_that_does_not_run_fails(self):
        assume = "[assumes.audit_help]\ncrates = {}\nreason = 'It is trusted.'\n"
        code, output = self.audit("assumed")
        self.assertEqual(code, 1, output)
        self.assertRegex(output, r"audit_help -> scratch::helper::first::<\S+> -> core::panicking::panic_bounds_check\n")
        self.assertIn("called at helper-1.2.3/src/lib.rs:4", output)

        code, output = self.audit("assumed", assumes=assume.format(["helper"]))
        self.assertEqual(code, 0, output)
        self.assertIn("audit_help: no panic in 2 functions, helper assumed\n", output)

        code, output = self.audit("assumed", assumes=assume.format(["helper", "tokio"]))
        self.assertEqual(code, 1, output)
        self.assertIn("audit_help assumes tokio, whose code it does not run", output)

    def test_our_own_code_run_by_an_assumed_crate_is_followed(self):
        assume = "[assumes.audit_help]\ncrates = ['helper']\nreason = 'It is trusted.'\n"
        code, output = self.audit("assumed_but_ours", assumes=assume)
        self.assertEqual(code, 1, output)
        self.assertIn("-> core::panicking::panic_bounds_check\n", output)
        self.assertRegex(output, r"called at \S+/assumed_but_ours/main\.rs:7\n")

    def test_our_own_function_called_by_an_assumed_crate_is_followed_however_it_comes_to_run_it(self):
        assume = "[assumes.{}]\ncrates = ['helper']\nreason = 'It is trusted.'\n"
        code, output = self.audit("callbacks", assumes="".join(map(assume.format, PROGRAMS["callbacks"][1])))
        self.assertEqual(code, 1, output)
        for path, other in (
            ("audit_called -> scratch::helper::first::<scratch::pick> -> scratch::pick", "audit_called_by_its_callee"),
            (
                "audit_dropped -> scratch::helper::first_kept::<scratch::Held> -> <scratch::Held as core::ops::drop::Drop>::drop",
                "audit_dropped_by_std",
            ),
        ):
            with self.subTest(path=path):
                panic = rf"{re.escape(path)} -> core::panicking::panic_bounds_check\n"
                self.assertRegex(output, rf"{panic}(?: {{4}}.*\n)+    also reached from {other}\n")
        self.assertNotRegex(output, r"panic_bounds_check: called at helper")  # the crate's own


class MachineCodeTests(unittest.TestCase):
    """What a function calls, from its disassembly."""

    TABLES = [
        "0000000000009000 R_X86_64_GLOB_DAT  free@GLIBC_2.2.5",
        "0000000000002000 l     F .text\t0000000000000010              core::panicking::panic",
        "0000000000003000 l     F .text\t0000000000000010              scratch::other",
    ]
    OTHERS = """
        0000000000002000 <core::panicking::panic>:
            2000:	ud2
        0000000000003000 <scratch::other>:
            3000:	ret
        0000000000004000 <std::panicking::take_hook>:
            4000:	ret
        0000000000005000 <std::panicking::set_hook>:
            5000:	jmp    3000 <scratch::other>
    """

    def body(self, code: str) -> panic_audit.Body:
        rows = [*textwrap.dedent(code).splitlines(), *textwrap.dedent(self.OTHERS).splitlines()]
        program = panic_audit.parse(self.TABLES, rows)
        return panic_audit.walk(program, program.functions[0x1000])

    def test_a_call_through_a_register_is_told_from_what_was_loaded_into_it(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	mov    0x7ff9(%rip),%rbx        # 9000 <free@GLIBC_2.2.5>
                1007:	lea    0x1ff2(%rip),%r12        # 3000 <scratch::other>
                100e:	call   *%rbx
                1010:	call   *%r12
                1013:	jmp    *0x7fe7(%rip)        # 9000 <free@GLIBC_2.2.5>
        """)
        self.assertEqual(body, panic_audit.Body({0x100E: "free", 0x1010: 0x3000, 0x1013: "free"}))

    def test_a_register_a_call_may_change_is_not_trusted_after_it(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	mov    0x7ff9(%rip),%rax        # 9000 <free@GLIBC_2.2.5>
                1007:	call   3000 <scratch::other>
                100c:	call   *%rax
                100e:	ret
        """)
        self.assertEqual(body, panic_audit.Body({0x1007: 0x3000}, [0x100C]))

    def test_a_register_that_was_overwritten_or_set_on_one_way_only_is_not_trusted(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	mov    0x7ff9(%rip),%rbx        # 9000 <free@GLIBC_2.2.5>
                1007:	mov    0x7ff2(%rip),%r12        # 9000 <free@GLIBC_2.2.5>
                100e:	test   %edi,%edi
                1010:	je     1015 <scratch::audit+0x15>
                1012:	mov    %rsi,%rbx
                1015:	call   *%rbx
                1017:	xchg   %r12,%rdi
                101a:	call   *%r12
                101d:	ret
        """)
        self.assertEqual(body, panic_audit.Body({}, [0x1015, 0x101A]))

    def test_an_instruction_the_audit_does_not_know_may_have_changed_every_register(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	mov    0x7ff9(%rip),%rbx        # 9000 <free@GLIBC_2.2.5>
                1007:	cpuid
                1009:	call   *%rbx
                100b:	ret
        """)
        self.assertEqual(body, panic_audit.Body({}, [0x1009]))

    def test_an_exchange_changes_the_registers_it_names_and_the_accumulator(self):
        for exchange, unresolved in (
            ("lock cmpxchg %ecx,(%rdi)", [0x1012]),
            ("lock xadd %rcx,(%rdi)", [0x1012]),
            ("xchg   %rbx,(%rdi)", [0x1012, 0x1014]),
        ):
            with self.subTest(exchange=exchange):
                body = self.body(f"""
                    0000000000001000 <scratch::audit>:
                        1000:	mov    0x7ff9(%rip),%rbx        # 9000 <free@GLIBC_2.2.5>
                        1007:	mov    0x7ff2(%rip),%rax        # 9000 <free@GLIBC_2.2.5>
                        100e:	{exchange}
                        1012:	call   *%rax
                        1014:	call   *%rbx
                        1016:	ret
                """)
                self.assertEqual(body.unresolved, unresolved)

    def test_code_that_only_an_unwinding_panic_enters_is_not_followed(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	call   3000 <scratch::other>
                1005:	ret
                1006:	mov    %rax,%rbx
                1009:	call   2000 <core::panicking::panic>
        """)
        self.assertEqual(body, panic_audit.Body({0x1000: 0x3000}))

    def test_nothing_is_followed_past_a_call_that_does_not_return(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	call   2000 <core::panicking::panic>
                1005:	call   3000 <scratch::other>
                100a:	ret
        """)
        self.assertEqual(body, panic_audit.Body({0x1000: 0x2000}))

    def test_code_after_a_function_that_is_named_like_a_panic_but_returns_is_followed(self):
        for hook in (0x4000, 0x5000):  # by a return, and by a jump to a function that does
            with self.subTest(hook=hex(hook)):
                body = self.body(f"""
            0000000000001000 <scratch::audit>:
                1000:	call   {hook:x} <std::panicking::hook>
                1005:	call   3000 <scratch::other>
                100a:	retq
                """)
                self.assertEqual(body, panic_audit.Body({0x1000: hook, 0x1005: 0x3000}))

    def test_padding_behind_a_call_that_ends_a_function_is_no_trap_and_a_breakpoint_in_its_midst_is(self):
        code = """
            0000000000001000 <scratch::audit>:
                1000:	call   3000 <scratch::other>
                1005:	int3
                1006:	{}
        """
        self.assertEqual(self.body(code.format("int3")), panic_audit.Body({0x1000: 0x3000}))
        self.assertEqual(self.body(code.format("ret")), panic_audit.Body({0x1005: "int3"}))

    def test_what_is_called_only_on_the_way_to_a_panic_is_part_of_the_panic(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	test   %edi,%edi
                1002:	je     100a <scratch::audit+0xa>
                1004:	call   3000 <scratch::other>
                1009:	ret
                100a:	call   3000 <scratch::other>
                100f:	call   *0x18(%rax)
                1012:	call   2000 <core::panicking::panic>
        """)
        self.assertEqual(body, panic_audit.Body({0x1004: 0x3000, 0x1012: 0x2000}))

    def test_a_loop_that_may_run_on_before_a_panic_is_followed(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	call   3000 <scratch::other>
                1005:	call   *0x18(%rbx)
                1008:	test   %eax,%eax
                100a:	jne    1000 <scratch::audit>
                100c:	call   2000 <core::panicking::panic>
        """)
        self.assertEqual(body, panic_audit.Body({0x1000: 0x3000, 0x100C: 0x2000}, [0x1005]))

    def test_every_instruction_that_kills_the_process_is_a_call(self):
        for text in ("ud0    %eax,%ecx", "ud1    0x4(%eax),%eax", "ud2", "int3", "hlt"):
            with self.subTest(text=text):
                body = self.body(f"""
            0000000000001000 <scratch::audit>:
                1000:	{text}
                """)
                self.assertEqual(body, panic_audit.Body({0x1000: text.split()[0]}))

    def branch(self, before: str, jump: str) -> panic_audit.Body:
        """A branch between a return and a trap: `jump` goes to the one that is named first."""
        condition, first = jump.split()
        second = {"ret": "ud2", "ud2": "ret"}[first]
        return self.body(f"""
            0000000000001000 <scratch::audit>:
                1000:	{before}
                1008:	{condition}    1010 <scratch::audit+0x10>
                100a:	{second}
                1010:	{first}
        """)

    def test_a_trap_is_called_by_the_branch_that_leads_to_it_whichever_way_that_goes(self):
        for jump in ("jle ud2", "jg ret"):
            with self.subTest(jump=jump):
                self.assertEqual(self.branch("test   %rdi,%rdi", jump), panic_audit.Body({0x1008: "ud2"}))

    def test_the_trap_at_the_overflow_of_a_reference_count_is_no_call(self):
        for jump in ("jle ud2", "jg ret"):
            for between in ("", "\n                1004:	mov    %rdi,%rax"):
                with self.subTest(jump=jump, between=between):
                    self.assertEqual(self.branch(f"lock incq 0x8(%rdi){between}", jump), panic_audit.Body())

    def test_a_trap_that_only_resembles_that_of_a_reference_count_is_a_call(self):
        for before, jump in (
            ("lock incq (%rdi)", "jg ud2"),  # at every count but an overflow
            ("lock incq (%rdi)", "je ud2"),
            ("lock incl (%rdi)", "jle ud2"),  # a count that a peer may get to overflow
            ("incq   (%rdi)", "jle ud2"),  # a number of ours, which may be below zero
            ("lock incq (%rdi)\n                1004:	dec    %esi", "jle ud2"),  # the flags are another number's
        ):
            with self.subTest(before=before, jump=jump):
                self.assertEqual(self.branch(before, jump), panic_audit.Body({0x1008: "ud2"}))

    def test_a_trap_that_no_branch_leads_to_is_called_where_it_is(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	mov    %rdi,(%rsi)
                1003:	ud2
        """)
        self.assertEqual(body, panic_audit.Body({0x1003: "ud2"}))

    def test_a_jump_through_a_table_may_lead_to_any_code_of_the_function(self):
        body = self.body("""
            0000000000001000 <scratch::audit>:
                1000:	jmp    *%rax
                1002:	call   3000 <scratch::other>
                1007:	ret
                1008:	int3
        """)
        self.assertEqual(body, panic_audit.Body({0x1002: 0x3000}, [0x1000]))

    def test_code_the_audit_cannot_read_is_refused(self):
        for text, reason in (
            ("jmp    3005 <scratch::other+0x5>", "leads into the middle of a function"),
            ("call   0x9999", "leads into the middle of a function"),
            ("loop   1000 <scratch::audit>", "does not know where `loop`"),
            ("syscall", "does not know where `syscall`"),
            ("sysenter", "does not know where `sysenter`"),
            ("int    $0x80", "does not know where `int`"),
            ("nop", "runs on past its end"),
        ):
            with self.subTest(text=text), self.assertRaisesRegex(panic_audit.Failure, reason):
                self.body(f"""
            0000000000001000 <scratch::audit>:
                1000:	{text}
                """)


class NameTests(unittest.TestCase):
    PROGRAM = panic_audit.Program({}, {})

    def test_a_function_that_panics_or_ends_the_process_is_known_by_its_name(self):
        for name in (
            "core::panicking::panic_fmt",
            "core::panicking::panic_const::panic_const_add_overflow",
            "std::panicking::panic_with_hook",
            "core::option::unwrap_failed",
            "core::option::expect_failed",
            "core::result::unwrap_failed",
            "core::cell::panic_already_mutably_borrowed",
            "core::slice::index::slice_index_fail",
            "core::slice::copy_from_slice_impl::len_mismatch_fail",
            "core::slice::sort::shared::smallsort::panic_on_ord_violation",
            "core::str::slice_error_fail_rt",
            "alloc::sync::panic_arc_overflow",
            "std::sys::thread_local::key::unix::fail",
            "std::process::abort",
            "std::process::exit",
            "std::sys::pal::unix::abort_internal",
            "__rustc::rust_begin_unwind",
            "__rustc::rust_panic",
            "_Unwind_RaiseException",
            "_Unwind_ForcedUnwind",
            *("abort", "exit", "_exit", "_Exit", "quick_exit", "__assert_fail", "__stack_chk_fail"),
        ):
            with self.subTest(name=name):
                self.assertTrue(self.PROGRAM.is_panic(name))
                self.assertFalse(self.PROGRAM.returns(name))

    def test_a_signal_is_as_bad_as_a_panic_but_code_may_run_on_after_it(self):
        for name in ("raise", "kill", "tgkill"):
            with self.subTest(name=name):
                self.assertTrue(self.PROGRAM.is_panic(name))
                self.assertTrue(self.PROGRAM.returns(name))

    def test_a_function_that_only_has_to_do_with_panics_is_not_taken_for_one(self):
        for name in (
            "std::panicking::panic_count::is_zero_slow_path",
            "std::panicking::catch_unwind::cleanup",
            "std::thread::panicking",
            "scratch::abort",
            "scratch::panic_later",
            *("free", "syscall", "atexit"),
        ):
            with self.subTest(name=name):
                self.assertFalse(self.PROGRAM.is_panic(name))
                self.assertTrue(self.PROGRAM.returns(name))


STD_LINE = "/rustc/20ddd017/library/core/src/option.rs:971"
TOKIO_LINE = "/home/user/.cargo/registry/src/index.crates.io-1949cf8c/tokio-1.53.3/src/sync/mpsc/chan.rs:479"
OUR_LINE = f"{ROOT}/crates/dotaoss_wire/src/client.rs:160"


class SourceLineTests(unittest.TestCase):
    def test_a_call_is_placed_at_and_owned_by_the_code_that_std_was_inlined_into(self):
        for lines, place, owner in (
            ([STD_LINE, TOKIO_LINE, OUR_LINE], "tokio-1.53.3/src/sync/mpsc/chan.rs:479", "tokio"),
            ([STD_LINE, OUR_LINE, TOKIO_LINE], "crates/dotaoss_wire/src/client.rs:160", panic_audit.OURS),
            ([STD_LINE], "library/core/src/option.rs:971", None),
            (["??:0", OUR_LINE], "crates/dotaoss_wire/src/client.rs:160", panic_audit.OURS),
            (["??:0"], "??:0", None),
        ):
            with self.subTest(lines=lines):
                self.assertEqual((panic_audit.place(lines), panic_audit.owner(lines)), (place, owner))

    def test_code_of_ours_is_not_taken_for_std_or_a_crate_by_the_folders_it_is_in(self):
        for folder in ("/home/user/library/std/src", "/srv/rustc/20ddd017/library/core/src", "/home/user/tokio-1.53.3/src"):
            with self.subTest(folder=folder):
                self.assertEqual(panic_audit.owner([f"{folder}/lib.rs:1"]), panic_audit.OURS)


class TrustTests(unittest.TestCase):
    """What is found in a program whose entrypoint assumes tokio, with functions as (the source line of its code, its calls)."""

    PANIC = "core::panicking::panic"

    def found(self, functions: dict[str, tuple[str, list[str]]], without_lines: str = "") -> list[str]:
        """The panics found, by the functions that lead to each. The calls `without_lines` makes have none."""
        addresses = {name: 0x1000 * place for place, name in enumerate([*functions, self.PANIC], 1)}
        rows = [f"{addresses[self.PANIC]:016x} <{self.PANIC}>:", f"    {addresses[self.PANIC]:x}:	ud2"]
        lines: dict[int, list[str]] = {}
        for name, (line, callees) in functions.items():
            at = addresses[name]
            rows.append(f"{at:016x} <{name}>:")
            for callee in callees:  # each call may be passed over
                rows += [f"    {at:x}:	je     {at + 8:x}", f"    {at + 2:x}:	call   {addresses[callee]:x} <{callee}>"]
                rows.append(f"    {at + 7:x}:	nop")
                lines |= {at: [line], at + 2: ["??:0"] if name == without_lines else [line]}
                at += 8
            rows.append(f"    {at:x}:	ret")
            lines[at] = [line]
        lists = panic_audit.Lists(["audit_receive"], {"audit_receive": {"tokio"}}, {})
        with (
            mock.patch.object(panic_audit, "disassemble", lambda _: panic_audit.parse([], rows)),
            mock.patch.object(panic_audit, "source_lines", lambda _, calls: {at: lines[at] for at in calls}),
        ):
            audit = panic_audit.Audit(Path("program"), lists)
            audit.run()
        self.assertEqual(audit.complaints, [])
        names = audit.program.functions
        return [" -> ".join(names[function].name for (function, _), _ in finding.path) for finding in audit.findings.values()]

    def test_a_panic_of_std_is_as_much_given_as_the_code_it_runs_for(self):
        functions = {
            "audit_receive": (OUR_LINE, ["tokio::send"]),
            "tokio::send": (TOKIO_LINE, ["core::fill", self.PANIC]),
            "core::fill": (STD_LINE, [self.PANIC]),
        }
        self.assertEqual(self.found(functions), [])
        functions["audit_receive"] = (OUR_LINE, ["tokio::send", "core::fill"])
        self.assertEqual(self.found(functions), ["audit_receive -> core::fill"])

    def test_what_std_runs_of_ours_for_an_assumed_crate_is_audited(self):
        functions = {
            "audit_receive": (OUR_LINE, ["tokio::send"]),
            "tokio::send": (TOKIO_LINE, ["core::ptr::drop_glue"]),
            "core::ptr::drop_glue": (STD_LINE, ["ours::drop", self.PANIC]),
            "ours::drop": (OUR_LINE, [self.PANIC]),
        }
        path = "audit_receive -> tokio::send -> core::ptr::drop_glue -> ours::drop"
        self.assertEqual(self.found(functions), [path])
        self.assertEqual(self.found(functions, without_lines="ours::drop"), [path])
        self.assertEqual(self.found(functions, without_lines="core::ptr::drop_glue"), [path])

    def test_a_crate_that_an_assumed_one_uses_is_audited(self):
        functions = {
            "audit_receive": (OUR_LINE, ["tokio::send"]),
            "tokio::send": (TOKIO_LINE, ["slab::insert"]),
            "slab::insert": (TOKIO_LINE.replace("tokio-1.53.3", "slab-0.4.11"), [self.PANIC]),
        }
        self.assertEqual(self.found(functions), ["audit_receive -> tokio::send -> slab::insert"])


class ListTests(unittest.TestCase):
    def refusal(self, indirect: str) -> str:
        with tempfile.TemporaryDirectory() as lists:
            (Path(lists) / "entrypoints.toml").write_text("entrypoints = []", encoding="utf-8")
            (Path(lists) / "indirect.toml").write_text(indirect, encoding="utf-8")
            with self.assertRaises(panic_audit.Failure) as refused:
                panic_audit.load_lists(Path(lists))
        return str(refused.exception)

    def test_an_entry_that_does_not_tell_how_many_calls_it_is_for_is_refused(self):
        for calls in ("", "calls = 0", "calls = true", 'calls = "2"', "calls = [2]"):
            with self.subTest(calls=calls):
                refusal = self.refusal(f'[audited."scratch::apply"]\n{calls}\nreason = "It adds."\n')
                untold = "indirect.toml does not tell in `calls` how many calls through a pointer scratch::apply makes"
                self.assertEqual(refusal, untold)

    def test_an_entry_that_is_not_in_the_form_the_audit_reads_is_refused(self):
        self.assertIn("cannot be read", self.refusal('"scratch::apply" = "It adds."'))


class BuildTests(unittest.TestCase):
    """The audited program is the product: compiled with a release's options, of the dependencies it ships."""

    def setUp(self):
        self.product = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        self.audit = tomllib.loads((ROOT / "tools/panic_audit/Cargo.toml").read_text(encoding="utf-8"))
        self.product_lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))["package"]
        self.audit_lock = tomllib.loads((ROOT / "tools/panic_audit/Cargo.lock").read_text(encoding="utf-8"))["package"]

    def test_it_is_compiled_with_the_options_of_a_release(self):
        release = self.product["profile"]["release"]
        audit = self.audit["profile"]["audit"]
        self.assertEqual(audit["inherits"], "release")
        # `lto` stays pinned to `"fat"` in the audit profile (strictly stronger than release's
        # `"thin"`) so whole-program panic reachability compiles into one LLVM unit.
        self.assertEqual(audit.get("lto"), "fat")
        options = {
            option: value
            for option, value in release.items()
            if option not in ("package", "build-override", "lto")
        }
        self.assertEqual({option: audit.get(option) for option in options}, options)
        # The product's own crates are dependencies here, which `"*"` applies to unless they are named.
        own = {package["name"] for package in self.audit_lock if "source" not in package} - {"panic_audit"}
        self.assertEqual(own, {"dotaoss_proto", "dotaoss_wire", "dotaoss_delta_stream"})
        checked = {"overflow-checks": release["overflow-checks"]}
        self.assertEqual(audit["package"], release["package"] | dict.fromkeys(own, checked))

    def test_it_is_made_of_the_dependencies_the_product_locks(self):
        shipped = {(package["name"], package["version"], package.get("checksum")) for package in self.product_lock}
        audited = {(package["name"], package["version"], package.get("checksum")) for package in self.audit_lock}
        stale = "tools/panic_audit/Cargo.toml says how its lock is made from the product's"
        self.assertEqual(audited - shipped, {("panic_audit", "0.0.0", None)}, stale)

    def test_its_dependencies_have_the_features_the_server_ships_them_with(self):
        def dependencies(*package: str) -> set[str]:
            options = ["--locked", "--offline", "--edges=normal", "--prefix=none", "--format={p} [{f}]"]
            rows = subprocess.run(["cargo", "tree", *options, *package], cwd=ROOT, check=True, capture_output=True, text=True)
            return {row.removesuffix(" (*)") for row in rows.stdout.splitlines() if " (/" not in row}

        audited = dependencies("--manifest-path=tools/panic_audit/Cargo.toml")
        self.assertTrue(audited)
        # No server unpacks a delta stream: what does ships with those who read one.
        shipped = dependencies("--package=dotaoss_server") | dependencies("--package=dotaoss_delta_stream", "--features=log")
        self.assertEqual(audited - shipped, set())


if __name__ == "__main__":
    unittest.main()

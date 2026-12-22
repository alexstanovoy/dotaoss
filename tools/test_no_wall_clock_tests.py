"""Unit tests for tools/no_wall_clock_tests.py."""

import json
from pathlib import Path
import unittest

import no_wall_clock_tests as scanner

REASON = "Its result holds on any machine because nothing it asserts is a time."


def rust(body: str, file: str = "crates/one/tests/net.rs", **others: str) -> list[scanner.Finding]:
    sources = {Path(file): body} | {Path(f"crates/one/tests/{name}.rs"): text for name, text in others.items()}
    return scanner.RustTests(sources).findings()


def rules(findings: list[scanner.Finding]) -> list[str]:
    return [finding.rule for finding in findings]


def python(body: str) -> list[scanner.Finding]:
    return sorted(scanner.PythonTests(Path("tools/test_x.py"), body).found)


class RustRules(unittest.TestCase):
    def test_a_thread_that_sleeps_is_refused_however_it_is_spelled(self):
        for body in (
            "fn t() { std::thread::sleep(TICK); }",
            "fn t() { thread::sleep(Duration::from_millis(5)); }",
            "use std::thread::{self, sleep};\nfn t() { sleep(TICK); }",
        ):
            self.assertEqual(rules(rust(body)), ["sleep"], body)

    def test_a_tokio_sleep_or_timeout_needs_a_clock_that_stands_still(self):
        self.assertEqual(rules(rust("#[tokio::test]\nasync fn t() { tokio::time::sleep(TICK).await; }")), ["sleep"])
        self.assertEqual(rules(rust("#[tokio::test]\nasync fn t() { tokio::time::timeout(TICK, f()).await; }")), ["tokio-timer"])
        self.assertEqual(rules(rust("use tokio::time::{self, timeout};\nasync fn t() { timeout(TICK, f()).await; }")), ["tokio-timer"])

    def test_a_paused_clock_may_sleep_and_time_out(self):
        for body in (
            "#[tokio::test(start_paused = true)]\nasync fn t() { tokio::time::sleep(TICK).await; }",
            "fn t() { let runtime = Builder::new_current_thread().start_paused(true).build(); runtime.block_on(tokio::time::timeout(TICK, f())); }",
            "async fn t() { tokio::time::pause(); tokio::time::sleep(TICK).await; }",
            "fn paused() -> Runtime { Builder::new().start_paused(true).build() }\nfn t() { paused().block_on(tokio::time::sleep(TICK)); }",
        ):
            self.assertEqual(rust(body), [], body)

    def test_a_clock_paused_in_one_test_does_not_excuse_another(self):
        body = "#[tokio::test(start_paused = true)]\nasync fn a() { f().await; }\n#[tokio::test]\nasync fn b() { tokio::time::sleep(TICK).await; }"
        self.assertEqual([(found.symbol, found.rule) for found in rust(body)], [("b", "sleep")])

    def test_a_wait_is_bounded_by_the_hang_guard_alone(self):
        self.assertEqual(rules(rust("fn t() { rx.recv_timeout(Duration::from_secs(300)); }")), ["bounded-wait"])
        self.assertEqual(rules(rust("fn t() { stream.set_read_timeout(Some(Duration::from_secs(5))); }")), ["bounded-wait"])
        self.assertEqual(rust("fn t() { rx.recv_timeout(dotaoss_dev_features::hang_guard()); }"), [])
        self.assertEqual(rust("fn t() { stream.set_read_timeout(None); }"), [])

    def test_a_constant_is_the_hang_guard_when_its_definition_is(self):
        guard = "pub const IO_GUARD: Duration = dotaoss_dev_features::hang_guard();"
        use = "const WAIT: Duration = crate::common::IO_GUARD;\nfn t() { stream.set_read_timeout(Some(WAIT)); }"
        self.assertEqual(rust(use, common=guard), [])
        self.assertEqual(rules(rust(use, common="pub const IO_GUARD: Duration = Duration::from_secs(300);")), ["bounded-wait"])
        self.assertEqual(rules(rust(use)), ["bounded-wait"], "a definition that is not found is no guard")

    def test_a_name_with_two_meanings_in_a_crate_is_no_guard(self):
        found = rust(
            "fn t() { rx.recv_timeout(WAIT); }",
            a="const WAIT: Duration = hang_guard();",
            b="const WAIT: Duration = Duration::from_millis(1);",
        )
        self.assertEqual(rules(found), ["bounded-wait"])

    def test_an_allocator_counts_for_the_thread_that_is_measured_alone(self):
        allocator = "unsafe impl GlobalAlloc for Counting { unsafe fn alloc(&self, layout: Layout) -> *mut u8 { %s; unsafe { System.alloc(layout) } } }"
        for count in ("self.allocs.fetch_add(1, Ordering::Relaxed)", "PEAK\n.fetch_max(live, Ordering::SeqCst)", "LIVE.store(live, Ordering::SeqCst)"):
            self.assertEqual([(found.symbol, found.rule) for found in rust(allocator % count)], [("alloc", "shared-count")], count)
        self.assertEqual(rust(allocator % "ALLOCATIONS.set(ALLOCATIONS.get() + 1)"), [])
        self.assertEqual(rust("fn t() { SERVED.fetch_add(1, Ordering::Relaxed); }"), [], "other counts are of what the test started")

    def test_a_lua_worker_gets_no_short_deadline_before_it_was_asked(self):
        for body in (
            "fn t() { let native = native_team(requests, replies, worker, Duration::from_millis(33)); }",
            "fn t() { let config = config().with_live_deadline(std::time::Duration::from_millis(33)); }",
        ):
            self.assertEqual(rules(rust(body)), ["live-deadline"], body)
        for body in (
            "fn t() { let native = native_team(requests, replies, worker, HANG_GUARD); }",
            "fn t() { let config = config().with_live_deadline(Duration::ZERO); }",
            "fn t() { native.after_send = Some(Box::new(|timeout| *timeout = Duration::from_millis(33))); }",
        ):
            self.assertEqual(rust(body), [], body)

    def test_time_is_neither_read_nor_compared(self):
        body = "fn t() { let began = Instant::now(); work(); assert!(began.elapsed() < LIMIT); }"
        self.assertEqual(rules(rust(body)), ["clock-read", "elapsed"])

    def test_a_deadline_of_one_hang_guard_may_be_polled(self):
        body = "const GUARD: Duration = hang_guard();\nfn t() { let deadline = Instant::now() + %s; while Instant::now() < deadline { poll(); } }"
        self.assertEqual(rust(body % "GUARD"), [])
        self.assertEqual(rules(rust(body % "SHORT")), ["clock-read"])

    def test_a_simulated_clock_may_be_compared(self):
        self.assertEqual(rust("fn t() { assert!(game.elapsed() < LIMIT); }"), [])

    def test_a_server_whose_deadlines_run_is_refused(self):
        self.assertEqual(rules(rust("fn t() { let deadlines = AdmissionDeadlines::start(); }")), ["live-deadlines"])
        self.assertEqual(rust("fn t() { let deadlines = HeldTime::start(); }"), [])

    def test_a_short_window_needs_a_clock_of_the_tests_own(self):
        window = "fn opts() -> Opts { Opts { empty_after: Some(Duration::from_millis(50)) } }"
        self.assertEqual(rules(rust(window)), ["short-window"])
        self.assertEqual(rules(rust("fn t() { opts.idle_timeout = Some(Duration::from_secs(5)); }")), ["short-window"])
        self.assertEqual(rules(rust("fn t() { ServerOpts { pick_time: Duration::from_secs(30) } }")), ["short-window"])
        self.assertEqual(rust(window.replace("from_millis(50)", "from_secs(60)")), [])
        self.assertEqual(rust(window.replace("Duration::from_millis(50)", "Duration::ZERO")), [])

    def test_a_clock_held_in_one_test_does_not_excuse_the_window_of_another(self):
        window = "opts.idle_timeout = Some(Duration::from_millis(50));"
        for own in ("let time = HeldTime::start();", "let clock = VirtualClock::new();", "let host = MemoryHost::new();"):
            body = f"use wire::{{HeldTime, VirtualClock, MemoryHost}};\nfn held() {{ {own} {window} }}\nfn live() {{ {window} }}"
            self.assertEqual([(found.symbol, found.rule) for found in rust(body)], [("live", "short-window")], own)

    def test_a_window_is_excused_by_a_helper_that_holds_the_clock_and_by_no_other_of_its_name(self):
        window = "opts.idle_timeout = Some(Duration::from_millis(50));"
        helper = "fn serve(opts: Opts) -> Served { Served { time: HeldTime::start(), opts } }\n"
        self.assertEqual(rust(helper + f"fn t() {{ {window} serve(opts); }}"), [])
        self.assertEqual(rust(f"impl Rig {{ {helper} fn t(&self) {{ {window} self.serve(opts); Self::serve(opts); }} }}"), [])
        self.assertEqual(rules(rust(helper + f"fn t() {{ {window} live::serve(opts); }}")), ["short-window"])
        self.assertEqual(rules(rust(helper + f"fn t() {{ {window} runtime.serve(opts); }}")), ["short-window"])

    def test_a_window_is_excused_where_the_caller_tells_the_time(self):
        body = "fn pair(now: %s) -> Conn { connect(Terms { idle_timeout: Some(Duration::from_secs(5)) }, now) }"
        self.assertEqual(rust(body % "MonoTime"), [])
        self.assertEqual(rust(body % "crate::MonoTime"), [])
        self.assertEqual(rules(rust(body % "Instant")), ["short-window"])
        self.assertEqual(rules(rust("fn t() { let now: MonoTime = clock.now(); opts.idle_timeout = Some(Duration::from_secs(5)); }")), ["short-window"])

    def test_only_test_code_is_judged(self):
        product = "fn run() { thread::sleep(TICK); }\n"
        self.assertEqual(rust(product, "crates/one/src/lib.rs"), [])
        self.assertEqual(rules(rust(product, "crates/one/src/net/tests.rs")), ["sleep"])
        self.assertEqual(rules(rust(product, "crates/one/src/transport_tests.rs")), ["sleep"])
        marked = product + "#[cfg(test)]\nmod checks { fn t() { thread::sleep(TICK); } }\n" + product
        self.assertEqual([found.line for found in rust(marked, "crates/one/src/lib.rs")], [3])
        self.assertEqual(rust("#[cfg(not(test))]\n" + product, "crates/one/src/lib.rs"), [])
        self.assertEqual(rules(rust("#[cfg(any(test, feature = \"test-support\"))]\n" + product, "crates/one/src/lib.rs")), ["sleep"])

    def test_an_attribute_on_a_field_marks_the_field_alone(self):
        body = "struct S { #[cfg(test)] held: Option<(A, B)>, }\nfn run() { thread::sleep(TICK); }"
        self.assertEqual(rust(body, "crates/one/src/lib.rs"), [])

    def test_comments_strings_and_definitions_are_not_calls(self):
        body = '''
// thread::sleep(TICK);
fn t() { let told = "thread::sleep(TICK)"; }
impl Peer { fn recv_timeout(&mut self, wait: Duration) -> Option<Msg> { None } }
'''
        self.assertEqual(rust(body), [])


class PythonRules(unittest.TestCase):
    def test_a_sleep_and_a_measured_time_are_refused(self):
        self.assertEqual(rules(python("import time\ndef test_a():\n    time.sleep(0.1)\n")), ["sleep"])
        self.assertEqual(rules(python("from time import sleep\ndef test_a():\n    sleep(0.1)\n")), ["sleep"])
        measured = "import time\ndef test_a():\n    began = time.monotonic()\n    assert time.monotonic() - began < 1\n"
        self.assertEqual(rules(python(measured)), ["clock-read", "clock-read"])

    def test_a_timeout_is_zero_or_ten_minutes_and_more(self):
        call = "import subprocess\ndef test_a():\n    subprocess.run(['x'], timeout=%s)\n"
        self.assertEqual(rules(python(call % "300")), ["short-timeout"])
        self.assertEqual(rules(python(call % "0.5")), ["short-timeout"])
        for limit in ("0", "600", "1800", "None"):
            self.assertEqual(python(call % limit), [], limit)

    def test_a_timeout_named_elsewhere_in_the_file_is_followed(self):
        body = "LIMIT = 5\ndef test_a():\n    run(boot_timeout=LIMIT)\n"
        self.assertEqual(rules(python(body)), ["short-timeout"])
        self.assertEqual(python(body.replace("5", "600")), [])

    def test_a_long_deadline_may_be_waited_for(self):
        body = "import time\ndef test_a():\n    deadline = time.monotonic() + %d\n    while time.monotonic() < deadline: poll()\n"
        self.assertEqual(python(body % 600), [])
        self.assertEqual(rules(python(body % 120)), ["clock-read"])


class Ledger(unittest.TestCase):
    found = scanner.Finding("crates/one/tests/net.rs", 7, "t", "sleep", "thread::sleep(TICK);")

    def ledger(self, *escapes: dict, cap: int | None = None) -> dict:
        return {"cap": len(escapes) if cap is None else cap, "escapes": list(escapes)}

    def escape(self, **changes: str) -> dict:
        return {"file": self.found.file, "symbol": "t", "rule": "sleep", "reason": REASON} | changes

    def test_a_finding_nothing_excuses_is_told_with_its_place(self):
        self.assertEqual(
            scanner.judge([self.found], self.ledger(), None),
            ["crates/one/tests/net.rs:7: [sleep] in `t`: thread::sleep(TICK);"],
        )

    def test_an_escape_covers_its_file_symbol_and_rule_alone(self):
        self.assertEqual(scanner.judge([self.found], self.ledger(self.escape()), None), [])
        for other in ({"file": "crates/one/tests/other.rs"}, {"symbol": "u"}, {"rule": "elapsed"}):
            problems = scanner.judge([self.found], self.ledger(self.escape(**other)), None)
            self.assertEqual(len(problems), 2, problems)
            self.assertIn("matches nothing", problems[1])

    def test_an_escape_says_why_and_is_listed_once(self):
        self.assertIn("does not say why", scanner.judge([self.found], self.ledger(self.escape(reason="flaky")), None)[0])
        self.assertIn("listed twice", scanner.judge([self.found], self.ledger(self.escape(), self.escape()), None)[0])

    def test_the_cap_is_the_number_of_escapes_and_never_rises(self):
        self.assertIn("they must be equal", scanner.judge([self.found], self.ledger(self.escape(), cap=2), None)[0])
        self.assertIn("the cap rose from 0 to 1", scanner.judge([self.found], self.ledger(self.escape()), 0)[0])
        self.assertEqual(scanner.judge([self.found], self.ledger(self.escape()), 1), [])
        self.assertEqual(scanner.judge([], self.ledger(), 1), [])


class Repository(unittest.TestCase):
    def test_no_test_of_this_repository_depends_on_the_wall_clock(self):
        findings = scanner.scan(scanner.ROOT, scanner.tracked(scanner.ROOT))
        ledger = json.loads((scanner.ROOT / scanner.ESCAPES).read_text())
        self.assertEqual(scanner.judge(findings, ledger, scanner.main_branch_cap(scanner.ROOT)), [])

    def test_the_hang_guard_is_what_a_busy_machine_never_reaches(self):
        helper = (scanner.ROOT / "crates/dotaoss_dev_features/src/lib.rs").read_text()
        self.assertRegex(helper, r"pub const fn hang_guard\(\) -> Duration")
        self.assertRegex(helper, rf"LIMIT\.as_secs\(\) >= {scanner.SHORTEST_GUARD_SECONDS}\b")


if __name__ == "__main__":
    unittest.main()

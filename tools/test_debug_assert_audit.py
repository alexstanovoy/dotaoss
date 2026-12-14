"""Unit tests for tools/debug_assert_audit.py."""

import unittest

import debug_assert_audit as audit


class DebugAssertAuditTests(unittest.TestCase):
    def test_catches_recv_and_send_inside_debug_assert(self):
        src = """
fn hang_up(&mut self) {
    debug_assert!(
        self.finished.recv().is_err(),
        "writer drops done sender"
    );
    debug_assert_eq!(self.tx.send(()).is_ok(), true);
}
"""
        issues = audit.audit_source(src, "ws.rs")
        self.assertEqual(len(issues), 2)
        self.assertIn("ws.rs:4: side-effecting call `.recv(...)` inside `debug_assert!`", issues[0])
        self.assertIn("ws.rs:7: side-effecting call `.send(...)` inside `debug_assert_eq!`", issues[1])

    def test_allows_hoisted_call_and_read_only_inspectors(self):
        src = """
fn hang_up(&mut self) {
    let ended = self.finished.recv();
    debug_assert!(ended.is_err(), "self.finished.recv() in message string is fine");
    debug_assert_eq!(self.items.len(), 0);
    // debug_assert!(self.tx.send(()).is_ok());
    /* debug_assert!(self.vec.push(1)); */
    let _s = r#"debug_assert!(self.rx.recv().is_ok())"#;
}
"""
        self.assertEqual(audit.audit_source(src, "ws.rs"), [])

    def test_handles_lifetimes_and_char_literals(self):
        src = """
fn check<'a>(x: &'a [u8], ch: char) {
    debug_assert!(ch != '"' && !x.is_empty());
    debug_assert_ne!(ch, '\\'');
}
"""
        self.assertEqual(audit.audit_source(src, "a.rs"), [])

    def test_workspace_is_clean(self):
        self.assertEqual(audit.check(), [])


if __name__ == "__main__":
    unittest.main()

"""Check manifest edges independently of which optional features Cargo selects."""

import unittest
from unittest import mock

import crate_graph as graph


class CrateGraph(unittest.TestCase):
    def package(self, name, dependency, kind=None, **kwargs):
        kwargs.setdefault("req", "=0.1.0")
        kwargs.setdefault("uses_default_features", False)
        return dict(name=graph.PREFIX + name, features={}, dependencies=[
            dict(name=dependency, kind=kind, features=[], **kwargs),
        ])

    def test_a_workspace_edge_needs_an_exact_version_and_explicit_features(self):
        package = self.package("core", "dotaoss_proto", req="^0.1", uses_default_features=True)
        self.assertIn("dotaoss_core -> dotaoss_proto requires an exact version", graph.declarations(package))
        self.assertIn("dotaoss_core -> dotaoss_proto enables default features", graph.declarations(package))
        pinned = self.package("core", "dotaoss_proto", req="=0.1.0", uses_default_features=False)
        self.assertEqual(graph.declarations(pinned), [])

    def test_an_optional_target_edge_is_checked_under_its_package_name(self):
        package = self.package("wire", "dotaoss_core", rename="rules", optional=True, target="cfg(unix)")
        self.assertIn("dotaoss_wire normal -> dotaoss_core", graph.declarations(package))

    def test_only_dev_edges_can_pull_the_unifier(self):
        for kind in [None, "build", "dev"]:
            problems = graph.declarations(self.package("core", "dotaoss_dev_features", kind))
            self.assertEqual(bool(problems), kind != "dev")

    def test_mint_cannot_be_forwarded_by_alias_or_requested_by_a_test(self):
        package = self.package("client", "dotaoss_proto", rename="schema")
        package["features"]["extra"] = ["schema?/mint"]
        self.assertIn("dotaoss_client requests proto/mint", graph.declarations(package))
        package = self.package("client", "dotaoss_proto", kind="dev")
        package["dependencies"][0]["features"] = ["mint"]
        self.assertIn("dotaoss_client requests proto/mint", graph.declarations(package))

    def test_runtime_closure_and_feature_implications(self):
        self.assertEqual(graph.violations("core", set(), {"dotaoss_proto", "tokio"}), {"tokio"})
        self.assertEqual(graph.violations("world", set(), {"getrandom", "dotaoss_testkit"}), {"getrandom", "dotaoss_testkit"})
        self.assertEqual(graph.violations("client", {"web"}, {"dotaoss_wire"}), {"web requires transport"})
        self.assertEqual(graph.violations("client", {"web", "transport"}, {"dotaoss_wire"}), set())
        with mock.patch.dict(graph.LEGACY, {"client": set()}):
            self.assertEqual(graph.violations("client", set(), {"dotaoss_wire", "getrandom"}), {"dotaoss_wire", "getrandom"})
            self.assertEqual(graph.violations("client", {"web"}, {"dotaoss_wire"}), {"web requires transport", "dotaoss_wire"})
        self.assertEqual(graph.violations("gym", set(), {"dotaoss_wire", "dotaoss_server"}), {"dotaoss_wire", "dotaoss_server"})
        self.assertEqual(graph.violations("bot", set(), {"dotaoss_server", "dotaoss_gym"}), {"dotaoss_server", "dotaoss_gym"})
        self.assertIn("dotaoss_lua normal -> dotaoss_server", graph.declarations(self.package("lua", "dotaoss_server")))
        self.assertEqual(graph.violations("proto", set(), {"miniz_oxide"}), set())
        self.assertIn("dotaoss_proto normal -> miniz_oxide", graph.declarations(self.package("proto", "miniz_oxide")))

    def test_stale_legacy_entries_fail(self):
        packages = [self.package("server", "dotaoss_core")]
        with mock.patch.dict(graph.LEGACY, {"server": {"derive"}}, clear=True), \
                mock.patch.dict(graph.LEGACY_DEV, {"server": {"replay"}}, clear=True):
            problems = graph.stale_legacy(packages)
        self.assertIn("stale LEGACY edge: dotaoss_server normal -> dotaoss_derive (not triggered)", problems)
        self.assertIn("stale LEGACY_DEV edge: dotaoss_server dev -> dotaoss_replay (not triggered)", problems)

    def test_archived_or_unknown_workspace_members_must_be_reviewed(self):
        self.assertTrue(graph.declarations(dict(name="dotaoss_future", dependencies=[], features={})))

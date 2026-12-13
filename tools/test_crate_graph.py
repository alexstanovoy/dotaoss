"""Check manifest edges independently of which optional features Cargo selects."""

import unittest

import crate_graph as graph


class CrateGraph(unittest.TestCase):
    def package(self, name, dependency, kind=None, **kwargs):
        kwargs.setdefault("req", "=1.0.0")
        kwargs.setdefault("uses_default_features", False)
        return dict(name="bota_" + name, features={}, dependencies=[
            dict(name=dependency, kind=kind, features=[], **kwargs),
        ])

    def test_a_workspace_edge_needs_an_exact_version_and_explicit_features(self):
        package = self.package("core", "bota_proto", req="^1", uses_default_features=True)
        self.assertIn("bota_core -> bota_proto requires an exact version", graph.declarations(package))
        self.assertIn("bota_core -> bota_proto enables default features", graph.declarations(package))
        pinned = self.package("core", "bota_proto", req="=1.0.0", uses_default_features=False)
        self.assertEqual(graph.declarations(pinned), [])

    def test_an_optional_target_edge_is_checked_under_its_package_name(self):
        package = self.package("wire", "bota_core", rename="rules", optional=True, target="cfg(unix)")
        self.assertIn("bota_wire normal -> bota_core", graph.declarations(package))

    def test_only_dev_edges_can_pull_the_unifier(self):
        for kind in [None, "build", "dev"]:
            problems = graph.declarations(self.package("core", "bota_dev_features", kind))
            self.assertEqual(bool(problems), kind != "dev")

    def test_mint_cannot_be_forwarded_by_alias_or_requested_by_a_test(self):
        package = self.package("client", "bota_proto", rename="schema")
        package["features"]["extra"] = ["schema?/mint"]
        self.assertIn("bota_client requests proto/mint", graph.declarations(package))
        package = self.package("client", "bota_proto", kind="dev")
        package["dependencies"][0]["features"] = ["mint"]
        self.assertIn("bota_client requests proto/mint", graph.declarations(package))

    def test_runtime_closure_and_feature_implications(self):
        self.assertEqual(graph.violations("core", set(), {"bota_proto", "tokio"}), {"tokio"})
        self.assertEqual(graph.violations("world", set(), {"getrandom", "bota_testkit"}), {"getrandom", "bota_testkit"})
        self.assertEqual(graph.violations("client", set(), {"bota_wire", "getrandom"}), {"bota_wire", "getrandom"})
        self.assertEqual(graph.violations("client", {"web"}, {"bota_wire"}), {"web requires transport", "bota_wire"})
        self.assertEqual(graph.violations("client", {"web", "transport"}, {"bota_wire"}), set())
        self.assertEqual(graph.violations("gym", set(), {"bota_wire", "bota_server"}), {"bota_wire", "bota_server"})
        self.assertEqual(graph.violations("bot", set(), {"bota_server", "bota_gym"}), {"bota_server", "bota_gym"})
        self.assertIn("bota_lua normal -> bota_server", graph.declarations(self.package("lua", "bota_server")))
        self.assertEqual(graph.violations("proto", set(), {"miniz_oxide"}), set())
        self.assertIn("bota_proto normal -> miniz_oxide", graph.declarations(self.package("proto", "miniz_oxide")))

    def test_archived_or_unknown_workspace_members_must_be_reviewed(self):
        self.assertTrue(graph.declarations(dict(name="bota_future", dependencies=[], features={})))

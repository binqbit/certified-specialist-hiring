#!/usr/bin/env python3
"""Verify resolved Compose environments and reject incompatible targets without a daemon."""

import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
INFRA = ROOT / "infra/backend"
sys.path.insert(0, str(INFRA))
loader = importlib.machinery.SourceFileLoader("backend_manager", str(INFRA / "manage"))
manager = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
loader.exec_module(manager)


class ComposeModes(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.infra = self.root / "infra/backend"
        self.infra.mkdir(parents=True)
        for filename in ("compose.backend.yaml", "compose.production.yaml"):
            shutil.copy(ROOT / filename, self.root)
        shutil.copy(INFRA / "production.env", self.infra)
        (self.root / ".env").write_text("OPENAI_API_KEY=synthetic-demo-only\n")
        clean = {k: v for k, v in os.environ.items()
                 if not k.startswith(("CSH_", "COMPOSE_", "OPENAI_"))}
        self.enterContext(patch.dict(os.environ, clean, clear=True))
        self.enterContext(patch.object(manager, "ROOT", self.root))
        self.enterContext(patch.object(manager, "COMPOSE_FLAGS", ["-f", "compose.backend.yaml"]))

    def production(self, values=""):
        if values:
            (self.root / ".env.production").write_text(values)
        manager.COMPOSE_FLAGS.extend(manager.production_flags())
        return manager.compose_config()

    def test_modes_have_separate_state_and_their_own_environment(self):
        demo = manager.compose_config()
        prod = self.production()
        for config, persona, port in ((demo, "true", "8080"), (prod, "false", "18080")):
            for name in ("api", "worker", "migrate"):
                self.assertEqual(config["services"][name]["environment"]["CSH_LOCAL_PERSONAS"], persona)
            self.assertEqual(config["services"]["api"]["ports"][0]["published"], port)
            manager.check_configuration(config)
        self.assertNotIn("labels", demo["volumes"]["pgdata"])
        self.assertEqual(prod["volumes"]["pgdata"]["labels"]["io.binqbit.certified.local-personas"], "false")
        self.assertEqual(prod["name"], "certified-hiring-production")
        manager.check_production_target(prod)
        for key in ("pgdata", "prometheus-data"):
            self.assertNotEqual(prod["volumes"][key]["name"], demo["volumes"][key]["name"])
        self.assertNotEqual(prod["secrets"], demo["secrets"])
        self.assertNotEqual(prod["x-backup-directory"], demo["x-backup-directory"])
        self.assertEqual(demo["services"]["worker"]["environment"]["OPENAI_API_KEY"], "synthetic-demo-only")
        self.assertFalse(prod["services"]["worker"]["environment"].get("OPENAI_API_KEY"))
        self.assertNotIn("OPENAI_API_KEY", prod["services"]["api"]["environment"])

    def test_production_file_feeds_both_compose_and_manager(self):
        config = self.production("COMPOSE_PROJECT_NAME=production-recovery-test\n"
                                 "CSH_BACKEND_BACKUP_DIR=./archives\n"
                                 "CSH_BACKEND_SECRETS_DIR=./keys\n"
                                 "CSH_PUBLIC_ORIGIN=http://localhost:18080\n"
                                 "CSH_TESTNET_NODE=https://node.example.invalid:20000\n")
        manager.check_configuration(config)
        manager.check_production_target(config)
        self.assertEqual(config["name"], "production-recovery-test")
        self.assertEqual(manager.backup_directory(), self.root / "archives")
        self.assertEqual(manager.secrets_directory(), self.root / "keys")

    def test_explicit_opt_out_skips_operator_files_but_keeps_production_defaults(self):
        with patch.dict(os.environ, {"COMPOSE_DISABLE_ENV_FILE": "1"}):
            config = self.production("COMPOSE_PROJECT_NAME=operator-override\nCSH_LOCAL_PERSONAS=true\n")
            self.assertEqual(config["name"], "certified-hiring-production")
            manager.check_production_target(config)

    def test_raw_overlay_labels_actual_runtime_mode(self):
        manager.COMPOSE_FLAGS.extend(["-f", "compose.production.yaml"])
        config = manager.compose_config()
        self.assertEqual(config["services"]["migrate"]["environment"]["CSH_LOCAL_PERSONAS"], "true")
        self.assertEqual(config["volumes"]["pgdata"]["labels"]["io.binqbit.certified.local-personas"], "true")
        with self.assertRaises(SystemExit):
            manager.check_production_target(config)

    def test_pinned_wallet_configuration_and_invalid_origins(self):
        config = self.production("CSH_TESTNET_NODE=https://node.example.invalid:20000\n"
                                 "CSH_PUBLIC_ORIGIN=http://[::1]:18080\n"
                                 "CSH_MARKET_INDEX=1\nCSH_MARKET_SUBINDEX=0\n"
                                 "CSH_VERIFIER_URL=https://verifier.example.invalid\n"
                                 f"CSH_MARKET_MODULE={'77' * 32}\n")
        manager.check_configuration(config)
        for key, value in (("CSH_TESTNET_NODE", "http://node.example.invalid"),
                           ("CSH_PUBLIC_ORIGIN", "https://agent.example.invalid/page"),
                           ("CSH_VERIFIER_URL", "https://user:credential@verifier.example.invalid")):
            with self.subTest(key=key), patch.dict(config["services"]["api"]["environment"], {key: value}):
                with self.assertRaises(SystemExit):
                    manager.check_configuration(config)

    def test_reject_accidental_demo_or_partial_wallet_before_startup(self):
        self.production()
        for setting in ({"CSH_LOCAL_PERSONAS": "true"}, {"COMPOSE_PROJECT_NAME": "certified-hiring-backend"},
                        {"CSH_BACKEND_SECRETS_DIR": "./.local/backend/secrets"},
                        {"CSH_TESTNET_NODE": "https://node.example.invalid:20000"},
                        {"CSH_MARKET_INDEX": "0"}, {"CSH_NETWORK": "mainnet"}):
            with self.subTest(setting=tuple(setting)), patch.dict(os.environ, setting):
                config = manager.compose_config()
                with self.assertRaises(SystemExit):
                    manager.check_production_target(config)
                    manager.check_configuration(config)

    def test_volume_mode_survives_down_and_refuses_ambiguous_state(self):
        config = self.production()
        name = config["volumes"]["pgdata"]["name"]
        owner = config["name"]
        for project, personas, allowed in ((owner, "", False), (owner, "true", False),
                                           ("other", "false", False), (owner, "false", True)):
            rows = f"{name}\t{project}\t{personas}\n"
            with self.subTest(project=project, personas=personas), patch("subprocess.check_output", return_value=rows):
                if allowed:
                    manager.check_volume_mode(config, production=True)
                else:
                    with self.assertRaises(SystemExit):
                        manager.check_volume_mode(config, production=True)
                if personas == "false":
                    with self.assertRaises(SystemExit):
                        manager.check_volume_mode(config, production=False)
                else:
                    manager.check_volume_mode(config, production=False)
        with patch("subprocess.check_output", return_value=f"{name}-other\t\t\n"):
            manager.check_volume_mode(config, production=True)

    def test_recovery_checks_new_profile_and_accepts_trusted_legacy_archive(self):
        archive = self.root / "recovery"
        archive.mkdir()
        dump = archive / "postgres.dump"
        dump.write_bytes(b"synthetic database content")
        files = {dump.name: manager.delivery_ops.digest(dump)}
        manifest = {"version": 1, "delivery_public_key": "test-key", "sha256": files}
        metadata = archive / "manifest.json"
        with patch.dict(os.environ, {"CSH_DELIVERY_PUBLIC_KEY": "test-key"}):
            metadata.write_text(json.dumps(manifest))
            for profile in ("base", "production"):
                self.assertEqual(manager.delivery_ops.verified_set(archive, profile), files)
            metadata.write_text(json.dumps({**manifest, "version": 2, "profile": "production"}))
            self.assertEqual(manager.delivery_ops.verified_set(archive, "production"), files)
            with self.assertRaisesRegex(ValueError, "original managed profile"):
                manager.delivery_ops.verified_set(archive, "base")


if __name__ == "__main__":
    unittest.main()

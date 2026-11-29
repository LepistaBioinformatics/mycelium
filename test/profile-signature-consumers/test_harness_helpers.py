"""Small deterministic regressions for the integration harness."""
import unittest
import json
import os
import tempfile
import argparse
import sys
from pathlib import Path
from unittest.mock import patch

from extract_login_code import extract_input_value, extract_login_code, extract_subject_code
from read_test_mail import latest_code
from collect_evidence import export
from write_test_config import adapter_config
from run_step import run
from derive_profile_signing_key import pem_pair


class LoginCodeParsingTests(unittest.TestCase):
    STUB = (
        "\x1b[32m  STUB EMAIL \u2014 not actually delivered\x1b[0m\n"
        "  To:      {to}\n"
        "  Subject: {subject}\n"
        "  Links:\n"
    )

    def stub(self, to, subject):
        return self.STUB.format(to=to, subject=subject)

    def test_last_code_of_the_recipient(self):
        text = (
            self.stub("a@localhost", "Your Mycelium sign-in code: 111111")
            + self.stub("b@localhost", "Your Mycelium sign-in code: 222222")
            + self.stub("a@localhost", "Your Mycelium sign-in code: 333333")
        )
        self.assertEqual(extract_login_code(text, "a@localhost"), "333333")
        self.assertEqual(extract_login_code(text, "B@localhost"), "222222")
        self.assertEqual(extract_login_code(text, "c@localhost"), "")

    def test_other_locales(self):
        text = self.stub("a@localhost", "Seu código de acesso ao Mycelium: 123456")
        self.assertEqual(extract_login_code(text, "a@localhost"), "123456")

    def test_bootstrap_and_malformed_codes_are_ignored(self):
        for subject in [
            "Your Mycelium bootstrap code: 123456",
            "Your Mycelium sign-in code: 12345",
            "Your Mycelium sign-in code: 1234567",
            "Welcome to Mycelium",
        ]:
            self.assertEqual(extract_subject_code(subject), "")

    def test_form_input_value(self):
        page = '<form><input type="hidden" name="csrf_token" value="abc-123"><input name="code"></form>'
        self.assertEqual(extract_input_value(page, "csrf_token"), "abc-123")
        self.assertEqual(extract_input_value(page, "missing"), "")

    def test_mailpit_reader_stops_at_the_marker(self):
        def message(id, to, subject):
            return {"ID": id, "To": [{"Address": to}], "Subject": subject}

        messages = [
            message("3", "a@localhost", "Welcome"),
            message("2", "a@localhost", "Your Mycelium sign-in code: 222222"),
            message("1", "a@localhost", "Your Mycelium sign-in code: 111111"),
        ]
        self.assertEqual(latest_code(messages, "a@localhost"), "222222")
        self.assertEqual(latest_code(messages, "a@localhost", "2"), "")
        self.assertEqual(latest_code(messages, "b@localhost"), "")


class EvidenceAndConfigTests(unittest.TestCase):
    def test_repeated_command_ids_keep_both_attempt_logs(self):
        with tempfile.TemporaryDirectory() as directory:
            evidence = Path(directory)
            for value in ("first", "second"):
                args = argparse.Namespace(evidence=evidence, id="repeat", timeout=5,
                    command=[sys.executable, "-c", f"print('{value}')"])
                self.assertEqual(run(args), 0)
            records = [json.loads(line) for line in (evidence / "commands.jsonl").read_text().splitlines()]
            self.assertNotEqual(records[0]["logPath"], records[1]["logPath"])
            self.assertEqual((evidence / records[0]["logPath"]).read_text().strip(), "first")
            self.assertEqual((evidence / records[1]["logPath"]).read_text().strip(), "second")

    def test_interrupted_benchmark_exports_lifecycle_without_claiming_e2e(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            runtime = base / "runtime"
            runtime.mkdir()
            output = base / "public"
            export(runtime, output, "full", "synthetic-run", 143, "benchmark")
            result = json.loads((output / "lifecycle-full.json").read_text())
            self.assertEqual(result["status"], "interrupted")
            self.assertFalse((output / "e2e-full.json").exists())

    def test_runtime_credentials_are_not_exported_and_failure_is_preserved(self):
        with tempfile.TemporaryDirectory() as directory:
            runtime = Path(directory) / "runtime"
            output = Path(directory) / "public"
            runtime.mkdir()
            (runtime / "api.log").write_text("PRIVATE-MARKER synthetic token")
            (runtime / "pair.json").write_text('{"signature":"PRIVATE-MARKER"}')
            (runtime / "results.jsonl").write_text(json.dumps(dict(id="test", label="completed assertion", outcome="pass")) + "\n")
            export(runtime, output, "full", "synthetic-run", 7)
            self.assertEqual(json.loads((output / "e2e-full.json").read_text())["exitCode"], 7)
            for path in output.iterdir():
                self.assertNotIn("PRIVATE-MARKER", path.read_text())

    def test_adapter_settings_validate_ports_and_use_env_resolvers(self):
        with patch.dict(os.environ, {"PSIG_SMTP_PORT": "1234", "PSIG_REDIS_PORT": "5678"}):
            text = adapter_config("full")
            self.assertIn('security = "starttls"', text)
            self.assertIn('env = "PSIG_DATABASE_URL"', text)
        with patch.dict(os.environ, {"PSIG_SMTP_PORT": "65536"}):
            with self.assertRaises(ValueError):
                adapter_config("postgres-only")


class ProfileSigningKeyDerivationTests(unittest.TestCase):
    def test_derivation_is_deterministic_and_distinct_per_secret(self):
        self.assertEqual(pem_pair(b"service-01-secret"), pem_pair(b"service-01-secret"))
        self.assertNotEqual(pem_pair(b"service-01-secret")[1], pem_pair(b"service-02-secret")[1])

    def test_derived_private_key_signs_what_its_public_half_verifies(self):
        import jwt
        private, public = pem_pair(b"service-01-secret")
        token = jwt.encode({"aud": "service-01"}, private, algorithm="EdDSA", headers={"kid": "1"})
        claims = jwt.decode(token, public, algorithms=["EdDSA"], audience="service-01")
        self.assertEqual(claims["aud"], "service-01")


if __name__ == "__main__":
    unittest.main()

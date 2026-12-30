# /// script
# requires-python = ">=3.11"
# dependencies = ["markdown-it-py==4.0.0", "mdurl==0.1.2", "tinycss2==1.5.1"]
# ///
"""Exercise CSS checks on isolated inputs and verify failure propagation through just."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest

if __name__ == "__main__":
    sys.dont_write_bytecode = True

import design_implementation as checks
import docs_check


ROOT = Path(__file__).resolve().parents[1]
SETTINGS = '''css = ["views/**/*.css"]
protected = ["ui-button", "--ink"]
'''


class Project(unittest.TestCase):
    def setUp(self):
        parent = ROOT / ".work/tmp"
        parent.mkdir(parents=True, exist_ok=True)
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(dir=parent)))
        self.config = tomllib.loads(SETTINGS)
        self.css = self.root / "views/orders.css"
        self.css.parent.mkdir()

    def check_config(self, settings, expected, message):
        (self.root / "design-check.toml").write_text(settings, encoding="utf-8")
        output = StringIO()
        with redirect_stdout(output), redirect_stderr(output):
            result = checks.main(self.root)
        self.assertEqual(result, expected, output.getvalue())
        self.assertIn(message, output.getvalue())


class StyleTests(Project):
    def violations(self, text):
        self.css.write_text(text, encoding="utf-8")
        return checks.check_styles(self.root, self.config)

    def test_tokens_zeroes_and_unrelated_content_are_not_violations(self):
        self.assertEqual(self.violations('''/* .ui-button { color: red } */
            .ui-button-group { margin: 0 auto; padding: 0px var(--gap); gap: calc(var(--gap) * 2);
                border: 1px solid currentColor; color: var(--ink); background: url("#abc") transparent;
                content: "color: red !important"; box-shadow: 0 1px 2px rgb(var(--ink-rgb) / 40%); }
        '''), [])

    def test_nested_rules_fallbacks_and_shorthands(self):
        errors = self.violations('''@media (max-width: 520px) {
            .orders { padding-inline: 0 calc(var(--gap) + 2px); background: linear-gradient(red, var(--ink));
                gap: var(--gap, 2%); color: var(--ink, #456); border: 1px solid rgb(2 3 4); }
        }''')
        self.assertEqual(len(errors), 5, errors)
        self.assertEqual(sum("간격 직접 지정" in e for e in errors), 2)
        self.assertEqual(sum("색상 직접 지정" in e for e in errors), 3)
        self.assertIn("views/orders.css:2", errors[0])
        self.assertIn("@media (max-width: 520px) → .orders", errors[0])

    def test_protected_class_token_and_priority(self):
        errors = self.violations('''.orders :is(.ui-button, .other) { display: none; }
            .orders { --ink: var(--accent); opacity: 0 !important; }
            .ui-button { &:focus { outline: none } }''')
        self.assertEqual(len(errors), 4, errors)
        self.assertIn("!important", errors[2])
        self.assertIn(".ui-button → &:focus", errors[3])

    def test_element_selectors_that_outrank_a_shared_class_are_overrides(self):
        self.config["protected"].append("button")
        for css in (".page-actions button { display: none }", "#main > button { display: none }",
                    ".a button:hover, .b { display: none }", ".a { button { display: none } }",
                    ".a :is(input, button) { display: none }", "button[disabled] { display: none }"):
            with self.subTest(css=css):
                errors = self.violations(css)
                self.assertEqual(len(errors), 1, errors)
                self.assertIn("공통 스타일 덮어쓰기", errors[0])
        # A lone element selector loses to `.button`; other elements and own classes stay free.
        self.assertEqual(self.violations('''button { display: none } div button { display: none }
            .a input:focus { display: none } .a .icon-button { display: none }
            .a button.own { display: none } .a :not(button) { display: none }
            :where(.a) button { display: none } .a button span { display: none }'''), [])

    def test_exception_does_not_cover_new_values_duplicates_or_another_scope(self):
        design = self.root / "docs/design/DESIGN.md"
        design.parent.mkdir(parents=True)
        definition = '''| 항목 | 값 |
| --- | --- |
| 상태 | Accepted |

| ID | 화면 ID | 대상과 범위 | 예외 기준 |
| --- | --- | --- | --- |
| DESIGN-EX-001 | SCR-001 | 정상 상태 요약 표 | 주문 목록 여백 |
'''
        design.write_text(definition, encoding="utf-8")
        entry = {"id": "DESIGN-EX-001", "file": "views/orders.css", "selector": ".orders", "declaration": "gap:2px",
                 "screen": "SCR-001", "scope": "정상 상태 요약 표"}
        self.config["exceptions"] = [entry]
        css = ".orders { gap:2px; }"
        for invalid in ("", "DESIGN-EX-001", "없음"):
            entry["review"] = invalid
            with self.assertRaisesRegex(ValueError, "수동 대조한 근거"):
                self.violations(css)
        entry["review"] = "DEC-7"
        for changed in ({"screen": "SCR-002"}, {"scope": "오류 상태 요약 표"}):
            self.config["exceptions"] = [entry | changed]
            with self.assertRaisesRegex(ValueError, "대상 범위가 다릅니다"):
                self.violations(css)
        self.config["exceptions"] = [entry]
        self.assertEqual(self.violations(css), [])
        entry["review"] = "https://reviews.example.org/orders/7"
        self.assertEqual(self.violations(css), [])
        other = self.css.with_name("returns.css")
        other.write_text(".returns { padding: 3px; }", encoding="utf-8")
        scoped = self.config | {"css": ["views/*.css"]}
        self.assertEqual(checks.check_styles(self.root, scoped, ["orders"]), [])
        errors = checks.check_styles(self.root, scoped, ["returns"])
        self.assertEqual(len(errors), 1)
        self.assertIn("returns.css", errors[0])
        with self.assertRaisesRegex(ValueError, "알 수 없는 화면"):
            checks.check_styles(self.root, scoped, ["missing"])
        other.unlink()
        self.assertEqual(len(self.violations(css * 2)), 1)
        for other in (css.replace("2px", "3px"), "@media print {" + css + "}", css.replace("orders", "returns")):
            errors = self.violations(other)
            self.assertIn("간격 직접 지정", errors[0])
            self.assertIn("일치하는 선언이 없는 예외", errors[1])
        entry["id"] = "DESIGN-EX-999"
        with self.assertRaisesRegex(ValueError, "DESIGN.md에 없는 예외"):
            self.violations(css)
        entry["id"] = "DESIGN-EX-001"
        design.write_text(definition.replace("Accepted", "Draft"), encoding="utf-8")
        docs_check.parse.cache_clear()
        with self.assertRaisesRegex(ValueError, "채택된 DESIGN"):
            self.violations(css)

    def test_adoption_keeps_only_the_original_count_in_each_file_and_scope(self):
        def git(*args):
            return subprocess.check_output(["git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
                                            *args], cwd=self.root, text=True).strip()

        css = ".old { gap:2px; }"
        self.css.write_text(css, encoding="utf-8")
        git("init", "-q")
        git("update-index", "--add", "--", "views/orders.css")
        base = git("commit-tree", git("write-tree"), "-m", "before")
        self.config["css_base"] = base
        log = StringIO()
        with redirect_stdout(log):
            self.assertEqual(self.violations("\n" + css), [])
        self.assertIn("기존 선언: views/orders.css 1건", log.getvalue())
        for extra in (css, css.replace("2px", "3px"), css.replace(".old", ".new")):
            errors = self.violations(css + "\n" + extra)
            self.assertEqual(len(errors), 1, errors)
            self.assertIn("views/orders.css:2", errors[0])
        self.css.with_name("new.css").write_text(css, encoding="utf-8")
        self.assertIn("views/new.css:1", self.violations(css)[0])
        for invalid in ("HEAD", "0" * 40):
            self.config["css_base"] = invalid
            with self.assertRaisesRegex(ValueError, "커밋"):
                self.violations(css)

    def test_css_supplement_needs_no_product_server_but_does_not_skip_violations(self):
        settings = 'only = "css"\n' + SETTINGS
        self.css.write_text(".item { color: var(--ink) }", encoding="utf-8")
        self.check_config(settings, 0, "CSS 1개, 오류 0개")
        self.css.write_text(".item { color: red }", encoding="utf-8")
        self.check_config(settings, 1, "색상 직접 지정")
        self.check_config('only = "none"', 1, "only")

    def test_missing_css_target_even_if_another_glob_matches(self):
        self.config["css"].append("elsewhere/*.css")
        with self.assertRaisesRegex(ValueError, "CSS 검사 대상 없음"):
            self.violations(".orders { gap: var(--gap); }")

    def test_generated_tokens_cannot_be_redefined_in_a_screen(self):
        for prop in ("--color-primary", "--space-md", "--radius-sm", "--type-body-size"):
            with self.subTest(prop=prop):
                errors = self.violations(".row { " + prop + ": var(--other) }")
                self.assertIn("공통 스타일 덮어쓰기", errors[0])

    def test_verify_rejects_missing_settings_empty_targets_and_style_regressions(self):
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        # A broken recipe must not start the parent workspace's gate from this fixture.
        (self.root / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
        shutil.copy(ROOT / "justfile", self.root)
        scripts = self.root / "scripts"
        scripts.mkdir()
        for filename in ("docs_check", "design_check", "design_catalog", "design_compare", "design_sources", "design_implementation"):
            shutil.copy(ROOT / f"scripts/{filename}.py", scripts)
        settings = self.root / "design-check.toml"

        def run(recipe, success, expected):
            result = subprocess.run(["just", recipe], cwd=self.root, capture_output=True,
                                    env=dict(os.environ, PYTHONUTF8="1"))
            output = (result.stdout + result.stderr).decode("utf-8", errors="replace")
            self.assertEqual(result.returncode == 0, success, output)
            self.assertIn(expected, output)

        run("verify", False, "design-check.toml")
        settings.write_text('only = "css"\n' + SETTINGS, encoding="utf-8")
        run("verify", False, "CSS 검사 대상 없음")
        self.css.write_text(".row { gap: var(--gap) }", encoding="utf-8")
        run("design-check", True, "CSS 1개, 오류 0개")
        self.css.write_text(".row { gap: 2px }", encoding="utf-8")
        run("verify", False, "간격 직접 지정")


if __name__ == "__main__":
    unittest.main(verbosity=2)

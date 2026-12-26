# /// script
# requires-python = ">=3.11"
# dependencies = ["markdown-it-py==4.0.0", "mdurl==0.1.2"]
# ///
"""Exercise docs_check and design_check on isolated inputs."""

from pathlib import Path
import sys
import tempfile
import unittest

if __name__ == "__main__":
    sys.dont_write_bytecode = True

import design_check
import docs_check


ROOT = Path(__file__).resolve().parents[1]


class Project(unittest.TestCase):
    def setUp(self):
        parent = ROOT / ".work/tmp"
        parent.mkdir(parents=True, exist_ok=True)
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(dir=parent))).resolve()
        self.errors = []

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def error(self, path, line, message):
        self.errors.append(message)


class LinkTests(Project):
    def test_fragment_into_a_local_html_page_must_name_an_element(self):
        self.write("docs/mockups/page.html", '<div id="scene-ko"></div><a name="old">x</a>')
        source = self.write("docs/a.md", "[a](mockups/page.html#scene-ko) [b](mockups/page.html#old)\n")
        docs_check.check_links(self.root, source, self.error)
        self.assertEqual(self.errors, [])
        source = self.write("docs/b.md", "[a](mockups/page.html#scene-kr)\n")
        docs_check.check_links(self.root, source, self.error)
        self.assertEqual(self.errors, ["HTML 앵커를 찾을 수 없습니다: mockups/page.html#scene-kr"])


class SceneTests(Project):
    def test_direct_approval_requires_evidence_and_does_not_extend_to_another_product(self):
        design = self.write("docs/design/DESIGN.md",
                            "| 제품 | 스펙 경로 | 시안 방식 | 원본 대조 | 시각 카탈로그 |\n"
                            "| --- | --- | --- | --- | --- |\n"
                            "| 앱 | app/ | Penpot | 직접 | 기본 |\n")
        spec = self.write("docs/specs/app/view.md", "# View\n")
        modes = docs_check.design_modes(self.root, design)
        self.assertTrue(docs_check.direct_spec(modes, spec))
        self.assertFalse(docs_check.direct_spec(modes, self.root / "docs/specs/app-web/view.md"))
        source = "https://design.example.org/view"
        index = self.write("docs/design/README.md",
                           "| 문서 | 대상 화면 스펙 | 화면·상태 바로가기 | 상태 | 결정일 | 시안 버전 | 범위 대조 근거 | 화면 ID | 화면 상태 | 영역 |\n"
                           "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n"
                           f"| [v]({source}) | [s](../specs/app/view.md) | [n]({source}#n) | Accepted | "
                           "2026-12-15 | [v1](https://design.example.org/v1) | 없음 | S | n | 전체 |\n")
        row, = docs_check.rows(index)
        design_check.check_source_scope(self.root, row, ("S", "n", "전체"),
                                        {spec: (source, {("S", "n")})}, {}, self.error, self.error)
        self.assertEqual(len(self.errors), 1, self.errors)
        self.assertIn("결정 ID나 링크", self.errors[0])

    def style_digest(self, head):
        scenes = design_check.Scenes("page.html", self.error)
        scenes.snapshot(f'<html><head>{head}</head><body><div id="a" data-screen="S" data-state="n"></div></body></html>')
        return scenes.style

    def test_attributes_of_shared_style_and_script_tags_change_the_review_digest(self):
        for tag, body in (("style", "p{}"), ("script", "go()")):
            with self.subTest(tag=tag):
                plain = self.style_digest(f"<{tag}>{body}</{tag}>")
                self.assertEqual(plain, self.style_digest(f"<{tag}>{body}</{tag}>"))
                self.assertNotEqual(plain, self.style_digest(f'<{tag} media="print">{body}</{tag}>'))

    def test_every_region_of_a_scene_needs_a_registration(self):
        design = self.write("docs/design/DESIGN.md", "# d\n")
        spec = self.write("docs/specs/a.md", "# s\n")
        mockup = self.write("docs/design/mockups/a.html",
                            '<div id="left" data-screen="S" data-state="n" data-region="left"></div>'
                            '<div id="right" data-screen="S" data-state="n" data-region="right"></div>')
        parser = design_check.check_html(mockup, {("S", "n")}, self.error)

        def index(*regions):
            self.errors.clear()
            rows = "".join(f"| [m](mockups/a.html) | [s](../specs/a.md) | S | n | {region} | Draft |"
                           f" [x](mockups/a.html#{region}) |\n" for region in regions)
            self.write("docs/design/README.md",
                       "| 문서 | 대상 화면 스펙 | 화면 ID | 화면 상태 | 영역 | 상태 | 화면·상태 바로가기 |\n"
                       "| --- | --- | --- | --- | --- | --- | --- |\n"
                       "| [d](DESIGN.md) | 없음 | 없음 | 없음 | 없음 | Draft | |\n" + rows)
            docs_check.parse.cache_clear()
            design_check.check_index(self.root, design, "Draft", None, {mockup: spec}, {mockup: parser},
                                     {}, None, self.error, self.error)
            return self.errors

        self.assertEqual(index("left"), ["목록에 없는 시안 장면: mockups/a.html S / n / right"])
        self.assertEqual(index("left", "right"), [])


if __name__ == "__main__":
    unittest.main(verbosity=2)

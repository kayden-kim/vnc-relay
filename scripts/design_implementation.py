# /// script
# requires-python = ">=3.11"
# dependencies = ["markdown-it-py==4.0.0", "mdurl==0.1.2", "tinycss2==1.5.1"]
# ///
"""Check dashboard and help CSS. Rust/CDP tests cover rendered controls.

A screen rule overrides a shared component when its selector names a protected class, or when it
ends in a `button` or `dialog` element without its own class or id and outranks a lone class
(for example `.actions button`). Other elements, `[type=...]` or `*` subjects without the element
name, `&` nesting on a bare element, and what a selector matches in the rendered page are not checked.
"""

from collections import Counter
from contextlib import closing
from pathlib import Path
import re
import sys
import tomllib

import tinycss2
from tinycss2.color4 import parse_color

if __name__ == "__main__":
    sys.dont_write_bytecode = True

from design_check import EVIDENCE, History
from docs_check import rows


SPACING = re.compile(r"(?:(?:margin|padding)(?:-(?:top|bottom|left|right|(?:block|inline)(?:-start|-end)?))?|(?:row-|column-)?gap)")
COLORS = re.compile(r"(?:.*-color|color|background(?:-image)?|border(?:-\w+)*|outline|(?:box|text)-shadow|fill|stroke)")
# Elements that only a shared component renders. Screens own plain inputs, selects and links.
SHARED_ELEMENTS = frozenset({"button", "dialog"})


def literal(tokens, spacing):
    for token in tokens:
        if token.type == "error":
            raise ValueError(f"CSS {token.source_line}행: {token.message}")
        if spacing:
            if token.type in ("dimension", "percentage") and token.value:
                return True
        elif token.type == "hash" or (token.type == "ident" and token.lower_value not in ("currentcolor", "transparent")
                                     and parse_color(token) is not None):
            return True
        if token.type == "function":
            if token.lower_name == "url":
                continue
            if not spacing and token.lower_name in ("rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklab", "oklch", "color"):
                channels = [item for item in token.arguments if item.type != "whitespace"]
                if channels and channels[0].type == "function" and channels[0].lower_name == "var" and len(channels[0].arguments) == 1:
                    if len(channels) == 1 or channels[1] == "/":
                        continue
                return True
            if literal(token.arguments, spacing):
                return True
        elif token.type == "() block" and literal(token.content, spacing):
            return True
    return False


def uses_shared_class(tokens, protected):
    for i, token in enumerate(tokens):
        if token == "." and i + 1 < len(tokens) and tokens[i + 1].type == "ident" and tokens[i + 1].value in protected:
            return True
        if token.type == "function" and token.lower_name != "not" and uses_shared_class(token.arguments, protected):
            return True
    return False


def compounds(prelude):
    """Yield each selector of a list as its compound selectors, split at the combinators."""
    parts, part = [], []
    for token in (*prelude, None):
        end = token is None or token == ","
        if end or token.type == "whitespace" or token in (">", "+", "~"):
            if part:
                parts.append(part)
                part = []
            if end and parts:
                yield parts
                parts = []
        elif token.type != "comment":
            part.append(token)


def outranks_element(compound):
    """True when the compound adds class-level or id specificity."""
    previous = None
    for i, token in enumerate(compound):
        if token.type in ("hash", "[] block") or token == ".":
            return True
        if previous == ":" and (i < 2 or compound[i - 2] != ":"):
            if token.type == "ident":
                return True
            if token.type == "function" and token.lower_name != "where":
                if token.lower_name not in ("is", "not", "has"):
                    return True
                if any(outranks_element(part) for parts in compounds(token.arguments) for part in parts):
                    return True
        previous = token
    return False


def shared_element(compound, elements):
    """True when the subject compound is a shared element with no class or id of its own."""
    if any(token == "." or token.type == "hash" for token in compound):
        return False
    if compound[0].type == "ident" and compound[0].lower_value in elements:
        return True
    return any(token.type == "function" and token.lower_name in ("is", "where")
               and any(shared_element(parts[-1], elements) for parts in compounds(token.arguments))
               for token in compound)


def declarations(nodes, protected, parents=(), shared=False, outranked=False):
    for node in nodes:
        if node.type == "error":
            raise ValueError(f"CSS {node.source_line}행: {node.message}")
        if node.type == "declaration":
            reasons = []
            if (shared or node.name in protected or node.important
                    or node.name.startswith(("--color-", "--space-", "--radius-", "--type-"))):
                reasons.append("공통 스타일 덮어쓰기" if not node.important else "!important")
            if SPACING.fullmatch(node.lower_name) and literal(node.value, True):
                reasons.append("간격 직접 지정")
            if (COLORS.fullmatch(node.lower_name) or node.name.startswith("--")) and literal(node.value, False):
                reasons.append("색상 직접 지정")
            if reasons:
                yield node.source_line, " → ".join(parents), node.serialize().strip(), ", ".join(reasons)
        elif node.content is not None:
            prefix = f"@{node.at_keyword}" if node.type == "at-rule" else ""
            selector = (prefix + tinycss2.serialize(node.prelude)).strip()
            nested = tinycss2.parse_blocks_contents(node.content, skip_whitespace=True, skip_comments=True)
            overrides, ranked = False, outranked
            if not prefix:
                elements = SHARED_ELEMENTS & protected
                overrides = uses_shared_class(node.prelude, protected)
                for parts in compounds(node.prelude):
                    ranks = outranked or any(outranks_element(part) for part in parts)
                    overrides = overrides or (ranks and shared_element(parts[-1], elements))
                    ranked = ranked or ranks
            yield from declarations(nested, protected, (*parents, selector), shared or overrides, ranked)


def css_exceptions(root, exceptions):
    if not exceptions:
        return {}
    design = root / "docs/design/DESIGN.md"
    definitions = list(rows(design))
    if not any(row.text("항목") == "상태" and row.text("값") == "Accepted" for row in definitions):
        raise ValueError("CSS 예외에는 채택된 DESIGN.md가 필요합니다.")
    scopes = {row.text("ID"): (row.text("화면 ID"), row.text("대상과 범위"))
              for row in definitions if "예외 기준" in row.cells}
    allowed = {}
    for entry in exceptions:
        key = entry["file"], entry["selector"], entry["declaration"]
        decision = entry["id"]
        if not re.fullmatch(r"DESIGN-EX-\d{3,}", decision) or decision not in scopes:
            raise ValueError(f"DESIGN.md에 없는 예외: {decision}")
        screen, scope = scopes[decision]
        if not screen or not scope or (entry.get("screen"), entry.get("scope")) != (screen, scope):
            raise ValueError(f"{decision}: DESIGN.md와 화면 ID·대상 범위가 다릅니다: {screen} / {scope}")
        # A matching selector alone cannot prove the CSS only affects the approved region.
        review = entry.get("review", "")
        if review == decision or not (EVIDENCE.fullmatch(review) or re.fullmatch(r"https?://[^/\s]+/\S+", review)):
            raise ValueError(f"{decision}: 실제 사용처의 범위를 수동 대조한 근거가 필요합니다: {screen} / {scope}")
        if key in allowed:
            raise ValueError(f"중복 예외: {key}")
        allowed[key] = f"{decision} ({screen} / {scope}, 수동 대조: {review})"
    return allowed


def _violations(text, protected):
    rules = tinycss2.parse_stylesheet(text, skip_comments=True, skip_whitespace=True)
    return declarations(rules, protected)


def _existing(history, commit, name, protected):
    kind, _, content = history.object(commit + b":" + history.prefix + name.encode())
    if kind == "missing":  # New file: an identical selector elsewhere does not cover it.
        return Counter()
    if kind != "blob":
        raise ValueError(f"CSS 기준 파일을 읽을 수 없습니다: {name}")
    return Counter((selector, declaration) for _, selector, declaration, _ in
                   _violations(content.decode("utf-8-sig"), protected))


def check_styles(root, config, screens=()):
    files = set()
    if not isinstance(config["css"], list):
        raise ValueError("css에는 파일 경로 패턴 목록이 필요합니다.")
    for pattern in config["css"]:
        if not isinstance(pattern, str) or Path(pattern).anchor or ".." in Path(pattern).parts or not pattern.endswith(".css"):
            raise ValueError(f"프로젝트 안의 CSS 경로가 필요합니다: {pattern}")
        matches = set(root.glob(pattern))
        for path in matches:
            if not path.is_file() or path.resolve() != path:
                raise ValueError(f"일반 CSS 파일이 아닙니다: {path}")
        if not matches:
            raise ValueError(f"CSS 검사 대상 없음: {pattern}")
        files.update(matches)
    protected = config["protected"]
    if not files or not isinstance(protected, list) or not protected or not all(
            isinstance(name, str) and re.fullmatch(r"[\w-]+", name) for name in protected):
        raise ValueError("css와 protected에 화면 CSS 경로와 보호할 클래스명·변수명을 지정하세요.")
    protected = set(protected)
    allowed = css_exceptions(root, config.get("exceptions", []))
    if screens:
        if unknown := set(screens) - {path.stem for path in files}:
            raise ValueError(f"알 수 없는 화면: {', '.join(sorted(unknown))}")
        files = {path for path in files if path.stem in screens}
        names = {path.relative_to(root).as_posix() for path in files}
        allowed = {key: value for key, value in allowed.items() if key[0] in names}
    errors = []
    unchanged = Counter()
    with closing(History(root)) as history:
        base = config.get("css_base")
        commit = None
        if base is not None:
            if not re.fullmatch(r"[0-9a-fA-F]{40}(?:[0-9a-fA-F]{24})?", base):
                raise ValueError("css_base에는 변경 전 커밋 전체 해시가 필요합니다.")
            kind, commit = history.commit(base)
            if kind != "commit" or commit.decode() != base.lower() or history.prefix is None:
                raise ValueError(f"CSS 기준 커밋을 확인할 수 없습니다: {base}")
            print(f"design-implementation: CSS 기준 {base}")
        for path in sorted(files):
            name = path.relative_to(root).as_posix()
            previous = None
            for line, selector, declaration, reason in _violations(path.read_text(encoding="utf-8-sig"), protected):
                if commit is not None and previous is None:
                    previous = _existing(history, commit, name, protected)
                key = selector, declaration
                existing = previous is not None and previous[key] > 0
                if existing:
                    previous[key] -= 1
                decision = allowed.pop((name, *key), None)
                message = f"{name}:{line}: {reason}: {selector} {{{declaration}}}"
                if decision:
                    print(f"예외 {decision}: {message}")
                elif existing:
                    unchanged[name] += 1
                else:
                    errors.append(message)
    for name, count in unchanged.items():
        print(f"기존 선언: {name} {count}건 (승인 예외 아님)")
    for key, decision in allowed.items():
        errors.append(f"일치하는 선언이 없는 예외 {decision}: {key}")
    print(f"design-implementation: CSS {len(files)}개, 오류 {len(errors)}개", flush=True)
    return errors


def main(root, screens=()):
    try:
        with (root / "design-check.toml").open("rb") as settings:
            config = tomllib.load(settings)
        if config.get("only") != "css":
            raise ValueError('이 저장소는 only = "css"로 검사합니다. 브라우저 시험은 cargo xtask gate에서 실행하세요.')
        errors = check_styles(root, config, screens)
    except (OSError, ValueError, KeyError, TypeError) as exc:
        print(f"design-implementation: {exc}", file=sys.stderr)
        return 1
    for error in errors:
        print(error, file=sys.stderr)
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main(Path(__file__).resolve().parents[1], sys.argv[1:]))

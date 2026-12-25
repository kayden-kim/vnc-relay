# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Check the RelayRegistry model, and that it still describes the code.

1. Compare every function in the SKILL.md coverage table with the sync commit.
2. Check the model within its bounds.
3. Check that each known defect breaks the property that it is meant to break.

Exit codes: 0 all good, 1 the model check failed, 2 covered code changed.
"""

import argparse
import difflib
import hashlib
import re
import shutil
import subprocess
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

SKILL = Path(__file__).resolve().parent
ROOT = SKILL.parents[2]
WORK = ROOT / ".work/tmp/relay-registry"

TLC_URL = "https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar"
TLC_SHA256 = "936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88"
TLC = ROOT / ".work/downloads/tla2tools-1.7.4.jar"

# Defect in the model: the bounds that reach it, and the property it must break.
DEFECTS = {
    "no_check_after_activation": ("Matching", "BlockReachesEveryone"),
    "check_before_activation": ("Matching", "BlockReachesEveryone"),
    "close_before_publish": ("Matching", "BlockReachesEveryone"),
    "waiter_not_flagged": ("Matching", "BlockReachesEveryone"),
    "deny_without_wake": ("Matching", "NoLostWake"),
    "match_trusts_flag": ("Matching", "DeniedNeverMatches"),
    "activate_ignores_shutdown": ("Matching", "NoLateSession"),
    "claim_guard_ignores_owner": ("Matching", "OneOccupant"),
    "owner_loss_without_completion": ("Sessions", "TerminationAnswered"),
}

VIOLATED = re.compile(r"(?:Invariant|property) (\w+) is violated")
FOUND = re.compile(r"(\d+) distinct states found, 0 states left on queue")
DEPTH = re.compile(r"depth of the complete state graph search is (\d+)")


def block(text, anchor):
    """The rustfmt block that starts at `anchor`, up to `}` at its own indent."""
    if anchor.startswith("fn "):
        start = re.compile(rf"^(\s*)(?:pub(?:\([^)]*\))? )?(?:async )?{re.escape(anchor)}\b")
    else:
        start = re.compile(rf"^(\s*)impl.* {re.escape(anchor)}\b")
    lines = text.splitlines()
    for first, line in enumerate(lines):
        if found := start.match(line):
            end = found[1] + "}"
            for last in range(first, len(lines)):
                if lines[last] == end:
                    return lines[first : last + 1]
    return None


def changed_functions():
    skill = (SKILL / "SKILL.md").read_text(encoding="utf-8")
    sync = re.search(r"동기화 커밋: `([0-9a-f]{40})`", skill)
    covered = re.findall(r"^\| `([^`]+\.rs)` \| `([^`]+)` \|", skill, re.M)
    if not sync or not covered:
        sys.exit("SKILL.md에서 동기화 커밋이나 대상 표를 찾지 못했습니다.")
    then, now = {}, {}
    for path in {path for path, _ in covered}:
        shown = subprocess.run(
            ["git", "show", f"{sync[1]}:{path}"], cwd=ROOT, capture_output=True, encoding="utf-8"
        )
        if shown.returncode:
            sys.exit(f"동기화 커밋에서 {path}을(를) 읽지 못했습니다: {shown.stderr.strip()}")
        then[path] = shown.stdout
        file = ROOT / path
        now[path] = file.read_text(encoding="utf-8") if file.is_file() else ""
    changed = []
    for path, anchor in covered:
        before, after = block(then[path], anchor), block(now[path], anchor)
        if before is None:
            sys.exit(f"동기화 커밋의 {path}에 `{anchor}`이(가) 없습니다. 대상 표를 고치세요.")
        if before != after:
            changed.append((path, anchor, before, after))
    print(f"코드 대조: 대상 {len(covered)}개 중 {len(changed)}개 변경 (동기화 커밋 {sync[1][:7]})")
    for path, anchor, before, after in changed:
        print(f"\n[변경] {path} `{anchor}`")
        if after is None:
            print("  이름이 바뀌었거나 없어졌습니다.")
            continue
        for line in difflib.unified_diff(before, after, "동기화 커밋", "현재", lineterm="", n=3):
            print("  " + line)
    return bool(changed)


def fetch_tlc():
    if not TLC.is_file():
        TLC.parent.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(TLC_URL, timeout=60) as reply:
            TLC.write_bytes(reply.read())
    if hashlib.sha256(TLC.read_bytes()).hexdigest() != TLC_SHA256:
        sys.exit(f"{TLC}의 SHA-256이 다릅니다. 파일을 지우고 다시 실행하세요.")


def run_tlc(bounds, defect="none", workers="auto"):
    """Returns the name of the violated property, or None, and the TLC log."""
    name = bounds if defect == "none" else defect
    here = WORK / name
    shutil.rmtree(here, ignore_errors=True)
    here.mkdir(parents=True)
    shutil.copy(SKILL / "RelayRegistry.tla", here)
    config = (SKILL / f"{bounds}.cfg").read_text(encoding="utf-8")
    (here / "RelayRegistry.cfg").write_text(
        config.replace('Break = "none"', f'Break = "{defect}"'), encoding="utf-8"
    )
    java = shutil.which("java")
    if not java:
        sys.exit("Java 11 이상이 필요합니다. `java`를 PATH에 두세요.")
    done = subprocess.run(
        [java, "-XX:+UseParallelGC", "-Djava.io.tmpdir=.", "-cp", str(TLC), "tlc2.TLC",
         "-workers", workers, "-metadir", "states", "-config", "RelayRegistry.cfg",
         "RelayRegistry.tla"],
        cwd=here, capture_output=True, encoding="utf-8", errors="replace",
    )  # fmt: skip
    log = done.stdout + done.stderr
    (here / "tlc.log").write_text(log, encoding="utf-8")
    shutil.rmtree(here / "states", ignore_errors=True)
    violated = VIOLATED.search(log)
    if not violated and not (done.returncode == 0 and FOUND.search(log)):
        sys.exit(f"{log}\nTLC가 검사를 끝내지 못했습니다: {here / 'tlc.log'}")
    return violated and violated[1], log


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--full", action="store_true", help="가장 큰 범위도 검사한다(수 분).")
    options = parser.parse_args()

    drifted = changed_functions()
    fetch_tlc()
    failed = False

    print("\n모델 검사")
    for bounds in ["Matching", "Sessions"] + ["Full"] * options.full:
        violated, log = run_tlc(bounds)
        if violated:
            failed = True
            # Only one worker is certain to find the shortest path first.
            violated, log = run_tlc(bounds, workers="1")
            print(f"  {bounds}: 실패, {violated} 위반\n{log[log.index('Error:'):]}")
        else:
            states, depth = int(FOUND.search(log)[1]), DEPTH.search(log)[1]
            print(f"  {bounds}: 통과, 상태 {states:,}개, 깊이 {depth}")

    print("\n고장 검출")
    with ThreadPoolExecutor(4) as pool:
        runs = {
            defect: pool.submit(run_tlc, bounds, defect, "2")
            for defect, (bounds, _) in DEFECTS.items()
        }
    for defect, (_, expected) in DEFECTS.items():
        violated, _ = runs[defect].result()
        failed |= violated != expected
        verdict = "검출" if violated == expected else f"실패, 기대 {expected}"
        print(f"  {defect}: {verdict} ({violated})")

    print(f"\n로그: {WORK.relative_to(ROOT).as_posix()}/<이름>/tlc.log")
    if failed:
        print("판정: 실패")
        return 1
    if drifted:
        print("판정: 대상 코드가 바뀌었습니다. 이 결과는 동기화 커밋의 코드에 대한 것입니다.")
        return 2
    print("판정: 통과")
    return 0


if __name__ == "__main__":
    sys.exit(main())

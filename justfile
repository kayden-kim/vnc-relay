set windows-shell := ["cmd.exe", "/D", "/C"]

# 공개 타깃 목록
default:
    @just --list

# 로컬 Markdown 링크·문서 목록과 요구사항·시나리오 연결 검사
docs-check:
    @uv run --script scripts/docs_check.py

# 스크립트마다 별도 환경을 만들면 같은 검사도 실행과 집계 시 PATH가 달라진다.
# `uv run --with`는 실행할 때마다 임의 이름의 환경을 PATH에 넣어 결과를 재사용할 수 없다.
formal_python := 'uvx --python ">=3.11" --with jsonschema==4.25.1 --with markdown-it-py==4.0.0 --with mdurl==0.1.2 --with PyYAML==6.0.3 --with websockets==15.0.1 python'
# 규칙 목록을 채택한 프로젝트는 '--require-inventory'로 고정한다.
formal_inventory := '--require-inventory'
# 이전 기준과 이번 결과를 생성할 프로젝트 타깃을 고정한다. 현재 목록에서 추론하지 않는다.
# 설계 묶음 하나가 결함 변형용 JVM을 최대 3개까지 동시에 실행한다.
# 실제 Chromium의 종료 확인과 미리보기 화면 생성은 다른 검사와 겹치지 않게 한다.
formal_evidence := '--jobs 2 --serial testkit/generated --serial trends/generated'

# 규칙·시나리오·검사·입력 변경의 검토 범위 조회. 실행 근거를 만들지 않는다.
formal-impact *args:
    @{{formal_python}} scripts/formal_impact.py {{ if args =~ '^(--(json|(rule|scenario|check|path|baseline|since) [\p{L}\p{N}_./:-]+)( |$))*$' { args } else { error("조회 옵션과 식별자·경로를 확인하세요.") } }}

# 실행 명세 생성·대조. --observe 또는 --observe-partial을 지정할 때만 검사 명령을 실행한다.
formal-manifest *args:
    @{{formal_python}} scripts/formal_manifest.py {{formal_inventory}} {{ if args =~ '^[A-Za-z0-9_./= -]*$' { args } else { error("경로와 옵션을 확인하세요. 복잡한 인수는 --commands 파일을 쓰세요.") } }}

# 마지막 코드 대조 이후 검토 후보 조회. 변경 후보가 있으면 1, 확인 불가면 2.
formal-sync *args:
    @uv run --script scripts/formal_sync.py {{ if args =~ '^(--(json|subsystem [A-Za-z0-9][A-Za-z0-9_-]*|skill verify-[A-Za-z0-9_-]+)( |$))*$' { args } else { error("대조 옵션과 서브시스템 이름을 확인하세요.") } }}

# 설계: 변경된 모델과 증명 실행 (--plan, --fresh, --subsystem 이름)
formal *args:
    @{{formal_python}} scripts/formal.py {{formal_inventory}} {{ if args =~ '^[A-Za-z0-9_./ -]*$' { args } else { error("설계 검증 옵션과 서브시스템 이름을 확인하세요.") } }} --scope formal

# 개발 전용: 제품의 테스트 러너를 직접 호출한다. 완료 근거는 만들지 않는다.
properties-dev suite="relay-stream":
    @echo properties-dev: development only - no completion evidence
    @{{ if suite == "relay-stream" { "cargo test --manifest-path tests/properties/relay-stream/Cargo.toml --locked --offline --target-dir target/properties/relay-stream" } else if suite =~ '^[a-z][a-z0-9-]*$' { formal_python + " scripts/property_suite.py " + suite } else { error("시험 폴더 이름을 확인하세요.") } }}

# 구현: 실제 제품 코드의 속성 테스트를 언어별 도구로 실행
properties *args:
    @{{formal_python}} scripts/formal.py {{formal_inventory}} {{ if args =~ '^(--(plan|changed|require-inventory|jobs [0-9]+|serial [A-Za-z0-9_./-]+|subsystem [A-Za-z0-9][A-Za-z0-9_-]*)( |$))*$' { args } else { error("속성 테스트 옵션과 서브시스템 이름을 확인하세요.") } }} --scope properties

# 구현: 더 많은 입력이나 긴 동작 시퀀스를 별도 명세로 실행
properties-extended *args:
    @{{formal_python}} scripts/formal.py {{formal_inventory}} {{ if args =~ '^(--(plan|changed|require-inventory|jobs [0-9]+|serial [A-Za-z0-9_./-]+|subsystem [A-Za-z0-9][A-Za-z0-9_-]*)( |$))*$' { args } else { error("속성 테스트 옵션과 서브시스템 이름을 확인하세요.") } }} --scope properties-extended

# 채택 시나리오·검증 규칙·경계조건 집계. 검증기를 실행하지 않는다.
formal-coverage *args:
    @{{formal_python}} scripts/formal_coverage.py {{ if args =~ '^(--(complete|current|strict|check|require-reviewed|(guard|guard-history|results|expected-runs|mutations|scenario-baseline|scenario-results) [[:alnum:]_./-]+)( |$))*$' { args } else { error("집계 옵션과 보고서 경로를 확인하세요.") } }}

# formal_evidence는 명령줄에 펼치지 않고 환경 변수로 넘기며 formal_guard.py만 해석한다.
# 제품 verify에 연결한다. 정상 검사 → 일반 시험·결함 주입 → 완료 판정
formal-verify: (_formal-verify formal_evidence)
_formal-verify $FORMAL_EVIDENCE:
    @{{formal_python}} scripts/formal_verify.py --evidence-env

# 이전 채택 커밋 또는 대상 브랜치와 현재 디자인 비교
design-compare base:
    @uv run --script scripts/design_catalog.py --compare "{{ if base =~ '^[[:alnum:]_./-]+$' { base } else { error('기준 브랜치 이름 또는 커밋 해시가 필요합니다.') } }}"

# 스펙에 원본을 연결한 화면별 HTML 시안 생성
design-mockups:
    @uv run --script scripts/design_catalog.py --mockups

# DESIGN.md 상태에 맞춰 docs/design/catalog/ 생성
design-catalog:
    @uv run --script scripts/design_catalog.py

# 디자인 선택·시안·카탈로그를 대조한 뒤 제품 CSS 검사
design-check: docs-check _design-docs _design-catalog design-implementation

# 화면 CSS 검사. 수정 중에는 화면 이름(app, login, help, site)을 지정한다.
design-implementation *screens:
    @uv run --script scripts/design_implementation.py {{ if screens =~ '^[A-Za-z0-9_ -]*$' { screens } else { error('화면 이름은 영문·숫자·밑줄·붙임표로 지정하세요.') } }}

# 루트 워크스페이스 밖의 속성 시험 서식·린트
properties-check:
    @{{formal_python}} scripts/property_rust.py --check
    @cargo fmt --manifest-path tests/properties/relay-stream/Cargo.toml --check
    @cargo clippy --manifest-path tests/properties/relay-stream/Cargo.toml --locked --offline --target-dir target/properties/relay-stream --all-targets --all-features -- -D warnings

# 디자인, 설계, 구현 속성, 제품 게이트를 각각 한 번 실행
verify: design-check properties-check formal-verify
    @cargo xtask gate

_design-docs:
    @uv run --script scripts/design_check.py

_design-catalog:
    @uv run --script scripts/design_catalog.py --check

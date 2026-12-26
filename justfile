set windows-shell := ["cmd.exe", "/D", "/C"]

# 공개 타깃 목록
default:
    @just --list

# 로컬 Markdown 링크·문서 목록과 요구사항·시나리오 연결 검사
docs-check:
    @uv run --script scripts/docs_check.py

# 검토한 형식 검증 규칙·경계조건 집계 (검증기 실행·이전 결과 자동 반영 안 함)
formal-coverage:
    @uv run --script scripts/formal_coverage.py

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

# 화면 CSS 검사. 실제 브라우저 시험은 cargo xtask gate에서 한 번 실행한다.
design-implementation:
    @uv run --script scripts/design_implementation.py

# 디자인과 제품의 전체 로컬 자동 검사
verify: design-check
    @cargo xtask gate

_design-docs:
    @uv run --script scripts/design_check.py

_design-catalog:
    @uv run --script scripts/design_catalog.py --check

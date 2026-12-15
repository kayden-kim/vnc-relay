---
version: alpha
name: "VNC Relay 운영 대시보드"
description: "참고 이미지(밝은 회녹색 바탕 위 흰 카드 격자, 청록·녹색 차트 색)와 shadcn/ui의 의미 토큰·컴포넌트 형태를 따른 운영 도구용 라이트 테마 디자인 기준(Accepted). 메뉴는 녹색 기운만 남긴 검정에 가까운 상단 막대에 둔다. 화면 문구는 한국어·영어다. 글꼴은 실행파일에 넣은 Pretendard이고 굵기는 400·700만 쓴다."
colors:
  background: "#f4f6f5"
  foreground: "#0d1a15"
  card: "#ffffff"
  muted: "#eef2f0"
  muted-foreground: "#58665f"
  border: "#e1e7e4"
  input: "#7d8a84"
  ring: "#12352b"
  primary: "#12352b"
  primary-foreground: "#ffffff"
  primary-hover: "#1e4a3d"
  link: "#0f7048"
  destructive: "#b42323"
  destructive-foreground: "#ffffff"
  destructive-hover: "#931b1b"
  destructive-bg: "#fdeeee"
  destructive-border: "#f2c4c4"
  success: "#166342"
  success-bg: "#e4f4eb"
  success-border: "#b5dec6"
  info: "#0b6173"
  info-bg: "#e3f2f5"
  info-border: "#b3dbe4"
  warning: "#8a4a00"
  warning-bg: "#fdf3dc"
  warning-border: "#efd497"
  neutral: "#47544e"
  neutral-bg: "#eaefec"
  neutral-border: "#d5ddd9"
  navbar: "#0b1210"
  navbar-foreground: "#eef3f0"
  navbar-muted-foreground: "#9eaca6"
  navbar-accent: "#1c2723"
  navbar-primary: "#5fd39a"
  navbar-ring: "#ffffff"
  navbar-brand: "#ffffff"
  chart-1: "#62b6c8"
  chart-2: "#4fb488"
  chart-line-1: "#1f7f94"
  chart-line-2: "#2a8a5a"
  chart-line-3: "#b36a00"
  gauge: "#2a8b9f"
  gauge-track: "#e2eae7"
  overlay: "#0d1a1580"
  shadow: "#0d1a1514"
typography:
  heading-page:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 24px
    fontWeight: 700
    lineHeight: 1.5
    letterSpacing: -0.03em
  heading-card:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 16px
    fontWeight: 700
    lineHeight: 1.5
    letterSpacing: -0.03em
  body:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: -0.03em
  body-strong:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 14px
    fontWeight: 700
    lineHeight: 1.5
    letterSpacing: -0.03em
  body-numeric:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: -0.03em
    fontFeature: "'tnum'"
  label:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: -0.03em
  badge:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 12px
    fontWeight: 400
    lineHeight: normal
    letterSpacing: -0.03em
  button:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 14px
    fontWeight: 400
    lineHeight: normal
    letterSpacing: -0.03em
  button-strong:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 14px
    fontWeight: 700
    lineHeight: normal
    letterSpacing: -0.03em
  input:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 16px
    fontWeight: 400
    lineHeight: normal
    letterSpacing: -0.03em
  # 설정 목록 입력용 고정폭 단계.
  input-data:
    fontFamily: "ui-monospace, 'SF Mono', 'Cascadia Mono', Consolas, 'Liberation Mono', monospace"
    fontSize: 16px
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: 0
  data:
    fontFamily: "ui-monospace, 'SF Mono', 'Cascadia Mono', Consolas, 'Liberation Mono', monospace"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: 0
    fontFeature: "'tnum'"
  metric:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 28px
    fontWeight: 700
    lineHeight: 1.5
    letterSpacing: -0.03em
    fontFeature: "'tnum'"
  # 도움말 사이트의 본문·절 제목·코드 단계.
  prose:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 16px
    fontWeight: 400
    lineHeight: 1.75
    letterSpacing: -0.01em
  heading-section:
    fontFamily: "Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif"
    fontSize: 20px
    fontWeight: 700
    lineHeight: 1.5
    letterSpacing: -0.03em
  code:
    fontFamily: "ui-monospace, 'SF Mono', 'Cascadia Mono', Consolas, 'Liberation Mono', monospace"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 1.6
    letterSpacing: 0
spacing:
  xs: 4px
  sm: 8px
  md: 12px
  lg: 16px
  xl: 24px
  2xl: 32px
  control-height: 36px
  control-height-sm: 32px
  control-height-touch: 44px
  target-min: 24px
  content-max: 1440px
  appbar-height: 56px
  brand-size: 32px
  border-width: 1px
  indicator-width: 3px
  focus-ring-width: 2px
  focus-ring-offset: 2px
  shadow-y: 1px
  shadow-blur: 3px
  mark-size: 10px
  icon-size: 16px
  icon-size-sm: 14px
  icon-stroke: 1.75px
  gauge-size: 120px
  gauge-stroke: 12px
  chart-height: 160px
  chart-stroke: 2px
  metric-card-min: 224px
  label-col: 128px
  kv-label-col: 160px
  alert-text-min: 192px
  index-min: 240px
  login-max: 400px
  dialog-max: 480px
  # 도움말 사이트의 목차 폭과 본문 최대 폭.
  sidebar-width: 280px
  prose-max: 760px
rounded:
  sm: 6px
  md: 8px
  lg: 10px
  xl: 14px
  mark: 3px
components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.primary-foreground}"
    typography: "{typography.button-strong}"
    rounded: "{rounded.md}"
    padding: "{spacing.lg}"
    height: "{spacing.control-height}"
  button-primary-hover:
    backgroundColor: "{colors.primary-hover}"
    textColor: "{colors.primary-foreground}"
  button-outline:
    backgroundColor: "{colors.card}"
    textColor: "{colors.foreground}"
    typography: "{typography.button}"
    rounded: "{rounded.md}"
    padding: "{spacing.lg}"
    height: "{spacing.control-height}"
  button-outline-hover:
    backgroundColor: "{colors.muted}"
    textColor: "{colors.foreground}"
  button-ghost:
    backgroundColor: "{colors.background}"
    textColor: "{colors.foreground}"
    typography: "{typography.button}"
    rounded: "{rounded.md}"
    padding: "{spacing.md}"
    height: "{spacing.control-height}"
  button-ghost-hover:
    backgroundColor: "{colors.muted}"
    textColor: "{colors.foreground}"
  button-destructive:
    backgroundColor: "{colors.destructive}"
    textColor: "{colors.destructive-foreground}"
    typography: "{typography.button-strong}"
    rounded: "{rounded.md}"
    padding: "{spacing.lg}"
    height: "{spacing.control-height}"
  button-destructive-hover:
    backgroundColor: "{colors.destructive-hover}"
    textColor: "{colors.destructive-foreground}"
  input:
    backgroundColor: "{colors.card}"
    textColor: "{colors.foreground}"
    typography: "{typography.input}"
    rounded: "{rounded.md}"
    padding: "{spacing.md}"
    height: "{spacing.control-height}"
  card:
    backgroundColor: "{colors.card}"
    textColor: "{colors.foreground}"
    typography: "{typography.body}"
    rounded: "{rounded.xl}"
    padding: "{spacing.xl}"
  stat:
    backgroundColor: "{colors.card}"
    textColor: "{colors.foreground}"
    typography: "{typography.metric}"
  navbar:
    backgroundColor: "{colors.navbar}"
    textColor: "{colors.navbar-foreground}"
    typography: "{typography.body-strong}"
    height: "{spacing.appbar-height}"
  navbar-item-active:
    backgroundColor: "{colors.navbar-accent}"
    textColor: "{colors.navbar-foreground}"
    rounded: "{rounded.md}"
  navbar-item:
    backgroundColor: "{colors.navbar}"
    textColor: "{colors.navbar-muted-foreground}"
    rounded: "{rounded.md}"
  lang-select:
    backgroundColor: "{colors.navbar}"
    textColor: "{colors.navbar-foreground}"
    typography: "{typography.button}"
    rounded: "{rounded.md}"
    height: "{spacing.control-height}"
  gauge:
    backgroundColor: "{colors.gauge-track}"
    textColor: "{colors.gauge}"
    size: "{spacing.gauge-size}"
  chart:
    backgroundColor: "{colors.card}"
    textColor: "{colors.muted-foreground}"
    typography: "{typography.label}"
    height: "{spacing.chart-height}"
  chart-empty:
    backgroundColor: "{colors.background}"
    textColor: "{colors.muted-foreground}"
    typography: "{typography.body}"
    rounded: "{rounded.md}"
    height: "{spacing.chart-height}"
  badge-success:
    backgroundColor: "{colors.success-bg}"
    textColor: "{colors.success}"
    typography: "{typography.badge}"
    rounded: "{rounded.sm}"
    padding: "{spacing.xs}"
  badge-info:
    backgroundColor: "{colors.info-bg}"
    textColor: "{colors.info}"
    typography: "{typography.badge}"
    rounded: "{rounded.sm}"
    padding: "{spacing.xs}"
  badge-warning:
    backgroundColor: "{colors.warning-bg}"
    textColor: "{colors.warning}"
    typography: "{typography.badge}"
    rounded: "{rounded.sm}"
    padding: "{spacing.xs}"
  badge-destructive:
    backgroundColor: "{colors.destructive-bg}"
    textColor: "{colors.destructive}"
    typography: "{typography.badge}"
    rounded: "{rounded.sm}"
    padding: "{spacing.xs}"
  badge-neutral:
    backgroundColor: "{colors.neutral-bg}"
    textColor: "{colors.neutral}"
    typography: "{typography.badge}"
    rounded: "{rounded.sm}"
    padding: "{spacing.xs}"
  alert-info:
    backgroundColor: "{colors.info-bg}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.lg}"
    padding: "{spacing.lg}"
  alert-warning:
    backgroundColor: "{colors.warning-bg}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.lg}"
    padding: "{spacing.lg}"
  alert-destructive:
    backgroundColor: "{colors.destructive-bg}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.lg}"
    padding: "{spacing.lg}"
  alert-neutral:
    backgroundColor: "{colors.neutral-bg}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.lg}"
    padding: "{spacing.lg}"
---

# VNC Relay 운영 대시보드 디자인 기준

## Overview

이 문서는 운영 대시보드의 공통 시각 기준을 정하는 디자인 시스템이다. `docs/design/DESIGN.md`에 둔다. 화면 동작은 [대시보드 화면 스펙](../specs/dashboard.md)이, 교환 형식은 [관리 API v1 계약](../contracts/management-api-v1.md)이 정한다. 이 문서는 동작과 문구를 새로 정하지 않고 색·글꼴·간격·배치만 정한다.

**이 문서는 이전 디자인을 새 문서 형식으로 옮긴 채택본이다.** 사용자가 2026-12-15에 새 선택 ID·컴포넌트·카탈로그용 토큰과 [디자인 목록](README.md)의 시안 행을 채택했다. 시각 값은 「이전 채택 커밋」의 정의와 같다. 메트릭 화면 확장은 사용자 결정 2026-11-19, 접속 출처와 주소 차단 확장은 2026-11-20 채택 기록을 보존한다. 다른 결정도 [이전 채택 이력](README.md#이전-채택-이력)에서 찾을 수 있다.


| 항목 | 값 |
| --- | --- |
| 상태 | Accepted |
| 이전 채택 커밋 | c81314be513812541cc4fecf526c5c41d41429cc |
| 적용 대상 | 운영 대시보드(SCR-001 운영 현황, SCR-002 세션 상세, SCR-003 관리자 로그인, SCR-004 설정 보기, SCR-005 동적 설정 편집, SCR-006 로그, SCR-007 메트릭, SCR-008 접속 출처), 도움말 사이트. 라이트 테마만 둔다. Windows 트레이 앱의 알림 영역 아이콘도 [아이콘 규칙](#아이콘-규칙)의 브랜드 표식을 따른다 |
| 채택 근거 | 사용자 결정 2026-12-15. 새 형식의 선택 ID(LAY-001~004, PAT-001~007, DESIGN-EX-001~003), 컴포넌트(Button·Badge·Input·Alert), [카탈로그용 토큰](examples/tokens.json) 변환과 [디자인 목록](README.md)의 시안 11행 |
| 적용 시작일 | 2026-12-15 |
| 관련 PRD·스펙 | [PRD](../requirements/PRD.md) FR-06·AC-31, [대시보드 화면 스펙](../specs/dashboard.md) DASH-015·DASH-021·DASH-023. 트레이 아이콘은 PRD FR-10과 [Windows 트레이 앱 스펙](../specs/windows-tray.md)의 공통 시각 기준 |
| 관련 아키텍처 문서·ADR | [공통 컴포넌트 설계](../architectures/dashboard-components.md), [xtask 모듈 설계](../architectures/xtask.md). 관련 ADR은 없다. 정적 HTML·JS 선택은 [PRD 확정 기준](../requirements/PRD.md#확정-기준)이 정한다 |
| 기준 시안 | [대시보드](mockups/dashboard.html)와 [도움말](mockups/help-site.html) 시안. 채택 범위와 시안 버전은 [디자인 목록](README.md)에 있다 |
| 토큰 원본 | [카탈로그용 토큰](examples/tokens.json) |
| 추가 테마 | 없음 |
| 공통 표현 스타일 | [시각 예시 CSS](examples/expressions.css) |
| 시각 카탈로그 | [카탈로그](catalog/index.html) |
| 컴포넌트 미리보기 | `web/dashboard/preview/`. `cargo xtask dashboard-serve`로 띄운다. 로컬 전용이며 실행 파일에 넣지 않는다. 명세의 컴포넌트를 상태별로 보여 준다 |
| 명세·도구 버전 | [DESIGN.md 명세](https://github.com/google-labs-code/design.md/blob/main/docs/spec.md) `version: alpha`. 카탈로그 생성기는 [저장소 스크립트](../../scripts/design_catalog.py)를 사용한다 |

제품 토큰의 원본은 이 문서의 YAML이다. [카탈로그용 형식으로 변환하는 방법](../conventions/frontend.md#시각-카탈로그-원본과-생성)은 프런트엔드 컨벤션을 따른다.

### 현행 선택 기준

아래 ID는 이전 채택본의 시각 구성을 새 형식으로 나눈 현행 기준이다. 예시는 실제 화면과 비교할 수 있는 정적 조각이다. 장면과 구현 원본은 별도로 연결한다.

| 선택 ID | 이름 | 적용 범위 | 허용 배치 | 기본 조합 | 전환 조건 | 피할 대안과 이유 | 대표 화면·원본 | 시각 예시 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| LAY-001 | 운영 앱 틀 | 인증된 대시보드 SCR-001·002·004~008, 320px 이상 | 없음 | 상단 막대(브랜드, 주 메뉴, 도움말·언어·로그아웃), 본문 머리말, 화면별 카드. 이동해도 상단 막대의 항목·순서를 유지한다 | 1024px 미만: 브랜드 이름은 화면에서만 감추고 주 메뉴를 둘째 줄로 옮기며 카드를 한 열로 쌓는다. 활성·최근 종료 목록의 폭은 PAT-002를 따른다 | 왼쪽 메뉴는 표 공간을 줄인다. 모바일에서 메뉴를 숨기지 않는다 | [SCR-001 정상](mockups/dashboard.html#scr001-normal), [앱 틀](../../web/dashboard/app/index.html), [공통 CSS](../../web/dashboard/app/styles/components.css) | [운영 앱 틀](examples/LAY-001.html) |
| LAY-002 | 로그인 화면 | SCR-003, 인증 전, 320px 이상 | 없음 | 상단 막대 없이 도움말·언어 선택을 카드 위 오른쪽에 두고 카드 제목 왼쪽에 브랜드 표식을 둔다. 입력과 로그인은 전체 폭 | 1024px 미만은 조작 높이 `spacing.control-height-touch`. 카드 최대 폭 `spacing.login-max`를 유지한다 | 보호 화면의 탐색을 노출하면 로그인 전 할 수 없는 행동이 보인다 | [SCR-003 입력](mockups/dashboard.html#scr003-input), [로그인 CSS](../../web/dashboard/login/login.css) | [로그인 화면](examples/LAY-002.html) |
| LAY-003 | 도움말 읽기 | HLP-001, 공개 도움말 책, 320px 이상 | 없음 | 스크롤되는 상단 막대 아래 목차 열과 본문 열. 검색은 기존 본문 열 위. 본문 글 상자 최대 폭 `spacing.prose-max` | 1080px 이상은 독립 목차 열(펼침 기본). 1080px 미만은 목차를 기본으로 숨기고 열면 본문 위에 쌓는다. 데스크톱의 숨김 선택에도 본문 열 폭 제한은 유지 | 목차를 본문에 덮으면 내용과 키보드 초점이 가려진다 | [HLP-001 목차 펼침](mockups/help-site.html#hlp001-desktop-ko), [책 테마 CSS](../../web/help/theme/help.css) | [도움말 읽기](examples/LAY-003.html) |
| LAY-004 | 도움말 진입 카드 | HLP-002·003, 공개 사이트 루트·없는 페이지, 320px 이상 | 없음 | 중앙 브랜드 표식과 카드. 두 언어의 제목·안내와 두 선택을 같은 무게로 보인다 | 1080px 미만은 두 링크를 세로로 쌓고 터치 높이를 쓴다. 넓을 때는 같은 폭으로 나란히 둔다 | 한국어·English 가운데 하나를 주요 버튼으로 칠하지 않는다 | [HLP-002 기본](mockups/help-site.html#hlp002-default), [HLP-003 기본](mockups/help-site.html#hlp003-default), [진입 CSS](../../web/help/site/assets/site.css) | [도움말 진입 카드](examples/LAY-004.html) |
| PAT-001 | 조회 머리말과 상태 | SCR-001·002·004·006~008의 조회 | LAY-001 | 제목·마지막 성공 갱신, 해당 화면의 조회 도구, 머리말 아래 상태 안내 순서. 오류에서 마지막 성공 데이터와 새 실패를 구별한다 | 1024px 미만은 제목·갱신 시각과 도구를 쌓는다. 첫 조회 전과 첫 실패는 모르는 값을 0으로 표시하지 않는다. 이전 성공 조회가 있으면 실패 시 이전 값·시각을 유지한다 | 실패를 0이나 빈 목록으로 보이면 운영자가 실제 연결 상태를 오해한다 | [이전 데이터가 있는 조회 실패](mockups/dashboard.html#scr001-failed), [공통 알림·배지 CSS](../../web/dashboard/app/styles/components.css) | [조회 머리말과 상태](examples/PAT-001.html) |
| PAT-002 | 표와 카드 목록 | SCR-001·007·008의 운영 데이터 표 | LAY-001 | 카드 제목 아래 표. 숫자 열은 오른쪽, 방향별 전송량 묶음은 왼쪽. 좁은 배치에서도 필드·행 순서와 표의 접근성 의미를 유지한다 | 모든 대상 표는 1024px 미만에 카드 목록. 활성 세션·최근 종료 목록은 더 높은 1440px 경계를 먼저 적용한다 | 열 숨김·페이지 가로 스크롤은 주소와 수량 비교에 필요한 정보를 가린다 | [SCR-001 정상](mockups/dashboard.html#scr001-normal), [공통 표 CSS](../../web/dashboard/app/styles/components.css) | [표와 카드 목록](examples/PAT-002.html) |
| PAT-003 | 영향 확인 대화상자 | SCR-002 세션 종료, SCR-005 변경 적용, SCR-008 주소 차단·해제 | LAY-001 | 대상·영향, 취소, 완료 결과가 분명한 확인 버튼 순서. 대상 화면을 뒤에 두고 작업을 혼동하지 않게 한다 | 종료·차단 확인은 destructive, 설정 적용·차단 해제는 primary. 1024px 미만에는 취소를 위로 쌓는다. 요청 중에는 해당 동작의 중복 실행을 막는다 | 위험 색을 행마다 쓰면 실제 실행 확인이 눈에 띄지 않는다 | [종료 확인](mockups/dashboard.html#scr002-dialog), [주소 차단 확인](mockups/dashboard.html#scr008-deny-block-dialog-ko), [대화상자 CSS](../../web/dashboard/app/styles/components.css) | [영향 확인 대화상자](examples/PAT-003.html) |
| PAT-004 | 설정 키 묶음 | SCR-004 설정 보기, SCR-005 동적 설정 편집 | LAY-001 | 제목 아래 계약 순서로 키 묶음을 두고 각 키와 실행 값 또는 편집 입력을 연결한다. 키는 고정 폭으로 보인다 | 보기에서는 편집 가능 여부와 파일 상태를 안내한다. 편집에서 숫자·목록은 용도별 입력으로 표시하며 검증 오류는 해당 입력·줄 아래에 둔다 | 파일 값과 실행 값을 같은 뜻으로 표시하면 현재 적용 상태를 오해한다 | [설정 보기](mockups/dashboard.html#scr004-normal-ko), [동적 설정 편집](mockups/dashboard.html#scr005-editable-ko), [공통 CSS](../../web/dashboard/app/styles/components.css) | [설정 키 묶음](examples/PAT-004.html) |
| PAT-005 | 로그 필터와 결과 | SCR-006 최근 로그 조회 | LAY-001 | 수준·사건 이름·값 검색 도구를 목록 위에 둔다. 결과 제목과 행의 자세히 열기 위치는 유지한다 | 좁은 폭은 도구를 쌓는다. 세션 지정으로 들어오면 세션 필터를 보이고, 빈 결과와 보관 꺼짐은 각각 구분한다 | 필터를 결과 아래 두거나 조회 실패를 빈 결과처럼 표시하면 다음 행동을 고르기 어렵다 | [로그 정상 장면](mockups/dashboard.html#scr006-normal-ko), [공통 CSS](../../web/dashboard/app/styles/components.css) | [로그 필터와 결과](examples/PAT-005.html) |
| PAT-006 | 도움말 검색 | HLP-001 현재 언어 책 검색 | LAY-003 | 본문 열 맨 위 카드에 제목·닫기, 입력·도움말, 상태·결과 순서. 결과는 장과 절 링크, 발췌로 보인다 | 2자 미만은 도움말만, 로딩·실패면 상태 안내를 우선 표시한다. 결과가 있으면 결과 수와 일치 부분을 보인다. 좁은 폭 조작 높이는 44px | 검색 모달이나 카드 안 별도 스크롤은 현재 장과의 관계를 숨긴다 | [검색 결과](mockups/help-site.html#hlp001-search-results-ko), [책 테마 CSS](../../web/help/theme/help.css) | [도움말 검색](examples/PAT-006.html) |
| PAT-007 | 두 언어 첫 페이지 링크 | HLP-002·003의 직접 이동 | LAY-004 | 한국어·English 이름을 각 언어로 쓰고 `lang`을 표시하고, 두 링크는 같은 outline 변형으로 둔다 | 없는 페이지에서는 각 언어의 첫 페이지로 돌아감을 링크에 표시한다. 두 링크를 쌓는 폭 조건은 LAY-004와 같다 | 버튼 모양으로 언어에 우선순위를 두거나 한쪽을 숨기지 않는다 | [언어 선택](mockups/help-site.html#hlp002-default), [없는 페이지](mockups/help-site.html#hlp003-default), [진입 CSS](../../web/help/site/assets/site.css) | [두 언어 첫 페이지 링크](examples/PAT-007.html) |

### 디자인 방향

- 대상 사용자와 주요 작업: 로그인한 관리자가 대기 연결·활성 세션·최근 종료 목록을 읽고, 한 세션을 골라 종료한다. 이 작업을 하는 화면은 [화면 스펙 1절](../specs/dashboard.md#1-범위와-사용자)을 따른다.
- 화면 구성: 위쪽에 검정에 가까운 짙은 색의 상단 막대를 둔다. 왼쪽에 브랜드와 메뉴, 오른쪽에 언어 선택과 [로그아웃]이 있다. 아래 본문은 밝은 회녹색 바탕 위에 페이지 머리말과 흰 카드 격자를 놓는다. 카드마다 제목 줄과 구분선이 있다. VNC Relay 요약과 중계 연결·관리 연결 사용량은 첫 줄 카드에, 목록은 그 아래 전체 폭 카드에 둔다. 자세한 배치는 [화면 구성](#화면-구성)을 따른다.
- 정보 밀도와 강조 방식: 요약 숫자는 크게 보인다. 표는 촘촘한 행을 유지한다. 운영 도구는 한 화면에 많은 행을 보여야 하기 때문이다. 강조는 요약 숫자, 연결 사용량 고리, 상태 표시, 종료 행동에만 쓴다. 정상 값에는 배지를 붙이지 않는다.
- 시각적 특징: shadcn/ui의 형태를 따른다. 카드는 흰 바탕에 1px 경계와 얕은 그림자, 14px 모서리를 쓴다. 버튼·입력은 8px 모서리, 36px 높이이고, 포커스는 2px 링으로 표시한다. 배지는 6px 모서리의 작은 사각형이다. 주요 버튼은 짙은 녹색이고, 세션 종료 버튼만 빨간색이다. 청록·녹색은 데이터 표식과 사용량 고리에만 쓴다.
- 참고 자료: [참고 자료](#참고-자료)에 기록한다. 접근성은 [WCAG 2.2](https://www.w3.org/TR/WCAG22/) 대비·포커스·대상 크기 기준을 따른다.
- 대표 화면: [dashboard.html](mockups/dashboard.html)의 SCR-001(요약 카드·사용량 고리·긴 표 7열, 빈 목록·오류·갱신 중 상태), SCR-002(종료 확인 대화상자, 긴 주소), SCR-003(입력 폼). 확인할 시나리오는 [대시보드 화면 스펙](../specs/dashboard.md)의 DASH-001~003·DASH-009·DASH-015·DASH-018·DASH-021·DASH-023이다. 시안의 토큰 블록은 채택된 YAML에서 만든 값과 같다([검증](#검증)).

#### 참고 자료

**사용자 제공 첨부 이미지 두 장, 원본 링크 없음.** 첫째는 SEO 분석 대시보드 화면("My Dashboard")이다. 둘째는 같은 제품의 위젯 편집 패널을 확대한 화면이다. 제작자·출처·사용 조건을 알 수 없다. 이 프로젝트는 이미지의 시각 방향만 참고한다. 이미지의 문구·로고·아이콘·이미지 자산은 복제하지 않는다. 이미지 파일을 저장소에 두지 않는다.

| 구분 | 요소 | 적용 방식과 이유 |
| --- | --- | --- |
| 벗어난 점 | 세로 내비게이션 대신 상단 막대. 활성 항목의 밝은 바탕과 녹색 표시 막대는 유지한다 | 세로 레일로 본문 폭을 줄이지 않는다. `navbar` 토큰을 쓴다. 활성 항목은 `navbar-accent` 바탕과 아래쪽 `navbar-primary` 막대로 표시한다. 아이콘 옆에 글씨 레이블을 둔다. 설정 항목도 같은 표시를 재사용한다 |
| 채택 | 밝은 회녹색 바탕, 큰 페이지 제목, 제목 아래 흐린 보조 줄 | 페이지 머리말은 바탕(`background`) 위에 둔다. 보조 줄에는 마지막 성공 갱신 시각을 쓴다 |
| 채택 | 흰 카드 격자, 카드 제목 줄 아래 구분선, 오른쪽 위 조작 | `card` 컴포넌트를 쓴다. SCR-001의 세 목록 제목 옆에는 개수 배지를 둔다. 문구는 [화면 스펙 CPY-084·085](../specs/dashboard.md#932-scr-001-운영-현황)를 따른다 |
| 채택 | 고리형 게이지(DR·UR·Top AR)와 가운데 큰 숫자 | 중계 연결·관리 연결 사용량에 `gauge`를 쓴다. 현재 값과 상한을 글씨로 함께 쓴다 |
| 채택 | 범례의 작은 색 사각형(청록·녹색) | 방향별 바이트 앞의 표식(`chart-1`·`chart-2`)으로 쓴다 |
| 채택 | 표의 흐린 열 머리글과 얇은 행 구분선 | `muted-foreground` 머리글과 `border` 구분선을 쓴다 |
| 채택 | 둘째 이미지의 폼 행, 녹색으로 칠한 선택 상태, 짙은 녹색 주요 버튼 | 입력과 주요 버튼(`primary`)에 쓴다 |
| 벗어난 점 | 세션 종료·종료 확인·주소 차단 확인 버튼은 빨간색 | 되돌릴 수 없는 행동을 주요 버튼과 구분한다. 이미지에는 위험 행동이 없다 |
| 벗어난 점 | 입력 경계는 3:1 대비의 진한 회녹색(`input`) | 입력은 경계로 식별하므로 WCAG 1.4.11의 3:1이 필요하다. 이미지와 shadcn/ui의 연한 경계는 이 기준에 못 미친다 |
| 벗어난 점 | 사용량 고리의 채움은 진한 청록(`gauge`) | 이미지의 연한 청록은 흰 바탕에서 3:1에 못 미친다 |
| 벗어난 점 | 메뉴 바탕은 이미지의 짙은 녹색 대신 녹색 기운만 남긴 검정에 가까운 색(`navbar`) | 채도 높은 녹색 면이 넓으면 투박해 보인다. 녹색은 활성 표시 막대(`navbar-primary`)에만 둔다. 브랜드 표식 선은 순백색(`navbar-brand`)이다 |

**[shadcn/ui](https://ui.shadcn.com/docs/theming)(Theming 문서).** React·Tailwind CSS 기반 컴포넌트 모음이다. 이 프로젝트는 시각 관례만 참고한다. 코드·패키지·빌드 도구는 쓰지 않는다.

| 구분 | 요소 | 적용 방식과 이유 |
| --- | --- | --- |
| 채택 | 의미 토큰 이름(`background`·`foreground`·`card`·`muted`·`muted-foreground`·`border`·`input`·`ring`·`primary`·`primary-foreground`·`destructive`·`chart-*`) | 같은 이름을 `colors.*`에 쓴다. 바탕 토큰과 `-foreground` 글씨 토큰을 짝으로 쓴다. 메뉴 색은 shadcn/ui `sidebar-*`와 같은 구조(`navbar`·`-foreground`·`-accent`·`-primary`·`-ring`)로 두되, 상단 막대에 쓰므로 이름은 `navbar-*`다 |
| 채택 | 모서리 단계(`sm`·`md`·`lg`·`xl`) | `rounded.sm` 6px, `md` 8px, `lg` 10px, `xl` 14px다. 문서 기본값 0.625rem(10px)을 `lg`로 보고 비율을 맞춘다 |
| 채택 | Button 변형(default·outline·ghost·destructive), Card, Badge, Alert, Dialog, Table, Input의 형태 | [Components](#components)에서 변형별로 정한다 |
| 채택 | 포커스 링: 2px 링과 2px 간격 | `ring` 색을 쓴다. 상단 막대 안에서는 `navbar-ring`을 쓴다 |

### 정적 파일 원칙

대시보드는 별도 빌드 단계 없는 정적 HTML·JS다([화면 스펙 1절](../specs/dashboard.md#1-범위와-사용자)). 따라서 다음을 지켜야 한다.

- 글꼴·스타일·스크립트·아이콘을 외부에서 불러오지 않는다. CDN, 웹 글꼴 서비스, `@import url(...)`, 아이콘 글꼴, shadcn/ui·Tailwind CSS 패키지를 쓰지 않는다.
- 모든 CSS·이미지·글꼴 파일은 실행파일에 포함한 정적 파일이어야 한다. 글꼴 파일은 Pretendard 부분 글자 woff2 두 개뿐이다([Typography](#typography)).
- 아이콘은 직접 그린 인라인 SVG를 쓴다. 아이콘만으로 뜻을 전하지 않는다.
- 토큰은 CSS 사용자 정의 속성(`--*`)으로 한 곳에서 정의한다. 아래 [이름 규칙](#css-사용자-정의-속성-이름-규칙)을 따른다.

## Colors

색 값의 원본은 YAML 머리말이다. 본문은 토큰 이름과 사용 조건을 쓴다. 상태 이름은 [관리 API v1 계약](../contracts/management-api-v1.md)과 [화면 스펙 4절](../specs/dashboard.md#4-화면-상태와-갱신)의 이름을 따른다.

### CSS 사용자 정의 속성 이름 규칙

| YAML 위치 | CSS 속성 이름 | 예 |
| --- | --- | --- |
| `colors.<이름>` | `--color-<이름>` | `colors.muted-foreground` → `--color-muted-foreground` |
| `spacing.<이름>` | `--space-<이름>` | `spacing.control-height` → `--space-control-height` |
| `rounded.<이름>` | `--radius-<이름>` | `rounded.xl` → `--radius-xl` |
| `typography.<단계>.fontFamily·fontSize·fontWeight·lineHeight·letterSpacing·fontFeature` | `--type-<단계>-family·size·weight·line·tracking·feature` | `typography.body.letterSpacing` → `--type-body-tracking` |

값을 CSS에서 직접 쓰지 않고 `var(--…)`로 참조한다. 이 규칙은 YAML에서 CSS를 기계적으로 만들 수 있게 한다. 생성 방법과 대조는 [프런트엔드 컨벤션 2절](../conventions/frontend.md#2-토큰-적용과-재사용)에서 정한다. 폭 토큰(`spacing.label-col`·`kv-label-col`·`alert-text-min`·`index-min`·`login-max`·`dialog-max`)은 레이아웃 폭을 정한다. 미디어 쿼리 조건은 사용자 정의 속성을 쓸 수 없어 예외다([중단점과 모바일 배치](#중단점과-모바일-배치)).

### 색 토큰과 사용 조건

| 토큰 | 역할 | 사용 조건 | 함께 쓰는 토큰·표시 |
| --- | --- | --- | --- |
| `colors.background` | 페이지 바탕 | 상단 막대 아래 본문 전체 바탕. 밝은 회녹색이다. 페이지 머리말은 이 바탕 위에 둔다 | `colors.foreground`·`colors.muted-foreground` |
| `colors.foreground` | 본문·값·제목 | 모든 값과 제목 | `colors.card`·`colors.background`·`colors.muted`·상태 바탕 |
| `colors.card` | 카드·입력·대화상자·outline 버튼 바탕 | 표·요약·폼의 기본 표면 | `colors.foreground`·`colors.muted-foreground` |
| `colors.muted` | 약한 표면 | 표 행 hover, outline·ghost 버튼 hover, 비활성 버튼 바탕. 표 행 줄무늬로 쓰지 않는다 | `colors.foreground`·`colors.muted-foreground` |
| `colors.muted-foreground` | 보조 글씨 | 열 머리글, 요약 레이블, 단위, 상한 값, 보조 줄. 12px 이상에서만 쓴다 | `colors.card`·`colors.background`·`colors.muted`에서 4.5:1 이상 |
| `colors.border` | 장식 경계·구분선 | 카드 경계, 카드 제목 줄 구분선, 표 행 구분선, outline 버튼 경계. 정보를 전달하지 않는 선만 해당한다 | 3:1을 요구하지 않는다 |
| `colors.input` | 입력 상자 경계 | 입력 상자 경계. 입력은 경계로 식별하므로 3:1 이상이어야 한다 | `colors.card`·`colors.background`에서 3:1 이상 |
| `colors.ring` | 포커스 링 | 상단 막대 밖 모든 조작 요소의 `:focus-visible` 윤곽선 | `spacing.focus-ring-width`·`spacing.focus-ring-offset` |
| `colors.primary` / `colors.primary-foreground` / `colors.primary-hover` | 주요 행동 | 로그인 버튼. 설정 보기의 편집·변경 확인·적용에도 재사용한다. 한 영역에 주요 버튼은 하나만 둔다 | 버튼 글씨 |
| `colors.link` | 링크 글씨 | 세션 식별자 링크 | 밑줄을 함께 쓴다 |
| `colors.destructive` / `colors.destructive-foreground` / `colors.destructive-hover` | 위험한 행동 | 세션 종료 버튼, 종료 확인 버튼, 주소 차단 확인 버튼에만 쓴다. 입력 오류 경계와 오류 문장에도 쓴다 | 버튼에 "종료"·"차단" 글씨를 쓴다 |
| `colors.navbar` / `colors.navbar-foreground` / `colors.navbar-muted-foreground` | 상단 막대 바탕·글씨 | 모든 폭의 상단 막대. 브랜드 이름·활성 항목·언어 선택 글씨는 `navbar-foreground`, 나머지 항목은 `navbar-muted-foreground`다. 언어 선택 경계도 `navbar-muted-foreground`다. 로그인 화면의 브랜드 표식 바탕은 `navbar`다 | 상단 막대 안의 모든 글씨 |
| `colors.navbar-accent` / `colors.navbar-primary` | 상단 막대 활성 항목 | `navbar-accent`는 활성 항목·hover 바탕과 상단 막대 브랜드 표식 바탕, `navbar-primary`는 활성 항목 아래 표시 막대다 | 글씨 레이블 |
| `colors.navbar-ring` | 상단 막대 포커스 링 | 상단 막대 안 조작 요소의 `:focus-visible` 윤곽선 | `spacing.focus-ring-width` |
| `colors.navbar-brand` | 브랜드 표식 선 | 상단 막대와 로그인 화면의 브랜드 표식 화살표 선. 순백색이다. 글씨에는 쓰지 않는다 | 브랜드 이름 글씨 |
| `colors.chart-1` / `colors.chart-2` | 방향 표식 | 방향별 바이트 레이블 앞의 작은 사각형이다. 뷰어 → 서버는 `chart-1`(청록), 서버 → 뷰어는 `chart-2`(녹색)다. 장식이며 글씨 레이블이 뜻을 전한다 | 방향 이름 글씨 |
| `colors.chart-line-1` / `chart-line-2` / `chart-line-3` | 추이 차트 선, 분포 막대·수 막대 채움 | SCR-007 추이 차트의 계열 선과 범례 선 견본에 쓴다. 한 차트에서 계열 순서대로 1(청록)·2(녹색)·3(황갈색)을 쓴다. 색과 함께 선 모양(실선·파선·점선)과 범례 글씨로 구분한다. `chart-line-1`은 분포 막대와 수 막대의 채움에도 쓴다([메트릭 화면 확장](#메트릭-화면-확장)) | `colors.card`에서 3:1 이상. 선 모양·범례 글씨. 막대는 숫자 글씨가 값을 전한다 |
| `colors.gauge` / `colors.gauge-track` | 사용량 고리 | `gauge`는 채움 호, `gauge-track`은 트랙이다. 중계 연결·관리 연결 고리에만 쓴다 | 현재·상한 값을 글씨로 함께 쓴다 |
| `colors.overlay` | 대화상자 뒤 가림막 | 모달 대화상자가 열린 동안 | 반투명 값. 대비 기준 대상이 아니다 |
| `colors.shadow` | 카드·대화상자 그림자 색 | [Elevation & Depth](#elevation--depth)의 그림자에만 쓴다 | 반투명 값. 대비 기준 대상이 아니다 |

`chart-*` 토큰은 글씨 색으로 쓰지 않는다. `chart-1`·`chart-2`는 흰 바탕에서 3:1도 만족하지 못하므로 값을 전하는 선에 쓰지 않는다. `chart-line-*`은 선(그래픽)에 필요한 3:1만 지킨다([대비 기준](#대비-기준)).

### 상태 색

상태 표시는 색만으로 구분하지 않는다([화면 스펙 6절](../specs/dashboard.md#6-화면-크기와-접근성)). 모든 상태는 **글씨 레이블 + 표시 도형 + 색**으로 나타낸다. 한 상태는 같은 이름의 `<상태>`·`<상태>-bg`·`<상태>-border` 세 토큰을 쓴다. 배지는 `<상태>` 글씨와 `<상태>-bg` 바탕을 쓴다. 안내(Alert)는 `<상태>-bg` 바탕과 `<상태>-border` 경계를 쓰고, 아이콘과 제목은 `<상태>`, 설명은 `foreground` 색이다.

| 상태 색 | 토큰 | 대상 상태 | 설명 |
| --- | --- | --- | --- |
| 성공 | `colors.success`·`success-bg`·`success-border` | VNC Relay 실행 상태 `ready`(준비됨) | 평소 값은 배지를 붙이지 않는다. VNC Relay 실행 상태만 배지로 보인다 |
| 정보 | `colors.info`·`info-bg`·`info-border` | 최초 로딩·갱신 중·종료 요청 중 | 진행 중임을 나타낸다. 참고 이미지의 청록 계열이다 |
| 경고 | `colors.warning`·`warning-bg`·`warning-border` | VNC Relay 실행 상태 `shutdown_grace`(종료 유예 중), 세션 상태 `closing`(종료 중), 오래된 성공 데이터, 종료 결과 불명, 종료 원인 `dead_connection`·`close_timeout` | 주의가 필요하지만 실패는 아니다 |
| 위험 | `colors.destructive`·`destructive-bg`·`destructive-border` | 조회 실패, 종료 실패, 로그인 실패 안내, 종료 원인 `connection_error`·`internal_error` | 실패를 뜻한다. 빈 목록과 구분한다 |
| 중립 | `colors.neutral`·`neutral-bg`·`neutral-border` | 활성 세션 모드·전송 경로·역할, 확인 불가 값, 대상 없음, 인증 필요, 종료 원인 `peer_eof`·`admin_terminated`·`server_shutdown`, 목록에 없는 알 수 없는 값 | 알 수 없는 값은 받은 그대로 보여주고 오류 색을 쓰지 않는다([관리 API 계약](../contracts/management-api-v1.md) 3절) |

세션 상태 `active`는 배지 없이 표시한다. 정상 상태를 모두 강조하면 예외가 보이지 않기 때문이다. 이 매핑은 시각 표현만 정한다. 상태의 의미는 스펙과 계약이 정한다.

"조회 중"(CPY-016)은 나오는 모든 자리에서 같은 정보 배지(`badge-info`, 시계 아이콘 + 글씨)로 쓴다. SCR-001의 자리는 카드 머리의 상태 배지, VNC Relay 요약 값, 사용량 고리 가운데, 목록 표의 빈 행이다. SCR-002의 자리는 세션 정보 카드 머리, 사실 다섯 줄의 값, 전송량 두 방향의 값이다. SCR-002는 첫 조회 중에도 항목 이름과 방향 표식을 보이고 값 자리에만 배지를 둔다. 같은 상태가 자리마다 다르게 보이지 않게 하기 위해서다. "확인 불가"는 중립 배지다. 이 규칙은 위 표의 정보 행(최초 로딩)을 모든 자리에 적용한다.

### 테마

라이트 테마만 둔다. `prefers-color-scheme`에 따른 대체 값과 수동 전환 버튼을 두지 않는다. 시안과 구현은 `color-scheme: light`를 선언한다.

### 대비 기준

기준은 WCAG 2.2 AA다. 일반 글씨는 대비 4.5:1 이상, 입력 경계·포커스 링·사용량 고리 채움은 3:1 이상이어야 한다. 아래 값은 YAML의 값에 WCAG 상대 휘도 공식을 적용한 대비다. 상태 쌍은 배지·안내 바탕 위의 글씨를 기준으로 한다.

| 전경 | 배경 | 기준 | 대비 |
| --- | --- | --- | --- |
| `foreground` | `card` | 4.5 | 17.86 |
| `foreground` | `background` | 4.5 | 16.46 |
| `foreground` | `muted` | 4.5 | 15.82 |
| `muted-foreground` | `card` | 4.5 | 6.03 |
| `muted-foreground` | `background` | 4.5 | 5.56 |
| `muted-foreground` | `muted` | 4.5 | 5.34 |
| `link` | `card` | 4.5 | 6.12 |
| `link` | `muted` | 4.5 | 5.42 |
| `primary-foreground` | `primary` | 4.5 | 13.38 |
| `primary-foreground` | `primary-hover` | 4.5 | 9.99 |
| `destructive-foreground` | `destructive` | 4.5 | 6.55 |
| `destructive-foreground` | `destructive-hover` | 4.5 | 8.70 |
| `destructive`(오류 문장) | `card` | 4.5 | 6.55 |
| `success` | `success-bg` | 4.5 | 6.36 |
| `info` | `info-bg` | 4.5 | 6.15 |
| `warning` | `warning-bg` | 4.5 | 6.22 |
| `destructive` | `destructive-bg` | 4.5 | 5.82 |
| `neutral` | `neutral-bg` | 4.5 | 6.82 |
| `foreground` | `info-bg`·`warning-bg`·`destructive-bg`·`neutral-bg` | 4.5 | 최소 15.36 |
| `navbar-foreground` | `navbar` | 4.5 | 16.89 |
| `navbar-muted-foreground` | `navbar` | 4.5 | 8.04 |
| `navbar-foreground` | `navbar-accent` | 4.5 | 13.72 |
| `navbar-muted-foreground` | `navbar-accent` | 4.5 | 6.53 |
| `input` | `card` | 3 | 3.60 |
| `input` | `background` | 3 | 3.31 |
| `ring` | `card` | 3 | 13.38 |
| `ring` | `background` | 3 | 12.32 |
| `navbar-ring` | `navbar` | 3 | 18.95 |
| `navbar-ring` | `navbar-accent` | 3 | 15.40 |
| `navbar-primary`(활성 표시 막대) | `navbar` | 3 | 10.17 |
| `navbar-muted-foreground`(언어 선택 경계) | `navbar` | 3 | 8.04 |
| `input`(로그인 화면 언어 선택 경계) | `background` | 3 | 3.31 |
| `navbar-brand`(상단 막대 브랜드 표식 선) | `navbar-accent` | 3 | 15.40 |
| `navbar-brand`(로그인 화면 브랜드 표식 선) | `navbar` | 3 | 18.95 |
| `gauge` | `gauge-track` | 3 | 3.24 |
| `gauge` | `card` | 3 | 3.97 |
| `chart-line-1`(추이 차트 선, 분포 막대·수 막대 채움) | `card` | 3 | 4.64 |
| `chart-line-2`(추이 차트 선) | `card` | 3 | 4.30 |
| `chart-line-3`(추이 차트 선) | `card` | 3 | 4.22 |

기준이 없는 쌍은 따로 적는다.

| 전경 | 배경 | 대비 | 판정 |
| --- | --- | --- | --- |
| `chart-1` | `card` | 2.32 | 기준 없음. 장식 표식이다 |
| `chart-2` | `card` | 2.56 | 기준 없음. 장식 표식이다 |
| `gauge-track` | `card` | 1.22 | 기준 없음. 값을 전달하지 않는 배경이다 |
| `border` | `card` | 1.25 | 기준 없음. 장식 구분선이다 |

- 방향 표식(`chart-1`·`chart-2`)은 장식이다. 방향 이름은 글씨로 쓰므로 대비 기준 대상이 아니다.
- 추이 차트 선(`chart-line-1`~`chart-line-3`)과 분포 막대·수 막대의 채움(`chart-line-1`)은 값을 전하는 그래픽이다. `card` 바탕에서 3:1을 지킨다. 한 차트의 선은 색만으로 구분하지 않고 선 모양(실선·파선·점선)과 범례 글씨를 함께 쓴다. 수 막대의 바탕 띠(`border`)는 장식이라 대비 기준이 없다.
- 차트 격자선과 0선은 `border`를 쓴다. 값을 전하지 않는 장식이다.
- outline 버튼과 카드의 경계는 3:1을 요구하지 않는다. 버튼은 글씨 레이블로, 카드는 제목으로 식별한다.

## Typography

글꼴 값의 원본은 YAML이다. 글꼴은 실행파일에 넣은 Pretendard이고, 값(고정 폭)만 시스템 고정 폭 글꼴이다.

| 역할 | 토큰 | 적용 대상 | 콘텐츠 처리 |
| --- | --- | --- | --- |
| 페이지 제목 | `typography.heading-page` | 화면 이름(운영 현황, 세션 상세의 "세션 …", 관리자 로그인 카드 제목). 24px 굵기 700, 행간 150% | 좁은 화면에서 줄바꿈한다. 말줄임으로 정보를 숨기지 않는다 |
| 카드 제목 | `typography.heading-card` | 카드 제목(VNC Relay 요약, 중계 연결, 관리 연결, 대기 연결, 활성 세션, 최근 종료 목록, 세션 정보, 전송량), 대화상자 제목. 16px 굵기 700, 행간 150% | 같음 |
| 본문 | `typography.body` | 설명, 오류·안내 문장. 14px 굵기 400, 행간 150% | 한글은 단어 단위로 줄바꿈한다(`word-break: keep-all`) |
| 강조 본문 | `typography.body-strong` | 안내 제목, 상단 막대 브랜드 이름, 시안 틀의 화면 식별자. 14px 굵기 700, 행간 150% | 같음 |
| 숫자 본문 | `typography.body-numeric` | 표 안의 개수, 시각, 전송량, 시간 길이. 14px 굵기 400, 행간 150% | 자릿수가 맞는 숫자(`tnum`). 숫자 열은 오른쪽 정렬한다. 세션 표의 전송량 칸은 줄 묶음이라 예외다(아래 Data table 행) |
| 레이블·보조 글씨 | `typography.label` | 열 머리글, 요약 레이블, 모바일 카드의 레이블, 입력 레이블, 카드 설명, 차트 축 눈금과 범례 값. 12px 굵기 400, 행간 150% | 12px 아래로 줄이지 않는다. 필요 시 `colors.muted-foreground`와 함께 쓴다 |
| 배지 | `typography.badge` | 배지 글씨. 12px 굵기 400, 행간 `normal` | 한 줄이다 |
| 버튼 | `typography.button` | outline·ghost 버튼, 상단 막대 항목, 언어 선택. 14px 굵기 400, 행간 `normal` | 한 줄. 좁은 폭에서 줄바꿈이 필요하면 버튼을 전체 폭으로 만든다 |
| 강조 버튼 | `typography.button-strong` | 주요 버튼과 위험 버튼. 14px 굵기 700, 행간 `normal` | 같음 |
| 입력 | `typography.input` | 계정명·비밀번호·설정 숫자 입력. 16px 굵기 400, 행간 `normal` | 모든 입력은 모든 폭에서 16px 이상이다. 모바일 브라우저가 입력 때 화면을 확대하지 않게 한다 |
| 값(고정 폭) | `typography.data` | 세션 식별자, 중계 ID, 상대 주소. 설정 키·문자열 값도 같은 단계다. 12px 굵기 400, 행간 150%, 자간 0 | 긴 값은 `overflow-wrap: anywhere`로 줄바꿈한다. 값을 잘라 표시하지 않는다 |
| 입력 값(고정 폭) | `typography.input-data` | SCR-005의 여러 줄 목록 입력. `data`와 같은 고정폭 계열·400 굵기·자간 0, 16px·행간 150% | 키 이름과 보기 값은 기존 `data`로 유지한다. 입력 값만 16px 이상을 지킨다. 긴 항목은 줄바꿈하며 항목의 원래 줄 번호를 유지한다 |
| 요약 숫자 | `typography.metric` | VNC Relay 요약의 개수·시간 길이, 사용량 고리 가운데 현재 값, 세션 상세의 전송량. 28px 굵기 700, 행간 150% | 자릿수가 맞는 숫자. 폭이 모자라면 줄바꿈한다 |

- 글꼴: Pretendard 1.3.9의 부분 글자 woff2 두 개(Regular 400, Bold 700)를 실행파일에 넣는다. 부분 글자 파일은 KS X 1001 한글 2,350자와 라틴 문자를 담는다. 이 밖의 글자는 그 글자만 다음 글꼴로 보인다. 글꼴 스택은 `Pretendard, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans KR', system-ui, -apple-system, 'Segoe UI', sans-serif`다.
- 굵기: 400(Regular)과 700(Bold)만 쓴다. 파일을 두 개로 줄이고, 대체 글꼴인 맑은 고딕(Malgun Gothic)에서도 위계를 지키기 위해서다. 맑은 고딕은 400과 700만 지원하며 500(Medium)이나 600(SemiBold)은 400으로 렌더링되어 위계가 사라진다.
- 크기: 모든 글꼴 크기는 짝수 px이고 12px 이상이어야 한다. 값 글꼴은 12px이다.
- 자간: Pretendard를 쓰는 모든 대시보드 단계는 -3%(`-0.03em`)다. 값(고정 폭) 단계는 0이다. 고정 폭 글꼴의 글자 폭과 자릿수 정렬을 지키기 위해서다. 글꼴 단계를 쓰는 CSS 규칙은 `font-family`와 함께 `letter-spacing`도 그 단계 값으로 정해야 한다. 자간은 상속되므로 생략하면 부모의 값이 남는다. 도움말 본문은 [도움말 사이트 확장](#도움말-사이트-확장)의 `typography.prose`를 따른다.
- 행간: 두 줄 이상이 될 수 있는 대시보드 역할은 150%(`1.5`)다. 한 줄로 고정된 역할(배지, 버튼, 강조 버튼, 입력, 버튼 글꼴을 쓰는 상단 막대 항목과 언어 선택)은 `normal`(글꼴의 기본 행간)이다. CSS는 실제 줄 수를 알 수 없으므로 역할별로 정한다. 도움말 본문·코드는 [도움말 사이트 확장](#도움말-사이트-확장)의 단계를 따른다.
- 시각 위계: 굵기(400 대 700), 크기, 색(`foreground` 대 `muted-foreground`)의 조합으로 위계를 드러낸다. 상대 굵기(`bolder`)를 쓰지 않고 명시적 700 토큰을 쓴다.
- 글꼴 자산과 사용 권한: Pretendard는 SIL Open Font License 1.1이다. 원본 파일과 라이선스 전문은 `web/dashboard/fonts/`에 둔다. 라이선스 전문은 배포 고지 `THIRD-PARTY-NOTICES.txt`에도 넣는다. 처리 방법은 [프런트엔드 컨벤션 2절](../conventions/frontend.md#2-토큰-적용과-재사용)을 따른다.
- 글꼴 로딩과 대체: `@font-face`는 `font-display: swap`을 쓴다. 글꼴 파일을 받기 전이나 받지 못했을 때는 위 스택의 다음 글꼴로 보인다. 데이터 고정 폭 글꼴은 `ui-monospace, 'SF Mono', 'Cascadia Mono', Consolas, 'Liberation Mono', monospace`를 쓴다.
- UI 문구 규칙: 화면 문구는 [화면 스펙](../specs/dashboard.md)이 정한다. 문구 확정은 [화면 스펙 9절](../specs/dashboard.md#9-화면-문구)이 관리한다. 이 문서는 문구를 정하지 않는다.
- 화면 언어: 한국어와 영어 두 가지다. 언어 선택 규칙은 [화면 스펙의 화면 언어](../specs/dashboard.md#화면-언어)를 따른다. 두 언어가 같은 글꼴 스택과 토큰을 쓴다. 문서 루트의 `lang` 속성을 고른 언어(`ko`·`en`)로 바꾼다. 영어 문구가 한국어보다 길 수 있으므로 버튼·레이블·카드 제목에 고정 폭을 두지 않는다. 언어 이름은 각 언어로 쓴다("한국어", "English").

### 공통 표기

#### 표시 형식

값의 의미와 단위는 [화면 스펙 3절](../specs/dashboard.md#시각전송량-표시-형식)이 정한다. 이 절은 그 스펙이 맡긴 자릿수·전환 경계를 정한다. 화면 언어를 바꿔도 형식은 같다. 단위 글씨만 언어에 따라 바뀐다.

| 값 | 형식 | 예 |
| --- | --- | --- |
| 전송량 | KiB와 MiB만 쓴다. 소수 첫째 자리까지 반올림해 표시한다. KiB 값이 반올림 뒤 1024.0 이상이면 MiB로 바꾼다. 자릿수 구분 기호는 브라우저 언어 설정을 따르며 화면 언어 선택과 관계없다. 1 GiB 이상도 MiB로 쓴다 | `0`→`0.0 KiB`, `1536`→`1.5 KiB`, `1048575`→`1.0 MiB`, `1572864`→`1.5 MiB` |
| 시각 | 브라우저 현지 시각 `YYYY-MM-DD HH:mm:ss`와 시간대 약어를 함께 쓴다. 두 언어에서 같다 | `2026-10-16 14:03:25 GMT+9` |
| 시간 길이(가동·대기·지속) | `D일 HH:MM:SS`(영어 `Dd HH:MM:SS`) 형식이다. 일수가 0이면 일 부분을 뺀다. 최근 종료 항목의 지속 시간도 같다 | `1일 02:03:04`·`1d 02:03:04`, `00:00:07` |
| 짧은 시간 길이(SCR-007 시간 분포의 평균·p95 상한, CPU 시간) | 초 값 기준이다. 1초 미만은 밀리초 정수와 `ms`로 쓴다. 1초 이상 60초 미만은 소수 첫째 자리와 초 단위 글씨(CPY-246: `초`·` s`)로 쓴다. 60초 이상은 위 `D일 HH:MM:SS`로 쓴다. 전환 경계는 반올림한 값으로 정한다. 밀리초가 1000 이상이 되면 초 형식으로, 초가 60.0 이상이 되면 `D일 HH:MM:SS`로 바꾼다. `D일 HH:MM:SS`의 초는 가장 가까운 정수로 반올림한다. `ms`는 단위 기호라 두 언어에서 같다 | `0.018`→`18 ms`, `0.9996`→`1.0초`·`1.0 s`, `34.72`→`34.7초`·`34.7 s`, `59.97`→`00:01:00`, `4360`→`01:12:40` |
| 처리량(초당 전송량) | 위 전송량 형식(KiB·MiB, 소수 첫째 자리)에 초당 단위 글씨(CPY-206: `/초`·`/s`)를 붙인다. 0은 `0.0 KiB/초`로 쓴다 | `39322`→`38.4 KiB/초`·`38.4 KiB/s` |
| CPU 사용률 | 백분율을 소수 첫째 자리로 반올림하고 숫자 바로 뒤에 `%`를 붙인다. 100.0%는 코어 1개를 모두 쓴 양이다. 코어가 여럿이면 100.0%를 넘을 수 있으며 100.0%로 자르지 않는다 | `0.034`→`3.4%` |
| 개수(세션·연결·누적 수) | 정수로 쓴다. 자릿수 구분 기호는 전송량과 같이 브라우저 언어 설정을 따른다. 소수점과 단위를 붙이지 않는다 | `1284`→`1,284` |
| 연결 1분당 증가량(SCR-007 연결 차트의 눈금·범례·접근 가능한 이름) | 소수 첫째 자리까지 쓴다. 단위 글씨를 붙이지 않는다. 차트 제목(CPY-215)이 단위를 말한다. 자릿수 구분 기호는 개수와 같이 브라우저 언어 설정을 따른다. 소수 둘째 자리에서 반올림한다 | `3`→`3.0`, `0.5`→`0.5`, `1.875`→`1.9`, `1234.5`→`1,234.5` |
| 차트 x축 눈금 | 현지 시각 `HH:mm`(24시간)로 쓴다. 시간대 약어는 붙이지 않는다. 시간대는 머리말의 마지막 성공 갱신에서 볼 수 있다 | `14:03` |
| 차트 y축 눈금 | 그리는 값의 종류에 맞는 위 형식(전송량·처리량·CPU 사용률·연결 1분당 증가량·개수)으로 쓴다. 세 눈금(0·절반·위 끝)은 위 끝 눈금의 단위와 소수 자릿수를 함께 쓴다. 바이트 축은 위 끝이 1024 KiB 이상이면 MiB, 아니면 KiB다 | `0.0 MiB`, `30.0 MiB`, `60.0 MiB`, `0.0 MiB/초`, `5.0%`, `3`, `6.0`·`3.0`·`0.0`(연결) |
| 확인 불가 값 | 글씨 "확인 불가"(영어 "Unavailable")와 중립 상태 색을 쓴다. 0이나 빈 칸으로 쓰지 않는다 | 연결 수 `null` |

## Layout

### 화면 구성

보호된 화면(SCR-001·SCR-002·SCR-004·SCR-005·SCR-006·SCR-007·SCR-008)은 앱 틀(상단 막대 + 본문) 안에 놓인다. 로그인 화면(SCR-003)은 상단 막대 없이 바탕 가운데에 카드 하나를 두고, 카드 위 오른쪽에 언어 선택을 둔다.

```text
+--------------------------------------------------------------------------+
| [표식] VNC Relay  [운영 현황]                       [언어 v] [로그아웃]   |
+--------------------------------------------------------------------------+
| 운영 현황                                                   [새로고침]   |
| 마지막 성공 갱신: 2026-10-16 14:03:25 GMT+9                              |
| (상태 안내: 조회 실패일 때만)                                             |
| +------------------------------+ +---------------+ +---------------+   |
| | VNC Relay 요약               | | 중계 연결     | | 관리 연결     |   |
| | 실행 상태  가동 시간  대기   | |   ( 312 )     | |   (  6  )     |   |
| | 활성  초기 교환 중  Mode I   | |  상한 1,000   | |  상한 100     |   |
| +------------------------------+ +---------------+ +---------------+   |
| +--------------------------------------------------------------------+ |
| | 대기 연결 [3건]                                                    | |
| +--------------------------------------------------------------------+ |
| | 활성 세션 [3건]                                                    | |
| +--------------------------------------------------------------------+ |
| | 최근 종료 목록 [7건]                                               | |
| +--------------------------------------------------------------------+ |
+--------------------------------------------------------------------------+
```

| 영역 | 데스크톱 폭 배치 | 근거 |
| --- | --- | --- |
| 상단 막대 | 높이 `spacing.appbar-height`, 전체 폭, `navbar` 바탕. 왼쪽부터 브랜드 표식과 "VNC Relay", 운영 현황·메트릭·접속 출처·로그·설정 다섯 항목, 오른쪽 끝에 도움말 링크·언어 선택·[로그아웃]. 가로 안쪽 여백은 본문과 같은 `spacing.xl` | 항목·브랜드·언어의 토큰을 재사용. 다섯 항목 순서와 활성 범위는 [로그 화면 확장](#로그-화면-확장)·[메트릭 화면 확장](#메트릭-화면-확장)·[접속 출처 화면 확장](#접속-출처-화면-확장), 도움말 링크는 [도움말 사이트 확장](#도움말-사이트-확장)을 따른다 |
| 페이지 머리말 | 왼쪽에 제목과 마지막 성공 갱신 시각, 오른쪽에 [새로고침]. SCR-002는 제목 위에 [목록으로] ghost 버튼 | DASH-003~005·DASH-007 |
| 상태 안내 | 머리말 아래 전체 폭 Alert. 상태가 있을 때만 | 화면 스펙 4절 |
| SCR-001 첫 줄 | 12열 격자. VNC Relay 요약 카드 6열, 중계 연결 카드 3열, 관리 연결 카드 3열. 연결 카드는 제목 아래 한 줄 설명으로 무엇을 세는지 밝힌다 | DASH-001·DASH-021 |
| SCR-001 목록 | 대기 연결, 활성 세션, 최근 종료 목록 카드를 이 순서로 전체 폭에 쌓는다. 화면 스펙 와이어프레임의 순서와 같다 | DASH-001·DASH-002·DASH-020 |
| SCR-002 | 세션 정보 카드 8열(모드·전송 경로·시작 시각·주소, 아래 카드 바닥에 [세션 종료]), 전송량 카드 4열(방향별 바이트) | DASH-006·DASH-009 |
| SCR-003 | 바탕 가운데, 위 오른쪽에 언어 선택(로그인형), 아래 로그인 카드. 브랜드 표식은 카드 제목 줄의 제목 왼쪽에 둔다(사용자 결정 2026-11-21) | DASH-017·DASH-018·DASH-024·DASH-025 |
| SCR-007 | 머리말(제목·상태 배지·마지막 성공 갱신·추이 기간 선택·[새로고침]), 외부 수집 안내, 상태 안내, 핵심 지표 격자(카드 8개), 추이 차트 카드 5개(연결 차트는 분당 값), 시간 분포 카드(행마다 분포 막대), 원인별 수 카드 6개(수 칸마다 수 막대), 프로세스 카드 순서로 쌓는다 | DASH-068~DASH-081 |

- 공통 콘텐츠 폭: 본문은 `spacing.content-max` 이하다. 좁은 화면에서는 전체 폭을 쓴다.
- 바깥 여백과 간격: 간격은 `spacing.xs`~`spacing.2xl` 척도만 쓴다. 데스크톱 폭의 본문 바깥 여백은 `spacing.2xl`(세로)·`spacing.xl`(가로)이다. 머리말·안내·카드 줄 사이와 카드 사이는 `spacing.lg`다. 카드 제목 줄의 안쪽 여백은 `spacing.lg`(세로)·`spacing.xl`(가로), 카드 본문은 `spacing.xl`이다. 표가 들어간 카드 본문은 가로 여백을 `spacing.md`로 줄이고, 표 칸 안쪽은 `spacing.sm`(세로)·`spacing.md`(가로)다. 첫 열 글씨가 카드 제목과 왼쪽 선이 맞는다. 모바일 폭의 본문 바깥 여백은 `spacing.lg`, 카드 본문은 `spacing.lg`다.
- 밀도 변형: 없음. 하나의 밀도만 쓴다. 모바일 폭에서는 조작 요소 높이만 `spacing.control-height-touch`로 키운다.
- 콘텐츠 경계 조건: 긴 중계 ID·IPv6 주소·세션 식별자는 줄바꿈해 모두 보여준다. 활성 세션·최근 종료 표는 콘텐츠 폭 1440px 미만에서 카드 목록이므로, 표로 보이는 폭에서는 30자 세션 식별자와 IPv4 주소·포트를 값 안에서 줄바꿈하지 않는다. IPv6 주소처럼 더 긴 값만 표 안에서 값 안 줄바꿈을 허용한다. 시각 값은 폭이 모자라면 날짜와 시각 두 줄로 나눈다. 대기 연결 표의 접속 시각과 활성 세션 표의 시작 시각은 폭과 관계없이 날짜와 시각 두 줄이다. 빈 목록은 스펙의 빈 목록 안내를 표 자리에 보이고 열 머리글은 유지한다. 알 수 없는 상태 값은 받은 그대로 보여준다.

### 중단점과 모바일 배치

화면 동작은 [화면 스펙](../specs/dashboard.md)을 따른다. 이 절은 배치 기준만 정한다.

| 이름 | 조건 | 적용 |
| --- | --- | --- |
| 모바일 폭 | 뷰포트 폭 1023.98px 이하(`@media (max-width: 1023.98px)`) | 브랜드 이름 글씨를 감춘다. 다섯 내비게이션 항목은 둘째 줄에 표시한다. 카드를 한 열로 쌓는다. 모든 표를 카드 목록으로 바꾼다. 조작 요소 높이는 `spacing.control-height-touch`다 |
| 넓은 표 폭 | 뷰포트 폭 1439.98px 이하(`@media (max-width: 1439.98px)`) | 활성 세션·최근 종료 표만 카드 목록으로 바꾼다. 나머지 배치와 조작 요소 높이는 데스크톱 폭과 같다. 1023.98px 이하에서는 모바일 폭이 함께 적용된다 |
| 데스크톱 폭 | 뷰포트 폭 1024px 이상 | 상단 막대 전체 항목, 12열 격자, 표를 쓴다. 활성 세션·최근 종료 표는 1440px 이상에서만 표다. 조작 요소 높이는 `spacing.control-height`다 |

중단점은 둘이다. 모바일 폭 1024px는 배치 전체를 바꾸고, 넓은 표 폭 1440px는 활성 세션·최근 종료 표만 카드로 바꾼다. 1440px는 `spacing.content-max`와 같다. CSS 미디어 쿼리에는 사용자 정의 속성을 쓸 수 없으므로 두 값을 CSS 한 곳씩에서만 쓴다. 넓은 표 폭의 근거는 실제 중계로 잰 값이다. 세션 식별자 30자와 IPv4 주소·5자리 포트가 있는 행으로 쟀을 때 영어 최근 종료 표는 1366px에서 값이 중간에서 끊기고 1440px에서 끊기지 않았다. 한국어는 1280px부터, 영어 활성 세션 표는 1160px부터 끊기지 않았다. 두 표는 같은 폭에서 바꾼다. 대기 연결 표는 1024px에서도 끊기지 않아 모바일 폭에서만 카드다. 최소 지원 폭은 320px이다.

| 구성 | 데스크톱 폭 | 모바일 폭 |
| --- | --- | --- |
| 상단 막대 | 브랜드 표식과 "VNC Relay", 운영 현황·메트릭·접속 출처·로그·설정, 언어 선택, [로그아웃] | 브랜드 표식·언어 선택·[로그아웃] 아래 둘째 줄에 운영 현황·메트릭·접속 출처·로그·설정을 모두 표시한다. 브랜드 이름은 화면에서만 감추고 접근성 트리에는 남긴다. SCR-002의 [목록으로]는 페이지 머리말에 그대로 둔다 |
| 페이지 머리말 | 왼쪽에 제목·갱신 시각, 오른쪽에 [새로고침]을 한 줄에 둔다 | 제목, 갱신 시각, 전체 폭 [새로고침] 순서로 쌓는다 |
| VNC Relay 요약 | 카드 안 값 격자 3열 | 실행 상태와 가동 시간은 각각 한 줄 전체 폭, 나머지 네 값은 2열. 320px에서도 같다. 순서는 데스크톱과 같다 |
| 중계 연결·관리 연결 사용량 | 카드 둘, 각 3열 | 각각 전체 폭 카드. 고리와 값은 가운데 정렬을 유지한다 |
| 대기 연결 표 | 6열 표(역할·중계 ID·전송 경로·상대 주소·접속 시각·대기 시간). 상대 주소 칸은 소켓 주소 아래에 있는 전달 주소만 레이블과 함께 보인다. 레이블은 값 위 줄에 둔다. 접속 시각 칸은 날짜 아래 줄에 시각(시간대 포함)을 둔다(시안의 `.wd`·`.wt`) | 행마다 첫 줄에 `중계 ID` 레이블과 중계 ID, 역할 배지(레이블 없음), 아래에 레이블·값 쌍(전송 경로, 상대 주소, 접속 시각, 대기 시간) |
| 활성 세션 표 | 1440px 이상에서 7열 표(세션·모드·전송 경로·시작·전송량·상대 주소·상세). 시작 칸은 날짜 아래 줄에 시각(시간대 포함)을 둔다(시안의 `.wd`·`.wt`). 전송량 칸은 방향 이름과 값을 두 줄로 보이며, 숫자 열이 아니라 줄 묶음이라 머리글과 값을 모두 왼쪽에 맞춘다(시안의 `th`·`td`에 `.r`이 없다). 상대 주소 칸의 레이블은 값 위 줄에 둔다(시안의 `.addr .k`) | 행마다 첫 줄에 세션 식별자 링크와 [상세] 버튼, 아래에 레이블·값 쌍(모드, 전송 경로, 시작, 전송량 2줄, 상대 주소). 1440px 미만이면 같은 카드 |
| 최근 종료 표 | 1440px 이상에서 8열 표(세션·종료 원인·모드·전송 경로·시각·전송량·상대 주소·로그). 시각 칸은 시작 시각·종료 시각·지속 시간 세 줄이고, 로그 칸은 [로그 보기] outline 버튼이다. 전송량 칸은 활성 세션 표와 같이 방향 이름과 값 두 줄이며 머리글과 값을 모두 왼쪽에 맞춘다. 시각 줄은 레이블, 날짜, 시각(시간대 포함)을 이어 쓴다. 폭이 모자라면 시각부터 다음 줄로 넘기고, 날짜와 시각은 각각 통째로 넘긴다. 1440px에서는 날짜가 레이블 옆에 온다. 상대 주소 칸의 레이블은 값 위 줄에 둔다. 전송 경로 머리글은 낱말 사이에서 줄바꿈을 허용하며 화살표는 앞뒤 낱말과 붙는다(시안의 `.tl`·`.addr .k`·`th.wrap`) | 행마다 첫 줄에 세션 식별자와 종료 원인 배지, 아래에 레이블·값 쌍(모드, 전송 경로, 시각 3줄, 전송량 2줄, 상대 주소, [로그 보기]). 1440px 미만이면 같은 카드 |
| 세션 상세 | 세션 정보 카드(레이블·값 두 열 목록)와 전송량 카드를 나란히 둔다. [세션 종료]는 세션 정보 카드 바닥 오른쪽 | 두 카드를 쌓는다. 레이블·값 한 열 목록. [세션 종료]는 전체 폭 |
| 종료 확인·주소 차단·해제 확인 대화상자 | 최대 폭 `spacing.dialog-max`, 가운데. 버튼은 가로로 [취소][종료 확인]([취소][차단]·[취소][차단 해제]) | 뷰포트 폭에서 가로 여백 `spacing.md`씩 뺀 폭. 버튼은 세로로 쌓고 전체 폭이며 [취소]가 위에 온다 |
| 로그인 | 최대 폭 `spacing.login-max` 카드, 가운데. 입력과 [로그인] 버튼은 전체 폭 | 전체 폭 카드. 같음 |
| 메트릭 핵심 지표 | 카드 8개 격자. 한 줄에 최대 4개 | 폭이 줄면 한 줄 카드 수가 4·3·2·1로 줄어든다. 카드 최소 폭은 `spacing.metric-card-min`이며 320px에서 1열이다 |
| 메트릭 추이 차트 | 카드 5개를 12열 격자에서 6열씩 둔다. 마지막 카드는 왼쪽에 혼자 둔다 | 카드를 한 열로 쌓는다. 차트 높이는 `spacing.chart-height` 그대로다. 눈금 글씨는 12px을 지킨다 |
| 메트릭 시간 분포 표 | 6열 표(항목·속성·개수·평균·p95 상한·분포) | 표를 카드 목록으로 바꾼다. 행마다 열 이름과 값을 쌍으로 보인다. 분포 막대는 한 칸으로 들어간다 |
| 메트릭 원인별 수 표 | 표 6개를 12열 격자에서 6열씩 둔다 | 표를 한 열로 쌓고 행을 카드 목록으로 바꾼다. 행마다 열 이름과 값을 쌍으로 보인다. 수 칸은 막대와 숫자를 한 줄에 둔다 |
| 메트릭 프로세스 | 카드 하나에 키·값 목록 | 레이블·값 한 열 목록. 같음 |

표를 카드로 바꾸는 규칙:

- 모바일 폭에서도 정보를 숨기거나 말줄임하지 않는다. 카드 첫 줄의 값(세션 식별자·중계 ID·역할·종료 원인·[상세])은 레이블 없이 제목처럼 보인다. 예외로 대기 연결 카드의 중계 ID는 숫자뿐이라 무엇인지 알 수 없으므로 `중계 ID` 레이블을 값 앞에 보인다(사용자 결정 2026-11-25). 역할 배지에는 레이블을 붙이지 않는다. 나머지 값은 같은 열 머리글 이름을 앞에 레이블로 보인다. 레이블은 `typography.label`과 `colors.muted-foreground`다. 넓은 표 폭의 카드도 같은 규칙이다.
- 가로 스크롤 표를 쓰지 않는다. 320px 폭에서 페이지에 가로 스크롤이 생기면 안 된다(WCAG 1.4.10).
- 표의 `display`를 바꾸면 일부 브라우저가 표 의미를 잃는다. 카드 배치에서도 `table`·`row`·`cell`·`columnheader` 역할을 명시해 보조 기술이 표로 읽게 한다. 열 머리글은 화면에서만 감추고 접근성 트리에는 남긴다.
- 레이블을 CSS 가상 요소로 만들면 보조 기술이 레이블을 두 번 읽을 수 있다. 가상 요소의 대체 텍스트를 비운다.
- 카드 순서는 표의 행 순서와 같다. 정렬은 [관리 API 계약 1.1절](../contracts/management-api-v1.md)을 따르며 화면에서 바꾸지 않는다.

### 접근성 기준

적용 기준은 WCAG 2.2 AA다. 지원 브라우저는 최신 Chrome·Edge·Firefox·Safari이다([PRD](../requirements/PRD.md#확정-기준)). 동작 요구는 [화면 스펙 6절](../specs/dashboard.md#6-화면-크기와-접근성)이 정한다.

| 항목 | 검증 가능한 기준 | 근거 |
| --- | --- | --- |
| 글씨 대비 | 본문·상태 글씨 4.5:1 이상 | WCAG 1.4.3. [대비 기준](#대비-기준) 표 |
| 조작 요소 대비 | 입력 경계·포커스 링·사용량 고리 채움 3:1 이상. 글씨 레이블이 있는 버튼의 경계는 요구하지 않는다 | WCAG 1.4.11 |
| 포커스 표시 | 모든 조작 요소가 `:focus-visible`에서 `spacing.focus-ring-width` 두께의 링과 `spacing.focus-ring-offset` 간격을 가진다. 상단 막대 밖은 `colors.ring`, 상단 막대 안은 `colors.navbar-ring`이다. `outline: none`을 대체 표시 없이 쓰지 않는다 | WCAG 2.4.7 |
| 포커스 가림 | 본문 위에 겹치는 고정(sticky·fixed) 머리글·바닥글을 두지 않는다. 상단 막대는 페이지와 함께 스크롤되어 본문과 겹치지 않는다. 대화상자는 포커스 요소를 가리지 않는다 | WCAG 2.4.11 |
| 대상 크기 | 데스크톱 폭에서 조작 요소는 가로·세로 `spacing.target-min` 이상, 높이는 `spacing.control-height`(표 안 [상세]는 `spacing.control-height-sm`). 모바일 폭에서 높이 `spacing.control-height-touch` | WCAG 2.5.8. 모바일 44px는 WCAG 최소(24px)보다 큰 이 프로젝트의 기준 |
| 색 외 표시 | 상태는 글씨 레이블과 도형으로 구분한다. 링크는 밑줄을 쓴다. 사용량은 고리와 함께 현재·상한 값을 글씨로 쓴다. 상단 막대 활성 항목은 바탕·표시 막대와 `aria-current="page"`를 함께 쓴다 | WCAG 1.4.1 |
| 사용량 고리 | 고리 묶음에 `role="progressbar"`와 현재·최소·최대 값, 접근 가능한 이름을 둔다. SVG는 `aria-hidden="true"`다 | WAI-ARIA `progressbar` 역할 |
| 추이 차트 | 그림 묶음(축 눈금·범례 포함)에 `role="img"`와 접근 가능한 이름을 둔다. 이름은 차트 제목과 계열마다 이름·CPY-219 문장이다. 안쪽 SVG는 `aria-hidden="true"`다. 키보드 초점·툴팁·호버 동작을 두지 않는다. 선은 색 외에 선 모양과 범례 글씨로 구분한다 | WAI-ARIA `img` 역할, 비텍스트 대비 3:1 |
| 랜드마크 | 상단 막대는 `nav`(이름 "주 메뉴"), 본문은 `main`이다. 시안은 한 파일에 프레임이 여럿이므로 본문을 `main` 대신 일반 요소로 둔다 | WCAG 1.3.1 |
| 언어 | 문서 루트 `lang`을 고른 언어로 둔다. 언어 선택의 각 항목은 자기 언어의 `lang`을 가진다. 언어 선택의 접근 가능한 이름은 두 언어를 함께 쓴다("언어 (Language)", "Language (언어)"). 읽지 못하는 언어가 선택된 사용자도 찾을 수 있게 하기 위해서다 | WCAG 3.1.1·3.1.2 |
| 재배치 | 320px 폭에서 가로 스크롤 없이 모든 정보와 행동을 쓴다 | WCAG 1.4.10 |
| 글씨 확대 | 브라우저 확대를 200%로 키워도 정보와 행동이 가려지지 않는다. 데스크톱 폭 1280px의 200% 확대는 640px 폭과 같으므로 모바일 폭 배치가 적용된다 | WCAG 1.4.4 |
| 입력 레이블 | 모든 입력에 보이는 레이블을 둔다. 자리표시자만으로 대신하지 않는다 | WCAG 3.3.2 |

## Elevation & Depth

shadcn/ui처럼 경계선과 얕은 그림자로 층을 나눈다.

| 대상 | 토큰·스타일 기준 | 사용 조건 |
| --- | --- | --- |
| 페이지 | `colors.background` | 상단 막대 아래 가장 아래 층 |
| 상단 막대 | `colors.navbar`. 경계·그림자 없음 | 화면 맨 위, 모든 폭 |
| 카드 | `colors.card`, `spacing.border-width` `colors.border` 경계, 그림자 `0 spacing.shadow-y spacing.shadow-blur colors.shadow` | 요약·사용량·목록·세션 정보·전송량·로그인 카드. 카드 안 구분은 `colors.border` 선이다 |
| 안내(Alert) | `<상태>-bg` 바탕, `spacing.border-width` `<상태>-border` 경계. 그림자 없음 | 상태 안내 |
| 대화상자 | 카드와 같은 경계, 그림자는 카드 그림자를 네 배 키운 값(`spacing.shadow-y`·`spacing.shadow-blur`의 4배). 뒤에 `colors.overlay` | 종료 확인·주소 차단·해제 확인 대화상자 |

## Shapes

| 대상 | 토큰 | 적용 조건 |
| --- | --- | --- |
| 버튼·입력 | `rounded.md` | 모든 크기 |
| 안내 | `rounded.lg` | 상태 안내 |
| 상단 막대 항목·언어 선택·브랜드 표식 | `rounded.md` | 상단 막대 안 항목 바탕, 언어 선택, 브랜드 표식 |
| 카드·대화상자 | `rounded.xl` | 모든 카드와 대화상자 |
| 배지 | `rounded.sm` | 상태 배지, 모드·전송 경로·역할 배지, 개수 배지 |
| 방향 표식 | `rounded.mark` | 방향별 바이트 앞의 사각형 |
| 사용량 고리 | 둥근 끝(`stroke-linecap: round`) | 채움 호의 양 끝 |
| 추이 차트 선 | 실선·점선은 둥근 끝, 파선은 평평한 끝(`stroke-linecap: butt`). 꺾임은 모두 둥글게(`stroke-linejoin: round`). 두께 `spacing.chart-stroke` | 계열 선과 범례 선 견본. 파선의 끝을 둥글게 하면 틈이 메워져 실선처럼 보인다 |

테두리 두께는 `spacing.border-width`, 포커스 링 두께는 `spacing.focus-ring-width`, 상단 막대 활성 표시 막대 두께는 `spacing.indicator-width`다.

### 아이콘 규칙

직접 그린 인라인 SVG 선 아이콘만 쓴다. 외부 아이콘 라이브러리, CDN, 아이콘 글꼴, 유니코드 문자 기호(◆ ▲ ● ■ ⓘ ⚠ 등)를 쓰지 않는다. 문자 기호는 플랫폼과 글꼴에 따라 정렬, 굵기, 이모지 치환이 달라져 일관된 시각 위계를 해치고 보조 기술 처리가 모호하기 때문이다.

- 규격: 선 색은 현재 글씨 색(`stroke="currentColor"`), 선 두께 `spacing.icon-stroke`, 둥근 끝과 꺾임(`stroke-linecap="round" stroke-linejoin="round"`), 보조 기술 숨김(`aria-hidden="true"`, `focusable="false"`). 그리는 좌표계는 `viewBox="0 0 16 16"`이다.
- 크기: 버튼·상단 막대 항목·언어 선택은 `spacing.icon-size`(16px), 배지·안내·언어 선택의 펼침 표시는 `spacing.icon-size-sm`(14px)이다.
- 사용 조건: 아이콘만으로 뜻을 전하지 않으며 글씨 레이블이 항상 함께 있다.
- 정의한 아이콘:
  - 상태: 성공(원 안 체크), 정보(원 안 시계 바늘), 경고(삼각형 안 느낌표), 위험(원 안 느낌표).
  - 행동: 새로고침(원호 화살표), 로그아웃(문과 오른쪽 화살표), 목록으로(왼쪽 화살표), 상세(오른쪽 꺾쇠), 세션 종료(원 안 가로줄), 언어 선택(원 안 경선·적도의 지구), 펼침·접기(아래·위 꺾쇠), 검색(돋보기), 다운로드(아래 화살표와 받침선), 닫기(×), 일시정지(막대 둘), 경로 화살표(→).
  - 내비게이션: 운영 현황(네 칸 격자), 메트릭(바닥선 위에 높이가 다른 막대 셋), 로그(문서와 줄 세 개), 설정(가로선 세 개와 조절 막대).
  - 브랜드 표식: 둥근 사각형 안의 서로 반대 방향 화살표 두 개. 중계를 뜻한다. 참고 이미지의 로고를 복제하지 않는다.
    - Windows 트레이 아이콘: 상단 막대의 브랜드 표식과 같다. `spacing.brand-size` 정사각형, `rounded.md` 모서리, `colors.navbar-accent` 바탕, `colors.navbar-brand` 선이다. 화살표는 `spacing.icon-size`의 1.25배 크기로 가운데에 두고 선 두께도 같은 비율로 키운다. 트레이 API는 SVG를 받지 않으므로 같은 경로를 32×32 RGBA로 그린다. 서비스 상태에 따라 그림을 바꾸지 않고, 상태는 툴팁과 메뉴의 상태 줄이 글씨로 보여 준다.
- 기호 없는 중립 배지: 중립 상태 배지와 역할·모드·전송 경로 배지(뷰어, 서버, Mode I, Mode II, TCP, WSS, 확인 불가 등), 개수 배지는 아이콘 없이 글씨만 쓴다. 정상 운영 데이터를 장식 기호로 어지럽히지 않기 위함이다. 중립 안내(Alert)에는 원 안 느낌표를 `neutral` 색으로 쓴다.

## Components

대시보드의 공통 컴포넌트 기준이다. 구현과 API는 [공통 컴포넌트 설계](../architectures/dashboard-components.md)가 정한다. 동작은 각 행의 스펙 시나리오를 따른다. 형태는 shadcn/ui의 같은 이름 컴포넌트를 따른다.

| 컴포넌트 | 변형 | 시각 상태 | 크기와 구성 | 관련 동작 |
| --- | --- | --- | --- | --- |
| Button | `button-primary`(로그인), `button-outline`(새로고침·상세·상태 재조회·취소·차단·차단 해제·안내 안 버튼), `button-ghost`(목록으로), `button-destructive`(세션 종료·종료 확인·주소 차단 확인), 상단 막대 항목형(로그아웃) | 기본·hover(`*-hover` 토큰)·focus-visible·disabled(투명도를 낮추지 않고 `colors.muted-foreground` 글씨와 `colors.muted` 바탕, 경계 `colors.border`)·진행 중(레이블을 진행 중 문구로 바꾸고 disabled). 주요·위험 버튼은 `typography.button-strong`, 나머지는 `typography.button` | 높이 `spacing.control-height`(표 안 [상세]·[차단]·[차단 해제]는 `spacing.control-height-sm`, 모바일 `spacing.control-height-touch`), 가로 안쪽 `spacing.lg`, 아이콘과 글씨 사이 `spacing.sm`. outline은 `colors.border` 경계와 `colors.card` 바탕이다. 한 영역의 주요 버튼은 하나다 | DASH-003·DASH-009~013·DASH-017~019·DASH-089·DASH-090 |
| Input | 텍스트·비밀번호 | 기본·focus-visible·오류 | 높이 `spacing.control-height`(모바일 `spacing.control-height-touch`), `typography.input`, `colors.input` 경계. 오류일 때 경계를 `colors.destructive`로 바꾸고 오류 문장을 입력 아래에 쓴다 | DASH-018 |
| Badge | `badge-success`·`badge-info`·`badge-warning`·`badge-destructive`·`badge-neutral` | 정적 | `typography.badge`, `rounded.sm`, 가로 안쪽 `spacing.sm`·세로 `spacing.xs`. 상태 배지는 아이콘 + 글씨, 중립·개수 배지는 글씨만 | DASH-001·DASH-003·DASH-020 |
| Alert | `alert-info`·`alert-warning`·`alert-destructive`·`alert-neutral` | 정적 | `<상태>-bg` 바탕, `<상태>-border` 경계, `rounded.lg`, 안쪽 `spacing.md`(세로)·`spacing.lg`(가로). 왼쪽 아이콘(`<상태>` 색), 제목 `typography.body-strong`(`<상태>` 색), 설명 `typography.body`(`foreground`), 오른쪽에 outline 버튼 | DASH-003·DASH-007·DASH-008·DASH-012·DASH-013 |
| Card | 없음 | 정적 | [Elevation & Depth](#elevation--depth)의 카드. 제목 줄은 `typography.heading-card`와 개수 배지, 아래 `colors.border` 구분선. 설명이 있으면 제목 아래 `typography.label`·`colors.muted-foreground`. 바닥 행동 줄은 위 `colors.border` 구분선 | DASH-002 |
| Stat | VNC Relay 요약 값 | 정적 | 레이블 `typography.label`+`colors.muted-foreground`, 값 `typography.metric`. 실행 상태는 배지로 쓴다. 확인 불가는 중립 배지, 조회 중은 정보 배지로 쓴다([상태 색](#상태-색)) | DASH-001·DASH-021 |
| Gauge | 없음(중계 연결·관리 연결 공통) | 정적 | 지름 `spacing.gauge-size`, 선 두께 `spacing.gauge-stroke`의 고리. 트랙 `colors.gauge-track`, 채움 호 `colors.gauge`, 12시 방향에서 시계 방향으로 채운다. 채움 비율은 현재/상한이며 100%를 넘지 않는다. 현재 값이 0이면 채움을 그리지 않는다. 가운데 현재 값(`typography.metric`)과 "상한 n"(`typography.label`, `colors.muted-foreground`). 임계값에 따른 색 변화는 없다(스펙에 임계값이 없다). 값을 확인하지 못하면 고리 없이 "확인 불가" 중립 배지를 쓴다. 첫 조회 전이면 "조회 중" 정보 배지를 쓴다. 접근 가능한 이름은 카드 제목과 "사용량"이다 | DASH-021 |
| Navbar | 상단 막대(모든 폭) | 항목: 기본·hover(`navbar-accent` 바탕)·활성(`navbar-accent` 바탕, 아래 `navbar-primary` 표시 막대, `navbar-foreground` 글씨)·focus-visible(`navbar-ring`) | 높이 `spacing.appbar-height`. 항목은 아이콘 + 글씨 한 줄, 높이 `spacing.control-height`, 가로 안쪽 `spacing.md`, `rounded.md`. 활성 표시 막대는 두께 `spacing.indicator-width`이고 상단 막대 아래 끝에 붙는다. 브랜드 표식은 `spacing.brand-size` 정사각형, `navbar-accent` 바탕에 `navbar-brand`(순백색) 선 | DASH-019 |
| Language select | 상단 막대형(`lang-select`, 어두운 바탕)·로그인형(밝은 바탕) | 기본·hover·focus-visible | 브라우저 기본 `<select>`. 왼쪽에 지구 아이콘, 오른쪽에 펼침 아이콘. 상단 막대형은 `navbar` 바탕·`navbar-foreground` 글씨·`navbar-muted-foreground` 경계, 로그인형은 `card` 바탕·`foreground` 글씨·`input` 경계. 높이는 버튼과 같다. 선택한 언어 이름을 보인다 | DASH-024·DASH-025 |
| Data table | 표(데스크톱 폭)·카드 목록(모바일 폭). 활성 세션·최근 종료 표는 콘텐츠 폭 1440px 미만에서 카드 목록 | 행 hover(`colors.muted`), 링크 hover·focus-visible | 머리글 `typography.label`·`colors.muted-foreground`, 바탕 없음, 아래에 `colors.border` 선. 행은 `colors.border` 선으로 나눈다. 숫자 열은 머리글과 값을 함께 오른쪽 정렬한다. 세션 표의 전송량 칸은 숫자 열이 아니다. 줄마다 방향 표식 + 흐린 방향 이름 + 값이며, 머리글과 값을 모두 왼쪽에 맞춘다 | DASH-001·DASH-015 |
| Link | 세션 식별자 | 기본(밑줄)·hover·focus-visible | `colors.link`, 밑줄, `typography.data` | DASH-006 |
| Dialog | 종료 확인, 주소 차단 확인, 주소 차단 해제 확인 | 열림·닫힘 | `<dialog>` 모달 기준. 제목 `typography.heading-card`, 설명 `typography.body`, 바닥에 오른쪽 정렬 버튼. 폭은 위 [배치](#중단점과-모바일-배치)를 따른다 | DASH-009·DASH-089·DASH-090 |
| Metric card | 값 하나(활성 세션 수·대기 연결 수·거절한 연결·CPU 사용률·메모리 사용량), 방향 두 줄(처리량), Gauge(중계 연결·관리 연결) | 정적. 값 상태는 값 있음·확인 불가·수집 중·조회 중이다 | Card·Stat·Gauge 재사용. 제목 줄 `typography.heading-card`(설명이 있으면 `typography.label`·`colors.muted-foreground`), 본문 가운데 값 `typography.metric`. 격자는 한 줄 최대 4개이고 카드 최소 폭은 `spacing.metric-card-min`이다. 상세는 [메트릭 화면 확장](#메트릭-화면-확장) | DASH-068·DASH-069·DASH-072 |
| Line chart | 계열 1·2·3개 | 정적. 데이터 있음 또는 빈 자리(CPY-220, 보관한 점이 차트별 최소 수보다 적을 때만). 호버·초점·툴팁 없음 | 높이 `spacing.chart-height`, 선 두께 `spacing.chart-stroke`, 선 색 `colors.chart-line-1`~`3`, 격자 `colors.border`. y축·x축 눈금은 `typography.label`·`colors.muted-foreground`. 값이 없는 자리는 선을 끊는다. `role="img"`. 상세는 [메트릭 화면 확장](#메트릭-화면-확장) | DASH-070·DASH-072 |
| Chart legend | 계열 1·2·3개 | 정적 | 선 견본(차트와 같은 색·모양·두께), 이름 `typography.body`, 값(CPY-219) `typography.label`·`colors.muted-foreground`. 현재 값이 없으면 그 자리에 "확인 불가" | DASH-070·DASH-072 |
| Histogram table | 시간 분포 표 | 행 hover(`colors.muted`) | Data table 재사용. 6열(항목·속성·개수·평균·p95 상한·분포). 숫자 열은 오른쪽 정렬. p95 상한은 `≤ 값` 또는 `> 값` 글씨다. 분포 열은 행마다 분포 막대다. 기록이 없는 항목은 항목 이름과 "기록 없음" 한 행이며 분포 막대가 없다 | DASH-071 |
| Distribution bars | 시간 분포 표의 분포 열 | 정적. 호버·초점·툴팁 없음 | 구간마다 같은 폭의 막대 하나. 막대 높이는 그 행의 가장 큰 구간 개수에 비례하되 `spacing.chart-stroke`(2px)보다 낮아지지 않는다. 개수 0은 막대가 없다. 바닥선 `colors.border`, 막대 `colors.chart-line-1`. 축·눈금 글씨 없음. `role="img"`와 CPY-247 이름. 상세는 [메트릭 화면 확장](#메트릭-화면-확장) | DASH-071·DASH-078 |
| Cause table | 원인별 수 표 6개 | 행 hover(`colors.muted`) | Data table 재사용. 카드마다 표 하나. 행은 수가 큰 순서다. 속성 값은 번역하지 않은 원문이다. 종료 원인은 SCR-001과 같은 배지다. 수 칸은 수 막대와 숫자다. 행이 없으면 머리글 아래 "기록 없음" 한 행이다 | DASH-071 |
| Count bar | 원인별 수 표의 수 칸 | 정적. 보조 기술에 드러나지 않음 | 띠 `colors.border` 위에 채움 `colors.chart-line-1`. 채움 길이는 그 표에서 가장 큰 수에 비례하되 0이 아닌 수는 `spacing.chart-stroke`(2px)보다 짧아지지 않는다. 숫자 글씨가 값을 전한다. `aria-hidden="true"` | DASH-071·DASH-078 |

### 버튼 시각 예시

| 항목 | 기준 |
| --- | --- |
| 용도 | 대시보드의 주요·보조·위험 행동 및 상단 막대 로그아웃. 아래 정적 예시는 상태 표현만 비교한다 |
| 시각 예시 | [버튼](examples/Button.html) |
| 필수 조합 | primary:default, primary:hover, primary:focus-visible, primary:disabled, primary:busy, outline:default, outline:hover, outline:focus-visible, outline:disabled, outline:busy, ghost:default, ghost:hover, ghost:focus-visible, destructive:default, destructive:hover, destructive:focus-visible, destructive:disabled, destructive:busy, navbar:default, navbar:hover, navbar:focus-visible |
| 사용 토큰 | components.button-primary.height, components.button-outline.height, colors.primary, colors.destructive, colors.ring, colors.navbar-ring, spacing.control-height-touch |
| 상태별 스타일 | 정적 호버·포커스는 캡션과 함께 고정 표시한다. 실제 호버와 키보드 포커스도 동작하나 버튼은 제품 요청을 보내지 않는다 |
| 사용 화면 | [로그인](mockups/dashboard.html#scr003-input), [종료 요청 중](mockups/dashboard.html#scr002-terminating) |
| 실행 예시 | [실제 컴포넌트 미리보기](../conventions/frontend.md#컴포넌트-미리보기) |

### 배지 시각 예시

| 항목 | 기준 |
| --- | --- |
| 용도 | 실행 상태와 조회 경과·실패·확인 불가를 구별한다 |
| 시각 예시 | [배지](examples/Badge.html) |
| 필수 조합 | success:default, info:default, warning:default, destructive:default, neutral:default |
| 사용 토큰 | colors.success, colors.info, colors.warning, colors.destructive, colors.neutral, typography.badge.fontSize, rounded.sm |
| 접근성 표시 | 상태 이름을 항상 보이며 상태를 나타내는 도형은 장식으로 숨긴다 |
| 사용 화면 | [운영 현황](mockups/dashboard.html#scr001-normal), [조회 실패](mockups/dashboard.html#scr007-failed-ko) |
| 실행 예시 | [실제 컴포넌트 미리보기](../conventions/frontend.md#컴포넌트-미리보기) |

### 입력 시각 예시

| 항목 | 기준 |
| --- | --- |
| 용도 | 로그인 폼에서 계정명과 비밀번호를 입력한다. 설치와 관리에 쓰는 실제 자격 증명은 시안에 넣지 않는다 |
| 시각 예시 | [입력](examples/Input.html) |
| 필수 조합 | text:default, text:focus-visible, text:invalid, password:default, password:focus-visible, password:invalid |
| 사용 토큰 | colors.input, colors.destructive, colors.ring, typography.input.fontSize, spacing.control-height-touch |
| 접근성 표시 | 보이는 레이블을 입력과 연결한다. 오류 입력은 `aria-invalid`와 해당 안내 문장을 함께 쓴다 |
| 사용 화면 | [로그인 입력 오류](mockups/dashboard.html#scr003-invalid) |
| 실행 예시 | [실제 컴포넌트 미리보기](../conventions/frontend.md#컴포넌트-미리보기) |

### 안내 시각 예시

| 항목 | 기준 |
| --- | --- |
| 용도 | 조회 경과·실패, 재조회가 필요한 결과 불명, 로그인 필요, 설정 적용 성공의 다음 행동을 알린다 |
| 시각 예시 | [안내](examples/Alert.html) |
| 필수 조합 | success:default, info:default, warning:default, destructive:default, neutral:default |
| 사용 토큰 | colors.success-border, colors.info-border, colors.warning-border, colors.destructive-border, colors.neutral-border, rounded.lg |
| 접근성 표시 | 도형과 상태 문구를 함께 보여 준다. 시각 예시는 정적이며 알림의 낭독은 실제 화면에서 대조한다 |
| 사용 화면 | [조회 실패](mockups/dashboard.html#scr001-failed), [저장 성공](mockups/dashboard.html#scr004-success-ko) |
| 실행 예시 | [실제 컴포넌트 미리보기](../conventions/frontend.md#컴포넌트-미리보기) |

### 설정 화면 확장

설정 화면은 공통 토큰과 설정 목록 입력용 `typography.input-data`를 쓴다. Input·Alert·Badge·Navbar·Card·Dialog의 설정 화면 구성은 다음과 같다. 함수·props는 모듈 설계에서 정한다.

| 공통 요소 | 토큰·구성 | 폭·상태·사용 조건 | 상태 |
| --- | --- | --- | --- |
| 여러 항목 내비게이션 | `navbar-item`·`navbar-item-active`, `navbar-accent`·`navbar-primary`, `indicator-width` 재사용. 항목 사이 `spacing.xs`, 아이콘·글씨 사이 `spacing.sm` | 운영 현황·메트릭·접속 출처·로그·설정 순서로 모두 표시. SCR-001·002는 운영 현황, SCR-007은 메트릭, SCR-008은 접속 출처, SCR-006은 로그, SCR-004·005는 설정 활성. `aria-current="page"`. 모바일에서는 브랜드·언어·로그아웃 아래 둘째 줄을 전체 폭으로 쓰고 항목을 숨기지 않음. 상단 막대 높이는 이때 내용만큼 늘어남 | Accepted |
| 여러 줄 목록 입력 | Input과 같은 바탕·경계·모서리·포커스. 채택한 단계 `typography.input-data`(고정폭 16px·행간 150%). 안쪽은 세로 `spacing.xs`·가로 `spacing.sm`, 최소 높이 `spacing.control-height`의 3배 | 세로 크기 조절 가능. 모든 폭에서 너비 100%, 가로로 늘리지 않음. 한 항목 한 줄. 원문 줄을 유지하며 긴 문자열은 시각적으로 줄바꿈. 오류는 destructive 경계와 아래 글씨 | Accepted |
| 단위 있는 숫자 입력 | 기존 `typography.input`(16px). 옆 단위는 `typography.label`·`muted-foreground`. 범위는 도움말. 안쪽은 여러 줄 입력과 같음 | 입력과 단위를 같은 행에 놓고 입력은 남는 폭 사용. 도움말은 다음 줄. 초·바이트·개수. 모바일 입력 높이 `control-height-touch` 유지 | Accepted |
| 설정 불리언 입력 | 수준 체크 그룹의 체크박스 상자를 재사용: `card` 바탕, `input` 경계, `radius-md`, 최소 높이 `control-height`(모바일 `control-height-touch`), 체크박스는 `icon-size`·`primary`. 상자 안 label은 설정 키 이름(`typography.data`)이며 수준 배지는 없음 | 키 하나가 상자 하나다(`relay.ticket.<role>.enabled`). 상자는 격자 칸 전체 폭이다. 데스크톱에서는 옆 칸 입력과 높이를 맞추려고 키 이름 한 줄 높이(`typography.data`)와 `spacing.xs`만큼 내려 놓고, 모바일 1열에서는 내리지 않음. 저장 중·결과 불명처럼 입력을 잠그는 상태에서는 체크박스도 `disabled` | Accepted |
| 입력 도움말·오류 | 설정 키 라벨은 `typography.data`. 도움말은 `typography.label`·`muted-foreground`. 오류는 `typography.body`·`destructive`와 위험 아이콘. 간격 `spacing.xs` | 보이는 label에 키 포함. 보기 목록·입력 라벨·확인 대화상자의 키 이름은 같은 고정폭 단계. 도움말·오류 모두 입력과 연결. 목록 입력 도움말(CPY-119)은 목록 입력이 있는 구역 맨 위에 한 번만 두고 그 구역의 목록 입력이 모두 연결한다(사용자 결정 2026-11-25). 오류는 색 외에 문장·줄 번호 포함. 첫 오류 초점은 스펙 6절 | Accepted |
| 적용 구분 표시 | dynamic은 `badge-info`, restart는 `badge-neutral`. 글씨와 정보 아이콘/재시작 필요 글씨로 구분. 기존 배지 형태 | 값 자체에 상태 배지를 붙이지 않음. 적용 구분은 별도 자리. 긴 영어 구분 문구는 배지 전체를 다음 줄로 보냄 | Accepted |
| 키·값 목록 | Card 안 항목별 `colors.border` 구분선, 안쪽 `spacing.lg`, 항목 사이 `spacing.md`. 키·문자열 값은 `typography.data`, 정수·불리언 값은 `typography.body-numeric`, 구분은 Badge | 데스크톱은 같은 너비 3열(키·값·적용 구분). 모바일은 키·값·구분 순서 1열. 배열은 항목별 줄, 빈 목록·null은 글씨로 구분. 긴 키·경로는 `overflow-wrap:anywhere`. 잘라 숨기지 않음 | Accepted |
| 화면 상단 안내 | 기존 Alert의 info·warning·destructive·neutral 재사용. 성공은 `colors.success-bg`·`success-border`·`success`, 설명은 `foreground`, 아이콘은 원 안 체크. 간격·모서리는 기존 Alert와 같음 | 머리말 아래 전체 폭. 저장 성공은 success, pending·충돌·결과 불명은 warning, 검증·쓰기 실패는 destructive, 꺼짐은 neutral. 파일 상태는 제목·본문·키·진단으로 표시 | Accepted |
| 변경 확인 | 기존 Dialog·Card·목록·Alert와 `dialog-max` 재사용. 키별 이전/새 값과 목록 추가/삭제를 세로로 쌓음. 항목 간 `spacing.lg` | 내용이 길면 대화상자 자체를 뷰포트 안에서 세로 스크롤. 최대 높이는 뷰포트에서 `spacing.md` 양쪽 여백을 뺀 값. 모바일 버튼은 전체 폭, 취소 먼저. 확인·적용은 primary, 취소는 outline | Accepted |
| 설정 구역 배치 | SCR-004는 테이블별 전체 폭 Card, SCR-005는 여섯 구역 전체 폭 Card. 여섯째 구역은 마지막의 "접속 ticket"(CPY-191)이다. 입력란 격자는 데스크톱 2열, 모바일 1열, 간격 `spacing.lg` | 읽기 순서는 스펙 구역 순서. 접속 ticket 구역은 뷰어 키 넷, 서버 키 넷 순서이며 키는 계약 순서(`enabled`, `issuer`, `relay_host`, `max_lifetime_secs`)를 따름. 한 줄 문자열은 기존 Input(`typography.input`), 정수는 "단위 있는 숫자 입력"을 재사용. 페이지 행동은 데스크톱 오른쪽, 모바일은 전체 폭으로 쌓음. 기존 content-max·카드 여백을 유지 | Accepted |
| 재로드 정보 글꼴 | 번역한 결과·계기는 `typography.body`, 키 이름은 `typography.data`. 시각은 화면 머리의 조회 시각과 같은 `typography.label`·`muted-foreground` | 시각 값은 두 자리 날짜·시각과 시간대를 포함하는 기존 표시 형식. 번역 문구에 고정폭 글꼴을 쓰지 않음 | Accepted |

설정 항목 아이콘은 같은 `viewBox`와 선 규칙으로 그린 가로선 세 개와 조절 막대다. 네트워크·외부 아이콘은 쓰지 않는다. 글씨 레이블을 항상 함께 둔다.

다섯 내비게이션 항목은 모든 보호된 화면에 적용하는 공통 기준이다. 입력은 모두 16px 하한을 지킨다.

### 로그 화면 확장

**Accepted.** SCR-006 로그 화면과 SCR-001·002·004·005의 관련 구성 기준이다. 상단 막대 순서는 운영 현황 · 메트릭 · 접속 출처 · 로그 · 설정이다. 시각 시안은 [dashboard.html](mockups/dashboard.html)의 SCR-006 프레임 32개(한국어·English 각 16개), SCR-002 `scr002-forwarded`·`scr002-forwarded-en`, SCR-001·004·005 프레임이다. 공통 색·간격·폭·글꼴 토큰을 쓴다. 모든 행은 Card·Data table·Badge·Alert·Button·Input·Navbar의 조합이나 변형이다. "관계·이유"는 공통 요소와의 관계와 해당 형태의 이유를 설명한다. 함수·props는 모듈 설계에서 정한다.

| 공통 요소 | 토큰·구성 | 폭·상태·사용 조건 | 관계·이유 | 상태 |
| --- | --- | --- | --- | --- |
| 다섯 항목 내비게이션 | 기존 `navbar-item`·`navbar-item-active`·`indicator-width` 재사용. 운영 현황·메트릭·접속 출처·로그·설정 순서. 로그 아이콘은 줄 세 개가 있는 문서 모양 | SCR-006은 로그 활성. `aria-current="page"`. 모바일 둘째 줄에서 항목이 한 줄에 다 들어가지 않으면(320px English) 다음 줄로 넘기고 숨기지 않음 | "여러 항목 내비게이션"과 같은 구성이다. 다섯 항목을 모든 보호된 화면에서 같은 순서로 표시한다 | Accepted |
| 로그 필터 카드 | Card(`card`)와 카드 제목 `typography.heading-card`. 안쪽 `spacing.lg` 세로 간격. 폼 `role="search"`, 이름은 CPY-172 | 수준 그룹과 사건 선택을 한 줄(데스크톱)에, 검색, 세션 칩 순서. 모바일은 한 열 | 새 컨테이너가 아니라 Card. 필터를 목록과 같은 카드에 섞지 않아 목록이 카드 하나로 읽힌다 | Accepted |
| 수준 체크 그룹 | `fieldset`+`legend`(`typography.label`, 그룹 이름 CPY-151). 항목은 체크박스(`icon-size`, `primary`)와 수준 배지를 한 label로 묶은 상자: `card` 바탕, `input` 경계, `radius-md`, 최소 높이 `control-height`(모바일 `control-height-touch`). 항목 사이 `spacing.sm` | 세 수준 모두 켜짐이 기본. 하나도 없으면 destructive 경계와 위험 아이콘·문장(CPY-173)을 그룹 아래에 둠. 배지 글씨가 label 이름 | 체크박스는 브라우저 기본을 쓰되 Input의 경계·높이·모서리·포커스 링과 같은 상자 안에 둬 조작 대상 크기를 맞춘다. 수준 배지를 그대로 써 목록과 같은 표식이 필터에도 보인다 | Accepted |
| 사건 선택 | Input과 같은 바탕·경계·모서리·높이·16px(`typography.input`). 오른쪽 아래 꺾쇠(`icon-size-sm`). 언어 선택(`lang-select`)과 같은 구조의 밝은 바탕 | 폭은 `index-min` 이상 두 배 이하(데스크톱), 모바일은 전체 폭. 첫 항목은 CPY-153. visible label은 CPY-152 | 언어 선택기와 같은 네이티브 select 변형. 항목이 많아(ops-info 사건 32개) 칩·라디오보다 select가 맞다 | Accepted |
| 검색 입력·검색 버튼 | Input 한 줄(`typography.input`)과 `button-primary`(CPY-155)를 한 행에 놓음. 도움말(CPY-156)은 `typography.label`·`muted-foreground`. 오류(CPY-165)는 `aria-invalid`·destructive 경계와 위험 아이콘·문장 | 입력은 남는 폭, 버튼은 입력 높이. 모바일에서도 같은 행을 유지. 도움말·오류는 `aria-describedby`로 연결. 이 구역의 유일한 primary 버튼 | "입력 도움말·오류"와 같은 규칙을 검색에 적용. 검색 제출은 이 필터 구역의 주 행동이라 primary로 둠. 페이지의 다른 버튼은 outline | Accepted |
| 세션 필터 칩 | `neutral-bg`·`neutral-border`, `radius-md`, 안쪽 `spacing.xs`·`spacing.md`. 글씨 `typography.body`. 세션 식별자는 `typography.data`. 오른쪽 `button-outline` `sm`의 닫기 아이콘과 "필터 해제"(CPY-158). 아래에 CPY-186 설명 | 세션 필터가 있을 때만. 모바일은 칩 전체 폭과 전체 폭 해제 버튼. 잘못된 식별자는 이 칩에 원문을 보이고 요청하지 않음 | neutral Alert 색과 Button outline `sm`의 조합이다. 칩은 닫기 아이콘만이 아니라 글씨 버튼을 둬 접근 이름과 클릭 대상이 분명하다 | Accepted |
| 자동 갱신 토글 | `button-outline`과 같은 크기. 켜짐은 `info-bg` 바탕·`info-border` 경계, 새로고침 아이콘과 상태 글씨(`info`, 700). 꺼짐은 기본 outline, 일시정지 아이콘, 상태 글씨 `muted-foreground`. 이름 CPY-159, 상태 CPY-170·171 | `role="switch"`·`aria-checked`. 상태 글씨는 화면에만 보이고 접근 이름은 CPY-159다. 아이콘+글씨로 상태를 구분하며 색만으로 전하지 않음. 보관 꺼짐·잘못된 세션에서는 비활성 | Button outline의 "눌림" 상태다. 같은 `info` 상태 색을 쓰되 "조회 중"과 구분하려고 아이콘이 다르다(새로고침 고리 대 시계) | Accepted |
| 로그 표 | 기존 Data table 확장. 머리글 `typography.label`·`muted-foreground`. 시각 `typography.body-numeric`, 사건 이름·요약·상세 값은 `typography.data`. 열 폭은 `label-col` 배수(시각 1+`md`, 수준 3/4, 사건 2−`md`, 자세히 1+`xl`)로 고정하고 요약이 남는 폭을 씀. 표 이름은 CPY-178 caption(화면에서만 감춤) | 한 사건은 요약 행 하나와 상세 행 하나(상세는 접힘이면 `hidden`). 긴 값은 `overflow-wrap:anywhere`로 줄바꿈하며 자르지 않음. 요약할 필드가 없는 사건은 요약 칸이 빔(모바일에서는 그 항목을 생략). 모바일은 사건 카드: 제목=사건 이름, 오른쪽=수준 배지, 항목 이름 시각·요약, 마지막에 전체 폭 자세히 버튼 | 기존 표·모바일 카드 규칙을 따른다. 행마다 펼치는 상세 행과 `table-layout:fixed`를 쓴다. 사건 이름이 길고 값이 가변이라 열 폭을 고정해야 프레임마다 열이 흔들리지 않는다 | Accepted |
| 수준 배지 | info는 아이콘 없는 `badge-neutral`, warn은 삼각형 아이콘 `badge-warning`, error는 원 느낌표 아이콘 `badge-destructive`. 글씨는 원문 `info`·`warn`·`error`이며 번역하지 않음 | 목록과 필터 체크박스에 같은 모양. 색 외에 글씨와 모양이 있다 | 기존 상태 배지 3종 재사용. `badge-info`는 "조회 중·진행 중"에 쓰고 있어 정상 로그 수준에 쓰면 두 뜻이 섞인다. 정상 데이터는 강조하지 않는 중립 배지로 둠 | Accepted |
| 자세히·접기와 상세 패널 | `button-outline` `sm`과 아래·위 꺾쇠 아이콘. 상세 패널은 `background` 바탕, `border` 경계, `radius-md`, 안쪽 `spacing.md`. 키는 `typography.data`·`muted-foreground`, 값은 `typography.data`·`foreground`. 키 열은 `kv-label-col`. 중첩 값은 들여쓴 JSON 문자열을 `pre-wrap`으로 | `aria-expanded`·`aria-controls`로 상세 행과 연결. 원문 필드와 값을 변형 없이 모두 표시(`ts`·`level`·`event` 포함). 모바일은 키·값 한 열 | 키·값 목록의 모양을 재사용. 접기·펼치기는 SCR-004의 `details`와 달리 표 행마다 독립이라 버튼으로 구현한다 | Accepted |
| 이전 로그 더 보기 | 목록 카드의 `card-foot` 가운데에 `button-outline`(CPY-160) | `has_more`일 때만 표시. 모바일은 전체 폭 | 기존 Card 푸터 재사용. 가운데 정렬은 오른쪽 정렬 푸터와 다른 점이다 | Accepted |
| 로그 상태 안내 | 기존 Alert 재사용. 누락 경고(CPY-168)는 warning, 일시정지(CPY-169)는 neutral, 다운로드 진행(CPY-174)은 info, 다운로드 실패(CPY-175)는 destructive, 조회 실패(CPY-018·020·021)와 요청 거절(CPY-176·177)은 destructive+[새로고침] | 필터 카드와 목록 사이 전체 폭. 다운로드 안내는 목록 카드 머리 아래(다운로드 버튼 가까이). 진행·누락·일시정지는 `role="status"`, 실패는 `role="alert"`. 목록 본문은 라이브 영역이 아님 | 새 변형 없음. 목록 상태와 다운로드 상태를 다른 위치로 분리해 서로 덮지 않는다 | Accepted |
| 표 자리 안내 | 기존 `td.empty`. 빈 결과(CPY-166)·보관 꺼짐(CPY-167)·조회 중·확인 불가를 열 머리글 아래 한 칸에 보임 | 보관 꺼짐은 안내 오른쪽에 "설정 보기"(`button-outline` `sm`). 열 머리글은 유지 | SCR-001의 빈 목록 규칙과 같다 | Accepted |
| SCR-001 전송 경로 열 | 두 중립 배지 사이 오른쪽 화살표 아이콘(`icon-size-sm`, `muted-foreground`). 머리글 CPY-187 | 셀은 `viewer → target` 순서. 알 수 없는 값은 번역하지 않고 중립 배지에 원문. 머리글은 줄바꿈을 허용 | 기존 중립 배지 둘과 화살표. 열 수는 그대로 | Accepted |
| SCR-002 세션 정보 | 키·값 목록에 서버 전송 경로(CPY-179), 뷰어 전달 주소(CPY-180), 서버 전달 주소(CPY-181)를 표시. 설명 줄 CPY-188(`typography.label`·`muted-foreground`, 위 간격 `spacing.md`). 카드 푸터에 `button-outline`(링크) "로그 보기"(CPY-182)와 destructive 종료 | 전달 주소 행은 값이 있을 때만 표시하고 null이면 행을 두지 않음. 로그 보기는 SCR-006 세션 필터로 이동. 푸터 순서는 로그 보기, 상태 재조회(있을 때), 세션 종료 | 키·값 목록과 버튼을 재사용한다. 로그 보기를 outline으로 둬 위험 행동과 섞이지 않게 함 | Accepted |
| SCR-004·005 설정 계약 v4 | 공통 컴포넌트 재사용. 읽기 카드 6개(`[relay.ws]`·`[relay.ws.viewer]`·`[relay.ws.server]`·`[relay.wss]`·`[relay.wss.viewer]`·`[relay.wss.server]`)와 `[recent_logs]`. 편집 입력은 목록 13·숫자 16. trusted_proxies 입력은 CPY-185 도움말 줄을 표시 | 변경 확인 대화상자: 빈 trusted_proxies는 CPY-183, 빈 allowed_origins는 CPY-184, 빈 허용 목록은 CPY-105를 각각 별도 warning Alert로. 안내 문구는 CPY-189 | "키·값 목록"·"여러 줄 목록 입력"·"변경 확인"을 키만 바꿔 재사용 | Accepted |

로그 화면 아이콘은 모두 공통 규칙(`viewBox="0 0 16 16"`, `currentColor`, 선 굵기 `spacing.icon-stroke`, 둥근 끝·꺾임, `aria-hidden="true"`·`focusable="false"`)으로 직접 그린다: 로그(문서와 줄 세 개), 검색(돋보기), 다운로드(아래 화살표와 받침선), 닫기(×), 일시정지(막대 둘), 위 꺾쇠(아래 꺾쇠의 반전), 경로 화살표(→). 글씨 레이블을 항상 함께 두며 유니코드 기호 문자는 쓰지 않는다(단, 표 머리글 문구 CPY-187의 "→"는 문구의 일부다).

상태 색 연결: 로그 수준은 info=중립(글씨), warn=warning, error=destructive를 쓴다. 보관 꺼짐·일시정지는 neutral, 누락은 warning, 다운로드 진행은 info, 실패는 destructive로 기존 상태 색 표의 뜻을 따른다.

접근성 요약: 수준 체크박스는 보이는 그룹 이름을 가진 `fieldset`이다. 사건 선택·검색·자동 갱신은 보이는 label이 있다. 검색 도움말·오류는 `aria-describedby`로 연결한다. 목록 본문은 라이브 영역이 아니며 상태 변화만 알린다. 포커스 링은 기존 `ring` 2px을 그대로 쓴다. 입력은 모두 16px 이상이다. SCR-006의 첫 성공 전 시각 자리에는 화면 스펙 4절에 따라 CPY-035를 쓴다. 시안의 "마지막 성공 갱신: 아직 없음 / None yet"은 기준 문구가 아니다.

### 메트릭 화면 확장

**Accepted (사용자 결정 2026-11-19).** SCR-007 메트릭 화면의 구성 기준이다. 화면 스펙과 충돌하면 스펙이 우선한다. 시각 시안은 [dashboard.html](mockups/dashboard.html)의 SCR-007 프레임 16개(한국어·English 각 8개)다. 상태는 최초 로딩·정상·추이 수집 중·일부 값 확인 불가·갱신 중·조회 실패(이전 값 있음)·조회 실패(이전 값 없음)·요청 거절이다. 관리 세션 만료 상태는 프레임을 두지 않는다. 프레임은 추이 기간으로 최근 1시간을 고른 화면이다. 최근 24시간에서 바뀌는 글씨는 화면 스펙의 CPY-252~254를 따른다. 시안의 숫자는 예시이며 VNC Relay 값이 아니다. 공통 토큰과 [메트릭 화면 전용 토큰](#메트릭-화면-전용-토큰)을 쓴다. 모든 행은 Card·Stat·Gauge·Data table·Badge·Alert·Button·Navbar의 조합이나 변형이다. 함수·props는 모듈 설계에서 정한다.

| 공통 요소 | 토큰·구성 | 폭·상태·사용 조건 | 관계·이유 | 상태 |
| --- | --- | --- | --- | --- |
| 다섯 항목 내비게이션 | 기존 `navbar-item`·`navbar-item-active`·`indicator-width` 재사용. 운영 현황·메트릭·접속 출처·로그·설정 순서. 메트릭 아이콘은 바닥선 위에 높이가 다른 막대 셋이다 | SCR-007은 메트릭 활성. `aria-current="page"`. 모바일 둘째 줄 규칙은 [로그 화면 확장](#로그-화면-확장)과 같다 | 새 토큰이 없다. 항목 수만 늘었다 | Accepted |
| 머리말 | 제목 `typography.heading-page`. 아래 한 줄에 상태 배지와 "마지막 성공 갱신: 시각"(`typography.body-numeric`·`colors.muted-foreground`). 오른쪽 끝에 추이 기간 선택(아래 행)과 `button-outline` [새로고침]을 이 순서로 두고 아래 끝을 맞춘다 | 최초 로딩과 조회 실패(이전 값 없음)는 시각 자리에 "확인 불가"를 쓴다. 정상·일부 값 확인 불가·추이 수집 중에는 상태 배지가 없다. 최초 로딩과 갱신 중은 버튼을 비활성으로 두고, 갱신 중은 글씨를 "갱신 중"으로 바꾼다. 추이 기간 선택은 모든 상태에서 쓸 수 있다. 모바일은 제목·상태·시각, 전체 폭 추이 기간 선택, 전체 폭 버튼 순서로 쌓는다 | 로그 화면 머리말과 같은 구성이다. 상태 배지는 `role="status"` 영역에 둔다 | Accepted (추이 기간 선택은 사용자 결정 2026-11-19) |
| 추이 기간 선택 | [로그 화면 확장](#로그-화면-확장)의 사건 선택과 같은 네이티브 select 변형이다. Input과 같은 바탕·경계·모서리·높이·`typography.input`, 오른쪽 꺾쇠(`icon-size-sm`, `colors.muted-foreground`). 위에 보이는 label(CPY-248, `typography.label`)을 `spacing.xs` 간격으로 둔다. 선택지는 CPY-249·250이다 | 폭은 가장 긴 선택지에 맞춘다. 데스크톱에서는 [새로고침] 왼쪽에 `spacing.sm` 간격으로 둔다. 모바일은 전체 폭이다. 비활성 상태가 없다 | 선택지가 둘이라 라디오도 쓸 수 있지만, 머리말 폭을 덜 쓰고 사건 선택을 그대로 재사용하는 select를 쓴다. 새 토큰과 컴포넌트가 없다. 분할 버튼(새 공통 컴포넌트 필요)과 추이 구역 제목 옆 배치(처리량·CPU 카드도 기간을 따르는 관계가 덜 드러남)는 채택하지 않았다 | Accepted (사용자 결정 2026-11-19) |
| 외부 수집 안내 | `alert-neutral`, neutral 색 원 안 느낌표 아이콘, 본문 `typography.body`. `/metrics`와 `[metrics] enabled = true`는 `typography.data`로 쓴다(CPY-244) | 머리말 아래 전체 폭이다. 모든 상태에서 보인다. 버튼과 제목이 없다. 라이브 영역이 아니다 | VNC Relay 설정 안내이며 오류가 아니므로 `warning`·`destructive`를 쓰지 않는다 | Accepted |
| 상태 안내 | 이전 값이 있는 조회 실패는 `badge-warning`(CPY-019)과 `alert-destructive`(CPY-020). 이전 값이 없는 조회 실패는 `badge-destructive`(CPY-018)와 `alert-destructive`(CPY-021). 요청 거절은 `badge-destructive`(CPY-018)와 `alert-destructive`(CPY-245). 알림 오른쪽에 `button-outline` [새로고침]. 알림은 제목 없이 문장만 쓴다 | 알림은 `role="alert"`다. 이전 값이 있으면 값·추이·성공 시각을 그대로 둔다. 이전 값이 없으면 구역을 그리지 않는다. 실패를 빈 표·빈 차트·0으로 대신하지 않는다 | SCR-006의 조회 실패 안내와 같은 조합이다 | Accepted |
| 구역 제목 | `typography.heading-card`, `colors.foreground`. 카드 밖 `colors.background` 위에 둔다. 제목 아래 간격 `spacing.md`, 구역 사이 `spacing.lg` | 핵심 지표·추이·원인별 수 세 구역에 쓴다. 시간 분포와 프로세스는 카드 제목이 구역 제목이다. 구역은 `section`과 `aria-labelledby`로 이름을 붙인다 | 카드 여러 장을 한 이름으로 묶는다. 카드 안에 카드를 넣지 않는다 | Accepted |
| 핵심 지표 격자 | 카드 8개. 열 최소 폭 `spacing.metric-card-min`, 간격 `spacing.lg`, 한 줄 최대 4개. 열 수는 폭에 맞춰 4·3·2·1로 줄어든다 | 미디어 쿼리 없이 `repeat(auto-fit, minmax(max(최소 폭, (100% - 간격 3개) / 4), 1fr))`로 정한다. 같은 행의 카드는 높이를 맞춘다. 순서는 화면 스펙 표를 따른다 | 한 줄에 4개를 넘기면 값이 좁아진다. 320px에서도 1열로 값이 잘리지 않는다 | Accepted |
| 값 카드 | Card 재사용. 제목 `typography.heading-card`, 설명이 있으면 `typography.label`·`colors.muted-foreground`. 본문은 가운데 정렬한 값 하나(`typography.metric`). 활성 세션 수·대기 연결 수·거절한 연결·CPU 사용률·메모리 사용량에 쓴다 | 값 상태는 아래 "값 상태 표시" 행을 따른다. 단위 글씨는 값과 같은 줄·같은 글씨다. 넘치면 줄을 바꾼다 | Stat의 레이블을 카드 제목 줄로 올렸다. 중계·관리 연결 카드와 제목 높이를 맞추기 위해서다 | Accepted |
| 처리량 카드 | Card 재사용. 본문에 방향 두 줄. 줄마다 방향 표식(`chart-1`·`chart-2`), 방향 이름(`colors.muted-foreground`), 값(`typography.metric`, 형식은 [표시 형식](#표시-형식)의 처리량) | 두 값 가운데 하나라도 없으면 카드 값 전체를 "확인 불가"로 쓴다. 이웃한 두 점이 없으면 "수집 중"을 쓴다 | SCR-002 전송량 카드와 같은 줄 구성이다 | Accepted |
| 사용량 고리 카드 | 기존 Gauge를 그대로 쓴다. 제목 줄과 설명은 SCR-001의 중계 연결·관리 연결 카드와 같다 | 사용량이 없으면 고리 없이 "확인 불가", 상한이 없으면 "상한 확인 불가"를 쓴다 | 새 컴포넌트를 만들지 않는다 | Accepted |
| 추이 차트 카드 | Card 재사용. 제목 줄에 차트 제목(CPY-214·215·217·208·210). 본문은 선 차트와 범례 | 12열 격자에서 6열을 쓴다. 홀수 번째 마지막 카드는 왼쪽에 혼자 둔다. 모바일은 한 열이다 | 차트마다 이름 있는 카드로 나눠야 접근성 이름과 제목이 같다 | Accepted |
| 선 차트 | `chart` 컴포넌트. 높이 `spacing.chart-height`, 선 두께 `spacing.chart-stroke`, 선 색 `chart-line-1`~`3`, 격자 `border`. 가로 격자선 3개(0·위 끝의 절반·위 끝). 세로 격자선은 없다. 선은 점(마커) 없이 잇는다 | 폭은 카드 본문을 채운다. 선 모양은 1번 실선, 2번 파선(`stroke-dasharray` 6 4, 평평한 끝), 3번 점선(`stroke-dasharray` 1 5, 둥근 끝). `vector-effect: non-scaling-stroke`로 폭이 바뀌어도 두께와 점선 간격이 같다. 값이 없는 자리는 선을 끊는다. 보관한 점이 차트별 최소 수(차트 1·5는 2개, 3·4는 3개, 연결 차트는 최근 1시간 13개·최근 24시간 3개) 이상이면 값이 없는 자리가 있어도 축과 범례를 그리고 그을 수 있는 선만 긋는다. 값이 모두 없으면 선 없는 빈 그림이고 범례의 현재 값은 "확인 불가"다. 연결 차트는 1분당 증가량이다(CPY-215). 묶음의 쌍 수 k는 최근 1시간 6, 최근 24시간 1이다. 가장 최근 점의 `seq` S부터 k씩 거꾸로 `S-k..S`, `S-2k..S-k`처럼 묶는다. 묶음은 점 k+1개(이웃한 두 점 k쌍)이고 이웃한 묶음은 경계 점 하나를 함께 쓴다. 묶음의 값은 (마지막 값 − 첫 값) ÷ 두 점의 `at` 차이(초) × 60이다. 기록 간격이 지켜지면 그 1분 동안 늘어난 수와 거의 같고, 기록이 늦어 간격이 길어도 1분당 비율이다. 값은 묶음의 마지막 점 시각에 그린다. 보관하지 않은 `seq`가 묶음에 있으면 모든 계열이, 그 계열 값이 `null`인 점이 있으면 그 계열만 묶음의 값이 없어 선이 끊긴다. 점 k+1개를 채우지 못한 가장 오래된 묶음은 그리지 않는다. 점이 360개(최근 1시간)이면 계열마다 값이 59개, 1440개(최근 24시간)이면 1439개다. y축은 0에서 시작한다. 위 끝은 {2, 4, 6, 8, 10} × 10^k(축 단위 기준) 가운데 보이는 최댓값 이상인 가장 작은 값이다. 그래서 절반 눈금도 항상 정수 배이고 개수 축은 정수 눈금이 된다. 보이는 값이 없거나 모두 0이면 위 끝은 2(축 단위)다. 세 눈금은 위 끝 눈금의 단위와 소수 자릿수를 함께 쓴다. 예: 메모리 최댓값이 49.6 MiB이면 위 끝은 60.0 MiB, 절반은 30.0 MiB, 0은 `0.0 MiB`다(`0.0 KiB`가 아니다). 연결 차트의 눈금은 `6.0`·`3.0`·`0.0`이다. x축 눈금은 보이는 기간을 4등분한 다섯 개다(1시간은 15분, 24시간은 6시간 간격) | 눈금과 범례는 글씨라 SVG 밖 HTML로 쓴다. 폭이 바뀌어도 글씨 크기가 변하지 않는다. 호버·툴팁·초점을 두지 않는다. 값은 범례와 접근 가능한 이름으로 전한다. 연결 차트의 첫 값은 첫 점보다 오른쪽(1분 묶음이 찬 자리)에서 시작한다 | Accepted |
| 차트 범례 | 가로로 나열하고 줄바꿈을 허용한다. 항목은 선 견본(차트와 같은 색·모양·두께), 이름(`typography.body`), 값(CPY-219, `typography.label`·`colors.muted-foreground`)이다. 견본과 이름 사이 `spacing.sm`, 항목 사이 가로 `spacing.lg`·세로 `spacing.xs` | 계열이 하나여도 범례를 둔다. 현재 값이 없으면 현재 값 자리에 "확인 불가"를 쓴다. 연결 차트의 CPY-216은 계열 세 개(수락·거절·중단)로 나눠 쓴다. 연결 차트의 현재 값은 가장 최근 묶음의 1분당 증가량이고 최댓값은 보이는 묶음 값 가운데 가장 큰 값이다. 둘 다 `연결 1분당 증가량` 형식이다 | 색을 못 보는 사용자도 선 모양과 이름으로 계열을 구분한다 | Accepted |
| 차트 빈 자리 | `chart-empty` 컴포넌트. `colors.background` 바탕, `colors.border` 경계, `rounded.md`, 높이 `spacing.chart-height`. 글씨는 가운데 `typography.body`·`colors.muted-foreground`(CPY-220, 최근 24시간은 CPY-253) | 보관한 점이 그 차트의 최소 수(차트 1·5는 2개, 3·4는 3개, 연결 차트는 최근 1시간 13개·최근 24시간 3개)보다 적을 때만 그 차트를 이 자리로 바꾼다. 점이 2개 미만이면 다섯 차트 모두, 2개이면 차트 2·3·4, 최근 1시간에서 12개이면 연결 차트만 이 자리다. 최소 수 이상이면 값이 없어도 이 자리를 쓰지 않는다. 축·범례·선을 그리지 않는다. 아이콘이 없다. 오류 색을 쓰지 않는다 | 빈 차트나 0 선이 "값이 0"으로 읽히지 않게 한다. 점 수가 충분하면 빈 선은 "확인 불가"이지 "모으는 중"이 아니다 | Accepted |
| 시간 분포 표 | Data table 재사용. 카드 제목 CPY-221, 카드 설명 CPY-225(`typography.label`·`colors.muted-foreground`). 열은 항목·속성·개수·평균·p95 상한·분포(CPY-222). 속성은 `typography.data`로 `이름=값`을 쉼표로 잇는다. 숫자 열은 오른쪽 정렬이고 분포 열은 왼쪽 정렬이다 | p95 상한은 `≤ 값`이다. 마지막 경계보다 큰 구간이면 `> 마지막 경계`로 쓴다. 항목 이름은 행마다 쓴다. 분포 열은 행마다 [분포 막대](#메트릭-화면-확장) 하나다. 기록이 없는 항목은 항목 이름과 "기록 없음"(`colors.muted-foreground`) 한 행이며 분포 막대가 없다. 모바일은 카드 목록이며 열 이름을 모두 보인다. 분포 막대도 열 이름이 붙은 한 칸이다 | p95 표시는 글씨라 색에 기대지 않는다. 설명은 정확한 백분위수가 아님을 알린다. 분포 막대는 개수·평균·p95 상한과 같은 `bucket_counts`에서 나온다 | Accepted |
| 원인별 수 표 | Data table 재사용. 카드마다 표 하나, 카드 제목 CPY-227의 항목. 열 머리글은 CPY-228~234. 수는 마지막 열에 오른쪽 정렬. 수 칸은 수 막대와 숫자를 한 줄에 둔다. 속성 값은 `typography.data`로 번역하지 않은 원문이다 | 행은 수가 큰 순서이고 같으면 응답 순서다. `close_cause`는 SCR-001과 같은 종료 원인 배지로 쓰고 목록에 없는 값은 원문을 중립 배지로 쓴다. 속성이 없는 칸은 비운다. 행이 없으면 머리글 아래 "기록 없음" 한 행이며 수 막대가 없다. 모바일은 카드 목록이며 열 이름을 모두 보인다. 수 막대와 숫자는 한 칸에 그대로 둔다 | 원인 코드를 번역하지 않아야 외부 수집 도구의 라벨과 맞춰 볼 수 있다. 수 막대는 어느 원인이 큰지 한눈에 보이게 하는 장식이다 | Accepted |
| 분포 막대 | `<svg>` 하나. 가로 `spacing.icon-size`의 8배, 세로 `spacing.icon-size`의 2배. 구간 개수만큼 같은 폭의 막대(`bucket_counts` 순서, 마지막 구간 포함)를 두고 막대 사이는 막대 폭의 4분의 1이다. 채움 `colors.chart-line-1`. 바닥에 `spacing.border-width` 두께 `colors.border` 선. 축·눈금 글씨가 없다 | 막대 높이는 그 행의 가장 큰 구간 개수에 비례한다. 개수가 0이 아닌 구간의 막대는 `spacing.chart-stroke`(2px)보다 낮아지지 않는다. 개수가 0인 구간은 막대를 그리지 않는다. 구간이 14개(대기·세션) 또는 15개(초기 교환·대상 연결)이다. `role="img"`이고 이름은 CPY-247이다. 이름에는 개수가 0이 아닌 구간만 `≤ 5 ms 3개`처럼 쓴다(경계는 CPY-224와 짧은 시간 길이 형식) | 한 행에서 어느 구간에 몰렸는지만 보여 준다. 최소 높이는 개수가 1이어도 눈에 띄게 하려는 것이라 작은 구간끼리의 높이 차이는 정확한 비례가 아니다. 정확한 값은 접근 가능한 이름과 p95 상한 글씨가 전한다. 폭이 고정이라 열이 늘지 않는다 | Accepted |
| 수 막대 | `<svg>` 하나. 가로 `spacing.icon-size`의 4배, 세로 `spacing.sm`. 띠 `colors.border` 위에 채움 `colors.chart-line-1`을 왼쪽부터 겹친다. 숫자 오른쪽 정렬 칸(`spacing.icon-size`의 2배 최소 폭)이 막대 오른쪽에 붙는다 | 채움 길이는 그 표에서 가장 큰 수에 비례한다. 가장 큰 수는 띠를 모두 채운다. 0이 아닌 수의 채움은 `spacing.chart-stroke`(2px)보다 짧아지지 않는다. 막대가 항상 같은 가로 위치에서 시작해 행끼리 비교할 수 있다. `aria-hidden="true"`이며 이름이 없다. 값은 숫자 글씨다. 행이 없는 표에는 없다 | 값은 숫자가 전하므로 막대를 못 봐도 정보를 잃지 않는다. 표 사이 길이는 비교하지 않는다 | Accepted |
| 프로세스 목록 | Card 재사용. 카드 제목 CPY-237. 레이블·값 목록은 SCR-002 세션 정보 카드의 키·값 목록과 같은 구성이다. 값은 `typography.body-numeric` | 응답에 있는 항목만 쓴다. 열린 핸들 수(Windows)와 열린 파일 기술자 수(Linux)는 응답에 있는 하나만 쓴다. 읽지 못한 값은 "확인 불가" 중립 배지다. CPU 시간은 `사용자 / 시스템` 두 값을 ` / `로 잇는다 | 값이 일곱 개이고 거의 숫자다. 큰 숫자 글씨(`typography.metric`)로 쓰면 목록이 길어진다 | Accepted |
| 값 상태 표시 | 조회 중은 `badge-info`와 시계 아이콘(CPY-016). 확인 불가는 `badge-neutral`(CPY-035)이다. 수집 중은 `badge-neutral`(CPY-212)이다. 기록 없음(CPY-236)은 `colors.muted-foreground` 글씨다 | 최초 로딩은 모든 값 자리에 "조회 중" 배지를 쓰고 차트·표 자리에는 `chart-empty` 박스 안에 같은 배지를 둔다. 차트·표·프로세스 값을 그리지 않고 0으로 대신하지 않는다 | "수집 중"은 오류가 아니라 곧 채워질 값이라 info·warning·destructive 상태 색을 쓰지 않고 중립 배지로 쓴다 | Accepted |

접근성 요약: 상태 배지는 `role="status"`, 실패·거절 알림은 `role="alert"`다. 추이 기간 선택은 보이는 label을 가진 네이티브 select이며 키보드로 고른다. 차트는 `role="img"`이고 이름에 제목과 계열별 값이 들어 있다. 분포 막대도 `role="img"`이고 이름에 개수가 0이 아닌 구간별 개수가 들어 있다(CPY-247). 수 막대는 장식이라 `aria-hidden="true"`이며 값은 숫자 글씨가 전한다. 표는 `caption`(화면에서는 감춤)과 `th scope="col"`을 쓴다. 색만으로 뜻을 전하지 않는다. 눈금 글씨는 12px 아래로 줄이지 않는다.

#### 메트릭 화면 전용 토큰

새 토큰은 모두 SCR-007 전용이다. 기존 토큰으로 만들 수 없는 값만 더했다.

| 토큰 | 값 | 쓰는 곳 | 만든 이유 |
| --- | --- | --- | --- |
| `colors.chart-line-1` | `#1f7f94` | 선 차트 1번 계열(실선) | `chart-1`은 `card`에서 대비 2.32:1이라 3:1을 못 지킨다. 같은 청록 계열로 4.64:1을 얻었다 |
| `colors.chart-line-2` | `#2a8a5a` | 선 차트 2번 계열(파선) | `chart-2`는 2.56:1이다. 같은 녹색 계열로 4.30:1을 얻었다 |
| `colors.chart-line-3` | `#b36a00` | 선 차트 3번 계열(점선) | 연결 차트의 세 번째 계열이 필요하다. 청록·녹색과 색조가 달라 4.22:1이다 |
| `spacing.chart-height` | `160px` | 선 차트 높이, 차트 빈 자리 높이 | 5개 차트가 같은 높이를 써야 줄이 맞는다 |
| `spacing.chart-stroke` | `2px` | 선 차트 선과 범례 견본 두께 | 아이콘 선(`icon-stroke`)보다 굵어야 격자 위에서 읽힌다 |
| `spacing.metric-card-min` | `224px` | 핵심 지표 격자의 카드 최소 폭 | 큰 값 글씨가 줄바꿈 없이 들어가는 최소 폭이다 |

`chart-1`·`chart-2`는 방향 표식에만 남긴다.

분포 막대와 수 막대는 새 토큰을 만들지 않았다. 채움은 `chart-line-1`(`card`에서 4.64:1), 바닥선과 띠는 `border`, 선 두께는 `spacing.border-width`, 크기는 `spacing.icon-size`(16px)의 배수(분포 막대 128px×32px, 수 막대 64px)와 `spacing.sm`(8px)으로 정했다. 0이 아닌 값의 최소 막대 크기(높이·길이)는 `spacing.chart-stroke`(2px)다. 기존 토큰의 배수로 충분해서 간격 토큰을 더하지 않았다.

### 접속 출처 화면 확장

**Accepted (사용자 결정 2026-11-20).** SCR-008 접속 출처 화면의 구성 기준이다. 화면 스펙과 충돌하면 스펙이 우선한다. 문구는 [화면 스펙 9.3.8](../specs/dashboard.md#938-scr-008-접속-출처)의 CPY-255~293을 그대로 쓴다. 이 절은 새 색·간격·글꼴 토큰을 만들지 않고 기존 토큰과 컴포넌트를 조합한다. 시각 시안은 [dashboard.html](mockups/dashboard.html)의 SCR-008 프레임 20개(한국어·English 각 10개)다. 상태는 최초 로딩·정상·사건 없음·IP 정보 DB 상태 둘(DB 상태 섞임, 읽기 실패와 GeoLite)·보관 상한 초과·갱신 중·조회 실패(이전 값 있음)·조회 실패(이전 값 없음)·요청 거절이다. 관리 세션 만료 상태는 프레임을 두지 않는다. 프레임은 집계 기간으로 최근 1시간을 고른 화면이다. 시안의 숫자와 주소는 예시이며 VNC Relay 값이 아니다. 모든 행은 Card·Stat·Data table·Badge·Alert·Button·Link·Navbar의 조합이나 변형이다. 함수·props는 모듈 설계에서 정한다.

상단 막대는 이 절의 채택으로 네 항목에서 다섯 항목이 됐다. 순서는 운영 현황 · 메트릭 · 접속 출처 · 로그 · 설정이다. 영어 상단 막대의 SCR-001 항목 이름은 CPY-294 "Overview"다(사용자 결정 2026-11-20). 화면 제목은 그대로 CPY-004 "Operations overview"다.

| 공통 요소 | 토큰·구성 | 폭·상태·사용 조건 | 관계·이유 | 상태 |
| --- | --- | --- | --- | --- |
| 다섯 항목 내비게이션 | 기존 `navbar-item`·`navbar-item-active`·`indicator-width` 재사용. 운영 현황·메트릭·접속 출처·로그·설정 순서. 접속 출처 아이콘은 위치 핀이다(아래 "접속 출처 아이콘") | SCR-008은 접속 출처 활성. `aria-current="page"`. 모바일은 둘째 줄에 다섯 항목을 모두 두고, 한 줄에 안 들어가면 다음 줄로 넘긴다(숨기지 않음) | 새 토큰이 없다. 항목 수만 늘었다. 기존 로그·메트릭 화면의 내비게이션 구성을 그대로 쓴다 | Accepted |
| 머리말 | 제목 `typography.heading-page`(CPY-255). 아래 한 줄에 상태 배지와 "마지막 성공 갱신: 시각"(`typography.body-numeric`·`colors.muted-foreground`). 오른쪽 끝에 집계 기간 선택과 `button-outline` [새로고침]을 이 순서로 두고 아래 끝을 맞춘다 | 정상·사건 없음·DB 상태·보관 상한 초과에는 상태 배지가 없다. 최초 로딩은 `badge-info` "조회 중"(CPY-016)이고 시각 자리는 "확인 불가"(CPY-035)다. 갱신 중은 `badge-info` "갱신 중"(CPY-017)이고 버튼은 비활성이며 글씨가 "갱신 중"이다. 이전 값이 있는 조회 실패는 `badge-warning` "오래된 데이터"(CPY-019). 이전 값이 없는 조회 실패와 요청 거절은 `badge-destructive` "조회 실패"(CPY-018). 상태 배지는 `role="status"` 영역에 둔다. 모바일은 제목·상태·시각, 전체 폭 집계 기간 선택, 전체 폭 버튼 순서로 쌓는다. | [메트릭 화면 확장](#메트릭-화면-확장)의 머리말과 같은 구성이다. | Accepted |
| 집계 기간 선택 | [메트릭 화면 확장](#메트릭-화면-확장)의 추이 기간 선택을 그대로 쓴다. 네이티브 select, 위에 보이는 label(CPY-256), 선택지 CPY-249·250 | 폭은 가장 긴 선택지에 맞춘다. 모바일은 전체 폭이다. 비활성 상태가 없다. 진입 때 값은 최근 1시간이다 | 새 변형이 없다. label 글씨만 다르다 | Accepted |
| 보관 상한 안내 | `alert-warning`, 경고 아이콘(삼각형 안 느낌표), 본문 `typography.body`(CPY-258) | `dropped_before`가 `window_start` 이상일 때만 머리말 아래 전체 폭에 둔다. 제목·버튼이 없다. 라이브 영역이 아니다. 오류가 아니므로 `alert-destructive`를 쓰지 않는다 | 실패는 아니지만 표의 수가 기간 전체의 수가 아니라는 주의다. 경고 색의 정의("주의가 필요하지만 실패는 아니다")와 맞는다 | Accepted |
| 상태 안내 | 이전 값이 있는 조회 실패는 `alert-destructive`와 CPY-020, 이전 값이 없는 조회 실패는 `alert-destructive`와 CPY-021, 요청 거절은 `alert-destructive`와 CPY-293. 알림 오른쪽에 `button-outline` `sm` [새로고침]. 제목 없이 문장만 쓴다 | `role="alert"`. 이전 값이 있으면(조회 실패·요청 거절) 값·성공 시각을 그대로 둔다. 이전 값이 없으면 구역 자리에 값을 그리지 않고 0이나 빈 표로 대신하지 않는다. 자동 조회로 바뀐 값은 알리지 않는다 | [메트릭 화면 확장](#메트릭-화면-확장)의 상태 안내와 같은 조합이다 | Accepted |
| 요약 구역·카드 7개 | 구역 제목 `typography.heading-card`(CPY-259), 그 아래 설명 한 줄(CPY-261, `typography.label`·`colors.muted-foreground`). 카드 7개는 [메트릭 화면 확장](#메트릭-화면-확장)의 핵심 지표 격자와 값 카드를 재사용한다. 카드 제목 CPY-260, 값 `typography.metric`. 순서는 연결 시도·거절·중단·시작한 세션·주소·국가·ASN | 열 최소 폭 `spacing.metric-card-min`, 간격 `spacing.lg`, 한 줄 최대 4개라 데스크톱은 4개와 3개 두 줄이다. 320px에서 1열이다. 값은 개수 형식(정수, 자릿수 구분)이다. 사건이 없으면 모두 0이다. 최초 로딩에는 카드마다 "조회 중" 배지를 쓴다 | 같은 격자·카드라 새 컴포넌트가 없다. 카드 7개에 설명은 구역 설명 하나로 묶었다. 카드마다 설명을 달면 같은 문장이 7번 나온다 | Accepted |
| IP 정보 DB 카드 | Card 하나. 제목 `typography.heading-card`(CPY-262). 본문에 DB 행 둘(국가 DB, ASN DB. CPY-263)을 이 순서로 쌓고 행 사이에 `colors.border` 구분선을 둔다. 행은 왼쪽에 행 이름(`typography.body-strong`, 최소 폭 `spacing.label-col`), 오른쪽에 상태 배지·메타 값·안내를 둔다. 메타는 로그 화면의 요약 목록(레이블 `muted-foreground`, 값은 `typography.data`와 `typography.body-numeric`)을 재사용한다. 레이블은 CPY-268(종류·빌드 시각·읽은 시각) | 상태 배지는 `not_configured`=`badge-neutral`(글씨만), `loaded`=`badge-success`(체크 아이콘), `stale`=`badge-warning`(삼각형 아이콘), `unavailable`=`badge-destructive`(원 느낌표 아이콘), 모르는 값=받은 글씨 그대로 `badge-neutral`. 글씨는 CPY-264~267이다. `loaded`·`stale`만 메타 값을 보인다. 안내는 `typography.body`다: CPY-269는 `ip_info.country_db`·`ip_info.asn_db` 키를 `typography.data`로 쓴다. CPY-270·271은 원인 문구(CPY-272~275, 모르는 값은 원문)를 넣고 `error`가 `null`이면 원인 문장을 뺀다. DB 상태는 화면 상태 배지를 바꾸지 않는다. 모바일은 행을 한 열로 쌓는다(이름, 배지·메타, 안내) | 상태 색 표의 뜻(성공·경고·위험·중립)을 그대로 따른다. 새 변형이 없다. DB 종류·빌드 시각·읽은 시각은 값이라 번역하지 않는다. 시각은 현지 시각과 시간대다 | Accepted |
| 출처 표시 | IP 정보 DB 카드 맨 아래, `colors.border` 윗선 아래. 문장마다 한 줄, `typography.label`. 링크 부분은 Link(`colors.link`, 밑줄)이고 끝에 새 탭 아이콘(`spacing.icon-size-sm`, 글씨와 간격 `spacing.xs`)을 둔다. 전체가 링크인 문구(CPY-276 DB-IP, CPY-277 IPinfo)와 주소 부분만 링크인 문구(CPY-278 GeoLite의 `https://www.maxmind.com`)가 있다 | 쓰는 DB의 제공자마다 한 번만 보인다. `maxmind`·`unknown`·모르는 값·`provider = null`은 보이지 않는다. 쓰는 DB가 없으면 출처 표시 줄도 없다. 두 언어에서 같은 영어 문구다. 링크는 `target="_blank"`·`rel="noopener noreferrer"`이고 접근 가능한 이름은 보이는 글씨 뒤에 CPY-196을 붙인 글이다. 새 탭 아이콘은 장식이다 | 도움말 링크의 새 탭 규칙(CPY-196, 아이콘 `aria-hidden`)을 재사용한다. 라이선스가 정한 문구라 줄이거나 번역하지 않는다 | Accepted |
| 표 세 개의 공통 구성 | Card 하나에 Data table 하나. 카드 제목 `typography.heading-card`(CPY-279·284·286)와 제목 옆 개수 배지, 아래 `colors.border` 구분선. 표 `caption`은 같은 글씨이며 화면에서만 감춘다. 열 머리글 CPY-280·285·287은 `th scope="col"`. 수 열은 `typography.body-numeric`이고 오른쪽 정렬이다. 행 hover는 `colors.muted` | 개수 배지는 `badge-neutral`이다. `total`이 `items` 수보다 크면 CPY-289("전체 150개 중 상위 100개"), 같으면 CPY-084·085다. 배지는 한 줄 글씨라 320px에서 카드 제목 줄 안에서 제목 아래로 넘어간다. 표는 응답 순서 그대로이며 정렬 조작이 없다. 세 카드는 주소별, 국가별, ASN별 순서로 전체 폭에 쌓는다. 긴 값은 `overflow-wrap:anywhere`로 줄바꿈하고 자르지 않는다 | SCR-001의 목록 카드와 같은 구성이다. 개수 배지 글씨가 길어지는 점만 다르다. ASN별 표가 7열이라 국가별 표와 나란히 두지 않는다 | Accepted |
| 주소별 표 | 9열(주소·국가·ASN·연결 시도·거절·중단·세션·마지막 사건·차단 상태). 마지막 열은 [주소 차단 확장](#주소-차단-확장)이 정한다. 카드 제목 아래 설명 세 줄(CPY-281·283·292, `typography.label`·`colors.muted-foreground`). 주소는 `typography.data`. 마지막 사건은 날짜 위·시각(시간대 포함) 아래 두 줄이다(기존 `.wd`·`.wt` 패턴). ASN 칸은 `AS{n}` 링크 아래 줄에 AS 이름(`typography.label`) | 주소가 38자인 IPv6도 열 안에서 줄바꿈한다. `local = false`이면 주소 글씨 전체가 `https://ipinfo.io/<ip>` 링크이고 글씨 뒤에 새 탭 아이콘이 붙는다. `local = true`이면 링크 없이 로컬 배지가 주소 옆에 온다. AS 이름이 길면 줄바꿈하고 `null`이면 그 줄이 없다 | 마지막 사건을 두 줄로 두어 1024px에서도 열 폭을 아낀다. SCR-001의 시각 칸과 같은 패턴이다 | Accepted |
| 조회 링크(주소·ASN) | Link 재사용(`colors.link`, 밑줄, 주소는 `typography.data`, ASN은 `typography.body-numeric`). 글씨 뒤에 새 탭 아이콘 `spacing.icon-size-sm`(`colors.link`와 같은 색) | 보이는 글씨는 주소 또는 `AS{n}`이고, 접근 가능한 이름은 CPY-291 뒤에 괄호로 CPY-196을 붙인 글이다. `target="_blank"`·`rel="noopener noreferrer"`. hover·focus-visible은 Link와 같다. 모바일에서도 같은 글씨 크기다. 이웃한 링크와 중심 간격이 `spacing.target-min` 이상이 되도록 표 행 간격을 쓴다 | 세션 식별자 링크와 같은 Link다. 새 탭으로 간다는 사실은 아이콘이 보이고 이름이 읽는다 | Accepted |
| 로컬 배지 | `badge-neutral`, 글씨만(CPY-282). 주소 글씨 뒤 `spacing.xs` 간격 | `local = true`인 주소에만 둔다. 글씨가 뜻을 전한다. 이 주소의 국가·ASN 칸은 "알 수 없음"(CPY-288)이다 | 중립 배지는 아이콘 없는 글씨 배지 규칙을 따른다 | Accepted |
| 국가·ASN 값 칸 | 국가는 `{이름} ({코드})`(`typography.body-numeric`). 이름은 화면 언어의 브라우저 지역 이름이고, 이름이 없으면 코드만 쓴다. ASN은 `AS{n}` 링크. 값이 없으면 `colors.muted-foreground` 글씨 "알 수 없음"(CPY-288) | `null` 국가·ASN은 배지가 아니라 흐린 글씨다. ASN이 `null`이면 링크가 없다. 국가별 표의 `null` 행은 응답 순서(같은 연결 시도 수 안에서 마지막)를 따른다. ASN별 표의 이름 칸은 `as_name`이 `null`이면 빈 칸이다 | "확인 불가"(VNC Relay가 값을 못 읽음)와 "알 수 없음"(DB에서 못 찾음)은 뜻이 다르다. 한 열에 배지가 줄줄이 있으면 정상 값이 묻혀서 글씨로만 둔다 | Accepted |
| 표 자리 안내 | 기존 `td.empty`. 기간 안 사건이 없으면 열 머리글 아래 한 칸에 CPY-290. 최초 로딩에는 같은 자리에 "조회 중" 배지 | 세 표 모두 열 머리글을 유지한다. 개수 배지는 "0건"(CPY-084)이다. 오류 색을 쓰지 않는다 | SCR-001의 빈 목록 규칙과 같다 | Accepted |
| 모바일 카드 목록 | 표를 카드 목록으로 바꾸는 규칙([표를 카드로 바꾸는 규칙](#중단점과-모바일-배치))을 그대로 쓴다. 카드 첫 줄은 주소별은 주소와 로컬 배지, 국가별은 국가, ASN별은 ASN이다. 나머지는 열 이름(레이블)과 값 쌍이다. 레이블 `typography.label`·`colors.muted-foreground` | 1023.98px 이하. 정보를 숨기거나 말줄임하지 않는다. `table`·`row`·`cell`·`columnheader` 역할을 명시한다. 이름이 `null`인 ASN별 이름 칸은 값이 없으므로 줄을 두지 않는다. 320px에서 가로 스크롤이 없다 | SCR-001·007의 카드 규칙과 같다 | Accepted |

접속 출처 아이콘: 내비게이션 아이콘은 위치 핀이다. 물방울 모양 윤곽 안에 작은 원이 있다. 연결이 온 곳(출처)의 위치를 뜻한다. 규격은 [아이콘 규칙](#아이콘-규칙)을 따른다: `viewBox="0 0 16 16"`, `stroke="currentColor"`, 선 두께 `spacing.icon-stroke`, 둥근 끝·꺾임. 좌표는 윤곽 `M8 14.25s4.5-3.9 4.5-7.5a4.5 4.5 0 1 0-9 0c0 3.6 4.5 7.5 4.5 7.5z`와 원 `cx="8" cy="6.75" r="1.5"`다. 크기는 `spacing.icon-size`이고 글씨 레이블 "접속 출처"가 항상 함께 있다. 지구 모양은 쓰지 않는다. 언어 선택 아이콘(원 안 경선·적도)과 헷갈리기 때문이다. 새 탭 아이콘(오른쪽 위 화살표와 열린 상자)은 기존 아이콘을 `spacing.icon-size-sm`으로 재사용한다. 체크·삼각형·원 느낌표·시계 아이콘도 기존 상태 아이콘이다.

접근성 요약: 세 표는 `caption`(화면에서는 감춤)과 `th scope="col"`을 쓴다. 모바일 카드 목록에서도 표 역할과 열 이름을 유지한다. 집계 기간 선택은 보이는 label을 가진 네이티브 select이고 조회 중에도 비활성이 아니다. 고른 뒤 초점이 선택에 남는다. 상태 배지는 `role="status"`, 실패·거절 알림은 `role="alert"`다. 자동 갱신으로 바뀐 값은 라이브 영역으로 읽지 않는다. DB 상태 배지와 로컬 배지는 색 외에 글씨(와 상태 아이콘)로 구분한다. 조회 링크와 출처 링크는 밑줄과 새 탭 아이콘이 있고 이름에 CPY-196이 들어간다. 새 탭 아이콘은 `aria-hidden="true"`다. 포커스 링은 기존 `ring` 2px(상단 막대 안은 `navbar-ring`)이다. 긴 IPv6 주소와 긴 AS 이름은 줄바꿈하며 자르지 않는다. 영어 문구는 한국어보다 길 수 있어 열 머리글과 배지에 고정 폭을 두지 않는다.

#### 접속 출처 화면 전용 토큰

새 토큰은 없다. 색은 기존 상태 색(`success`·`warning`·`destructive`·`neutral`·`info`의 세 쌍)과 `link`·`muted-foreground`만 쓴다. 대비는 위쪽 [대비 기준](#대비-기준) 표의 쌍(`link`↔`card` 6.12:1, `muted-foreground`↔`card` 6.03:1, 상태 글씨↔상태 바탕 5.82~6.82:1)을 그대로 쓴다. 간격은 `spacing.label-col`·`metric-card-min`·`xs`~`2xl`·`icon-size-sm`, 모서리는 `rounded.sm`~`xl` 안에서 정했다. 새 값이 필요해지면 이 표에 값과 이유를 먼저 적는다.

#### 채택한 결정

사용자 결정 2026-11-20이다. 초안의 선택을 모두 채택했다. 같은 날 사용자가 시안의 SCR-008 프레임 20개도 채택했다.

| 번호 | 결정한 것 | 채택한 선택 | 이유 |
| --- | --- | --- | --- |
| 1 | 국가별·ASN별 표 배치 | 세 표를 모두 전체 폭으로 쌓는다 | ASN별 7열 표는 AS 이름이 길어 1024px에서 나란히 두면 좁다. 화면 스펙의 와이어프레임은 정보 묶음만 보인다 |
| 2 | 접속 출처 내비게이션 아이콘 | 위치 핀 | 지구는 언어 선택 아이콘과 겹친다 |
| 3 | 값이 없는 국가·ASN(CPY-288)의 표현 | 흐린 글씨 | 중립 배지로 쓰면 로컬 주소 행에서 배지가 세 개(로컬·국가·ASN) 겹친다 |
| 4 | 보관 상한 안내 색 | `alert-warning` | 표의 수가 모자라다는 뜻이라 경고로 둔다 |
| 5 | 최초 로딩의 구역 틀 | SCR-007과 같이 구역 제목과 "조회 중" 배지를 그리고 값은 그리지 않는다 | 화면 스펙 4절이 요약·IP 정보 DB·표의 값을 0으로 대신하지 않도록 정했다 |
| 6 | 데스크톱 1024px 영어 상단 막대 | 다섯 항목을 한 줄에 둔다. SCR-001 항목 이름은 CPY-294 "Overview"를 쓴다(사용자 결정 2026-11-20) | 화면 제목과 같은 "Operations overview"로 두면 1024px에서 메뉴와 도구 사이 간격이 8px만 남고, 도구가 오른쪽 안쪽 여백 24px 중 6.5px를 침범했다. "Overview"로 줄이면 간격이 66.7px이고 오른쪽 여백 24px을 모두 지킨다. 영어 프레임 64개의 상단 막대는 1024·390·320px에서 가로 넘침이 없다 |

시안에서 확인하는 경계 콘텐츠: 로컬 주소 행, 38자 IPv6 주소, 긴 AS 이름, 국가·ASN이 `null`인 행, 제목 옆 CPY-289(전체 150개 중 상위 100개, 전체 120개 중 상위 100개), 보관 상한 안내, DB 상태 넷(`not_configured`·`stale`·`unavailable`·`loaded`)과 제공자별 출처 표시(DB-IP·IPinfo·GeoLite), 사건 없음, 최초 로딩·갱신 중·조회 실패(이전 값 유무)·요청 거절. 폭은 1280·1024·390·320px, 언어는 한국어·English다.

### 주소 차단 확장

**Accepted (사용자 결정 2026-11-20).** SCR-008의 주소 차단·해제, SCR-004·005의 차단 목록, SCR-001의 종료 원인 `ip_denied`의 구성 기준이다. 화면 스펙과 충돌하면 스펙이 우선한다. 문구는 [화면 스펙 9.3.8](../specs/dashboard.md#938-scr-008-접속-출처)·9.3.5·9.3.2의 CPY-295~324를 그대로 쓴다. 동작 기준은 스펙 SCR-008 "주소 차단과 해제" 소절, 5.5절, DASH-089~091이다. 이 절은 새 색·간격·글꼴 토큰을 만들지 않고 기존 토큰과 컴포넌트를 조합한다. 시각 시안은 [dashboard.html](mockups/dashboard.html)의 "주소 차단" 그룹 프레임 36개다. SCR-008은 한국어·English 각 12개(차단 가능·편집 꺼짐·차단 확인·차단 해제 확인·차단 요청 중·차단 해제 요청 중·차단 성공·차단 해제 성공·실패(충돌)·실패(검증 거부)·결과 불명·결과 알림 일람)다. SCR-004는 [relay.deny] 카드, SCR-005는 입력·검증 실패·변경 확인(추가·뺌), SCR-001은 `ip_denied` 행이며 각각 한국어·English 프레임이 있다. 화면 일부만 보이는 프레임은 캡션에 생략한 카드를 적었다. 기존 SCR-008 프레임 20개에도 차단 상태 열을 더했다. 시안의 주소는 문서용 대역이고 숫자는 예시다.

| 공통 요소 | 토큰·구성 | 폭·상태·사용 조건 | 관계·이유 | 상태 |
| --- | --- | --- | --- | --- |
| 차단 상태 열 | 주소별 표의 아홉 번째(마지막) 열. 열 머리글 CPY-295(`th scope="col"`). 칸 안은 가로 `flex`, `flex-wrap`, 간격 `spacing.xs`(세로)·`spacing.sm`(가로). 배지, 버튼, 안내를 이 순서로 둔다 | 데스크톱 열 최소 폭은 `spacing.2xl`의 4배(192px)다. 1024px에서도 표가 가로로 넘치지 않는다(1280·1024·390·320px 측정). 칸이 비는 경우는 로컬 주소이면서 차단되지 않았을 때, 편집이 꺼져 있고 차단되지 않았을 때다. 빈 칸에 글씨를 넣지 않는다. 최초 로딩·사건 없음의 표 자리 안내 칸은 아홉 열 전체에 걸친다 | 스펙이 주소별 표 끝에 열을 더하라고 정했다. 마지막 열이라 기존 8열의 폭 배분을 건드리지 않는다 | Accepted |
| [차단]·[차단 해제] 행 버튼 | `button-outline` `sm`. 글씨는 CPY-296·298이다. 접근 가능한 이름은 `aria-label`로 CPY-297·299(주소 포함)이다. 아이콘 없음. 높이 `spacing.control-height-sm`(32px), 모바일 `spacing.control-height-touch`(44px) | `deny_editable = true`이고 로컬이 아닌 행에만 둔다. 차단 안 된 행은 [차단], 단일 항목으로만 차단된 행은 [차단 해제]다. 범위 항목이 하나라도 있으면 버튼이 없다. 요청 중에는 모든 행의 버튼이 `disabled`(`colors.muted` 바탕, `colors.muted-foreground` 글씨)다. 누르면 확인 대화상자가 열리고 바로 요청하지 않는다 | 행마다 빨간 버튼을 두지 않는다는 기존 규칙(허용·금지 조합 "위험 행동")을 지킨다. 빨강은 대화상자의 확인 버튼에만 쓴다(결정 2·3). 보이는 글씨 "차단"이 접근 가능한 이름에 들어 있어 음성 제어와 맞는다 | Accepted |
| 차단됨 배지 | `badge-destructive` + 원 안 가로줄 아이콘(기존 "세션 종료" 아이콘, `spacing.icon-size-sm`) + 글씨 CPY-300. 아이콘은 `aria-hidden` | 이 주소가 차단 목록에 걸리면 편집 가능 여부와 상관없이 보인다. 로컬 주소도 보인다(로컬 배지 옆에 둘 다). 배지만 보이고 버튼이 없는 경우: 로컬 주소, 범위 항목, 편집 꺼짐 | 글씨·모양·색 세 가지로 전한다. 목록에서 차단된 주소를 빨리 찾는 것이 이 열의 일이다(결정 1) | Accepted |
| 범위 항목 안내 | `typography.label`·`colors.muted-foreground`, 글씨 CPY-301. 배지 아래 줄, 칸 폭 전체(`flex-basis:100%`) | 이 주소가 `/`나 `-`가 든 항목으로 차단되었을 때만 보인다(단일 항목과 섞여도 보인다). 이때 [차단 해제] 버튼은 없다. 링크·버튼이 없는 일반 글이다. 줄바꿈하고 자르지 않는다 | 화면에서 풀 수 없다는 사실과 풀 곳(설정)을 한 문장으로 알린다. 안내가 짧은 열 폭에서 3줄까지 늘어난다 | Accepted |
| 편집 꺼짐 안내 | 주소별 카드 설명의 마지막 줄. `typography.label`·`colors.muted-foreground`, 글씨 CPY-302. 키 이름과 값은 글에 그대로 들어 있다 | `deny_editable = false`일 때만 표 위에 한 줄 더한다. 버튼과 범위 안내(CPY-301)는 없고 차단된 주소의 배지는 남는다. 알림 컴포넌트가 아니라 설명 줄이라 라이브 영역이 아니다 | 같은 카드의 다른 설명 세 줄과 자리·글씨가 같다. 매번 눈에 띄는 알림은 편집을 일부러 끈 운영자에게 잡음이다(결정 7) | Accepted |
| 차단·해제 확인 대화상자 | 기존 `dialog`(최대 폭 `spacing.dialog-max`, 그림자 4배, 뒤 `colors.overlay`). 제목 `typography.heading-card`(CPY-303·307), 라벨 `typography.label`·`colors.muted-foreground`(CPY-304·308), 주소 `typography.data`, 본문 `typography.body`(CPY-305·309), 아래 오른쪽에 `button-outline` [취소] (CPY-011)와 확인 버튼. 차단 확인은 `button-destructive` "차단"(CPY-296), 해제 확인은 `button-primary` "차단 해제"(CPY-298) | 열릴 때 초점이 [취소]에 있다(초점 링 `ring` 2px). Escape·[취소]는 닫고 호출한 행 버튼으로 초점을 돌려준다. 버튼이 사라졌으면 결과 알림 영역으로 돌려준다. 모바일은 버튼을 세로로 쌓고 [취소]가 위다. 뒤 화면은 `inert`다 | SCR-002 세션 종료 대화상자와 같은 모양이다. 새 컴포넌트가 없다. 해제는 되돌릴 수 있는 쪽이라 primary로 둔다(결정 3) | Accepted |
| 요청 중 상태 | 확인 버튼 글씨가 "차단 중…"(CPY-306)·"차단 해제 중…"(CPY-310)으로 바뀌고 `disabled`. [취소]도 `disabled`. 표의 모든 행 버튼도 `disabled`. 새 스피너·막대 없음 | 요청이 끝나면 어떤 결과든 대화상자가 닫힌다. 요청 중에 뒤 화면을 다시 조회하지 않는다 | 기존 버튼 규칙("진행 중 = 글씨 바꿈 + 비활성")이다. 모션을 새로 만들지 않는다 | Accepted |
| 결과 알림 영역 | 머리말 바로 아래, 상태 안내 자리(위 "상태 안내"와 같은 자리). `alert-*` 하나만 보인다. 제목 없이 문장만 쓴다. 주소는 `typography.data` | 성공(CPY-311 차단, CPY-312 해제)은 `alert-success`와 체크 아이콘, `role="status"`. 충돌(CPY-313)·파일 상태(CPY-314)·결과 불명(CPY-317)·해제할 항목이 현재 목록에 없음(CPY-324, PATCH 없이 한 번 다시 조회)은 `alert-warning`, `role="alert"`. 검증 거부(CPY-315, 뒤에 VNC Relay 진단. 신뢰 프록시 겹침은 CPY-322)·요청 오류(CPY-316)·설정 읽기 실패(CPY-318)는 `alert-destructive`, `role="alert"`. 편집 꺼짐(CPY-097)은 `alert-neutral`, `role="status"`. 닫기 버튼이 없다. 알림을 지우는 시점은 스펙에 없어 구현에서 정한다. 어떤 실패도 성공 색으로 보이지 않는다 | SCR-005의 결과 알림 색 배정(충돌·결과 불명은 warning, 검증·쓰기 실패는 destructive, 꺼짐은 neutral)을 그대로 따른다. 새 변형이 없다(결정 8·9·10) | Accepted |
| 모바일 카드의 차단 상태 | 표를 카드로 바꾸는 규칙을 그대로 쓴다. 카드 첫 줄은 주소(와 로컬 배지)다. 차단 상태는 마지막에 레이블 "차단 상태"(CPY-295)와 값 쌍으로 둔다. 값 안은 배지·버튼·안내이고 버튼 높이는 44px다 | 1023.98px 이하. 칸이 비면 그 줄을 두지 않는다(`td:empty{display:none}`). `data-label`·`role` 속성을 유지한다. 가로 스크롤이 없다 | 다른 열과 같은 규칙이라 읽는 순서가 일정하다(결정 5) | Accepted |
| SCR-004 [relay.deny] 카드 | 기존 설정 카드(`card-head`에 `[relay.deny]` `typography.heading-card`, 본문 `config-list`). 행은 키 `relay.deny.sources`(`typography.data`), 값(항목마다 한 줄, `typography.data`), `badge-info` "재시작 없이 적용" | 카드 순서는 `[relay.ticket.server]`, `[relay.deny]`, `[mode1]`이다(설정 계약 순서). 빈 목록은 기존 키처럼 "빈 목록 []"이고 경고하지 않는다 | 동적 키 표시(DASH-091)는 기존 `relay.ticket.*`와 같은 배지다 | Accepted |
| SCR-005 차단 목록 입력 | 접근 정책 카드의 목록 입력(`textarea.input.list-input`, `typography.input-data`). 라벨 한 줄에 이름(CPY-319, `typography.label`)과 키 `relay.deny.sources`(`typography.data`)를 간격 `spacing.sm`으로 둔다. 입력란 아래 도움말은 CPY-320 한 줄이다(`typography.label`·`colors.muted-foreground`). CPY-119는 구역 맨 위의 공통 도움말이 맡는다. 순서는 `mode1.allow_targets` 앞이다 | 문법 오류는 기존 줄 오류(`p.err`, 위치 "n줄:"과 `relay.deny.sources[i]`)이고 입력란은 `aria-invalid="true"`다. 신뢰 프록시와 겹치면 같은 자리에 CPY-322를 보인다. 빈 목록에는 경고(CPY-105)가 없다 | 다른 목록 입력란과 같은 컴포넌트다. 이름을 앞에 둔 점만 다르다(결정 12) | Accepted |
| SCR-005 확인 대화상자의 경고 | 키별 변경 카드 안에 `alert-warning`(경고 아이콘)과 CPY-321("예외: 차단 목록에 새로 넣거나 바꾼 항목에 해당하는 주소의 열린 세션과 대기 연결은 저장 직후 끊깁니다.")을 넣는다. CPY-194(ticket.enabled)와 같은 방식이다. 이전 값 / 새 값, 추가한 항목이 그 위에 있다 | 새 값에 옛 값에 없던 항목 글씨가 있을 때(항목을 더했거나 바꿨을 때)만 보인다. 늘기만 하는 경우로 한정하지 않는다. 뺀 항목만 있으면 경고가 없다. `role="alert"` | 이미 있는 키별 경고 패턴이다. 대화상자 설명(CPY-189)의 "기존 중계 세션은 계속 동작합니다"는 그대로 두고, 이 키의 예외는 CPY-321이 알린다(결정 13) | Accepted |
| 종료 원인 `ip_denied` | SCR-001 최근 종료 목록의 종료 원인 칸. `badge-neutral`, 글씨만(CPY-323) | 다른 종료 원인 배지와 같은 칸·같은 위치다. 아이콘이 없다. 글씨가 뜻을 전한다 | 운영자가 일부러 끊은 일이라 `admin_terminated`·`session_expired`(중립)와 같은 계열이다. 실패 색은 장애로 읽힌다(결정 11) | Accepted |

접근성 요약: 행 버튼의 접근 가능한 이름은 주소를 포함한다(CPY-297·299). 보이는 글씨 "차단"·"차단 해제"가 이름 안에 있다. 차단됨 배지는 색 외에 글씨와 아이콘(`aria-hidden`)으로 전한다. 범위 항목 안내는 일반 글이라 같은 칸에서 배지 뒤에 이어 읽힌다. 확인 대화상자는 `role="dialog"`, `aria-modal="true"`, `aria-labelledby`(제목), `aria-describedby`(본문)를 쓴다. 열릴 때 초점은 [취소]이고, 닫을 때 호출한 버튼으로 돌아간다. 요청 중에는 두 버튼과 모든 행 버튼이 비활성이고, 글씨가 "차단 중…"으로 바뀌어 비활성 이유를 알린다. 성공 알림은 `role="status"`, 실패·결과 불명·해제 대상 없음 알림은 `role="alert"`다. 상태는 색만으로 전하지 않는다(글씨·아이콘 병행). 행 버튼 높이는 데스크톱 32px(최소 24px 이상), 모바일 44px이고, 시안에서 측정했다. 이웃한 행 버튼의 간격이 목표 크기 24px 이상인지는 구현에서 다시 확인한다. 1280·1024·390·320px에서 SCR-008 프레임 44개(기존 20개 포함)와 SCR-004·005·001 차단 프레임 12개가 가로로 넘치지 않는다(측정). 영어 문구가 길어도 열·버튼에 고정 폭을 두지 않는다. 포커스 링은 기존 `ring` 2px이다.

#### 주소 차단 화면 전용 토큰

새 토큰은 없다. 색은 기존 `destructive`·`warning`·`success`·`neutral`·`info`의 세 쌍과 `muted`·`muted-foreground`·`ring`만 쓴다. 대비는 위쪽 [대비 기준](#대비-기준) 표의 쌍을 그대로 쓴다. 간격은 `xs`~`xl`, `dialog-max`, `control-height-sm`, `control-height-touch`, `icon-size-sm`을 쓴다. 차단 상태 열 최소 폭은 `spacing.2xl`의 배수로 계산했다(새 값이 아니다). 새 값이 필요해지면 이 표에 값과 이유를 먼저 적는다.

#### 채택한 결정

사용자 결정 2026-11-20이다. 초안의 결정 1·3·11은 A로, 나머지도 권장안(A)으로 채택했다. 같은 날 사용자가 시안도 채택했다. 결정 3을 따라 위험 버튼 규칙 문장을 함께 고쳤다: 색 표 `colors.destructive` 행, Button 행, 허용·금지 조합 "위험 행동" 행, "벗어난 점" 행이다. 대화상자 행·Dialog 행에는 차단·해제 확인을 더했고, 접속 출처 주소별 표 행은 9열로 고쳤다. 후보 비교 프레임은 채택해서 지웠다.

| 번호 | 결정한 것 | 채택한 선택 | 이유 |
| --- | --- | --- | --- |
| 1 | 차단됨 배지 모양 | `badge-destructive` + 원 안 가로줄 아이콘 | 이 열의 일은 차단된 주소를 한눈에 찾는 것이다. 글씨·모양·색 세 가지로 전하고 확인 버튼의 빨강과 이어진다 |
| 2 | 행 버튼 모양 | 둘 다 `button-outline` `sm` | 기존 변형만 쓰고 "행마다 빨간 버튼 금지"를 지킨다 |
| 3 | 확인 버튼 색 | 차단 확인 `button-destructive`, 해제 확인 `button-primary` | 스펙이 차단 확인을 destructive로 정했다. 해제는 되돌릴 수 있는 쪽이다. 위험 버튼 규칙에 주소 차단 확인을 더했다 |
| 4 | 칸 안 배치 | 배지와 버튼을 한 줄에 두고 모자라면 줄바꿈 | 행 높이를 낮춘다 |
| 5 | 모바일 차단 상태 자리 | 카드 맨 아래 레이블 줄 | 다른 열과 같은 규칙이고 범위 안내가 폭을 넓게 쓴다 |
| 6 | 범위 안내 표현 | 배지 아래 흐린 글씨 한 줄 | 조용하고 열 안에 들어간다. 툴팁은 키보드·터치에서 읽기 어렵다 |
| 7 | 편집 꺼짐 안내 | 주소별 카드 설명 마지막 줄 | 다른 설명 줄과 같은 모양이고 조용하다 |
| 8 | 결과 알림 위치 | 머리말 아래 알림 영역(스펙 와이어프레임) | 다른 상태 알림과 같은 자리다. 알림이 생길 때 그 자리로 스크롤하고 초점을 옮기는 동작이 구현에서 필요하다 |
| 9 | 알림 색 배정 | SCR-005와 같음: 충돌·파일 상태·결과 불명·해제 대상 없음 warning, 검증·요청·읽기 실패 destructive, 꺼짐 neutral | 화면 사이 일관성이 있고 "다시 조회하면 된다"와 "입력을 고쳐야 한다"가 구분된다 |
| 10 | 성공 알림 색 | `alert-success` | SCR-004의 저장 성공 안내와 같다 |
| 11 | `ip_denied` 배지 | `badge-neutral` 글씨만 | 운영자가 일부러 끊은 일이라 `admin_terminated`와 같은 중립이 어울린다 |
| 12 | 차단 목록 입력 라벨 | 이름과 키를 한 줄에 | 스펙 문장("label은 CPY-319와 키 이름")을 그대로 한 줄에 둔다 |
| 13 | 확인 대화상자 설명과 CPY-321 | 설명(CPY-189)은 그대로, 경고는 키 카드 안에 | 스펙과 같다. 같은 화면에서 설명이 모순처럼 읽힐 수 있는 점은 스펙 문구 확인으로 남긴다 |
| 14 | 기존 SCR-008 프레임 20개 | 차단 상태 열을 더한다 | 문서와 구현의 어긋남을 없앤다. 표가 있는 프레임 14개는 행마다 칸을 더했고, 표 자리 안내가 있는 프레임은 열 머리글과 열 걸침(colspan 9)을 맞췄다 |
| 15 | 차단 아이콘 | 기존 원 안 가로줄 재사용 | 새 아이콘이 없다. 같은 모양이 "세션 종료"에도 쓰이지만 뜻("멈춤")이 이어진다 |

시안에서 확인하는 경계 콘텐츠: 38자 IPv6 주소(단일·범위 항목), 로컬 주소(차단됨·차단 안 됨), 단일과 범위가 섞인 주소, 범위 안내가 3줄로 늘어나는 좁은 열, 편집 꺼짐, 요청 중, 실패·결과 불명·해제 대상 없음 문구(CPY-097·313~318·324), 신뢰 프록시 겹침 진단, 차단 항목을 더하는 변경과 빼기만 하는 변경, 영어 문구. 폭은 1280·1024·390·320px, 언어는 한국어·English다.

### 도움말 사이트 확장

**Accepted.** [도움말 사이트 스펙](../specs/help-site.md)의 HLP-001~003과 대시보드 도움말 링크(DASH-064)의 시각 기준이다. 시안은 [help-site.html](mockups/help-site.html)과 [dashboard.html](mockups/dashboard.html)의 도움말 링크 프레임이다. 도움말 사이트는 mdBook 0.5.4로 만든다. mdBook 기본 테마의 색·글꼴·간격 대신 이 문서의 토큰을 쓴다. 아래 다섯 토큰은 도움말 전용이며, 나머지는 공통 토큰과 컴포넌트를 재사용한다.

| 도움말 전용 토큰 | 값 | 쓰임 | 이유 |
| --- | --- | --- | --- |
| `typography.prose` | Pretendard 16px, 400, 행간 1.75, 자간 -0.01em | 도움말 본문의 문단·목록·인용 | 도움말은 긴 글을 읽는 화면이다. 대시보드 본문(`typography.body` 14px, 자간 -0.03em)은 짧은 레이블·값에 맞춘 단계다 |
| `typography.heading-section` | Pretendard 20px, 700, 행간 1.5, 자간 -0.03em | 장 안의 절 제목(`h2`) | 장 제목(`typography.heading-page` 24px)과 소절 제목(`typography.heading-card` 16px) 사이 단계가 없다 |
| `typography.code` | 고정폭 14px, 400, 행간 1.6, 자간 0 | 코드 블록과 본문 안 코드 | `typography.data`(12px)는 표 값용이라 긴 명령·설정 예시에는 작다 |
| `spacing.sidebar-width` | 280px | 데스크톱 폭의 목차 폭 | 가장 긴 장 이름(ko·en)을 한 줄에 담고 본문 폭을 `spacing.prose-max`로 남긴다 |
| `spacing.prose-max` | 760px | 본문 글 상자의 최대 폭 | 한 줄 길이를 한국어 약 45자, 영어 약 90자로 묶어 읽기 쉽게 한다 |

| 구성 | 토큰·구성 | 폭·상태·사용 조건 | 관계·이유 | 상태 |
| --- | --- | --- | --- | --- |
| 페이지 틀 | 바탕 `colors.background`. 위에 상단 막대(전체 폭), 아래 왼쪽 목차와 오른쪽 본문 열 | 데스크톱 폭은 목차 열 `spacing.sidebar-width`와 본문 열. 목차를 접으면 본문 열이 전체 폭을 쓴다. 모바일 폭은 상단 막대·목차·본문을 한 열로 쌓는다 | 대시보드 앱 틀(상단 막대 + 바탕 위 카드)과 같은 층 구조다 | Accepted |
| 상단 막대 | Navbar 재사용: `navbar` 바탕, 높이 `spacing.appbar-height`, 가로 안쪽 `spacing.xl`(모바일 `spacing.lg`). 왼쪽부터 목차 단추(`navbar-item`, 목차 아이콘 + HCP-003), 브랜드 표식과 사이트 이름(HCP-001, `typography.body-strong`, 첫 페이지 링크). 오른쪽에 검색 단추(`navbar-item`, 검색 아이콘 + HCP-004)와 언어 링크(`navbar-item`, 언어 아이콘 + HCP-012) | 페이지와 함께 스크롤하며 고정하지 않는다. 목차 단추는 목차가 펼쳐져 있으면 `navbar-item-active` 바탕이다. 모바일 폭에서는 사이트 이름을 화면에서만 감추고 항목 높이를 `spacing.control-height-touch`로 키운다. 오른쪽 묶음이 한 줄에 들어가지 않으면 다음 줄로 넘기고 숨기지 않는다 | 대시보드 상단 막대 규칙을 그대로 쓴다. 목차 단추를 활성 바탕으로 둬 상태를 색 외에 `aria-expanded`와 함께 알린다 | Accepted |
| 목차 | `card` 바탕, 오른쪽 `spacing.border-width` `colors.border` 선. 안쪽 `spacing.lg`(세로)·`spacing.md`(가로). 항목은 `typography.body`, `foreground`, 안쪽 `spacing.sm`·`spacing.md`, `rounded.md`. hover는 `muted` 바탕. 현재 장은 `muted` 바탕, `typography.body-strong`, 왼쪽 `spacing.indicator-width` `primary` 표시 막대, `aria-current="page"`. 고지 앞 구분선은 `colors.border` | 데스크톱 폭에서는 목차 열의 `card` 바탕과 오른쪽 선이 본문 열 높이만큼 이어진다. 열 안의 항목 목록은 세로로 스크롤해도 화면 안에 남고(sticky), 화면보다 길면 목록 안에서 스크롤한다. 모바일 폭에서는 상단 막대 바로 아래 전체 폭으로 펼치고 아래 `colors.border` 선을 둔다. 닫으면 보이지 않는다 | 상단 막대 항목형 표시(바탕 + 표시 막대)를 밝은 바탕에 맞게 쓴다. 목차는 본문과 다른 열이라 본문·초점을 가리지 않는다([예외](#예외)) | Accepted |
| 본문 글 상자 | Card 재사용(`card`, `colors.border` 경계, 카드 그림자, `rounded.xl`). 최대 폭 `spacing.prose-max`, 안쪽 `spacing.2xl`(모바일 `spacing.lg`). 본문 열 안 바깥 여백은 대시보드 본문과 같다 | 장 제목 `h1`은 `typography.heading-page`. `h2`는 `typography.heading-section`, 위 간격 `spacing.2xl`, 아래 `colors.border` 선과 `spacing.sm` 간격. `h3`는 `typography.heading-card`. 문단·목록은 `typography.prose`, 문단 사이 `spacing.lg`. 링크는 `colors.link` 밑줄. 제목의 절 링크는 `foreground`이며 hover 때만 밑줄 | 대시보드의 Card·Link 규칙을 긴 글에도 적용한다. 공통 색을 재사용한다 | Accepted |
| 본문 안 코드 | `typography.code`, `muted` 바탕, `rounded.sm`, 가로 안쪽 `spacing.xs` | 줄바꿈을 허용한다(`overflow-wrap:anywhere`) | 값 표시(`typography.data`)와 같은 고정폭 계열 | Accepted |
| 코드 블록과 복사 | `muted` 바탕, `colors.border` 경계, `rounded.lg`. 위 막대(`colors.border` 아래 선, 안쪽 `spacing.xs`·`spacing.sm`)에 복사 단추(`button-outline`, 높이 `spacing.control-height-sm`, 복사 아이콘 + HCP-015)와 그 왼쪽 결과 글씨(`typography.label`. 성공은 `success` 색과 성공 아이콘 + HCP-016, 실패는 `destructive` 색과 위험 아이콘 + HCP-017). 코드는 `typography.code`, 안쪽 `spacing.md`·`spacing.lg` | 코드 줄은 줄바꿈하지 않고 블록 안에서만 가로 스크롤한다([예외](#예외)). 결과 글씨는 `role="status"`로 알린다. 모바일에서 복사 단추 높이는 `spacing.control-height-touch` | Button outline `sm`과 상태 색 글씨의 조합이다 | Accepted |
| 인용(참고·주의) | Alert 재사용. "참고"·"Note"는 `alert-info`와 정보 아이콘, "주의"·"Warning"은 `alert-warning`과 경고 아이콘. 그 밖의 인용은 `alert-neutral`. 글씨는 `typography.prose`. 원문 첫 낱말(`**참고:**` 등 굵은 글씨)은 Alert 제목처럼 상태 색(`info`·`warning`)이고 나머지는 `foreground`다 | 원문 첫 낱말을 그대로 보여 주며 색 외에 글씨로 구분한다 | 새 변형 없이 Alert 색 쌍과 제목 색 규칙을 쓴다 | Accepted |
| 문서 표 | Data table 재사용: 바깥 틀은 `colors.border` 경계와 `rounded.lg`. 머리글 `typography.label`·`muted-foreground`, 행 사이 `colors.border` 선, 칸 안쪽 `spacing.sm`·`spacing.md`, 칸 최소 폭 `spacing.label-col`의 1.5배, 글씨 `typography.body` | 모든 폭에서 표 모양을 유지하고, 넓으면 표 틀 안에서만 가로 스크롤한다([예외](#예외)). 칸 안 코드는 낱말 중간에서 줄을 바꾸지 않고 항목 사이에서만 바꾼다 | 대시보드 표와 같은 모양. 바깥 틀은 스크롤 영역의 경계를 보인다 | Accepted |
| 그림 | 최대 폭 100%, `colors.border` 경계, `rounded.lg`, 위아래 `spacing.lg` | 대체 텍스트 필수. 화면 캡처는 실제 대시보드의 데스크톱 폭 화면이다. 구성도는 손으로 쓴 SVG다. 흰 바탕(`card`)에 밝은 테마 색 값(`muted`·`border`·`foreground`·`muted-foreground`·`primary` 계열·`link`·`info` 계열)과 본문 글꼴 목록만 쓴다. 규칙은 [도움말 작성 규칙](../help/AGENTS.md#구성도)을 따른다 | 카드 안 이미지에 Card 경계 규칙을 적용 | Accepted |
| 이전·다음 | 링크 두 개. `card` 바탕, `colors.border` 경계, `rounded.md`, 안쪽 `spacing.md`·`spacing.lg`. 첫 줄은 꺾쇠 아이콘과 HCP-013·HCP-014(`typography.label`·`muted-foreground`), 둘째 줄은 장 이름(`typography.body-strong`, `colors.link`, 밑줄) | 본문 글 상자 아래. 데스크톱은 이전 왼쪽·다음 오른쪽, 각 절반 폭. 모바일은 전체 폭으로 이전 위·다음 아래. 첫 장에는 이전, 마지막 장에는 다음이 없다 | Button outline 모양의 링크. 글씨 레이블이 있어 아이콘만으로 뜻을 전하지 않는다 | Accepted |
| 검색 패널 | Card 재사용. 본문 열 맨 위, 최대 폭 `spacing.prose-max`. 제목 줄은 `typography.heading-card` 제목(HCP-005, 입력 `label`)과 오른쪽 닫기(`button-outline` `sm`, 닫기 아이콘 + HCP-011). 입력은 Input(`typography.input`, 전체 폭). 도움말 HCP-006은 `typography.label`·`muted-foreground`. 상태(HCP-007~HCP-010)는 `typography.body`. 결과는 항목마다 위 `colors.border` 선, 안쪽 `spacing.md`(세로). 첫 줄 장 이름 › 절 이름(`typography.body-strong`, `colors.link`, 밑줄), 둘째 줄 발췌(`typography.body`, `muted-foreground`). 일치 부분은 `<mark>`, `warning-bg` 바탕과 `foreground` 글씨 | 결과 수가 많아도 패널 안에서 줄이지 않고 페이지가 스크롤된다. 실패 상태는 `alert-destructive`, 불러오는 중은 `alert-info`. 모바일에서 입력·단추 높이 `spacing.control-height-touch` | 로그 화면의 검색(Input + 도움말 + 상태 Alert)과 같은 조합. 강조색은 상태 색 가운데 뜻이 겹치지 않는 경고 바탕만 빌린다 | Accepted |
| 단축키 도움말 | Dialog 모양: `card`, `rounded.xl`, 대화상자 그림자, 뒤에 `colors.overlay`. 제목 `typography.heading-card`, 줄마다 키(`kbd`: `typography.code`, `muted` 바탕, `colors.border` 경계, `rounded.sm`, 안쪽 `spacing.xs`)와 설명(`typography.body`) | 폭은 `spacing.dialog-max` 이하, 가운데 | 대시보드 Dialog 모양 재사용 | Accepted |
| 언어 선택(HLP-002)·없는 페이지(HLP-003) | 바탕 가운데, 위에 브랜드 표식, 아래 최대 폭 `spacing.login-max` 카드. 제목 `typography.heading-page`, 안내 `typography.body`. 두 언어 글씨는 각자 `lang`을 가진 줄로 쌓는다. 언어 링크는 `button-outline` 모양(높이 `spacing.control-height`, 모바일 `spacing.control-height-touch`) | 링크 두 개를 데스크톱에서는 한 줄 같은 폭, 모바일에서는 전체 폭으로 쌓는다 | 로그인 카드와 같은 첫 화면 모양. 두 선택이 같은 무게라 primary를 쓰지 않는다 | Accepted |
| 대시보드 도움말 링크 | 상단 막대형: 상단 막대 항목형 링크(`navbar-item`), 도움말 아이콘 + CPY-195 + 새 탭 아이콘(`spacing.icon-size-sm`, 글씨와 간격 `spacing.xs`). 로그인형: Link 재사용(`colors.link`, 밑줄, `typography.body`), 같은 두 아이콘(간격 `spacing.xs`), 높이 `spacing.control-height`(모바일 `spacing.control-height-touch`), 언어 선택과 간격 `spacing.md` | 상단 막대에서는 오른쪽 도구 맨 앞(언어 선택 앞), SCR-003에서는 언어 선택 앞. 모바일 상단 막대 첫 줄에 들어가지 않으면 도구 묶음 안에서 오른쪽 정렬로 다음 줄에 넘기고 숨기지 않는다. 이때 브랜드 표식은 첫 줄 높이(`spacing.control-height-touch`)에 맞춘다. 새 탭 아이콘은 장식이며 CPY-196이 접근 가능한 이름에 들어간다 | 로그아웃과 같은 항목형이다. 로그인 화면은 밝은 바탕이라 Link 규칙을 쓴다 | Accepted |

도움말 아이콘은 공통 규칙(`viewBox="0 0 16 16"`, `currentColor`, 선 굵기 `spacing.icon-stroke`, 둥근 끝·꺾임, `aria-hidden="true"`·`focusable="false"`)으로 직접 그린다: 도움말(원 안 물음표), 새 탭(오른쪽 위 화살표와 열린 상자), 목차(점 셋과 가로줄 셋), 복사(겹친 사각형 둘), 이전·다음(왼쪽·오른쪽 꺾쇠). 이전·다음은 상세 아이콘(오른쪽 꺾쇠)과 그 반전이다. 글씨 레이블을 항상 함께 둔다. mdBook이 싣는 Font Awesome 아이콘은 이 사이트의 조작 요소에 보이지 않게 한다. 이 프로젝트의 조작 요소는 위 아이콘만 쓴다.

도움말 사이트는 라이트 테마만 쓴다. mdBook의 테마 선택·검색·인쇄·목차 폭 조절 손잡이·Font Awesome 메뉴 막대는 쓰지 않거나 보이지 않게 한다. mdBook의 전환 효과는 끈다([모션](#모션)). 포커스 링은 상단 막대 안에서 `navbar-ring`, 밖에서 `ring`이다.


### 모션

모션을 쓰지 않는다. 전환 효과·스피너 애니메이션·스켈레톤 깜박임이 없다. 진행 중 상태는 글씨와 도형으로 표시한다. 따라서 움직임 감소 설정(`prefers-reduced-motion`)에 따른 별도 표현은 필요 없다. 모션을 추가하려면 이 절을 먼저 갱신한다.

## Do's and Don'ts

### 허용·금지 조합

| 대상 | 허용 예시 | 금지 예시 | 판정 이유 |
| --- | --- | --- | --- |
| 상태 표시 | 글씨 "갱신 중" + 정보 도형 + `info` 색 | 색만 다른 점 | 색을 구분하지 못하는 사용자가 상태를 알 수 없다 |
| 링크 | 밑줄 + `link` 색 | 색만 다른 글씨 | 색 외 표시가 없다 |
| 상단 막대 항목 | 아이콘 + 글씨 레이블 | 아이콘만 있는 항목, 툴팁으로만 뜻을 알리기 | 아이콘만으로 뜻을 전하지 않는다 |
| 모바일 표 | 카드 목록으로 바꾸고 모든 값을 보인다 | 가로 스크롤 표, 열 숨김, 말줄임 | 필수 정보가 가려진다([화면 스펙 6절](../specs/dashboard.md#6-화면-크기와-접근성)) |
| 확인하지 못한 값 | "확인 불가" 배지 | 0, 빈 칸, `-`, 빈 고리 | 0과 구분할 수 없다([화면 스펙 3절](../specs/dashboard.md#3-화면-구성과-와이어프레임)) |
| 포커스 | 토큰의 링 | `outline: none`만 적용 | 키보드 위치를 알 수 없다 |
| 위험 행동 | `button-destructive`는 세션 종료·종료 확인·주소 차단 확인에만 쓴다 | 목록 행마다 빨간 종료·차단 버튼, 주요 행동을 빨간색으로 표시 | 종료는 SCR-002의 확인 절차로만 시작한다([화면 스펙 2절](../specs/dashboard.md#2-화면-흐름)). 차단은 SCR-008의 확인 대화상자로만 시작한다 |
| 차트 색 | 방향 표식, 사용량 고리, 추이 차트 선(`chart-line-*`, 선 모양과 범례 글씨를 함께 쓴다) | 글씨 색, 상태 의미를 혼자 전하는 색, 스펙에 없는 그래프, 값을 전하는 선에 `chart-1`·`chart-2` | 글씨 대비 4.5:1을 못 넘는다. 값을 전하는 선은 3:1이 필요하다. 그래프는 새 데이터가 필요하다 |
| 사용량 고리 | 현재·상한 값을 글씨로 함께 쓴다 | 값 없이 고리만 쓰기, 비율에 따라 색 바꾸기 | 스펙에 임계값 규칙이 없다. 값을 확인하려면 글씨가 필요하다 |
| 카드 | `border` 경계와 얕은 그림자 | 굵은 테두리, 진한 그림자, 표 행 줄무늬 | shadcn/ui의 평평한 카드 형태다 |
| 글꼴·자산 | 실행파일에 넣은 Pretendard woff2와 시스템 대체 글꼴, 인라인 SVG | 웹 글꼴 서비스, CDN, 아이콘 글꼴, shadcn/ui·Tailwind 패키지 | 정적 파일만 쓴다 |
| 색 값 | `var(--color-…)` | 화면 CSS에 직접 쓴 `#rrggbb` | 토큰 원본이 둘이 된다 |
| 참고 이미지 | 카드 격자·고리·범례 표식 같은 시각 방향 | 검색·알림·위젯 편집, 스펙에 없는 차트, 이미지 자산 복제 | 스펙에 없는 화면 요소는 새 동작을 만든다 |
| 아이콘 기호 | 직접 그린 인라인 SVG 선 아이콘과 글씨 레이블 함께 쓰기 | 유니코드 문자 기호(◆ ▲ ● ■ ⓘ ⚠), 외부 아이콘 글꼴, CDN | 문자 기호는 플랫폼·글꼴별 정렬·굵기·이모지 치환 차이가 크다. 외부 글꼴은 정적 파일 원칙을 위반한다 |
| 글꼴 굵기 | 400(Regular)과 700(Bold)만 쓴다 | 500 또는 600 굵기 지정, `bolder` 임시 방편 | 글꼴 파일이 두 굵기뿐이다. 대체 글꼴인 맑은 고딕에서 500·600이 400으로 렌더링되어 위계가 사라진다 |

### 예외

아래는 [이전에 채택한 도움말 사이트 확장](README.md#이전-채택-이력)의 예외를 화면별로 식별한 것이다. HLP-002·003의 1080px 배치는 목차와 무관한 공통 LAY-004 규칙으로 기록한다. 대시보드 화면 전용 예외는 없다.

| ID | 대상 스펙 | 화면 ID | 대상과 범위 | 예외 기준 | 이유·채택 근거 | 재검토 조건 |
| --- | --- | --- | --- | --- | --- | --- |
| DESIGN-EX-001 | [도움말 사이트](../specs/help-site.md) | HLP-001 | 목차와 본문 열 | 대시보드 1024px와 다른 1080px 중단점을 쓴다 | mdBook 0.5.4 템플릿의 인라인 스크립트가 폭 1080px로 목차의 처음 상태를 정한다. 다른 값을 쓰면 1024~1079px에서 목차 상태와 배치가 어긋난다. [이전 채택 이력](README.md#이전-채택-이력) | mdBook 버전을 바꾸거나 템플릿을 직접 관리하게 되면 1024px로 맞출지 다시 정한다 |
| DESIGN-EX-002 | [도움말 사이트](../specs/help-site.md) | HLP-001 | 본문의 표·코드 블록 | 표를 카드 목록으로 바꾸지 않고 코드 줄을 줄바꿈하지 않는다. 둘 다 자기 영역 안에서만 가로 스크롤한다 | 문서 표는 Markdown으로 만들며 대시보드 카드 변환의 열 구조가 없다. 코드 줄을 바꾸면 명령·설정이 바뀐 것처럼 보인다. [이전 채택 이력](README.md#이전-채택-이력) | 넓은 표가 읽기 어렵다는 확인이 나오면 [도움말 작성 규칙](../help/AGENTS.md)에 표를 나누는 규칙을 더한다 |
| DESIGN-EX-003 | [도움말 사이트](../specs/help-site.md) | HLP-001 | 데스크톱 목차 | 독립 목차 열의 항목 목록이 화면에 남는다(sticky) | 본문과 다른 열이라 본문과 키보드 초점을 가리지 않는다. [접근성 기준](#접근성-기준)의 포커스 가림 항목은 본문 위에 겹치는 머리글·바닥글을 막는 규칙이다. [이전 채택 이력](README.md#이전-채택-이력) | 목차가 본문 위에 겹치는 배치로 바뀌면 다시 정한다 |

### 선택 기준 변경 이력

폐기하거나 대체한 ID는 없다. 2026-12-15 채택본은 이전 디자인(커밋 `c81314be5138`)에 새 선택 ID를 붙였다.

### 검증

- 실행 절차: [대시보드 프런트엔드를 검증하는 방법](../how-to/verify-dashboard-frontend.md)(Draft)이 정한다.
- 통과 조건: lint 오류 0건. 대비는 [대비 기준](#대비-기준) 표의 기준 이상이다.
- 생성 산출물 대조: `cargo xtask tokens --check`가 이 문서의 YAML에서 만든 CSS를 저장된 CSS 파일과 시안 토큰 블록에 대조한다. 절차와 방법은 [프런트엔드 컨벤션 2절](../conventions/frontend.md#2-토큰-적용과-재사용)이 정한다.
- 자동 검증 결과: `cargo xtask scenarios`가 생성하는 `scenario-report.md`와 CI 실행 결과에서 확인한다([테스트 컨벤션](../conventions/testing.md)).
- 시각 카탈로그: [시각 카탈로그](catalog/index.html)에서 라이트 테마의 토큰, 실제 문구를 넣은 컴포넌트·패턴·배치를 확인한다.
- 시각 검토 범위: SCR-001~008, 도움말 사이트, 대시보드 도움말 링크, 트레이 아이콘. 데스크톱·모바일 폭에서 관련 기준을 대조한다.

문서 검사만으로 실제 화면의 접근성과 시각 품질이 검증되지는 않는다. 시안만 확인한 결과는 구현 검증의 증거가 아니다. 아래 표는 수동 대조와 별도 브라우저 확인의 최신 기록이다. 에이전트 대조는 사람의 비교 판정을 대신하지 않는다.

| 확인 대상 | 대상 버전·범위 | 날짜·환경 | 방법 | 실제 결과·증거 |
| --- | --- | --- | --- | --- |
| 설정 화면 브라우저 호환성 | 커밋 `7ce077f`과 같은 소스. 로그인·설정 보기·편집·변경 확인·적용·VNC Relay 진단·로그아웃 | 2026-11-08. Windows. Chrome 157.0.8103.38·Edge 156.0.4314.58·Firefox 157.0·WebKit 27.2 | 1280·390px × ko·en, 실제 키 입력으로 별도 실행 | 통과(16회). 단계마다 가로 넘침 0. WebKit은 Safari 대체다. 실제 Safari·실기기·스크린 리더·사람 비교는 미실행이다. [검증 how-to](../how-to/verify-dashboard-frontend.md#4-검증) |
| 로그 화면 구현과 시안 대조 | 기준 `f001385` 위 작업 트리. 구현은 커밋 `3df0693`에 포함. SCR-001·002·004·005·006 시안 115개 프레임과 세 항목 상단 막대 | 2026-11-08. Windows, Chrome 157.0.8103.38 | 실제 제품 모듈·CSS와 계약 모양 가짜 API로 1280·390px에서 230쌍·양쪽 PNG 460장 대조 | 통과(확인 범위 한정). 차이 34건 중 구현 결함 15건 수정. 스펙·디자인 우선 차이 17건과 예시 데이터 차이 2건 유지. 구현 가로 넘침·CSP 위반·페이지 오류 0건. 콘솔 오류는 favicon 404 한 건. 에이전트 대조이며 사람 비교는 미실행이다. [검증 how-to](../how-to/verify-dashboard-frontend.md#4-검증) |
| 로그 화면 브라우저 호환성 | 로그 화면과 SCR-001·002·004·005 관련 변경의 실행 작업 트리 | 2026-11-09. Windows Chrome 157.0.8103.38·Edge 156.0.4314.58·WebKit 27.2, WSL Ubuntu Firefox 159.0 | 1280·390px × ko·en, 실제 키 입력으로 별도 실행 | 통과(16회). 240개 관찰점·720개 요소에서 가림·화면 밖·크기 0은 0건. 가로 넘침·페이지 오류 0건. WebKit 네이티브 select·캡처 도구 CSP 보고와 종료 확인 GET의 예상된 404는 별도 기록. WebKit은 Safari 대체다. 실제 Safari·실기기·스크린 리더·사람 비교·키보드 판정은 미실행이다. [검증 how-to](../how-to/verify-dashboard-frontend.md#4-검증) |
| 도움말 사이트 구현과 시안 대조 | 도움말 사이트 구현 작업 트리. [help-site.html](mockups/help-site.html) 21개 프레임(HLP-001~003) | 2026-11-12. Windows, 헤드리스 Chrome(CDP) | `cargo xtask help-serve`로 띄운 사이트를 같은 상태로 만들어 1080·400px(모바일 목차 펼침은 390px)에서 캡처·대조 | 통과(확인 범위 한정). 차이 5건 중 검색 단추 강조 1건 수정. 브라우저 기본 지우기 단추·본문 없는 절의 검색 결과·포인터 흔적·실제 내용 4건 유지. 에이전트 대조이며 사람 비교·다른 브라우저·실기기·스크린 리더·대비 재측정은 미실행이다. [도움말 게시 검증](../how-to/publish-help.md#4-검증) |
| 대시보드 도움말 링크 구현과 시안 대조(DASH-064) | 도움말 링크 구현 작업 트리. SCR-001 정상·SCR-003 프레임, ko·en | 2026-11-12. Windows, 헤드리스 Chrome | 1280·1024·1023·768·390·320px에서 24쌍 캡처·대조 | 통과(확인 범위 한정). 가로 넘침 0건. 모든 링크가 뷰포트 안이다. 차이는 로그인 제목과 예시 데이터다. 사람 비교는 미실행이다. [검증 how-to](../how-to/verify-dashboard-frontend.md#4-검증) |
| 최근 종료 카드 구현과 시안 대조(DASH-066) | 목록 정보 확대 구현 작업 트리. SCR-001 정상 프레임(ko·en)의 최근 종료 카드 | 2026-11-17. Windows, 에이전트가 조작한 Chromium 탭 | 가짜 API 시험 페이지와 시안을 1280·1024·390·320px에서 캡처·대조 | 통과(확인 범위 한정). 배지 줄바꿈·시각 열 폭·좁은 폭 날짜 끊김·머리글 줄바꿈·주소 레이블 위치 수정. en 1024px 주소 열 줄바꿈은 허용 기준과 일치한다. 예시 데이터 차이는 유지. 사람 비교는 미실행이다. [검증 how-to](../how-to/verify-dashboard-frontend.md#4-검증) |
| 대기·활성 카드 구현과 시안 대조(DASH-001·065) | 대기·활성 표 통일 작업 트리. SCR-001 정상 프레임(ko·en)의 대기 연결·활성 세션 카드 | 2026-11-17. Windows, 에이전트가 조작한 Chromium 탭 | 가짜 API 시험 페이지의 대기·활성 카드 16장과 시안 8장을 1280·1024·390·320px에서 캡처·대조 | 통과(확인 범위 한정). 대기 접속 시각·활성 시작 시각은 날짜 아래 시각 한 줄. 활성 주소 레이블은 값 위 줄. 스펙을 따른 활성 주소 레이블 문구와 시안 차이는 유지. 사람 비교는 미실행이다. [검증 how-to](../how-to/verify-dashboard-frontend.md#4-검증) |
| 트레이 아이콘의 브랜드 표식 대조 | 트레이 아이콘 구현 작업 트리. `crates/tray/src/ui.rs`의 `brand_mark_rgba`, 32×32 RGBA | 2026-11-18. Windows | 임시 단위 시험으로 RGBA 추출. 8배 확대한 PNG와 상단 막대 `.navbar-mark` CSS 값(32px·반지름 8px·`#1c2723`·20px `brand` 경로·선 1.75)으로 만든 SVG 렌더링을 육안 비교. 2×2 평균으로 줄인 16px도 확인 | 통과(확인 범위 한정). 모서리 투명, 바탕 `#1c2723`, 화살표 흰색. 화살표 두 개의 위치·방향·두께가 기준 SVG와 일치. 16px에서도 구분된다. 실제 알림 영역 표시와 Windows 자체 축소는 범위 밖이다. 임시 시험과 그림은 저장소에 남기지 않았다 |
| 트레이 아이콘 Windows 그리기 | Release `v2026.11.6`의 브랜드 표식 32×32 RGBA | 2026-11-18. Windows 11, tray-icon 0.26.1과 같은 변환 방식 | RGBA를 BGRA로 바꾸고 픽셀마다 AND 마스크 바이트 하나를 만들어 `CreateIcon`에 전달. `DrawIconEx`로 밝은 바탕·어두운 바탕(`#202020`)에 16·20·24·32px로 그림. 설치 뒤 작업 표시줄 오른쪽 끝을 클릭 없이 캡처 | 통과(확인 범위 한정). 밝은 가장자리 테두리 없음. 16px에서도 두 화살표 구분. 어두운 바탕에서 사각형 테두리는 거의 구분되지 않고 흰 화살표는 또렷하다. 실제 알림 영역 표시는 보지 못했다. 아이콘은 숨김 목록 안에 있고 Windows 저장 스냅숏은 확인 시점에 이전 그림이었다. 그림과 스크립트는 저장소에 남기지 않았다. [수동 운영 검증](../how-to/operate-relay.md#4-검증) |
| 새 문서 형식 전환 검토 | 커밋 `907ee84b6b86`. 시각 카탈로그 5쪽, [dashboard.html](mockups/dashboard.html) 198개·[help-site.html](mockups/help-site.html) 21개 프레임 | 2026-12-15. Windows, Chrome(Playwright)과 Ego Lite 0.6.4.33 | 카탈로그 5쪽의 메뉴 이동·직접 주소·새로 고침과 LAY-001 미리보기 폭 1023·1024·1025·1439·1440·1441px. 이전 채택본(`c81314be5138`)의 시안과 프레임마다 화면 HTML·공통 스타일 대조. `scr001-normal` 1440px과 `hlp001-mobile-open-ko` 390px 픽셀 대조. 새 관리 세션 만료 장면 4개(`scr007-expired-ko`·`-en`, `scr008-expired-ko`·`-en`)를 1440·1024·1023·390·320px에서 채택된 SCR-006 만료 장면과 픽셀 대조 | 통과(확인 범위 한정). 기존 194개·21개 프레임의 화면 HTML과 공통 스타일이 이전 채택본과 같다. 픽셀 차이는 글꼴 안티앨리어싱 수준(최대 밝기 차 16)이다. 새 장면 4개는 모든 폭에서 가로 넘침이 없다. 사람 비교와 다른 브라우저는 미실행이다. 캡처는 저장소에 남기지 않았다 |
| 로그인 화면 브랜드 표식 위치·제목(SCR-003) | 브랜드 표식을 카드 제목 왼쪽으로 옮기고 CPY-006에서 "관리자"를 뺀 작업 트리. 시안 SCR-003 프레임 7개 | 2026-11-21. Windows, 헤드리스 Chrome | `web/dashboard/login/`을 정적 서버로 띄워 1280px과 폭 고정 iframe 320·390px을 ko·en으로 캡처. 시안 `scr003-input`·`scr003-input-en` 프레임 캡처와 대조. 도움말 그림 `login.png`(ko·en)는 Ubuntu에서 3.4절 캡처로 다시 만듦 | 통과(확인 범위 한정). 모든 폭에서 표식이 카드 제목 줄 안 제목 왼쪽에 있고 세로 가운데로 맞는다. 제목은 두 언어 모두 320px에서 한 줄이다. 표식 바탕은 `navbar`다. 실제 VNC Relay의 화면 상태별 동작은 대시보드 실브라우저 시험으로 확인했다. Firefox·WebKit은 보지 않았다. 캡처는 저장소에 남기지 않았다 |

### 미결정 사항

열린 항목은 없다.

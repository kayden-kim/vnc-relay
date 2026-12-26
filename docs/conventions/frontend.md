# VNC Relay 운영 대시보드 프런트엔드 컨벤션

채택된 디자인 기준을 `web/dashboard/`의 HTML·CSS·JavaScript에 일관되게 적용하는 규칙이다. 제품 동작은 [대시보드 화면 스펙](../specs/dashboard.md)에서, 코드의 책임과 내부 구조는 아키텍처 문서에서 정한다.

| 항목 | 값 |
| --- | --- |
| 상태 | Active |
| 채택 근거 | 사용자 확정(2026-10-22, Q09·Q32~Q39) — 대시보드 구현과 검증 규칙. 성능 예산은 별도로 두지 않는다(2026-11-07, Q159). |
| 적용 대상 | `web/dashboard/` 아래 HTML·CSS·JavaScript, 토큰 생성·대조 코드(`xtask/`), 테스트 페이지(`web/dashboard/tests/`), 미리보기(`web/dashboard/preview/`), 시안의 토큰 블록(`docs/design/mockups/dashboard.html`·`help-site.html`), 도움말 사이트의 테마와 사이트 루트(`web/help/theme/`·`web/help/site/`. 예외는 5절) |
| 기준 버전 | Rust 1.99.1(`rust-toolchain.toml`). 대시보드 런타임 의존성 없음. 브라우저 검증에 쓴 Chromium 버전은 검증 기록에 적는다 |
| 관련 디자인 기준 | [운영 대시보드 디자인 시스템](../design/DESIGN.md), [시안과 채택 이력](../design/README.md). 디자인 초안 작업 중 구현 기준은 DESIGN.md에 적은 이전 채택 커밋이다 |
| 관련 아키텍처 문서 | [코드 지도](../architectures/code-map.md), [xtask 모듈 설계](../architectures/xtask.md) |
| 관련 계약 | [관리 API 계약 1.11절](../contracts/management-api-v1.md) (정적 경로·비인증 범위·응답 헤더) |
| 관련 ADR | 없음 |
| 규칙 준수 확인 방법 | `just design-check`, `cargo xtask tokens --check`, 제공 표 대조 테스트(`tests/dashboard_assets.rs`), 브라우저 테스트, [검증 how-to](../how-to/verify-dashboard-frontend.md)의 수동 검토. 변경 범위별 명령과 통과 조건은 [6절](#6-검증-명령과-통과-기준) |

이 문서가 다루는 항목은 다음과 같다.

| 항목 | 이 문서의 절 |
| --- | --- |
| 토큰 CSS 생성과 대조 | [2절](#2-토큰-적용과-재사용) |
| 정적 파일 구조 | [1.1절](#11-정적-파일-구조) |
| 실행 파일 내장 | [1.2절](#12-실행-파일-내장) |
| 시각 카탈로그와 원본 | [시각 카탈로그 원본과 생성](#시각-카탈로그-원본과-생성) |
| 컴포넌트 미리보기 위치, 시안 대조 | [3절](#3-컴포넌트와-콘텐츠) |
| 접근성 검사 | [4절](#4-접근성반응형성능-확인) |
| 브라우저 검증과 검증 방법 | [6절](#6-검증-명령과-통과-기준) |

## 1. 기준과 선택

코드 규칙은 [컨벤션 작성 규칙의 우선순위](AGENTS.md#규칙-우선순위)를 따른다. 디자인·동작 기준의 충돌은 [기준 문서 적용과 충돌 처리](../AGENTS.md#기준-문서-적용과-충돌-처리)를 따른다.

| 선택 항목 | 채택 값·버전 | 근거·기준 위치 |
| --- | --- | --- |
| 프레임워크와 빌드 도구 | 없다. 빌드 단계, 번들러, 트랜스파일러를 쓰지 않는다. 브라우저가 읽는 HTML·CSS·JavaScript를 그대로 배포한다 | [PRD](../requirements/PRD.md) 대시보드 구현, [화면 스펙 1절](../specs/dashboard.md#1-범위와-사용자) |
| 스타일 적용 방식 | 외부 CSS 파일. 토큰 CSS는 DESIGN.md에서 생성하고, 화면 CSS는 `var(--…)`로만 토큰을 쓴다 | [DESIGN.md 정적 파일 원칙](../design/DESIGN.md#정적-파일-원칙), [2절](#2-토큰-적용과-재사용) |
| 컴포넌트 기반 | 외부 UI 라이브러리를 쓰지 않는다. ES 모듈 함수로 공통 컴포넌트를 만들고, 반복 조각은 `<template>` 요소로 둔다 | [PRD](../requirements/PRD.md) (JS 프레임워크 없음), [3절](#3-컴포넌트와-콘텐츠) |
| 아이콘 | 직접 그린 인라인 SVG다. 규격은 [DESIGN.md 아이콘 규칙](../design/DESIGN.md#아이콘-규칙)(크기 16px·14px, 선 두께 `spacing.icon-stroke`)을 따른다. 장식용 SVG는 `aria-hidden="true"`, `focusable="false"`를 붙인다 | [DESIGN.md 아이콘 규칙](../design/DESIGN.md#아이콘-규칙) |
| 미리보기 | 실제 컴포넌트를 불러 쓰는 정적 페이지(`web/dashboard/preview/`) | [3절 컴포넌트 미리보기](#컴포넌트-미리보기) |

선택이 비어 있으면 특정 프레임워크나 라이브러리를 기본값으로 설치하지 않는다. 기존 설정과 사용자 요청을 먼저 확인한다.

### 1.1 정적 파일 구조

대시보드 파일은 `web/dashboard/` 아래에 둔다. 제공 경로는 [관리 API 계약 1.11절](../contracts/management-api-v1.md)의 경로 표와 같아야 한다.

```text
web/dashboard/
├── fonts/            글꼴 원본(Pretendard 부분 글자 woff2 두 개와 라이선스 전문 LICENSE.txt). 제공하지 않는다
├── login/            인증 없이 제공한다 (SCR-003, 로그인 화면)
│   ├── index.html    제공 경로 /login/
│   ├── main.js
│   ├── login.js
│   ├── language.js   app/language.js의 복사본(로그인이 쓰는 것). 생성 산출물. 직접 고치지 않는다
│   ├── login.css
│   ├── components/   app/components/의 복사본(로그인이 쓰는 것). 생성 산출물. 직접 고치지 않는다
│   ├── fonts/        fonts/의 woff2 복사본. 생성 산출물. 직접 고치지 않는다
│   ├── styles/       app/styles/의 base.css·components.css 복사본. 생성 산출물. 직접 고치지 않는다
│   └── tokens.css    생성 산출물. 직접 고치지 않는다
├── app/              관리 세션이 있어야 제공한다 (SCR-001·SCR-002)
│   ├── index.html    제공 경로 /  (/app/index.html은 제공하지 않는다)
│   ├── main.js
│   ├── language.js
│   ├── components/   공통 컴포넌트 ES 모듈
│   ├── fonts/        fonts/의 woff2 복사본. 생성 산출물. 직접 고치지 않는다
│   ├── styles/       화면 CSS
│   └── tokens.css    생성 산출물. 직접 고치지 않는다
├── preview/          개발용 미리보기. 실행 파일에 넣지 않는다
└── tests/            브라우저 테스트 페이지. 실행 파일에 넣지 않는다
```

위 목록은 파일 구조 예시다. 파일을 추가하거나 이름을 정할 때는 아래 규칙을 지킨다.

| 제공 경로 | 원본 파일 | 관리 세션 | 세션이 없을 때 |
| --- | --- | --- | --- |
| `GET /login/` | `login/index.html` | 불필요 | 해당 없음 |
| `GET /login/<파일>` | `login/<파일>` | 불필요 | 해당 없음 |
| `GET /` | `app/index.html` | 필요 | `303 See Other`, `/login/`으로 이동 |
| `GET /app/<파일>` | `app/<파일>` | 필요 | `303 See Other`, `/login/`으로 이동 |

- 제공 표에 없는 파일은 제공하지 않는다. `preview/`와 `tests/`는 제공 표에 넣지 않는다.
- `login/`에는 운영 데이터, 계정 정보, 설정 값을 넣지 않는다([계약 1.11절](../contracts/management-api-v1.md)).
- `login/`과 `app/`은 파일을 공유하지 않는다. 로그인 화면은 세션이 없으므로 `/app/` 파일을 받을 수 없다. 같은 내용이 두 곳에 필요하면 생성 도구가 두 곳에 같은 내용으로 쓰고, 대조 명령이 두 파일의 같음을 확인한다. 로그인 화면이 쓰는 공통 컴포넌트와 스타일도 같은 방식이다(2.3절).
- 파일 이름은 소문자와 하이픈(kebab-case)으로 쓴다. 허용 확장자는 `.html`, `.css`, `.js`다. 다른 형식이 필요하면 이 절을 먼저 고친다.

### 1.2 실행 파일 내장

제공 파일은 실행 파일에 들어 있어야 한다([PRD](../requirements/PRD.md), [DESIGN.md 정적 파일 원칙](../design/DESIGN.md#정적-파일-원칙)).

- 제공 파일은 `include_bytes!`로 실행 파일에 넣는다. 파일이 없으면 빌드가 실패한다.
- 제공 경로, 원본 파일, `Content-Type`을 한 Rust 파일의 표에 적는다. 표에 없는 파일은 넣지 않는다.
- `Content-Type`은 확장자로 정한다: `text/html; charset=utf-8`, `text/css; charset=utf-8`, `text/javascript; charset=utf-8`, `font/woff2`.
- 표 대조 테스트는 `login/`과 `app/`을 걸어 실제 파일 목록과 표를 비교한다. 표에 없는 파일이나 표에만 있는 항목이 있으면 실패한다. 제공 표에 `preview/`나 `tests/` 경로가 있어도 실패한다.
- 정적 응답에는 계약 1.11절의 헤더를 붙인다. `Cache-Control: no-store`는 보호된 정적 응답과 로그인 화면 응답 모두에 붙인다. `Content-Security-Policy: default-src 'self'; frame-ancestors 'none'`은 필수다. `X-Content-Type-Options: nosniff`와 `Referrer-Policy: no-referrer`는 계약에서 권장이다.
- 내장 방법은 `include_bytes!` 표와 대조 테스트다. `build.rs`와 외부 crate는 쓰지 않는다.

### 1.3 HTML·CSS·JavaScript 작성 규칙

다음 규칙은 CSP `default-src 'self'`를 전제로 한다. CSP는 필수다([계약 1.11절](../contracts/management-api-v1.md)). 계약 1.11절은 대시보드가 인라인 스크립트를 쓰지 않는다고 정한다.

- HTML 루트에 `lang`을 둔다. 언어 선택에 따라 값을 바꾼다([화면 언어](../specs/dashboard.md#화면-언어)).
- 스크립트는 `<script type="module" src="…">`로만 불러온다. 인라인 스크립트, `on…` 이벤트 속성, `javascript:` 주소를 쓰지 않는다.
- 스타일은 `<link rel="stylesheet">`로 같은 출처의 파일만 불러온다. `<style>` 요소와 `style` 속성을 쓰지 않는다. 시안(`docs/design/mockups/*.html`)의 `<style>`은 시안 파일 안에서만 쓴다.
- 스크립트로 값을 넣을 때는 `element.style.setProperty()`를 쓴다. 이 방식이 CSP에서 막히는지는 브라우저 테스트로 확인한다.
- 외부 자원을 쓰지 않는다. CDN, 외부 글꼴, 외부 이미지, 외부 스크립트, 외부 `@import`를 금지한다. 요청은 같은 출처의 제공 경로와 `/api/v1/`만 보낸다.
- API에서 받은 값은 `textContent`나 속성으로 넣는다. `innerHTML`에 API 값을 넣지 않는다.
- 폴링 주기와 조회 제한 시간은 코드에 상수로 쓰지 않는다. [관리 API 계약 1.12절](../contracts/management-api-v1.md#112-폴링-주기와-조회-제한-시간의-전달)의 전달 방법을 따른다. 기본값과 범위는 [설정 계약 1.2절](../contracts/config-v4.md#12-키-표)이 정한다.
- JavaScript는 ES 모듈만 쓴다. 번들러, 트랜스파일러, npm 패키지를 쓰지 않는다. 문법 오류는 브라우저 테스트가 찾는다.

## 2. 토큰 적용과 재사용

| 대상 | 해야 할 것 | 피해야 할 것 | 판정 방법 |
| --- | --- | --- | --- |
| 공통 시각 값 | DESIGN.md의 YAML 머리말을 원본으로 쓰고, 생성된 토큰 CSS의 변수로 참조한다. | 같은 색·간격 값을 화면 CSS마다 따로 적는다. | 화면 CSS 검사(2.2절)와 `cargo xtask tokens --check` |
| 생성된 스타일 | 원본을 고치고 `cargo xtask tokens`로 다시 쓴다. | 생성 파일을 손으로 고쳐 원본과 다르게 만든다. | `cargo xtask tokens --check`의 차이 출력 |
| 공통 컴포넌트 | `app/components/`의 기존 컴포넌트와 변형을 먼저 쓴다. | 같은 용도의 컴포넌트를 화면마다 복제한다. | [실제 화면의 공통 요소 검사](../how-to/set-up-and-verify.md#332-화면-구현-검사)와 호출 위치 검토 |
| 새 공통 스타일 | DESIGN.md에 사용 조건을 적은 뒤 변형을 추가한다. | 기존 변형을 설명 없이 덮어쓴다. | 문서와 미리보기 대조 |
| 화면별 예외 | DESIGN.md의 [예외 절](../design/DESIGN.md#예외)에 범위와 근거를 연결한다. | 추적할 수 없는 개별 스타일을 쌓는다. | 예외 ID와 적용 범위 검토 |

이 규칙은 공통 기준으로 관리하는 값에 적용한다. 화면 배치의 근거는 관련 스펙에 연결한다.

| 토큰 관리 항목 | 프로젝트 기준 |
| --- | --- |
| 원본 참조 | [DESIGN.md](../design/DESIGN.md) 첫 `---`부터 둘째 `---`까지의 YAML 머리말. 본문의 표는 원본이 아니다 |
| 참조·생성 관계 | DESIGN.md YAML → `web/dashboard/login/tokens.css`, `web/dashboard/app/tokens.css`(같은 내용) → 화면 CSS가 `var(--…)`로 참조 → 시안의 토큰 블록(표식 사이). 글꼴 원본 `web/dashboard/fonts/` → `app/fonts/`, `login/fonts/`(같은 바이트) |
| 생성 방법 | `cargo xtask tokens`가 원본을 읽어 `:root` 블록과 Pretendard `@font-face` 규칙을 쓰고 글꼴 파일을 복사한다. 생성 파일은 저장소에 커밋한다 |
| 대조 방법 | `cargo xtask tokens --check`가 생성 결과와 두 CSS 파일, 시안 표식 사이 줄, 글꼴 복사본의 바이트를 비교한다. 차이가 있으면 파일과 줄 번호를 출력하고 종료 코드 1로 끝난다 |
| 생성 대상 밖의 규칙 | 중단점과 미디어 쿼리는 [DESIGN.md 중단점 절](../design/DESIGN.md#중단점과-모바일-배치)을 따른다. 화면 배치 미디어 쿼리는 `web/dashboard/app/styles/components.css`에만 둔다(`app.css`에는 `@media`가 없다). 로그인 복사본은 2.3절의 복사 규칙을 따른다. 모션은 없다([DESIGN.md 모션 절](../design/DESIGN.md#모션)). 대비 기준은 [DESIGN.md 대비 기준](../design/DESIGN.md#대비-기준)을 따른다. 글꼴 굵기는 400·700만 쓴다. 글꼴 단계를 쓰는 규칙은 `font-family`와 `letter-spacing`을 함께 그 단계 변수로 정한다([DESIGN.md Typography](../design/DESIGN.md#typography)) |

### 2.1 원본 읽기와 이름 규칙

- 허용 키는 `colors`, `typography`, `spacing`, `rounded`다. `version`, `name`, `description`과 `components`는 CSS로 내보내지 않는다. `components`는 원본 참조용이다.
- `typography`의 단계 아래에는 `fontFamily`, `fontSize`, `fontWeight`, `lineHeight`, `letterSpacing`, `fontFeature`만 쓴다. `fontFeature` 말고는 모든 단계에 있어야 한다.
- 허용하지 않는 키, 중복된 키, 해석할 수 없는 줄이 있으면 생성과 대조를 멈추고 종료 코드 1로 끝난다.
- 값은 YAML 값을 그대로 쓰고, 바깥 따옴표만 벗긴다. 값 안의 따옴표(`'tnum'`, 글꼴 이름)는 그대로 둔다. `#`으로 시작하는 색 값은 따옴표로 감싸야 한다. YAML에서 `#`은 주석 시작이다. 현재 원본은 이 규칙을 따른다(예: `overlay: "#0d1a1580"`).
- 이름은 DESIGN.md의 [CSS 사용자 정의 속성 이름 규칙](../design/DESIGN.md#css-사용자-정의-속성-이름-규칙)을 따른다.

| 원본 | CSS 이름 |
| --- | --- |
| `colors.<이름>` | `--color-<이름>` |
| `spacing.<이름>` | `--space-<이름>` |
| `rounded.<이름>` | `--radius-<이름>` |
| `typography.<단계>.fontFamily·fontSize·fontWeight·lineHeight·letterSpacing·fontFeature` | `--type-<단계>-family·size·weight·line·tracking·feature` |

- 출력은 `:root { … }` 블록 하나와 그 뒤의 `@font-face` 규칙들이다. 한 줄에 한 속성을 쓴다. 속성 순서는 원본 순서를 따른다. 첫 줄에 `Generated file. Do not edit. Source: <경로>` 형식의 주석을 쓴다.
- `@font-face`는 2.4절의 글꼴 파일마다 하나다. 글꼴 이름 `Pretendard`, 굵기, `font-display: swap`, `src: url("<기준>/<파일>") format("woff2")`를 쓴다. 기준은 두 토큰 파일에서 `fonts`(토큰 파일 옆의 `fonts/`)이고, 시안에서 `../../../web/dashboard/fonts`(글꼴 원본)다. 그래서 시안 블록은 이 기준만 토큰 파일과 다르다.

### 2.2 화면 CSS 검사

`cargo xtask tokens --check`는 토큰 파일을 뺀 화면 CSS도 검사한다. 대상은 `web/dashboard/`와 `web/help/` 아래 CSS다. 다음 항목이 있으면 실패한다.

- 16진수 색(`#`과 3·4·6·8자리 수), `rgb(`, `hsl(`
- `url(`, `@import`
- 길이 리터럴(`px`, `em`, `rem`). 미디어 쿼리 조건에서만 쓴다. 조건의 값은 DESIGN.md 중단점 절을 따른다.
- `font-weight`에 토큰 변수나 `inherit`이 아닌 값
- 정의되지 않은 `var(--…)`

`url(`이 필요한 `@font-face`는 생성 토큰 파일에만 있다. 화면 CSS에는 계속 `url(`을 쓰지 않는다.

`just design-implementation`은 화면 CSS의 직접 지정 값과 공통 클래스·토큰 덮어쓰기를 추가로 검사한다. 검사할 경로와 공통 클래스는 [design-check.toml](../../design-check.toml)에 둔다. 새 화면 CSS나 공통 요소를 추가할 때 검사 대상도 함께 갱신한다. [구현 검사 절차](../how-to/set-up-and-verify.md#332-화면-구현-검사)에서 기존 선언과 승인 예외의 구분, 브라우저와 수동 확인의 경계를 확인한다.

### 2.3 로그인 화면의 공통 복사본

로그인 화면은 `app/`의 공통 컴포넌트와 스타일을 복사해 쓴다. 복사본은 손으로 만들지 않는다.

- 복사 목록은 `xtask/src/tokens/shared.rs`의 `SHARED_FILES`다. 현재 목록은 `components/icons.js`, `components/alert.js`, `components/button.js`, `components/text-field.js`, `components/language-select.js`, `styles/base.css`, `styles/components.css`, `language.js`다.
- `cargo xtask tokens`가 `app/`의 원본을 `login/components/`, `login/styles/`, `login/language.js`에 같은 내용으로 쓴다. 첫 줄 주석은 `Generated file. Do not edit. Source: <경로>`다. CSS는 `/* … */`, JavaScript는 `// …` 형식이다.
- `cargo xtask tokens --check`는 복사본마다 생성 결과와 실제 파일을 비교한다. 다르면 차이를 알린다. 없거나 읽을 수 없으면 파일 경로와 함께 오류로 멈춘다. 복사 목록에 없는 파일이 `login/components/`나 `login/styles/`에 있으면 차이로 집계한다.
- 복사본도 화면 CSS 검사(2.2절)와 제공 표 대조(1.2절)의 대상이다. 복사본은 원본과 같으므로 두 검사를 그대로 통과한다.
- 원본을 고치면 `cargo xtask tokens`로 복사본을 다시 쓴다. 로그인 화면에만 다른 모양이 필요하면 복사본을 고치지 않고, 원본 컴포넌트에 옵션을 추가한 뒤 [xtask 모듈 설계](../architectures/xtask.md)와 컴포넌트 모듈 설계에 적는다.

### 2.4 글꼴 파일

글꼴 원본은 `web/dashboard/fonts/`의 `Pretendard-Regular.subset.woff2`(400), `Pretendard-Bold.subset.woff2`(700), `LICENSE.txt`(SIL Open Font License 1.1 전문)다. Pretendard 1.3.9 배포본(`dist/web/static/woff2-subset/`, `dist/LICENSE.txt`)의 원본 그대로다. 파일 목록과 굵기는 `xtask/src/tokens/fonts.rs`의 `FONT_FACES`다.

- `cargo xtask tokens`는 woff2 원본을 `app/fonts/`와 `login/fonts/`에 바이트 그대로 복사한다. 머리 주석은 붙이지 않는다. 로그인 화면은 인증 없이 받아야 하므로 `app/`과 따로 둔다(1.1절).
- `cargo xtask tokens --check`는 복사본의 바이트가 원본과 다르거나, 두 `fonts/` 폴더에 목록 밖 파일이 있으면 차이로 집계한다.
- `web/dashboard/fonts/`는 제공하지 않는다. 시안은 이 원본을 상대 경로로 읽는다.
- `cargo xtask notices`는 `LICENSE.txt` 전문을 배포 고지 `THIRD-PARTY-NOTICES.txt`에 넣는다([라이선스 검사 how-to](../how-to/check-dependency-licenses.md)).
- 글꼴을 바꾸려면 원본과 `FONT_FACES`를 같은 변경에서 고치고 `cargo xtask tokens`와 `cargo xtask notices`를 다시 실행한다.

## 3. 컴포넌트와 콘텐츠

- 변형·크기·시각 상태는 DESIGN.md의 [컴포넌트 표](../design/DESIGN.md#components)를 따른다.
- props, 책임과 내부 상태 관리는 모듈 설계를 따른다.
- 사용자 행동과 오류·로딩·빈 결과·권한 상태는 관련 스펙을 따른다.
- 필요한 변형과 상태는 실행 가능한 컴포넌트 예시로 연결한다.
- 실제 서비스 문구와 비슷한 한글·숫자·긴 문자열로 표시를 확인한다.

좋음: 기존 버튼 컴포넌트의 문서화된 변형으로 주요 행동을 표시한다.

나쁨: 화면마다 버튼의 색과 패딩을 새로 정한다.

이유: 공통 값과 변형을 재사용하면 디자인 기준을 바꿀 때 영향 범위를 확인할 수 있다. 컴포넌트 이름은 예시이며 실제 코드의 이름을 사용한다.

### 컴포넌트 미리보기

미리보기는 `web/dashboard/preview/`에 둔다. 미리보기 페이지는 `app/components/`, `app/tokens.css`, `app/styles/`를 그대로 가져와 쓴다. 미리보기용으로 컴포넌트나 스타일을 복제하지 않는다.

| 미리보기 관리 항목 | 프로젝트 기준 |
| --- | --- |
| 구현과 실행 위치 | `web/dashboard/preview/` 아래 정적 HTML 페이지. 실행은 `cargo xtask dashboard-serve`로 하는 로컬 전용 서버로 한다. 브라우저는 모듈 스크립트를 `file://`로 읽지 않으므로 서버가 필요하다 |
| 재사용 대상 | `web/dashboard/app/components/`, `web/dashboard/app/tokens.css`, `web/dashboard/app/styles/`. 원본은 한 곳이다 |
| 확인할 상태 | DESIGN.md 컴포넌트 표의 항목별 기본·호버·비활성·포커스 상태. 오류·빈 값·긴 한글·긴 영문·긴 숫자(`data` 단계) 상태 |
| 확인 환경 | 폭 1440·1280·1024·1023·768·390·320px, 한국어·영어 문구, 라이트 테마 |
| 배포·공유 범위 | 실행 파일에 넣지 않는다. 제공 표에 없다(1.2절 대조 테스트가 확인한다) |
| 검증과 증거 | 테스트 페이지의 결과(`data-result`), 폭별 스크린샷(저장소에 넣지 않고 `target/`에 둔다), 검증 기록 |

기본 컴포넌트, 컴포넌트 조합, 화면 순서로 확인한다. 예를 들어 `button`과 `input`을 확인한 뒤 필드 묶음과 로그인 폼을 확인한다. 검증을 위해 제품에 없는 상태나 기능을 추가하지 않는다.

### 시각 카탈로그 원본과 생성

- [시각 카탈로그](../design/catalog/index.html)는 제품을 실행하지 않고 디자인 정의와 조합을 비교하는 자료다. `docs/design/examples/`의 본문 조각과 `expressions.css`를 같이 쓴다. `parts/`의 버튼·배지·안내·표 등은 `include:`로 실제 컴포넌트 예시, 패턴, 페이지 템플릿에서 재사용한다. 제품 JavaScript를 실행하거나 운영 요청을 보내지 않는다.
- 기존 제품 표현은 대시보드 `web/dashboard/app/styles/components.css`, 로그인 `web/dashboard/login/login.css`, 도움말 `web/help/theme/help.css` 및 `web/help/site/assets/site.css`가 원본이다. 카탈로그 예시 CSS는 이 표현을 같은 토큰으로 조립하지만 제품 CSS나 시안에서 가져오지 않는다. 카탈로그는 글꼴 파일을 요청하지 않으므로 Pretendard가 설치되지 않았으면 같은 글꼴 스택의 대체 글꼴을 쓴다. 실제 글꼴·포커스·동작은 컴포넌트 미리보기와 구현에서 대조한다.
- 제품 토큰 원본은 계속 DESIGN.md의 YAML이다. 기본 카탈로그 생성기는 그룹 참조를 직접 읽지 못한다. 예를 들어 `{typography.button}`은 `fontSize`, `fontWeight` 등의 묶음이다. `examples/tokens.json`은 원본의 그룹 참조를 필드별 참조로 펼친 생성 입력이며 직접 수정하지 않는다. 원본을 바꾸면 저장소 루트에서 다음 명령으로 이 입력을 다시 만들고 `just design-catalog`로 `docs/design/catalog/`의 다섯 HTML 파일을 갱신한다.

```text
uv run --with pyyaml==6.0.3 python -c "import json,yaml; from pathlib import Path; d=yaml.safe_load(Path('docs/design/DESIGN.md').read_text(encoding='utf-8').split('---',2)[1]); [c.update(typography={k:'{'+ref+'.'+k+'}' for k in d['typography'][ref.split('.',1)[1]]}) for c in d['components'].values() if (ref:=c.get('typography','')[1:-1]).startswith('typography.')]; Path('docs/design/examples/tokens.json').write_text(json.dumps({k:d[k] for k in ('version','name','colors','typography','spacing','rounded','components')},ensure_ascii=True,indent=2)+'\n',encoding='utf-8',newline='\n')"
just design-catalog
```

- `just design-check`로 선택 ID, 등록 장면과 바로가기, 카탈로그 출력 일치를 확인한다. 카탈로그가 읽는 것은 변환한 JSON이므로 YAML과 JSON의 대조는 위 변환으로 한다. 브라우저에서는 320px과 배치 경계 직전·경계·직후(1024·1080·1440px)에서 같은 예시를 본다.
- 초기 형식 이전의 채택본에는 카탈로그 입력과 생성물이 없어 `just design-compare`의 자동 전후 비교를 적용할 수 없다. [이전 채택 이력](../design/README.md#이전-채택-이력)의 고정 버전에서 정의와 HTML 시안을 열어 같은 내용·화면 폭으로 직접 대조한다. 이 대조는 새 시안 채택을 대신하지 않는다.

### 화면 시안과 대조

- HTML 시안은 디자인 기준과 화면 구성을 보여 주는 산출물이다([디자인 문서 작성 규칙](../design/AGENTS.md#html-시안)). 시안은 동작·상태·검증의 기준이 아니다([화면 스펙 서문](../specs/dashboard.md)).
- 시안과 스펙 문장이 다르면 스펙 문장을 따른다.
- 새 화면과 구성이 바뀐 부분은 [채택 당시 버전의 시안](../how-to/set-up-and-verify.md#332-화면-구현-검사)과 같은 상태·폭에서 나란히 대조한다. 기존 화면은 변경 전 구현과도 비교한다. 자동 픽셀 비교는 쓰지 않는다. 비교 페이지를 사용하면 사용자가 차이를 판정한다. 에이전트의 대조는 사람의 비교 판정을 대신하지 않는다. 절차와 스크린샷 위치는 [검증 how-to 3.4절](../how-to/verify-dashboard-frontend.md#34-폭별-스크린샷과-시안-대조-수동), 결과를 남기는 곳과 허용한 차이는 [검증 how-to 4절](../how-to/verify-dashboard-frontend.md#4-검증)을 따른다.
- `docs/design/mockups/`의 기존 두 시안은 직접 작성한 독립 HTML이다. 스펙의 「HTML 시안 원본」을 `없음`으로 두며 `just design-mockups`로 다시 쓰지 않는다. 스펙의 한 화면·상태마다 대표 장면 하나에 `id`, `data-screen`, `data-state`를 붙인다. 같은 상태의 한국어·영어·세부 변형은 기존 `id`와 별도 목차를 유지한다. 기존 표시와 토큰 블록은 그대로 두고 추가 상태에만 기존 표식을 재사용한다.
- 시안의 토큰 블록은 시작·끝 표식으로 감싸고, 생성 결과와 같아야 한다. `cargo xtask tokens --check`가 이 표식 사이를 대조한다. 시안은 저장소 안의 기존 글꼴 원본을 상대 경로로 읽는다. CDN이나 네트워크 요청은 필요하지 않다.

## 4. 접근성·반응형·성능 확인

접근성은 다양한 입력 방식과 보조 기술로 UI를 쓸 수 있는지를 뜻한다. 자동 검사 결과만으로 전체 기준 준수를 선언하지 않는다.

| 대상 | 적용 기준 | 확인 방법 |
| --- | --- | --- |
| 접근성 수준 | WCAG 2.2 AA([DESIGN.md 접근성 기준](../design/DESIGN.md#접근성-기준)). 동작 요구 범위는 [화면 스펙 6절](../specs/dashboard.md#6-화면-크기와-접근성) | 자동: 테스트 페이지가 역할·이름·속성을 확인한다. 수동 체크리스트: 키보드 전체 순회와 스크린 리더 확인. 해당 시나리오는 부분으로 본다. 스크린 리더를 확인하지 않았으면 검증 기록에 미실행으로 남긴다 |
| 키보드와 포커스 | 포커스 표시는 토큰 `spacing.focus-ring-width`와 `spacing.focus-ring-offset`, 링 색 `colors.ring`(상단 막대 안은 `colors.navbar-ring`). 대화상자 포커스 규칙은 [화면 스펙 6절](../specs/dashboard.md#6-화면-크기와-접근성) | 자동: 포커스 순서, 대화상자 열기·닫기 뒤 포커스 위치. 수동: Tab 순회, Esc로 닫기, 기록 |
| 이름과 의미 | 시맨틱 HTML. 상단 막대 메뉴는 `nav`(이름 "주 메뉴"), 본문은 `main`. 카드 배치에서도 `table`·`row`·`cell`·`columnheader` 역할을 명시한다([DESIGN.md 중단점 절](../design/DESIGN.md#중단점과-모바일-배치)) | 자동: 역할과 이름. 수동: 접근성 트리 확인 |
| 대비와 의미 전달 | DESIGN.md [대비 기준](../design/DESIGN.md#대비-기준) 표. 상태는 글씨 레이블과 도형으로 구분한다 | 토큰 쌍은 WCAG 상대 휘도 공식으로 다시 계산하고 값을 검증 기록에 적는다. 색 외 표시는 수동 확인 |
| 반응형과 확대 | 폭 1440·1280·1024·1023·768·390·320px. 200% 확대는 640px과 같다([DESIGN.md 중단점 절](../design/DESIGN.md#중단점과-모바일-배치)) | 자동: 폭별로 Chromium을 열어 `scrollWidth`가 `clientWidth`를 넘지 않는지 확인. 대상 크기는 수동 측정 |
| 모션 | 없다([DESIGN.md 모션 절](../design/DESIGN.md#모션)). 모션을 추가하기 전에 DESIGN.md를 먼저 고친다 | 해당 없음. 추가하면 움직임 감소 설정 처리를 이 표에 추가한다 |
| 성능 | 성능 지표와 예산을 두지 않는다. PRD에 대시보드 성능 요구가 없고, 대시보드는 루프백·소수 관리자용이다. 성능 통과 조건은 없다 | 해당 없음 |

## 5. 예외와 외부 자료

- 시각 예외는 [DESIGN.md 예외 절](../design/DESIGN.md#예외)을 따른다. 현재 도움말 사이트의 세 항목(중단점 1080px, 본문 표·코드 블록의 자기 영역 가로 스크롤, 데스크톱 목차의 sticky)이 있다.
- 코드 예외는 `FE-EX-001`부터 번호를 매기고 범위·근거·재검토 조건을 아래 표에 적는다.

| ID | 범위 | 예외 내용 | 근거 | 재검토 조건 |
| --- | --- | --- | --- | --- |
| FE-EX-001 | 도움말 사이트 전체(`web/help/`) | CSP를 응답 헤더가 아니라 `meta` 요소로 둔다. `meta` CSP는 `frame-ancestors`를 적용하지 않는다. 책 페이지(`web/help/theme/head.hbs`)는 `script-src`와 `style-src`에 `'unsafe-inline'`을 더한다. 사이트 루트(`web/help/site/`)는 `'unsafe-inline'` 없이 1.3절을 따른다 | GitHub Pages는 응답 헤더를 정할 수 없다. 고치지 않고 싣는 mdBook 0.5.4 템플릿에 인라인 스크립트와 `style` 속성이 있다. 사이트는 공개 문서이며 관리 세션·비밀 값·사용자 입력 저장이 없다. 외부 출처 요청은 `default-src 'self'`가 계속 막는다 | mdBook 템플릿을 직접 관리하거나, 응답 헤더를 정할 수 있는 호스팅으로 옮기면 다시 정한다 |
| FE-EX-002 | 도움말 책 스크립트(`web/help/theme/help.js`) | ES 모듈이 아닌 classic 스크립트다. mdBook이 만든 DOM을 고친다. 상단 막대(`.help-top`)를 본문 컨테이너 맨 앞으로 옮겨 Tab 순서를 화면 순서(상단 막대 → 목차 → 본문)와 맞춘다 | mdBook의 `additional-js`는 classic `<script src>`로만 싣는다. 템플릿은 목차를 상단 막대보다 앞에 두며, 템플릿을 고치지 않는다. 초점 순서는 [HELP-010](../specs/help-site.md#7-수용-테스트)이 확인한다 | FE-EX-001과 같다 |

- DESIGN.md는 shadcn/ui의 시각 관례만 참고한다. shadcn/ui와 Tailwind CSS 패키지는 쓰지 않는다([참고 자료](../design/DESIGN.md#참고-자료), [정적 파일 원칙](../design/DESIGN.md#정적-파일-원칙)).
- 참고 이미지는 시각 방향만 참고한다. 이미지 자산과 문구는 복제하지 않는다([DESIGN.md 참고 자료](../design/DESIGN.md#참고-자료)).

## 6. 검증 명령과 통과 기준

절차는 [대시보드 프런트엔드를 검증하는 방법](../how-to/verify-dashboard-frontend.md)(Draft)이 정한다. 결과와 증거는 [검증 기록](../AGENTS.md#검증-기록)을 따른다.

- 실행 환경: [개발 환경·검증 how-to](../how-to/set-up-and-verify.md)의 [전제 조건](../how-to/set-up-and-verify.md#2-전제-조건)이 정한 지원 환경(Windows 11 x64·PowerShell, Ubuntu 24.04 LTS x64·bash)과 고정 Rust 툴체인(1.99.1). Chromium(Chrome 또는 Edge)은 두 OS 모두에 필수다. 없거나 실행되지 않으면 브라우저 시험은 실패한다. Chromium 실행 파일 경로는 환경 변수 `DASHBOARD_BROWSER`로 준다. Node.js는 선택 항목인 DESIGN lint에만 필요하다.
- 실행 위치: 저장소 루트.
- 명령 확인 근거: `xtask/src/main.rs`에 `tokens [--check]`와 `dashboard-serve`가 있다. `tests/dashboard_browser.rs`는 컴포넌트·목 응답 시험을 맡는다. 실제 VNC Relay 화면 시험은 CDP(Chromium의 원격 조작 프로토콜)로 헤드리스 브라우저를 조작한다. `tokio-tungstenite`를 개발 의존성으로 재사용하며 새 crate나 외부 드라이버는 추가하지 않는다. 제공 표 대조는 `tests/dashboard_assets.rs`가 맡는다.
- 브라우저 범위: 자동 검증은 Chromium을 쓴다. Firefox는 수동으로 확인하고 버전을 기록한다. Safari 확인은 저장소 밖 검증 도구인 Playwright의 WebKit 자동 확인으로 대신한다. Playwright를 프로젝트 의존성에 넣지 않는다. 이 엔진은 실제 Safari와 같은 빌드가 아니므로 결과를 "WebKit 대체 확인"으로 적고 Safari 통과로 적지 않는다.
- 실기기 모바일 확인: 변경마다 필수는 아니다. 릴리스 전에 한 번 확인하고 기록한다.

| 변경 범위 | 확인 명령·방법 | 통과 조건 | 절차와 증거 위치 |
| --- | --- | --- | --- |
| 디자인 토큰·문서 | `cargo xtask tokens --check`. 선택: DESIGN.md lint(`@google/design.md`, 고정 버전) | 종료 코드 0. 차이 0건, 금지 항목 0건. lint 오류 0건. 경고 수는 기록한다 | [검증 how-to 3.1절](../how-to/verify-dashboard-frontend.md#31-토큰과-문서-확인) |
| 정적 파일과 내장 | 제공 표 대조 테스트(`tests/dashboard_assets.rs`) | 실제 파일과 표가 일치한다. 금지 경로가 없다 | [검증 how-to 3.2절](../how-to/verify-dashboard-frontend.md#32-제공-파일과-실행-파일-내장-대조) |
| 컴포넌트·스타일 | 브라우저 테스트(`tests/dashboard_browser.rs`)와 화면 CSS 검사(2.2절) | 테스트 페이지의 `data-result`가 `pass`다 | [검증 how-to 3.3절](../how-to/verify-dashboard-frontend.md#33-브라우저-테스트와-보고서) |
| 사용자 동작 | 브라우저 테스트와 `cargo xtask scenarios` | 시나리오의 모든 기대 결과를 확인해야 비부분 표식을 붙인다. 실제 VNC Relay 시험은 실제 로그인·조회·중계·종료 경로를 연결한다. 실패·지연·응답 유실은 시험용 전달 프록시로 만든다. 관리 세션 Si 만료는 실제 300초를 기다린다. 일반 데이터는 실제 VNC Relay 응답을 쓰며, 주입한 오류 응답을 제품에서 발생한 오류로 보고하지 않는다. 설정 화면 시험은 정상 화면 흐름에서 실제 VNC Relay가 만들 수 없는 계약 모양 4xx 응답도 주입할 수 있다. DASH-040의 PATCH 진단 코드와 DASH-043의 `409`·`403`이 해당한다. DASH-043은 같은 VNC Relay 인스턴스에 원시 요청을 보내 얻은 실제 본문을 재생한다. 주입 수를 기록하고 제품에서 발생한 증거로 세지 않는다. 정상 응답 본문은 바꾸지 않는다. 브라우저별 호환성과 사람의 접근성 확인은 DASH-015·DASH-023의 별도 확인 범위다 | [테스트 컨벤션 7절](testing.md#7-테스트와-스펙-시나리오-연결), `.work/reports/scenario-report.md` |
| 시각 결과·접근성 | 폭별 스크린샷, 시안과 나란히 대조, 키보드·스크린 리더 수동 확인 | 스펙과 DESIGN.md 기준을 만족한다. 검토자가 기록한다 | [검증 how-to 3.4~3.7절](../how-to/verify-dashboard-frontend.md#34-폭별-스크린샷과-시안-대조-수동), 판정 주체와 미실행 범위는 [4절](../how-to/verify-dashboard-frontend.md#4-검증) |
| 도움말 사이트 | `cargo xtask help-site`(mdBook 0.5.4, 환경 변수 `MDBOOK` 또는 `PATH`)와 브라우저 시험(`tests/help_site.rs`), 시안 대조 | 빌드·검사의 종료 코드 0. HELP-001~012·014~018 시험 통과. 시안과의 차이는 기준에 맞게 고치거나 기록한다 | [도움말 게시 how-to 3절](../how-to/publish-help.md#3-절차)·[4절](../how-to/publish-help.md#4-검증) |
| 전체 완료 | `just verify`와 변경 범위의 수동 확인 | 필수 자동 검사와 해당 화면·상태의 수동 대조를 모두 통과한다 | [화면 구현 검사](../how-to/set-up-and-verify.md#332-화면-구현-검사) |

시행하지 않은 검사는 성공으로 표시하지 않는다. 미실행 사유와 영향을 검증 기록에 적는다.

## 7. 기존 코드 적용

목업의 `<style>`은 시안 파일이며 제품 파일이 아니므로 CSP 적용 대상이 아니다. 원본을 고치면 생성 산출물은 `cargo xtask tokens`로 다시 쓴다.

## 8. 미결정 사항

열린 항목은 없다.

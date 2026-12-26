# 대시보드 프런트엔드를 검증하는 방법

대시보드 프런트엔드(`web/dashboard/`)가 [프런트엔드 컨벤션](../conventions/frontend.md)과 [디자인 기준](../design/DESIGN.md)을 지키는지 확인한다. 자동 검사 결과는 실행할 때 생성한다. 수동 확인은 [검증 기록](../AGENTS.md#검증-기록)에 따라 실행 결과나 작업 보고에 남긴다. 미실행 범위를 통과로 표시하지 않는다.

이 문서는 Draft다.

| 항목 | 값 |
| --- | --- |
| 대상 독자 | 대시보드 프런트엔드 구현자와 검토자 |
| 검증 상태 | Draft |
| 검증 환경·버전 | 고정 Rust 툴체인과 지원 OS는 2·3절을 따른다. 검토에 사용한 브라우저·도구의 실제 버전은 해당 실행 결과에 적는다 |
| 최종 검증일 | 없음(Draft). 범위별 최신 기록은 2026-11-29이며 4절에 있다 |
| 관련 기준 문서 | [프런트엔드 컨벤션](../conventions/frontend.md), [디자인 기준](../design/DESIGN.md), [화면 스펙](../specs/dashboard.md), [관리 API 계약 1.11절](../contracts/management-api-v1.md) |

## 1. 대상과 영향

- 대상: `web/dashboard/` 정적 파일, `docs/design/DESIGN.md`의 YAML 토큰, `docs/design/mockups/dashboard.html`·`help-site.html`의 토큰 블록, `tests/dashboard_assets.rs`·`tests/dashboard_browser.rs`·`tests/dashboard_live/main.rs`와 그 공통·화면별 본문.
- 예상 사용자 영향: 운영 중인 VNC Relay를 멈추지 않는다. 실제 VNC Relay 시험은 OS 임시 폴더에 계정·설정·브라우저 프로필을 만들고, 임의 루프백 포트에 시험용 VNC Relay·전달 프록시·TCP 중계를 연다. 자신이 시작한 프로세스와 소켓만 종료한다. 기존 토큰·정적 검사는 파일을 읽고 `target/` 아래에 결과를 쓴다.
- 작업 허용 시간: 자동 검사는 VNC Relay 중단이 필요 없다. 수동 검토(3.4~3.7절)는 검토자의 시간이 필요하다.

## 2. 전제 조건

- [ ] 검증할 커밋을 정했고, `git status --short` 결과를 검증 기록에 적었다.
- [ ] 고정 Rust 툴체인 1.99.1을 쓴다(`rust-toolchain.toml`).
- [ ] Chromium(Chrome 또는 Edge)은 두 OS 모두 필수다. 실행 파일 경로를 환경 변수 `DASHBOARD_BROWSER`에 넣을 수 있다. 넣지 않으면 표준 설치 경로와 PATH에서 Chrome, 다음 Edge를 찾는다. 찾지 못하면 브라우저 시험은 실패한다. 환경 변수 이름은 이 문서의 기본값이다.
- [ ] Firefox 수동 검토에 쓸 버전을 정했다. 실제 버전은 검증 기록에 적는다.
- [ ] Safari 대체 확인에 쓸 Playwright와 WebKit을 저장소 밖에 준비했다. 두 버전은 검증 기록에 적는다.
- [ ] (선택) Node.js와 고정 버전의 `@google/design.md`를 준비했다. 고정 버전은 검증 기록에 적는다.
- [ ] 수동 검토자와 스크린 리더 환경을 정했다.


## 3. 절차

- 실행 환경: Ubuntu 24.04 LTS x64는 bash, Windows 11 x64는 PowerShell을 쓴다. 지원 환경은 [개발 환경·검증 how-to 2절](set-up-and-verify.md#2-전제-조건)을 따른다.
- 실행 위치: 저장소 루트
- 바꿔 넣을 값: `DASHBOARD_BROWSER`에는 Chromium 실행 파일 경로를 넣는다. 확인하려면 경로를 직접 실행해 `--version`이 버전을 출력하는지 본다. 경로에 공백이 있으면 큰따옴표로 감싼다.
- 최대 대기 시간: 일반 자동 명령은 10분을 기본값으로 쓴다. 실제 VNC Relay 브라우저 시험 묶음과 전체 게이트는 `Si=300s` 실제 만료를 포함하므로 20분 이상 허용한다. 수동 검토에는 시간 한도가 없다.

### 3.1 토큰과 문서 확인

1. 저장된 토큰 CSS를 DESIGN.md YAML에서 다시 만든 결과와 대조한다. 로그인 화면의 생성 복사본(`web/dashboard/login/components/`, `web/dashboard/login/styles/`)도 원본 `web/dashboard/app/`과 같은지 대조한다.

   영향: 없음. 파일을 쓰지 않는다.

   ```shell
   cargo xtask tokens --check
   ```

   기대 결과: 종료 코드 0. 차이가 있으면 파일 이름과 줄이 출력되고 종료 코드가 0이 아니다.

2. (선택) DESIGN.md 린트를 실행한다.

   영향: 없음. `npx`가 패키지를 내려받는다. 고정 버전은 아직 정하지 않았다. 처음 실행할 때 정하고 검증 기록에 적는다.

   ```shell
   npx -y -p @google/design.md@<고정 버전> designmd lint docs/design/DESIGN.md
   ```

   기대 결과: 오류 0건. 경고 수와 정보 수를 검증 기록에 적는다([디자인 기준 검증 절](../design/DESIGN.md#검증)).

### 3.2 제공 파일과 실행 파일 내장 대조

1. 제공 표와 `web/dashboard/`의 실제 파일을 비교한다. 빠진 파일이나 표에 없는 파일이 있는지 확인한다.

   영향: 없음. 테스트 빌드 결과는 `target/` 아래에 쓴다.

   ```shell
   cargo test --test dashboard_assets
   ```

   기대 결과: `test result: ok.` 줄이 나온다. 실패한 테스트 이름이 있으면 실패다.

### 3.3 브라우저 테스트와 보고서

1. 헤드리스 Chromium으로 브라우저 테스트를 실행한다.

   영향: 임시 브라우저 프로필을 만든다. 실행이 끝나면 지운다(이 문서의 기본값).

   ```shell
   cargo test --test dashboard_browser
   ```

   기대 결과: `test result: ok.` 줄이 나온다. 각 테스트 페이지의 `data-result` 값이 `pass`다. `DASHBOARD_BROWSER`가 없거나 실행되지 않으면 테스트가 실패해야 한다.

   폭 매트릭스(1440·1280·1024·1023·768·390·320px)의 1440px 실행은 활성 세션·최근 종료 표의 카드 배치다. 헤드리스 Chromium의 화면 폭이 `--window-size`보다 약 22px 작기 때문이다. 두 표의 표 배치(화면 폭 1440px 이상)는 `operations_shows_the_session_tables_in_table_layout_in_browser`가 1600px에서 따로 확인한다.

   실제 VNC Relay·CDP 수용 시험도 실행한다. `dashboard_controls_use_shared_styles`는 실제 로그인부터 운영 현황, 세션 종료 확인, 설정 보기·편집, 최근 로그, 메트릭, 접속 출처까지 연다. 화면별 필수 요소와 버튼·선택·입력·탐색·대화상자·표의 공통 클래스와 인라인 스타일을 확인한다. 이 검사만 실행하려면 `cargo test --test dashboard_live dashboard_controls_use_shared_styles`를 쓴다.

   ```shell
   cargo test --test dashboard_live
   ```

   일반 API 데이터는 실제 `serve`에서 얻는다. 시험 TCP 프록시의 지연·유실·계약 모양 500은 전달·주입 카운터로 구분한다. 주입한 500을 VNC Relay 자체 실패 증거라고 적지 않는다. DASH-008은 운영 현황과 상세에서 `Si=300s`를 실제로 기다린다. 이 명령을 60초에 끊지 않는다. Chrome·Edge 경로 탐색은 기존 `DASHBOARD_BROWSER` 규칙과 같다. 브라우저·VNC Relay·프록시는 시험 종료 시 정리한다. DASH-015·023의 수동 확인은 이 명령으로 대체하지 않는다.


2. 시나리오 보고서를 갱신한다.

   영향: `.work/reports/scenario-report.md`를 덮어쓴다.

   ```shell
   cargo xtask scenarios
   ```

   기대 결과: 자동으로 연결된 DASH 항목의 상태가 `통과`다. `부분` 표식이 붙으면 검증 기록에 이유를 적는다. `tests/dashboard_live/main.rs`의 비부분 행은 각 기대 결과 전체를 연결한다. 실행하지 않은 시험은 통과가 아니다. DASH-015·023의 수동 범위는 별도다([테스트 컨벤션 7절](../conventions/testing.md#7-테스트와-스펙-시나리오-연결)).

### 3.4 폭별 스크린샷과 시안 대조 (수동)

1. 미리보기 서버를 실행한다.

   영향: 루프백 주소의 포트 하나를 연다. Ctrl+C로 멈춘다.

   ```shell
   cargo xtask dashboard-serve
   ```

   기대 결과: 로컬 주소 한 줄이 출력되고 프로세스가 계속 실행된다.

2. 같은 화면 상태를 폭 1440·1280·1024·1023·768·390·320px에서 연다. [채택 버전](set-up-and-verify.md#332-화면-구현-검사)의 `docs/design/mockups/dashboard.html`에서 같은 상태의 프레임도 같은 폭에서 연다.

   영향: 없음. 스크린샷은 `target/dashboard-shots/<폭>/<화면 상태>.png`에 저장하고 커밋하지 않는다.

   기대 결과: 페이지에 가로 스크롤이 없다. 화면 상태는 [화면 스펙 4절](../specs/dashboard.md#4-화면-상태와-갱신)의 SCR-001·SCR-002·SCR-003이다.

3. [화면 구현 검사](set-up-and-verify.md#332-화면-구현-검사)의 조건을 맞춰 변경 전·후 구현을 나란히 본다. 새 화면과 의도한 변경은 채택된 시안과 대조한다. 차이와 기준 버전을 적는다. 자동 픽셀 비교는 하지 않는다.

   영향: 없음.

   기대 결과: 차이가 없거나, 차이가 화면 스펙과 디자인 기준에 맞는다. 시안과 스펙 문장이 다르면 스펙을 따른다.

4. 사람의 비교에는 비교 페이지를 쓴다. 저장소 밖 도구로 시안 프레임 26개와 같은 상태의 구현 화면을 2단계의 7개 폭(1440·1280·1024·1023·768·390·320px)으로 찍어 `target/` 아래 비교 페이지에 나란히 놓는다. 사용자가 이 페이지를 보고 차이를 판정한다. 설정·최근 로그·접속 ticket·도움말 링크·목록의 검토에는 해당 시안 프레임도 포함한다.

   시안 페이지는 프레임마다 18px 여백이 있다. 그래서 도구는 시안 뷰포트를 18px 넓혀 시안 내용 폭을 구현 뷰포트와 맞춘다. 1023px만 예외다. 시안 뷰포트를 1041px로 넓히면 중단점 `max-width:1023.98px`을 넘어 데스크톱 배치가 된다. 그래서 1023px에서는 두 뷰포트를 모두 1023px로 두어 모바일 배치를 유지하고, 시안 내용 폭은 1005px이 된다. 비교 페이지는 이 26쌍에 그 사실을 표시한다.

   영향: `cargo xtask dashboard-serve`의 루프백 포트 하나를 쓴다. 관리 API 응답은 도구가 시안과 같은 값으로 준다.

   기대 결과: 26개 프레임 × 7폭의 짝 182쌍이 모두 있고, 구현 쪽 가로 넘침·페이지 오류·응답 없는 API 요청이 0건이다. 차이의 판정은 사용자가 한다.

### 3.5 키보드 확인 (수동)

1. 로그인 화면에서 Tab으로 모든 조작 요소를 차례로 지나간다.

   기대 결과: 포커스 순서가 화면 순서와 같다. 포커스가 사라지지 않는다.

2. 포커스 표시를 확인한다.

   기대 결과: 링 두께 2px(`spacing.focus-ring-width`), 간격 2px(`spacing.focus-ring-offset`), 색 `colors.ring`이다. 상단 막대 안에서는 `colors.navbar-ring`이다.

3. 조작 요소를 Enter 또는 Space로 실행한다.

   기대 결과: 마우스로 실행한 것과 같은 행동이 일어난다.

4. 대화상자를 열고 닫는다.

   기대 결과: [화면 스펙](../specs/dashboard.md) 6절의 대화상자 포커스 규칙을 따른다.

검토자, 날짜, 브라우저 이름과 버전, 각 결과를 검증 기록에 적는다.

### 3.6 스크린 리더 확인 (수동)

스크린 리더 확인은 프런트엔드 기본 완료 조건에 포함하지 않는다. 실행하지 않으면 4절에 미실행으로 남긴다.

1. 스크린 리더를 켜고 로그인 화면과 SCR-001 화면을 연다. 스크린 리더 이름과 버전을 기록한다.

   기대 결과: 아래 2단계의 항목을 모두 확인했다.

2. 다음 항목을 확인한다.

   - 상단 막대의 이름이 "주 메뉴"이고, 본문이 랜드마크로 읽힌다([디자인 기준 접근성 절](../design/DESIGN.md#접근성-기준)).
   - 폭 390px에서 활성 세션 카드 목록이 `table`·`row`·`columnheader`·`cell` 역할로 읽힌다.
   - 사용량 고리가 이름과 현재·최소·최대 값을 읽는다(`progressbar`).
   - 언어 선택의 이름이 "언어 (Language)" 또는 "Language (언어)"로 읽힌다.
   - 장식용 SVG는 읽히지 않는다.

### 3.7 다른 브라우저와 실기기 확인 (수동)

1. Firefox에서 3.4의 2단계와 3.5 전체를 실행한다. 브라우저 이름과 버전을 적는다.

   영향: 없음.

   기대 결과: 결과가 Chromium과 같다. 차이가 있으면 검증 기록에 적는다.

2. Safari 대신 Playwright WebKit으로 자동 확인한다. Playwright는 저장소 밖 Python 가상 환경에 설치한다. 프로젝트 의존성에 넣지 않는다. 다음 두 가지를 실행한다.
   - `cargo xtask dashboard-serve`의 시험 페이지에서 `tests/dashboard_browser.rs`와 같은 사례를 7폭과 `lang=ko`·`lang=en`으로 연다. `data-result`, `data-failures`, CSP 위반 상세, 가로 넘침을 모은다.
   - 루프백의 실제 `vnc-relay serve`와 실제 TCP 중계 세션으로 SCR-003 로그인 → SCR-001 → SCR-002 → 종료 취소·확인 → 로그아웃을 1280·390·320px, ko·en으로 실행한다. 필수 요소가 화면 안에 있고 가려지지 않는지 `elementFromPoint`로 확인한다.

   영향: 시험 계정·설정·운영 로그를 저장소 밖 임시 폴더에 만든다. 끝나면 실행 파일 복사본과 계정 파일을 지운다.

   기대 결과: 결과가 Chromium과 같다. 결과는 "WebKit 대체 확인"으로 적고 Safari 통과로 적지 않는다. 엔진 차이와 도구가 만든 현상(예: 스크린샷이 넣는 `<style>`)은 나누어 적는다.

3. 실제 모바일 기기에서 390px 폭 화면을 확인한다. 릴리스 전 한 번 실행한다([프런트엔드 컨벤션 6절](../conventions/frontend.md#6-검증-명령과-통과-기준)). 이 확인은 프런트엔드 기본 완료 조건과 구분한다. 모바일 폭의 데스크톱 브라우저 실행으로 대신하지 않는다.

   영향: 없음.

   기대 결과: 카드 목록에서 정보와 행동이 가려지지 않는다.

## 4. 검증

[검증 기록](../AGENTS.md#검증-기록)에 따라 실제 결과와 성공 조건을 대조한다. 자동 검사의 현재 결과는 3.1~3.3절의 명령 출력, `cargo xtask scenarios`가 만드는 `.work/reports/scenario-report.md`, CI에서 확인한다. 과거 기록의 통과를 현재 결과로 쓰지 않는다.

| 관찰 대상 | 성공 조건 | 확인 명령·방법 | 판정 | 결과 확인 위치 |
| --- | --- | --- | --- | --- |
| 토큰·생성 복사본·제공 파일 | 3.1·3.2절 기대 결과 | `cargo xtask tokens --check`, `cargo test --test dashboard_assets` | 자동 | 명령 출력, CI |
| 화면 동작·실제 VNC Relay 흐름 | 3.3절 기대 결과. 연결된 DASH 항목이 `통과`다 | `cargo test --test dashboard_browser`, `cargo test --test dashboard_live`, `cargo xtask scenarios` | 자동(헤드리스 Chromium) | `.work/reports/scenario-report.md`, CI |
| 시안 대조 | 3.4절 1~3단계 기대 결과. 남은 차이가 [허용하는 시안 차이](#허용하는-시안-차이)에 맞다 | 같은 상태·폭의 구현과 시안 스크린샷을 나란히 본다 | 에이전트 또는 사람 | 작업 보고. 보존한 기록은 [4.1절](#41-시각-대조-기록) |
| 시안 비교 판정 | 3.4절 4단계 기대 결과 | 비교 페이지 | 사용자 | 작업 보고. 보존한 판정은 4.1절의 2026-11-07 SCR-001~003 한 건이다 |
| 키보드·포커스 | 3.5절 기대 결과 | 사람이 Tab·Enter·Space·Esc로 조작한다 | 사람 | 사람의 판정 기록은 없다. 저장소 밖 도구가 실제 키 입력을 보낸 기록은 [4.2절](#42-키보드다른-엔진-확인-기록) |
| 스크린 리더 | 3.6절 2단계 항목 | 사람이 듣는다 | 사람 | 미실행. 기본 완료 조건이 아니다 |
| Firefox | 3.7절 1단계 기대 결과 | Firefox에서 3.4절 2단계와 3.5절 | 사람 또는 저장소 밖 도구 | 4.2절 |
| Safari | 3.7절 2단계 기대 결과 | Playwright WebKit | 저장소 밖 도구. "WebKit 대체 확인"으로 적는다 | 4.2절, [4.3절](#43-webkit-인증csrf-관찰-기록). 실제 Safari는 미실행 |
| 실기기 모바일 | 3.7절 3단계 기대 결과 | 실제 기기에서 390px 화면 | 사람 | 미실행. 릴리스 전에 한 번 확인한다 |

실제 Safari·모바일 기기·스크린 리더 확인이 미실행인 이유는 실제 기기가 없고, 스크린 리더는 사람이 읽기 순서와 발음을 들어야 하기 때문이다. 사람의 판정이 필요한 범위를 에이전트 대조나 도구 실행 결과로 대신하지 않는다.

4.1~4.3절은 Chromium 자동 시험으로 다시 얻을 수 없는 당시 검토 증거다. 채택·수용의 근거로 쓴 화면도 여기에 있다. 각 기록의 통과는 그 대상 버전과 범위에만 적용한다. "`<커밋>` 위 작업 트리"는 그 커밋에 커밋하지 않은 변경을 더한 상태다. 증거의 `target/`·`.work/`·저장소 밖 경로는 기록한 PC의 로컬 사본이다. 기록마다 쓴 포트·실행 명령·측정 경과 전체는 기록 보존본 [b09f196의 4절](https://github.com/kayden-kim/vnc-relay/blob/b09f196d17e33a5a825503ad7ccf5b04845c6954/docs/how-to/verify-dashboard-frontend.md#4-검증)에 있다. 이 커밋은 기록을 보관한 버전이며 검증 대상 버전이 아니다.

### 4.1 시각 대조 기록

판정 순서는 화면 스펙의 동작·문구 → DESIGN.md → 시안이다. 자동 픽셀 비교는 하지 않았다. 사람의 비교 판정은 2026-11-07 기록뿐이고, 나머지는 에이전트의 대조다. 원본 기록: [b09f196 4.1절](https://github.com/kayden-kim/vnc-relay/blob/b09f196d17e33a5a825503ad7ccf5b04845c6954/docs/how-to/verify-dashboard-frontend.md#41-시각-대조-기록).

| 범위·날짜 | 대상 | 판정·환경·방법 | 결론·남은 차이·미실행 | 증거 |
| --- | --- | --- | --- | --- |
| 공통 컴포넌트 미리보기 배치, 2026-10-22 | `6cc47a1`의 미리보기 격자 | 에이전트. Windows 10.0.26200 x64, Chrome 155.0.8059.84, 배율 1, ko·en. `cargo xtask dashboard-serve`의 1280·1024·1023·390·320px 캡처에서 열 수·여백을 대조했다 | 통과. 1280·1024px은 3열, 1023px 이하는 1열이고 본문 여백은 16px이다. 가로 넘침·CSP 위반 0건. 버튼·배지·좁은 폭 견본·영어 대화상자와 긴 문구가 가려지지 않았다. 첫 한국어 페이지의 favicon 404는 화면에 영향이 없다 | `target/dashboard-shots/preview-546/` |
| SCR-001·002·003 시안 비교, 2026-11-07 | 제품 `ae4e98b`의 세 화면, 시안 26프레임 | **사용자 판정**. Windows 10.0.26200 x64, Chrome 157.0.8103.38, Playwright 1.64.1(Python 3.14.6), 배율 1, Asia/Seoul. 실제 앱과 시안 값의 가짜 API로 1280·1024·1023·768·390·320px의 156쌍 비교 페이지를 만들었다. 사용자가 비교 페이지와 조회 중 표시를 검토했다 | 통과. 사용자가 비교 결과와 조회 중 표시를 받아들였다. 구현 가로 넘침·페이지 오류·가로채기 경로가 없는 API 요청·CSP 콘솔 오류 0건. SCR-001 조회 중 15곳은 같은 정보 배지다. SCR-002는 사실 다섯 줄·두 방향 이름과 값 배지 7개를 보인다. 1023px의 시안 내용 폭은 1005px로 표시했다. 1440px은 이 비교에 없다 | `target/mockup-compare-q138/index.html`, `results.json`, `mock/`, `impl/`. 최종 `SHA256SUMS.txt`의 SHA-256은 `f892808cd55617ca56c1b41153a6421c0ca865902426fbdfaf8392c8e3fb5409` |
| 글꼴 로드·계산 값, 2026-11-07 | `3050858` 위 Pretendard·자간·행간 변경 작업 트리, 미리보기·로그인·시안 | 에이전트. Windows 10.0.26200, Chrome 157.0.8103.38, Playwright 1.64.1 Python. 1280·320px에서 `document.fonts`·`getComputedStyle`을 읽고 SCR-002 정상 390px 비교 그림을 열었다 | 통과. 세 페이지·두 폭과 비교 페이지 156쌍 양쪽에서 Pretendard 400·700이 `loaded`다. 본문 14px·21px·-0.42px, 제목 24px·36px·-0.72px, 레이블 12px·18px·-0.36px다. 배지·버튼·입력·언어 선택 행간은 `normal`, 고정폭 값은 12px·18px·자간 0, 수치는 28px·42px·-0.84px다. 가로 넘침 0건. 미확인: 첫 미리보기의 404 URL | 저장소 밖 `D:/vr-tools/tmp/font_smoke.py` 출력, `target/mockup-compare-q138/` |
| SCR-001·002·004·005·006 전수 대조, 2026-11-08 | `f001385` 위 로그 화면·설정·공통 스타일 변경 작업 트리(`3df0693`에 포함) | 에이전트. Windows, Chrome 157.0.8103.38, Asia/Seoul, 배율 1, 높이 900px. `cargo xtask dashboard-serve`의 제품 모듈·CSS와 계약 모양 가짜 API로 시안 115프레임 × 1280·390px의 230쌍을 모두 나란히 보고 대표 차이를 원래 크기·확대로 확인했다 | 통과(대조 범위). 구현 결함 15건의 수정을 확인했다. 스펙·DESIGN 우선 차이 17건과 예시 데이터 차이 2건은 허용한다. 가로 넘침·CSP 위반·페이지 오류 0건. 콘솔 오류는 `scr001-loading`의 favicon 404 한 건이다. 제외: SCR-003. 사람의 비교는 미실행이다 | `target/logs-compare/index.html`, `results.json`, `scope.json`, `mock/`·`impl/` 각 230장. `SHA256SUMS.txt`의 SHA-256은 `0ac688f0c41af94b5f44f18ae0e36cc01a5c62a1a5f7ae26ce456705ad2e4b41` |
| 접속 ticket의 설정·종료 원인 표시, 2026-11-11 | `4be8e0e`의 접속 ticket 화면. SCR-001 정상·SCR-004 정상·SCR-005 편집·오류·확인 | 에이전트. OS·브라우저 버전은 원 기록에 없다. 채택 시안 10프레임을 같은 상태의 구현과 1280·390px × ko·en 20쌍으로 대조했다 | 통과(대조 범위). 확인 대화상자 경고는 본문 400·foreground, 데스크톱 불리언 체크박스는 옆 입력 높이에 맞는 여백, 모바일 체크박스는 44px다. 가로 넘침·페이지 오류·콘솔 오류 0건. 남은 차이: 실제 모달의 스크롤과 취소 초점 복귀는 기준을 따르는 차이, 예시 도메인·키 경로는 데이터 차이다. 사람의 검토는 미실행이다 | `target/ticket-dashboard-compare/mock/`, `impl/` 각 20장, `mock-results.json`, `impl-results.json`, `checkbox-results.json`, `confirm-results.json` |
| 도움말 링크, 2026-11-12 | `92749c8`의 도움말 링크. SCR-001 정상과 SCR-003 ko 입력 오류·en 입력 | 에이전트. OS·브라우저 버전은 원 기록에 없다. `cargo xtask dashboard-serve`의 운영 현황 가짜 API와 실제 로그인 페이지를 같은 상태의 시안과 1280·1024·1023·768·390·320px × ko·en 24쌍으로 대조했다 | 통과(대조 범위). 가로 넘침 0건, 링크가 뷰포트 안에 있다. 화면 언어의 도움말 URL과 이름 “도움말 (새 탭에서 열림)”·“Help (opens in a new tab)”을 확인했다. 높이는 데스크톱 36px·모바일 44px다. 320px의 도구 영역 두 줄과 1280·390·320px의 위치·모양은 시안과 같다. 남은 차이: 로그인 제목은 CPY-006과 DESIGN의 24px를 따른다. 사람의 검토는 미실행이다 | `target/dashboard-shots/<폭>/mock-scr001-<언어>.png`, `mock-scr003-<언어>.png`, `scr001-<언어>.png`, `scr003-<언어>.png`, `pair-{1280,390,320}-{scr001-ko,scr003-en}.png` |
| 대기·활성·최근 종료 표, 2026-11-17 | `9d43e3e`의 표 배치 | 에이전트. Windows의 에이전트 조작 Chromium 탭(버전은 원 기록에 없다). `cargo xtask dashboard-serve`의 `/tests/operations.html?case=<dash-001\|dash-065\|dash-066>&lang=<언어>`와 `file:///` 시안을 1280·1100·1024·1023·768·390·320px × ko·en에서 쟀다 | 통과(대조 범위). 가로 넘침 0건. 모든 폭에서 대기·활성 시각은 날짜 한 줄과 시각·시간대 한 줄이다. 상대 주소 레이블은 값 위에 있다. CPY-056·057 문구를 유지한다. 허용: en 1024px 최근 종료 표의 IPv4 값 안 줄바꿈. 최근 종료 시각의 날짜·시각 조각은 각각 한 줄이며 폭에 따라 조각 사이에서 줄을 바꾼다. 사람의 검토는 미실행이다 | `target/dashboard-shots/q236/mock/` 8장, `impl/` 20장(`<waiting\|active\|closed>-<언어>-<폭>.png`) |
| SCR-007 메트릭, 2026-11-19 | `456c206` 위 SCR-007 작업 트리와 채택 시안 SCR-007 | 에이전트. Windows 10.0.26200 x64, Chrome 157.0.8103.79, Asia/Seoul, 높이 900px, 에이전트 조작 탭. (1) `/tests/metrics.html?case=shot-<상태>&lang=<언어>`와 시안의 같은 상태 10쌍: 정상 ko 1280px의 핵심 지표·추이·시간 분포·원인별 수, 부분·수집 중 ko 1280px의 추이, 첫 조회 실패 ko 1280px, 정상 en 390px의 추이·시간 분포·원인별 수. (2) 시안 값의 계약 모양 가짜 API([메트릭 계약](../contracts/metrics-v1.md) 1.5절 경계, 시안의 분포 11행·원인 표 행, 합성한 360점 추이)로 실제 `mountMetrics`를 마운트한 그림 5장. (3) 320·390·768·1023·1024·1280px × ko·en의 가로 넘침, 1023·1024px 카드 폭, 빈 표 행 상자, 배지 폭 측정 | 통과(대조 범위). 카드 순서·간격, 축 눈금과 단위, 범례 문구, 계열별 선 스타일(실선·긴 점선·점선)과 색, 분포 막대·수 막대, 배지가 시안과 같다. 분포 11행의 개수·평균·p95 상한 글씨(`> 7일 00:00:00` 포함)가 시안과 같다. 가로 넘침 0건. 구현과 시안 모두 1023px에서 추이·원인 카드가 한 열, 1024px에서 두 열이다. 고친 차이: 외부 수집 안내 아이콘은 구현을 DESIGN의 원 안 느낌표로 고쳤다(`createAlert`의 `icon` 옵션). 시안 CSS는 두 곳을 고쳤다. 빈 원인 표의 "기록 없음"은 공통 표 빈 행처럼 가운데 정렬, 모바일 종료 원인 배지는 공통 배지처럼 글자 폭이다. 영향 범위: 빈 행 선택자에 맞는 칸은 SCR-007의 20칸뿐이고, 배지 규칙을 끄고 켠 측정에서 폭이 바뀐 배지는 356개 중 SCR-007의 50개뿐이다. 대조하지 않은 범위: 추이 선의 값 모양(합성 데이터), 로딩·갱신 중·조회 실패·요청 거절 그림(요청 거절은 구현만 열었다). 사람의 검토는 미실행이다 | `target/dashboard-shots/scr007/mock/` 10장, `impl/` 18장(같은 이름 10쌍, 시안 값 화면 `mock-*` 5장, 구현만 연 `normal-ko-process`·`partial-ko-kpi`·`rejected-ko-main`). `SHA256SUMS.txt`의 SHA-256은 `55e3faff68c12db6158f119a693b31de8d8e8f635430168d170320c52a6cca53` |
| SCR-007 추이 기간 선택, 2026-11-19 | `8b24e36` 위 24시간 추이 작업 트리와 채택 시안 SCR-007(추이 기간 선택 포함) | 에이전트. Windows 10.0.26200 x64, Chrome 157.0.8103.79, Asia/Seoul, 에이전트 조작 탭. (1) `/tests/metrics.html?case=shot-<normal\|refreshing\|loading\|failed-first\|rejected>&lang=<언어>`와 시안의 같은 상태 프레임을 1280·1024·1023·768·390·320px × ko·en 60쌍으로 열어 선택 상자와 [새로고침]의 폭·높이, 레이블 간격, 아래 끝 차이, 배치, 글자 크기, 꺾쇠 위치를 쟀다. 시안 뷰포트는 1023px만 1023px이고 나머지는 18px 넓다. (2) 갱신 중 ko 1280px와 정상 en 390px의 머리말 2쌍을 그림으로 대조했다. (3) `metrics-fixture.js`의 1분 간격 1440점으로 제품 `mountMetrics`에서 "최근 24시간"을 골라 ko 1280px·en 390px 추이 구역을 열었다 | 통과(대조 범위). 데스크톱(1280·1024px)에서 선택 상자는 [새로고침] 왼쪽 8px 간격에 있고 두 요소의 아래 끝이 같으며 높이는 둘 다 36px다. 1023px 이하에서는 선택 상자가 [새로고침] 위 8px 간격에 전체 폭으로 놓이고 높이는 44px다. 레이블은 선택 상자 위 4px 간격이며 12px·400, 선택 상자 글자는 16px다. 다섯 상태 모두 선택 상자가 활성이다. 구현의 가로 넘침은 0건이다. 24시간 추이는 범위 "추이: 최근 24시간, 1분 간격 · 점 1440/1440개", 제목 "추이(최근 24시간)", x축 눈금 `19:00 01:00 07:00 13:00 19:00`(6시간 간격)을 보이고 두 폭에서 가로 넘침이 없다. 남은 차이: 꺾쇠 오른쪽 여백(구현 12px, 시안 8px)과 그에 따른 데스크톱 선택 상자 폭(ko 113px·en 129px, 시안 115px·131px). 1023px의 폭 차이는 시안 틀 여백, 첫 조회 실패의 768px 이하 폭 15px 차이는 구현 페이지에 세로 스크롤 막대가 없기 때문이다. 이전부터 있던 차이: 정상 상태에서 빈 상태 칸(`#metrics-status`)과 16px 간격 때문에 "마지막 성공 갱신"이 16px 들여 쓰인다. 고치지 않았다. 사람의 검토는 미실행이다 | `target/dashboard-shots/scr007-period/results.json`(60쌍 측정값), `impl/` 4장(`head-refreshing-ko-1280`, `head-normal-en-390`, `trends-24h-ko-1280`, `trends-24h-en-390`), `mock/` 2장(`head-refreshing-ko-1280`, `head-normal-en-390`). `SHA256SUMS.txt`의 SHA-256은 `dfff2be9eb53de765edbe470c9999e6a3cec16df5aa2e9641feb1f0db036af64` |
| SCR-008 접속 출처, 2026-11-20 | `40c67bb` 위 접속 출처 작업 트리와 채택 시안 SCR-008 | 에이전트. Windows 10.0.26200 x64, Chrome 157.0.8103.79 헤드리스, Asia/Seoul. 시험 페이지 `/tests/sources.html`의 가짜 API로 10상태(정상·DB 상태 섞임·DB 읽기 실패·사건 없음·조회 중·갱신 중·첫 조회 실패·조회 실패·요청 거절·보관 상한)를 1280·1024·390·320px × ko·en의 80장으로 찍었다. 390·320px은 브라우저의 기기 크기 설정으로 찍었다. 채택 시안 그림 8장(정상 ko 1280px·en 390px, DB 상태 ko 1280px, 사건 없음·조회 중 ko 1280px, 첫 조회 실패·보관 상한 ko 390px, en 1024px 상단 막대)과 같은 상태의 구현 그림을 나란히 열었다 | 통과(대조 범위). 요약 카드 7개의 배치, IP 정보 DB 행의 배지·종류·시각·안내·출처 표시, 세 표의 열 순서·조회 링크 아이콘·로컬 배지·"알 수 없음", en 1024px 상단 막대의 "Overview"가 시안과 같다. 80장 모두 가로 넘침이 없었다. 한계: 이 PC의 헤드리스 Chrome은 `--window-size=320,800`에서도 `innerWidth`가 512였다. `tests/dashboard_browser.rs`는 `--window-size`로 폭을 정하므로 Windows의 390·320px 실행은 512px 배치다. 실제 VNC Relay 시험(`tests/dashboard_live/`)은 기기 크기 설정(`set_width`)을 쓴다. 키보드·스크린 리더·다른 엔진은 미실행이다 | `target/scr008-impl/`(커밋하지 않음), `tests/dashboard_browser.rs`의 DASH-082~088 |
| SCR-008 주소 차단과 해제·SCR-004/005 차단 목록, 2026-11-20 | `4ab4d8f` 위 주소 차단 작업 트리의 접속 출처·설정 구현과 채택 시안(DESIGN.md "주소 차단 확장"의 `scr008-deny-*`·`scr004-deny-*`·`scr005-deny-*`) | 에이전트. Windows 10.0.26200 x64, Chrome 157.0.8103.79 헤드리스, 높이 900px(모바일 844px), 배율 1. 저장소 밖 스크립트가 시험 페이지(`/tests/sources.html?case=shot-deny-<상태>`, `/tests/settings.html?case=shot-scr005-deny-<상태>`)와 `file:///` 시안을 열었다. 390px은 기기 크기 지정으로 찍었다. (1) 구현 15상태 × 1280·390px × ko·en 60장과 설정 5상태 × 같은 조합 20장. (2) 시안과 나란히 연 그림: 차단 가능 표 ko 1280px·390px, 차단 확인 대화상자, 결과 알림 한 묶음, 설정 차단 목록 입력·오류, 변경 확인(항목 추가). (3) 차단 5상태 × 1280·1024·768·390·320px × ko·en의 가로 넘침 측정 | 통과(대조 범위). 가로 넘침 0건. 상태 열의 배지·버튼·범위 안내 배치, 대화상자, 알림 어조(success·warning·destructive·neutral)와 문구, 주소가 고정폭인 점, 설정 입력의 이름·키·도움말 두 줄이 시안과 같다. 고친 차이: 행 버튼의 좌우 안쪽 여백이 16px이라 시안의 `.btn.sm` 12px보다 넓었고 12px로 고쳤다. 대조하지 않은 상태: 차단 해제 확인·처리 중·편집 꺼짐 상태의 그림, 설정 확인의 항목 삭제, SCR-001 `ip_denied` 행(자동 시험으로 확인했다). 사람의 검토는 미실행이다 | `target/deny-impl/` 그림 전부(`<상태>-<언어>-<폭>.png`, `cmp-*`·`mock-*`·`fld-*`·`dlg-*`) |
| SCR-001 표·카드 폭 경계와 문구 정리, 2026-11-26 | `589b247` 위 작업 트리의 대기·활성·최근 종료 목록, 설정 편집 목록 안내, 도움말 그림 6장(운영 현황·세션 상세·설정 편집 × ko·en) | 에이전트. Windows 10.0.26300 x64, 에이전트 조작 Chromium 탭(버전은 기록하지 않았다), 배율 1. 시험 계정으로 실제 VNC Relay를 띄우고 250바이트 트래픽으로 세션을 만들었다. (1) 변경 전: 폭 1024~1440px 사이 여러 폭에서 표마다 중간에서 끊긴 세션 ID·`IP:포트` 개수를 쟀다. (2) 구현 뒤: 1024·1280·1366·1439·1440·1600px × ko·en에서 같은 측정을 했다. (3) `cargo test --test dashboard_browser`와 WSL의 `cargo test --test dashboard_live`를 실행했다. (4) 도움말 그림 6장을 모두 열었다 | 카드 전환 폭의 근거: 변경 전에는 영문 최근 종료 표가 1366px 이하, 한글 최근 종료 표가 1240px 이하, 영문 활성 표가 1100px 이하에서 토큰이 끊겼다. 활성·최근 종료 목록을 1439.98px 이하에서 카드로 바꾼 뒤 (2)의 모든 폭에서 끊긴 토큰 0개, 페이지 가로 넘침 0건. 비용: 1024~1439px에서 두 목록이 긴 카드 목록이다. 대기 연결 카드 첫 줄에 "중계 ID" 레이블이 있다. 설정 편집은 구역 맨 위에 목록 안내가 한 번 나온다. (3)의 자동 시험은 최종 실행에서 통과했다. 이때 관찰한 "전송량" 머리글 정렬은 다음 행에서 고쳤다 | 캡처와 측정 값은 저장소에 넣지 않았다. 도움말 그림은 저장소의 `docs/help/*/src/images/`에 있다 |
| SCR-001 전송량 머리글 정렬, 2026-11-26 | `a8037a2` 위 작업 트리의 활성 세션·최근 종료 표, 도움말 그림 `operations.png` ko·en | 에이전트. Windows 10.0.26300 x64, Chrome(`C:\Program Files\Google\Chrome\Application\chrome.exe`, 버전은 기록하지 않았다) 헤드리스와 에이전트 조작 탭, 배율 1. 도움말 그림은 WSL Ubuntu에서 다시 찍었다. (1) 활성 표에 `numericColumns: ['bytes']`를 임시로 되돌려 새 시험을 실행했다. (2) `/tests/operations.html?case=dash-001`을 1600px 탭으로 열어 계산 스타일과 가장자리 좌표를, 1440px 탭으로 방향 줄 높이를 쟀다. (3) 커밋 `e0c2081`에서 `cargo xtask gate`, WSL에서 `dashboard_live`의 `dashboard_001_real_overview_data_and_unavailable_values`·`dashboard_017_real_login_opens_overview_and_queries`를 실행했다 | 통과. 머리글은 `text-align: left`이고, 머리글 글씨 왼쪽 가장자리와 `.cell-bytes` 왼쪽 가장자리가 같은 751.8px이다. 칸 `td`의 클래스는 비었고 `.cell-bytes`의 `white-space`는 `nowrap`이다. 1440px에서 방향 줄 6개의 높이가 모두 21px로 한 줄이다(ko·en, 가짜 API의 가장 큰 바이트 값 포함). 도움말 그림에서 `전송량`·`Transfer` 머리글이 값 위 왼쪽에 있고, 대기 시간 머리글과 값은 오른쪽이다. 새 시험은 (1)의 되돌린 코드에서 "byte header and values share the left side"로 실패하고(ko·en) 변경 뒤 통과했다. 기존 폭 매트릭스의 1440px 실행은 카드 배치라서 1600px 시험을 추가했다. 이 시험은 DASH-001·020·066의 표 배치 분기도 실행한다. (3)은 통과했다. 한계: 도구가 탭 폭을 바꾸지 못해 방향 줄 높이는 1440px 하나만 쟀다 | `tests/dashboard_browser.rs`의 `operations_shows_the_session_tables_in_table_layout_in_browser`, `web/dashboard/tests/operations-scenarios.js`, `docs/help/ko/src/images/operations.png`, `docs/help/en/src/images/operations.png` |
| SCR-007·008 머리말 요약 제거, 2026-11-29 | `65467b2` 위 작업 트리의 메트릭·접속 출처 화면과 시안 | 에이전트. Windows 10.0.26300 x64, Chromium(UA `Chrome/156.0.0.0`). `cargo xtask dashboard-serve`에서 제품 모듈을 시험 응답으로 실행해 1280px 한국어 정상 화면과 390px 영어 메트릭 정상·접속 출처 보관 상한 화면을 확인했다. `cargo test --test dashboard_browser`는 변경한 DASH-070·073·074·079~081·083·086·087만 실행했다 | 통과(범위 한정). 머리말 요약은 보이지 않는다. 마지막 성공 갱신 시각, 기간 선택, 새로고침은 보인다. 가로 넘침은 없다. 보관 상한 안내를 유지한다. 실행한 자동 시험은 통과했다. 운영 서버나 실기기는 확인하지 않았다 | `.work/captures/dashboard-header-copy/impl-metrics.png`, `.work/captures/dashboard-header-copy/impl-sources.png`, `.work/reports/dashboard-header-copy/browser.log` |

도움말 그림의 내용·비밀 값 확인 기록은 [도움말 게시 how-to 4절](publish-help.md#4-검증)에 있다.

#### 허용하는 시안 차이

위 대조에서 허용한 차이는 다음과 같다. 동작·문구의 기준은 [화면 스펙](../specs/dashboard.md), 시각 기준은 [DESIGN.md](../design/DESIGN.md)다.

- 공통 셸은 내용에 맞는 높이와 실제 조작 요소를 쓴다. 세 항목 모바일 상단 막대는 시안의 100px 대신 108px다. 공통 배지 세로 안쪽 여백은 2px 대신 `spacing.xs`(4px)다.
- 인증 만료는 보호 데이터를 제거하고 로그인으로 이동한다. 시안의 보호 화면 안 작은 로그인 견본과 구분한다.
- SCR-001·002의 조회 중 안내는 전체 폭 배너 대신 카드 머리와 값 자리의 공통 정보 배지다. CPY에 없는 설명은 넣지 않는다. SCR-001 조회 실패는 요청별 카드에서 실패와 이전 데이터를 구분한다.
- SCR-002의 대상 없음·잘못된 식별자·종료 결과는 스펙이 정한 행동·톤·복구 안내를 쓴다. 정보의 키·값은 공통 `fact` 행 구분선·안쪽 여백·모바일 한 열을 쓴다.
- 설정 파일 상태는 상태 제목·본문·키·번역한 진단을 안내 안에 둔다. `invalid`·`unreadable`은 위험 톤이다. VNC Relay 진단에는 알려진 코드의 번역한 줄 오류를 쓰며 원문 키를 따로 덧붙이지 않는다.
- 설정 확인의 이전 값·새 값·목록 추가·삭제는 세로로 쌓는다. 계약과 입력 순서를 따르고 정수는 `typography.body-numeric`을 쓴다. 실제 대화상자는 뷰포트 가운데에 놓고 내부에서 스크롤한다. 초기 초점은 취소다.
- 설정 카드·표·구역은 모두 펼친다. 모바일 페이지 행동은 전체 폭으로 세로로 쌓는다. 취소·설정 보기 행동과 CPY-189 안내는 스펙 상태에 맞게 유지한다. 변경 없음 안내 CPY-106은 확인 대화상자 안에 있고 적용 시 PATCH 없이 설정 보기로 돌아간다.
- 최근 로그의 첫 성공 전 시각은 CPY-035 “확인 불가”·“Unavailable”이다. 다운로드 수집 중에는 시작 필터를 고정하고 입력·필터·수동 조회를 잠시 비활성화한다. 언어·이동·상세 조작은 유지한다.
- 표의 바이트 머리글과 주소 레이블은 시안의 짧은 문구 대신 스펙 CPY 문구를 쓴다. 긴 값은 자르지 않고 줄바꿈한다. 샘플 ID·주소·경로·revision·로그 수·시각·진단·검색 입력과 그 길이에 따른 높이 차이는 데이터 차이다.
- SCR-008의 제목 단계는 시안의 h4~h6 대신 h1·h2·h3이다. 주소별·ASN별 개수 배지의 `{shown}`은 `items` 수다. 그래서 가짜 API가 7행을 주면 "상위 7개"이고, 시안은 100행 응답을 가정해 "상위 100개"로 그렸다. 숫자·이름·주소는 데이터 차이다.
- SCR-007의 제목 단계는 시안의 h5·h6 대신 h2·h3이다. 조회 중에는 프로세스 카드의 핸들·fd 행을 생략한다. 시험 페이지 가짜 API의 적은 추이 점, 긴 원인 값의 줄바꿈 위치는 데이터와 열 폭에 따른 차이다.
- 모바일 빈 표 행의 높이는 시안 77px, 구현 53px다. 시안은 행 여백 12px 안에 칸 여백 16px을 두고, 구현은 행 여백 16px만 둔다. 같은 차이가 SCR-001 빈 목록에도 있다(2026-11-19 390px 측정). 글씨는 둘 다 가운데다.
- 추이 기간 선택의 꺾쇠 오른쪽 여백은 시안 8px(`spacing.sm`), 구현 12px(`spacing.md`)다. 선택 상자의 오른쪽 안쪽 여백은 시안 26px, 구현 24px(`spacing.xl`)다. 그래서 데스크톱 선택 상자가 시안보다 2px 좁다. DESIGN은 이 선택을 SCR-006 사건 선택과 같은 변형으로 정했고, 구현은 사건 선택의 규칙을 그대로 쓴다. 같은 차이가 SCR-006 사건 선택에도 있다(2026-11-19 1280px 측정).
- 차단 표시: 결과 알림의 중립 톤(CPY-097)은 시안의 느낌표 원 아이콘 대신 공통 알림 컴포넌트의 중립 아이콘을 쓴다. 같은 차이가 다른 중립 알림에도 있다. 설정 변경 확인의 차단 목록은 시안처럼 한 줄 화살표 대신 이전 값·새 값·추가한 항목·뺀 항목을 세로로 쌓는다(위 설정 확인 항목과 같은 이유). VNC Relay 진단 키(`relay.deny.sources[1]`)는 위 설정 파일 상태 항목처럼 덧붙이지 않고 오류가 난 줄을 선택한다. 결과 알림은 `scrollIntoView({ block: 'nearest' })`로 보이게 하고, 포커스는 호출한 버튼으로 돌아가며 버튼이 사라지면 알림 영역으로 간다(DESIGN.md 결정 8의 구현).

### 4.2 키보드·다른 엔진 확인 기록

저장소 밖 도구로 실행한 기록이다. 실제 키 입력을 보냈지만 사람의 키보드 판정이나 스크린 리더 청취는 아니다. WebKit은 Safari 대체 확인이며 실제 Safari 통과를 뜻하지 않는다. 원본 기록: [b09f196 4.2절](https://github.com/kayden-kim/vnc-relay/blob/b09f196d17e33a5a825503ad7ccf5b04845c6954/docs/how-to/verify-dashboard-frontend.md#42-키보드다른-엔진-확인-기록).

| 범위·날짜 | 대상·환경 | 방법 | 결론·한계 | 증거 |
| --- | --- | --- | --- | --- |
| 포커스 링 색, 2026-10-23 | `8f3c20f` 위 표·버튼 줄바꿈 수정 작업 트리. Firefox 158.0.1(WSL2 Ubuntu 24.04.4), Edge 155.0.4283.62(Windows 10.0.26200), 헤드리스·높이 900px·DPR 1 | 실제 앱·라우터 API fixture에서 BiDi `input.performActions`·CDP `Input.dispatchKeyEvent`로 1280·390px의 세션 ID 링크에 Tab으로 이동했다 | 통과. 두 브라우저·두 폭 모두 `:focus-visible=true`, outline 2px·offset 2px·`rgb(18,53,43)`으로 `colors.ring`과 같다. ID 링크는 같은 행의 상세보다 먼저 오고 Enter가 해당 상세를 열었다. Firefox 로그인 버튼·계정 입력과 상단 링은 `154d3ec` 위 요약 격자 수정 작업 트리에서 각각 `#12352b`·`#ffffff`와 대조했다. 한계: 실제 인증·세션 조회 시험은 아니다 | `target/firefox-417/firefox.json`, `edge-final.json`, `*-link-focus-<폭>.png`; 로그인·상단 색은 `target/firefox-412/keyboard.json` |
| 로그인 Tab·대화상자·320px 흐름, 2026-11-07 | 제품 `ae4e98b`, debug 빌드 복사본. Windows 10.0.26200 x64의 Chrome 157.0.8103.38·Edge 156.0.4314.58·WebKit 27.2(Playwright v2370), WSL Ubuntu 24.04.4 snap Firefox 159.0. Playwright 1.64.1(Python 3.14.6), Firefox는 Bun·WebDriver BiDi | 실제 Mode II 활성 세션·대기 연결을 만들고 1280·390·320px × ko·en으로 로그인 → 목록 → 상세 → 종료 취소·확인 → 목록 → 로그아웃을 엔진별 6회 실행했다. ko 1280·390px에서는 실제 Tab·Enter·Escape를 보냈다 | 통과(범위 한정). 로그인 Tab은 언어 → 계정 → 비밀번호 → 로그인이다. 링은 실선 2px·간격 2px다. 대화상자 Tab 순환과 Escape 뒤 종료 버튼 초점 복귀·세션 유지가 맞았다. 24회에서 가림·가로 넘침 0건. 한계: 로그인 링 색은 미판정, Firefox 페이지 오류는 수집하지 않았다. WebKit은 Tab·Alt+Tab이 링크를 건너뛰어 스크립트로 초점을 준 뒤 Enter로 상세를 열었다. 설치 버전은 당시 최신 안정판 Chrome 158·Edge 157·Firefox 159.0.1보다 낮았다 | `target/q412-close/<엔진>/results-b.json`의 `login_tab`·`keyboard`, Firefox의 `login_tab_after_logout`, `shots/` |
| 설정 적용·VNC Relay 진단, 2026-11-08 | `7ce077f`와 같은 소스의 Windows debug VNC Relay. Windows 10.0.26200 x64, Chrome 157.0.8103.38·Edge 156.0.4314.58·Playwright Firefox 157.0(빌드 1555)·WebKit 27.2(빌드 2370) | 1280·390px × ko·en 16회. 실제 키 입력으로 로그인·보기·편집·확인 취소·적용·VNC Relay 진단·로그아웃을 실행했다 | 통과. `limits.waiting` 8→10과 `relay.tcp_viewer.allow`의 `10.0.0.1`을 적용해 실제 파일과 “설정 2개를 적용했습니다.”·“Applied 2 settings.”를 확인했다. `not-an-ip`의 3줄 오류는 입력으로 초점을 옮기고 해당 줄을 선택했다. 대화상자 초기 초점·Tab 순환·Escape 복귀가 맞고 가로 넘침 0건. 한계: WebKit CSP 보고는 네이티브 select와 캡처 스타일 보고를 포함하며 정확한 일대일 대응은 확인하지 못했다 | `target/settings-engines/results.json`, `shots/` 48장 |
| 로그·공통 셸·상세·설정 탐색, 2026-11-09 | `f001385` 위 로그·공통 스타일·실제 VNC Relay 시험 작업 트리(`3df0693`에 포함). Windows 10.0.26200 x64, WSL Ubuntu 24.04.4 UID 1000. Chrome 157.0.8103.38·Edge 156.0.4314.58·snap Firefox 159.0·WebKit 27.2(v2370). Node 26.7.0, Playwright `1.64.0-beta-1791568591000`, WSL Bun 1.3.11, 높이 900px·Asia/Seoul·헤드리스 | Windows `node target/logs-engines/runner.js chrome`·`msedge`·`webkit`, Firefox `wsl -d Ubuntu -- bash -c 'TZ=Asia/Seoul bun /mnt/d/Workspace/vnc-relay/target/logs-engines/runner.js'`. 실제 TCP 뷰어·WS 서버와 양방향 11바이트, 실제 거절 사건 1050개로 1280·390px × ko·en 16회를 실행했다 | 통과. 240개 관찰점·720개 요소 검사에서 가림·화면 밖·크기 0·가로 넘침·페이지 오류 모두 0건이다. 로그 필터·검색·상세·더 보기·자동 갱신·다운로드, 설정 보기·편집·확인 취소, 세션 종료 취소·확인, 로그아웃이 동작했다. 세부 판정은 표 아래에 있다. 한계: 실제 Safari·실기기·사람 판정은 미실행이다. 버전은 당시 최신 안정판 Chrome 158.0.8127.18·Edge 157.0.4341.42·Firefox 159.0.1보다 낮다 | `target/logs-engines/summary.json`, 엔진별 `results.json`, 관찰점 PNG 240장, `provenance.json`, `environment.json`, `latest-versions.json` |

2026-11-09 기록의 세부 판정은 다음과 같다.

- 실제 응답의 제품 JS·CSS는 실행마다 현재 소스와 바이트가 같았다. VNC Relay·전체 소스 해시는 `provenance.json`에 있다.
- 상세에는 `TCP → WS`, 대상 WS와 전달 주소 `192.0.2.20`이 보였다. 로그의 세션 필터는 해당 ID와 같고 해제하면 칩·URL에서 사라졌다. warn·`connection_rejected`·`forwarded_for_invalid` 검색은 검색어가 든 실제 GET과 200행을 확인했다. 더 보기는 200→400행, 상세 펼침은 `aria-expanded` true→false, 자동 갱신은 `aria-checked` false→true였다.
- 다운로드 파일은 실제 API 5페이지의 모든 entry와 같았다. Chrome·Edge·WebKit은 4977줄, Firefox는 4975줄이다. UTF-8·LF·마지막 LF도 맞았다. 각 실행의 VNC Relay 응답·필터 결과와 대조했으며 서로 다른 실행의 파일 내용 일치는 요구하지 않았다.
- 취소 뒤 실제 상세 GET은 200이고 초점은 종료 버튼으로 돌아왔다. 종료 확인 완료 안내 뒤 GET은 404였다. 로그아웃은 `/login/`으로 이동하고 보호 화면·로그 행·설정 입력을 제거했다.
- Chrome·Edge는 CSP 0건, 콘솔은 종료 확인 GET의 예상된 404 한 건이다. Firefox는 CSP·콘솔 오류 0건이다.
- WebKit은 실행마다 select 생성의 `style-src-attr` 64건과 캡처의 `style-src-elem` 15건을 보고했다. 콘솔은 이 거부 79건과 예상된 404 한 건이다. `select-probe.json`의 분리 재현에서 스타일 속성 없는 select만 보고를 만들고 div는 만들지 않았다. 캡처 직전·직후 차이로 캡처 보고를 구분했다. 제품 CSP는 완화하지 않았다. 제품 style 요소·속성은 0개이고 필수 행동은 모두 동작했다.
- 증거 목록 `target/logs-engines/SHA256SUMS`는 351개 파일·98,271,828바이트이며 SHA-256은 `23e767997a7911d8a11b2bc50005e12067ffe15027efda6dc941741efe0a670e`다. 초기 시도 파일도 포함하므로 최종 16회 수와 구분한다.

### 4.3 WebKit 인증·CSRF 관찰 기록

- 날짜·대상: 2026-11-07, `e71dcee` 위 대화상자 포커스 복귀 변경 작업 트리의 관리 API 인증 경로. 인증·CSRF 관찰은 대화상자 코드를 쓰지 않는다.
- 환경: Windows 10.0.26200 x64, Python 3.14.6, Playwright 1.64.1, WebKit 27.2(빌드 v2370), argon2-cffi 25.1.0. 루프백에서 실행한 debug VNC Relay와 로컬 공격·대조 페이지를 썼다.
- 방법: 저장소 밖 `D:/vr-tools/webkit-q135/check_auth.py`로 `Session`·`Basic` 401 탐색, 다른 사이트의 JSON·`no-cors`·폼 로그인, 정상 로그인 뒤 다른 사이트 조회·종료 요청을 관찰했다.
- 결과: JSON 로그인은 OPTIONS 401·CORS 헤더 없음 뒤 `TypeError`로 막혔다. `no-cors`의 `text/plain`과 폼 POST는 415였고 `Set-Cookie`가 없었다. 공격 뒤 쿠키는 0개였다. 정상 로그인 뒤 VNC Relay가 `SameSite=Strict`를 보냈지만 이 빌드는 `sameSite=None`으로 저장해 다른 사이트 GET 두 건에 쿠키를 실었고 200을 받았다. 공격 페이지는 불투명 응답만 받았다. 쿠키가 실린 종료 요청도 `X-CSRF-Token`이 없어 403이며 세션은 유지됐다. `text/plain` POST는 415였다.
- 판정 한계: `Session`·`Basic` 401 모두 JSON 본문을 보여 기본 인증 창 대조가 성립하지 않았다. 실제 Safari의 인증 창·SameSite 동작은 판정하지 못했다. Windows용 WebKit의 쿠키 처리 한계라는 해석은 추정이다.
- 증거: `target/webkit-q135/results-auth.json`, `relay-auth-run.jsonl`, 저장소 밖 `D:/vr-tools/webkit-q135/check_auth.py`와 `repro/`.

## 5. 중단 조건

- `cargo xtask tokens --check`의 종료 코드가 0이 아니면 3.2 이후 단계를 실행하지 않는다.
- `DASHBOARD_BROWSER`가 없거나 `--version`이 실행되지 않으면 3.3을 실행하지 않는다.
- `data-result`가 `pass`가 아닌 테스트 페이지가 하나라도 있으면 실패로 기록하고 3.4 이후를 실행하지 않는다.
- 브라우저 네트워크 목록에 대시보드 출처 밖 요청이 있으면 중단한다. 외부 자원 금지는 [프런트엔드 컨벤션 1.3절](../conventions/frontend.md)을 따른다.
- 스크린샷에 가로 스크롤이 생기면 그 폭을 실패로 기록하고, 나머지 폭은 계속 확인한다.

## 6. 롤백 또는 복구

검증 절차는 저장소 파일을 바꾸지 않는다. 생성 산출물이 원본과 다르면 원본을 고친 뒤 `cargo xtask tokens`로 다시 쓴다.

1. `target/dashboard-shots/`와 `.work/reports/scenario-report.md`를 지운다. 저장소 밖에 만든 임시 파일도 지운다.
2. `git status --short`로 `web/dashboard/`와 `docs/design/mockups/`에 의도하지 않은 변경이 없는지 확인한다. 변경이 있으면 검증 기록에 적고 전달 대상에게 넘긴다.

## 7. 해결되지 않을 때 전달할 대상

- 전달 대상: 대시보드 프런트엔드 담당자와 검토자.
- 보존할 증거: 실행한 명령과 전체 출력, `rustc --version`, 브라우저 이름과 `--version` 결과, 스크린 리더 이름과 버전, `.work/reports/scenario-report.md`, 실패한 폭과 화면 상태의 스크린샷 경로, 커밋 해시와 `git status --short` 결과
- 비밀 값 제외 규칙: 스크린샷과 로그에 비밀번호, 세션 식별자, 쿠키 값이 보이면 공유 전에 지운다. 지운 자리에 `<redacted>`를 적는다.

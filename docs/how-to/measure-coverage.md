# 라인 커버리지를 측정하는 방법

Windows 11 x64 또는 Ubuntu 24.04 LTS x64에서 전체 시험을 계측 빌드로 한 번 실행한다. 그 결과로 제품 코드의 라인 커버리지와 같은 실행의 시나리오 보고서를 만든다. `cargo xtask coverage`가 종료 코드 0으로 끝나고 `라인 커버리지:` 줄과 HTML·JSON 보고서 경로를 출력하면 측정이 끝난 것이다. 커버리지 수치는 보고만 한다. 수치가 낮아져도 실패로 처리하지 않는다.

| 항목 | 값 |
| --- | --- |
| 대상 독자 | 릴리스 담당자와 시험 범위를 확인하는 개발자·코딩 에이전트 |
| 검증 상태 | Verified — Windows와 Ubuntu에서 `cargo xtask coverage` 전체 실행을 확인했다([4절](#4-검증)). 도구 설치 명령은 Ubuntu에서만 실행했다. |
| 검증 환경·버전 | Windows 11 x64 10.0.26300, Ubuntu 24.04.4 LTS x86_64(WSL2), Rust 1.99.1과 `llvm-tools` 구성요소, cargo-llvm-cov 0.9.2 |
| 최종 검증일 | 2026-11-29 |
| 관련 기준 문서 | [테스트 컨벤션 8절](../conventions/testing.md#8-라인-커버리지), [xtask 모듈 설계](../architectures/xtask.md), [개발 환경·검증 how-to](set-up-and-verify.md), [릴리스 how-to](release.md) |

## 1. 대상과 영향

- 대상: 개발용 컴퓨터 한 대와 이 저장소의 작업 트리
- 예상 사용자 영향: 없다. 사용자 홈의 Rust 툴체인에 `llvm-tools`를, Cargo 홈에 `cargo-llvm-cov`를 설치한다. Cargo 대상 디렉터리 아래 `llvm-cov-target/`에 계측 빌드와 측정 파일을 만든다. 보고서는 저장소의 `.work/reports/`에 만든다.
- 작업 허용 시간: 제한 없다. 전체 시험을 한 번 실행하므로 [전체 완료 검증](set-up-and-verify.md#34-전체-완료-검증)보다 오래 걸린다.

### 1.1 측정 범위

| 구분 | 내용 |
| --- | --- |
| 측정하는 코드 | 작업 공간 제품 crate의 소스: 루트 `src/`, `crates/domain`·`crates/app`·`crates/adapters`, Windows의 `crates/tray` |
| 빼는 코드 | `xtask/`, `crates/testkit/`, 각 crate의 `tests/` 디렉터리, 의존 crate. 소스 파일 안의 `#[cfg(test)] mod tests`는 같은 파일이라 수치에 들어간다 |
| 실행하는 시험 | `cargo test --workspace --no-fail-fast`(전체 완료 검증의 5번 검사와 같다). `#[ignore]` 시험과 문서 시험은 실행하지 않으므로 그 경로는 측정하지 않는다 |
| 시스템 시험 | 시험이 띄운 `vnc-relay` 프로세스도 측정한다. 시험이 이 프로세스를 강제 종료해도 그때까지 실행한 줄은 남는다([설계 선택](../architectures/xtask.md#7-설계-선택)) |
| 측정하지 않는 것 | 분기 커버리지. Rust 1.99.1에서는 불안정 기능이라 nightly 컴파일러가 필요하다. 함수·영역 수치는 JSON·HTML 보고서에만 있다 |
| 보관 | 로컬 `.work/reports/coverage/<OS>/`에만 둔다. 저장소에 넣지 않고 외부 서비스로 보내지 않는다 |

## 2. 전제 조건

- [ ] [개발 환경·검증 how-to](set-up-and-verify.md) 2절과 3.1절의 준비를 마쳤다. 브라우저 시험과 도움말 시험에 쓰는 Chromium과 mdBook 0.5.4도 필요하다.
- [ ] 같은 작업 트리에서 전체 완료 검증이 통과한다. 시험이 실패해도 커버리지 보고서는 만들지만 종료 코드는 1이다.
- [ ] WSL에서 Windows 드라이브의 작업 트리를 쓰면 `CARGO_TARGET_DIR`을 Linux 홈 아래로 정했다. 계측 빌드는 그 아래 `llvm-cov-target/`에 생긴다.
- [ ] Cargo 대상 디렉터리가 있는 디스크에 여유 공간이 있다. 계측 빌드는 일반 빌드와 따로 생긴다.

## 3. 절차

- 실행 환경: Ubuntu는 bash, Windows는 PowerShell
- 실행 위치: 1단계와 2단계는 아무 디렉터리, 3단계부터는 저장소 루트
- 바꿔 넣을 값: 없다.
- 최대 대기 시간: 설치 단계는 각각 20분이다. 3단계는 전체 시험 시간에 계측 빌드 시간을 더한 만큼 걸린다. 10분 중단 기준을 적용하지 않는다. 진행 줄이 30분 넘게 바뀌지 않으면 Ctrl+C로 중단하고 마지막 시험 출력을 확인한다.

1. 고정 툴체인에 `llvm-tools` 구성요소를 설치한다.

   영향: 사용자 홈의 Rust 1.99.1 툴체인에 LLVM 도구를 더한다. `rustup component remove llvm-tools --toolchain 1.99.1`로 지울 수 있다.

   ```shell
   rustup component add llvm-tools --toolchain 1.99.1
   ```

   기대 결과: `info: downloading component llvm-tools` 뒤 종료 코드 0. 이미 있으면 `is up to date`가 나온다.

2. cargo-llvm-cov 0.9.2를 설치한다. `cargo xtask coverage`는 다른 버전이면 시작하지 않는다.

   영향: Cargo 홈의 `bin/`에 `cargo-llvm-cov`를 설치한다. `cargo uninstall cargo-llvm-cov`로 지울 수 있다.

   ```shell
   cargo install cargo-llvm-cov --version 0.9.2 --locked
   cargo llvm-cov --version
   ```

   기대 결과: 마지막 줄이 `cargo-llvm-cov 0.9.2`다.

3. 저장소 루트에서 커버리지를 측정한다. Windows에서 NASM이 없으면 먼저 `$env:AWS_LC_SYS_PREBUILT_NASM = "1"`을 실행한다.

   ```shell
   cargo xtask coverage
   ```

   이 명령은 다음을 차례로 한다.
   1. `cargo llvm-cov --version`이 `cargo-llvm-cov 0.9.2`인지 확인한다.
   2. `<Cargo 대상 디렉터리>/llvm-cov-target/`의 이전 측정 파일과 작업 공간 계측 빌드를 지운다(`cargo llvm-cov clean --workspace`).
   3. `cargo xtask scenarios`와 같은 시험 실행을 계측 빌드로 한다. 진행 줄과 시나리오 보고서(`.work/reports/scenario-report.md`)도 같다.
   4. `.work/reports/coverage/<OS>/`를 지우고 JSON 요약과 HTML 보고서를 다시 만든다. `<OS>`는 `windows` 또는 `linux`다.
   5. 전체와 패키지별 라인 커버리지를 출력한다.

   기대 결과: 종료 코드 0. 출력 끝에 다음 형식의 줄이 나온다. 수치는 실행마다 다를 수 있다.

   ```text
   판정: 통과
   라인 커버리지: 81.2% (12345/15200)
     vnc-relay                     74.0% (…)
     vnc-relay-adapters            …
   HTML: <저장소 루트>/.work/reports/coverage/<OS>/html/index.html
   JSON: <저장소 루트>/.work/reports/coverage/<OS>/summary.json
   coverage: 통과
   ```

   시험이 실패하면 보고서를 만든 뒤 `coverage: 실패 (시나리오 판정 실패, 커버리지 보고서는 만들었다)`와 종료 코드 1로 끝난다. 이때 커버리지 수치는 실패한 시험이 멈춘 지점까지만 반영한다.

4. HTML 보고서를 브라우저로 열어 파일별로 실행되지 않은 줄을 확인한다. 이전 실행과 비교하려면 3단계 전에 이전 `summary.json`을 `.work/reports/` 아래 다른 이름으로 복사해 둔다. 3단계가 그 디렉터리를 지우고 다시 만들기 때문이다.

## 4. 검증

[검증 기록](../AGENTS.md#검증-기록)에 따라 실제 결과와 성공 조건을 대조한다. 측정할 때마다 아래 표의 조건을 확인한다. 이번 실행의 시험 수·소요 시간·로그 경로는 작업 보고에 남기고 이 문서에 누적하지 않는다.

| 관찰 대상 | 성공 조건 | 확인 명령·방법 | 결과 확인 위치 |
| --- | --- | --- | --- |
| 도구 버전 | `cargo-llvm-cov 0.9.2` | 3절 2단계의 `cargo llvm-cov --version` | 명령 출력 |
| 전체 측정 | 종료 코드 0, `판정: 통과`, `라인 커버리지:` 줄, HTML·JSON 파일 | 3절 3단계 | 명령 출력, `.work/reports/coverage/<OS>/`, `.work/reports/scenario-report.md` |
| 측정 대상 패키지 | `summary.json`의 파일이 모두 1.1절의 제품 패키지에 속하고, 패키지별 합계가 전체 합계와 같다 | `summary.json` 대조 | `.work/reports/coverage/<OS>/summary.json` |
| 강제 종료한 VNC Relay의 측정 | 시스템 시험만 실행해도 `src/serve.rs`에 실행된 줄이 있다 | `cargo test --test relay_matching_scenarios`를 계측 빌드로 실행하고 `cargo llvm-cov report --json`으로 확인한다 | 판단 근거: [xtask 설계 선택](../architectures/xtask.md#7-설계-선택)의 LLVM 연속 모드 행. 연속 모드 없이 0/787줄, 연속 모드로 Windows 421/809줄·Ubuntu 414/716줄이었다 |

`Verified` 상태의 근거는 2026-11-29의 두 OS 전체 측정이다. 두 실행 모두 위 성공 조건을 만족했다. 한 번 측정에 두 OS 모두 45~55분이 걸렸다.

| OS | 대상·환경 | 결론 |
| --- | --- | --- |
| Windows | 커밋 `3744d66`, Windows 11(10.0.26300), `AWS_LC_SYS_PREBUILT_NASM=1`, `MDBOOK` 지정. cargo-llvm-cov는 이미 설치되어 있었다 | 통과. 전체 `92.2% (34393/37313)`. `summary.json`의 파일이 모두 제품 패키지 5개에 속했다 |
| Ubuntu | 커밋 `73464e5` 위의 미커밋 작업 트리(보고서 패키지 선택 수정 포함), WSL2 Ubuntu 24.04.4, `CARGO_TARGET_DIR=$HOME/vnc-relay-target`, `MDBOOK` 지정. 도구 설치 명령(3절 1·2단계)을 실행했다 | 통과. 전체 `96.4% (33809/35054)`. tray는 Windows 전용 코드를 빼고 남은 3줄이 0.0%다 |

보고서는 1.1절에 따라 로컬에만 만들고 보관하지 않는다. 당시 시험 수·소요 시간·패키지별 수치는 [기록 보존본](https://github.com/kayden-kim/vnc-relay/blob/b09f196d17e33a5a825503ad7ccf5b04845c6954/docs/how-to/measure-coverage.md#4-검증)에 있다.

## 5. 중단 조건

- 3단계가 `cargo-llvm-cov 0.9.2이 필요하다`로 끝나면 2단계를 다시 실행한다.
- 3단계가 `cargo llvm-cov show-env` 실패나 출력 해석 실패로 끝나면 진행하지 않는다. cargo-llvm-cov 버전과 오류 줄을 [7절](#7-해결되지-않을-때-전달할-대상)의 대상에게 전달한다.
- 시험 빌드가 실패하면 커버리지 보고서를 만들지 않는다. 일반 빌드에서 `cargo xtask gate`가 통과하는지 먼저 확인한다.

## 6. 롤백 또는 복구

측정 파일과 보고서는 소스에서 다시 만든다. 지워도 소스는 바뀌지 않는다.

1. 보고서를 지우려면 저장소 루트의 `.work/reports/coverage/`를 지운다.
2. 계측 빌드와 측정 파일을 지우려면 Cargo 대상 디렉터리 아래 `llvm-cov-target/`을 지운다. 일반 빌드(`target/debug/`)는 그대로 남는다.
3. 도구를 지우려면 3절 1·2단계의 영향 줄에 적은 명령을 실행한다.
4. `cargo xtask coverage`를 다시 실행해 `coverage: 통과`가 나오는지 확인한다.

## 7. 해결되지 않을 때 전달할 대상

- 전달 대상: vnc-relay 프로젝트 관리자
- 보존할 증거: 3단계의 전체 출력, OS와 `rustc --version`·`cargo llvm-cov --version` 출력, 대상 커밋, `.work/reports/coverage/<OS>/summary.json`
- 비밀 값 제외 규칙: 측정 명령은 비밀 값을 다루지 않는다. 환경 변수 전체를 붙여 넣지 않는다.

## 8. 생성 파일과 정리

| 위치 | 만드는 명령·도구 | 정리 방법 | `.work/` 밖에 두는 이유 |
| --- | --- | --- | --- |
| `<Cargo 대상 디렉터리>/llvm-cov-target/`. 계측 빌드와 프로세스마다 생기는 `.profraw` 측정 파일이다 | `cargo xtask coverage` | [6절](#6-롤백-또는-복구) 2단계 | Cargo와 cargo-llvm-cov가 대상 디렉터리 아래에 둔다. 일반 빌드와 섞이지 않게 하위 디렉터리를 따로 쓴다 |
| Cargo 홈의 `bin/cargo-llvm-cov`, 툴체인의 `llvm-tools` | 3절 1·2단계 | 3절 1·2단계의 영향 줄 | rustup과 Cargo가 위치를 정한다 |

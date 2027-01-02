# 개발 환경을 준비하고 변경을 검증하는 방법

Windows 11 x64 또는 Ubuntu 24.04 LTS x64에서 고정된 Rust 툴체인으로 저장소를 빌드하고, 변경 범위에 맞는 검증 명령과 전체 완료 검증을 실행한다. 마지막 절차의 명령이 모두 종료 코드 0으로 끝나면 변경을 완료로 보고할 수 있다.

| 항목 | 값 |
| --- | --- |
| 대상 독자 | 이 저장소의 코드를 바꾸는 개발자와 코딩 에이전트 |
| 검증 상태 | Draft — rustup 설치와 Windows 서비스·트레이의 미실행 분기가 남아 있다. 자동 검사 결과는 3.4절의 보고서와 CI에서 확인한다. 수동 확인 범위는 [4절](#4-검증)을 따른다. |
| 검증 환경·버전 | Ubuntu 24.04.4 LTS x86_64(WSL2), rustup 1.29.1, Rust 1.99.1, cc 13.3.0, git 2.43.0, cargo-deny 0.20.2. Windows 11 Pro 10.0.26200 x64, rustup 1.29.1, Rust 1.99.1, Visual Studio Build Tools 2022 17.14.37806.7, git 2.55.0.windows.3, cargo-deny 0.20.2, NASM 미설치 |
| 최종 검증일 | 전체 절차는 미완료. 2026-11-18에 확인한 [Windows 서비스·트레이의 수동 검증 범위](#43-windows-서비스트레이-수동-근거)는 자동 검사와 구분한다. |
| 관련 기준 문서 | [Rust 코드 컨벤션](../conventions/rust.md), [테스트 컨벤션](../conventions/testing.md), [코드 지도](../architectures/code-map.md), [의존성 라이선스 검사](check-dependency-licenses.md), [PRD 확정 기준](../requirements/PRD.md#확정-기준)의 지원 OS |

## 1. 대상과 영향

- 대상: 개발용 컴퓨터 한 대와 이 저장소의 작업 트리
- 예상 사용자 영향: 없다. 사용자 홈에 Rust 툴체인을 설치하고, Cargo 대상 디렉터리에 빌드 결과를, 저장소의 `.work/reports/`에 시나리오 보고서를 만든다. Windows에서는 Visual Studio Build Tools를 시스템에 설치한다.
- 작업 허용 시간: 제한 없다.

명령에서 `cargo`는 저장소 루트의 `rust-toolchain.toml`이 정한 툴체인(Rust 1.99.1, rustfmt, clippy)을 쓴다. rustup은 저장소 안에서 처음 Cargo를 실행할 때 이 툴체인을 내려받는다.

두 OS의 차이는 다음과 같다.

| 항목 | Windows 11 x64 | Ubuntu 24.04 LTS x64 |
| --- | --- | --- |
| Rust 대상 | `x86_64-pc-windows-msvc` | `x86_64-unknown-linux-gnu` |
| 링커 | Visual Studio Build Tools의 MSVC `link.exe`(C++ 빌드 도구 작업 부하) | 시스템 C 컴파일러 `cc`(gcc) |
| C 컴파일러·어셈블러(aws-lc-sys 빌드) | MSVC `cl.exe`와 NASM. NASM이 없으면 환경 변수 `AWS_LC_SYS_PREBUILT_NASM=1`로 crate에 든 미리 만든 NASM 오브젝트를 쓴다([aws-lc-rs Windows 요구 사항](https://aws.github.io/aws-lc-rs/requirements/windows.html)). | `cc`(gcc). 추가 도구는 없다. |
| 셸 | PowerShell | bash |
| 실행파일 | `target\debug\vnc-relay.exe` | `target/debug/vnc-relay` |
| 관리자 권한 | Build Tools 설치에 UAC 승인이 필요하다. | Rust 설치에는 필요 없다. `cc`가 없을 때 `apt` 설치와 Chrome 설치에 root 권한이 필요하다. WSL에서는 Windows에서 `wsl -d Ubuntu -u root`로 root 셸을 열 수 있다. |

## 2. 전제 조건

- [ ] 운영체제가 Windows 11 x64 또는 Ubuntu 24.04 LTS x64다.
- [ ] git이 설치되어 있고 저장소를 내려받았다.
- [ ] 문서·웹 화면·설계 모델·구현 속성을 검사할 때는 두 OS 모두 `just`와 `uv`가 필요하다. `uv`가 Python 3.11 이상과 검사 패키지를 준비한다. `just design-check`에는 [CSS 기준 커밋](../../design-check.toml)까지의 Git 기록이, `just formal-verify`에는 Java 11 이상과 설계 묶음별 `sync_commit`까지의 기록이 필요하다. `just verify`에는 두 조건이 모두 필요하다.
- [ ] 인터넷에 연결되어 있다. rustup과 Cargo가 툴체인과 crate를 내려받는다.
- [ ] Chromium(Chrome 또는 Edge)이 설치되어 있다. Windows와 Ubuntu 모두 필수이며, 브라우저 테스트에 쓴다. 실행 파일 경로는 환경 변수 `DASHBOARD_BROWSER`로 준다(이 문서의 기본값). Ubuntu에 없으면 Google Chrome 안정판 .deb를 설치한다.

  영향: 시스템에 `google-chrome-stable` 패키지와 Google 패키지 저장소 설정(`/etc/apt/sources.list.d/google-chrome.sources`)을 더한다. `sudo apt remove google-chrome-stable`로 패키지를 지울 수 있다.

  ```shell
  wget https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb
  sudo apt install -y ./google-chrome-stable_current_amd64.deb
  google-chrome --version
  ```

  기대 결과: 마지막 명령이 `Google Chrome 156.0.8078.47`처럼 버전을 출력한다.
- [ ] mdBook 0.5.4가 설치되어 있다. Windows와 Ubuntu 모두 필수이며, 도움말 사이트 빌드(`cargo xtask help-site`)와 도움말 브라우저 시험(`tests/help_site.rs`)에 쓴다. 실행 파일 경로는 환경 변수 `MDBOOK`으로 주거나 `PATH`에 둔다. 내려받기와 SHA-256 확인은 [도움말 게시 how-to 2.1절](publish-help.md#21-mdbook-054-설치)을 따른다.
- [ ] Windows: 설치 승인(UAC)을 할 수 있는 사용자가 컴퓨터 앞에 있다.
- [ ] WSL에서 Windows 드라이브(`/mnt/<드라이브>/`)의 작업 트리를 쓰면 `CARGO_TARGET_DIR`을 Linux 홈 아래로 정하는 것을 권장한다. 예: `export CARGO_TARGET_DIR="$HOME/vnc-relay-target"`. Windows 쪽 Cargo와 빌드 결과가 섞이지 않는다.

## 3. 절차

- 실행 환경: Ubuntu는 bash, Windows는 PowerShell
- 실행 위치: 1단계와 2단계는 아무 디렉터리, 3단계부터는 저장소 루트
- 바꿔 넣을 값: 없다.
- 최대 대기 시간: 설치 단계는 각각 20분, 빌드·검증 단계는 각각 10분이다. 넘으면 Ctrl+C로 중단하고 네트워크 연결과 출력의 마지막 오류를 확인한다.

### 3.1 도구 설치

1. 링커를 준비한다.

   Ubuntu에서 `cc`가 있는지 확인한다.

   ```shell
   cc --version
   ```

   기대 결과: `cc (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0`처럼 버전이 나온다. 명령을 찾지 못하면 `sudo apt install build-essential`로 설치한다.

   Windows에서는 Visual Studio Build Tools 2022의 C++ 빌드 도구를 설치한다.

   영향: 시스템에 Build Tools를 설치한다. UAC 승인 창이 뜬다. Windows "설치된 앱"에서 제거할 수 있다.

   ```powershell
   winget install --id Microsoft.VisualStudio.2022.BuildTools --exact --source winget --accept-package-agreements --accept-source-agreements --override "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
   ```

   기대 결과: winget이 설치 성공을 알리고 종료 코드 0으로 끝난다. 종료 코드 1602는 UAC 승인이 거절되었거나 승인하지 않은 상태다.

   Windows에서는 aws-lc-sys(HMAC·난수·TLS 암호 모듈의 C 라이브러리) 빌드에 NASM도 필요하다. NASM을 설치하지 않으면 빌드하는 PowerShell에서 `$env:AWS_LC_SYS_PREBUILT_NASM = "1"`을 먼저 실행한다. crate에 든 미리 만든 NASM 오브젝트를 쓴다. [nasm.us](https://nasm.us/)에서 NASM을 설치하고 `PATH`에 더할 수도 있다.

   Linux에서 `--target x86_64-pc-windows-msvc`로 `cargo clippy`를 실행하는 타입 검사는 할 수 없다. aws-lc-sys의 빌드 스크립트가 Windows용 C 컴파일러를 요구한다. Windows 분기는 Windows에서 6단계를 실행해 확인한다.

2. rustup을 설치한다. 이미 있으면 건너뛴다.

   영향: 사용자 홈의 `.cargo`와 `.rustup`에 설치한다. `rustup self uninstall`로 지울 수 있다.

   Ubuntu:

   ```shell
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
   . "$HOME/.cargo/env"
   ```

   Windows:

   ```powershell
   Invoke-WebRequest https://win.rustup.rs/x86_64 -OutFile rustup-init.exe
   .\rustup-init.exe -y --profile minimal
   ```

   기대 결과: 새 셸에서 `rustup --version`이 버전을 출력한다.

   Windows에서 명령을 찾지 못하면 `%USERPROFILE%\.cargo\bin`이 `PATH`에 없는 것이다. 그 PowerShell에서 `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`를 먼저 실행한다. 사용자 `PATH`에 영구로 더할 수도 있다.

#### WSL 끊긴 연결 감지 시험 준비

Linux 전용 `tests/relay_dead_peer_linux.rs`는 사용자·네트워크 네임스페이스 안에서 루프백 패킷을 `nft`로 버린다. 호스트의 방화벽과 네트워크 설정은 바꾸지 않는다. Windows에서는 응답 없이 끊긴 네트워크를 root 없이 만들 수단이 없어 부분 시험으로 확인한다.

1. WSL Ubuntu에서 사용자가 `nftables`를 설치한다.

   ```shell
   sudo apt-get install -y nftables
   ```

   영향: WSL 배포판에 `nftables` 패키지를 설치한다. 시험 자체에는 `sudo`를 쓰지 않는다.

   WSL의 `sudo` 암호를 입력할 수 없으면 Windows PowerShell에서 root로 설치할 수 있다.

   ```powershell
   wsl -d Ubuntu -u root -- bash -lc 'DEBIAN_FRONTEND=noninteractive apt-get install -y nftables'
   ```

2. WSL Ubuntu에서 필수 도구를 확인한다.

   ```shell
   command -v unshare
   command -v ip
   command -v nft
   ```

   기대 결과: 각 명령이 도구 경로를 출력하고 종료 코드 0으로 끝난다.

3. 권한 없는 사용자로 네임스페이스를 만들 수 있는지 확인한다.

   ```shell
   unshare -rn true
   ```

   기대 결과: 출력 없이 종료 코드 0으로 끝난다. 시험은 `unshare --user --map-root-user --net`으로 자신을 다시 실행한다. 필수 도구나 사용자 네임스페이스가 없으면 누락 조건을 밝히고 실패한다. 조용히 건너뛰지 않는다.

4. 저장소 루트에서 Linux 전용 시험을 실행한다.

   ```shell
   cargo test --test relay_dead_peer_linux -- --nocapture
   ```

   기대 결과: 대기 서버와 활성 세션의 뷰어·서버·Mode I 대상에 실제 DROP을 적용한 시험 2건이 통과한다. 한 번 실행에 약 47초 걸린다. K는 설정 최솟값인 11초다. Linux 타이머·스케줄링 오차는 최대 5초로 제한한다(DROP 직전 시각 기준 최대 16초). 이 오차를 K 설정값에 더하지는 않는다.

   시험은 DROP 직전 시각과 정리 사건 줄을 읽은 시각을 단조 시계(`Instant`)로 비교한다. 로그 `ts`는 벽시계라서 쓰지 않는다. WSL2는 실행 중에 벽시계를 보정할 수 있어 경과 시간이 왜곡될 수 있다. 로그를 읽는 지연(10ms 주기 확인)은 측정값을 늘리기만 하므로 상한 판정을 느슨하게 하지 않는다. 마지막 활동 이후 9초 이상이라는 하한 판정은 그 지연만큼 느슨해진다.

#### noVNC 상호운용 시험 준비

`tests/websocket_browser.rs`의 WS-025 시험은 고정한 noVNC 1.7.0 압축 파일이 있어야 실행할 수 있다. [테스트 컨벤션](../conventions/testing.md)에 따라 `#[ignore]`가 붙어 있어 6단계의 기본 실행에서는 `미실행`으로 보고된다. 같은 파일의 WS-020 시험은 noVNC가 필요 없으며 6단계에서 함께 실행된다. noVNC는 시험 중에만 임시 디렉터리에 풀고, 저장소와 배포물에 넣지 않는다.

1. 고정한 압축 파일 `novnc-v1.7.0.zip`을 준비한다. 받은 주소와 SHA-256은 [호환성 검증 기록 2.4절](../contracts/repeater-compat-record.md)에 있다. 아래 예시는 `D:\vr-lab\installers\novnc-v1.7.0.zip`(WSL에서는 `/mnt/d/vr-lab/installers/novnc-v1.7.0.zip`)을 쓴다.
2. 압축을 풀 도구를 확인한다. Windows는 기본 제공 `%SystemRoot%\System32\tar.exe`를, Ubuntu는 `python3 -m zipfile`을 쓴다.

   ```shell
   python3 --version
   ```

   기대 결과: Ubuntu에서 Python 3 버전이 출력된다. Windows에서는 이 단계를 건너뛴다.

3. 저장소 루트에서 압축 파일 경로를 환경 변수 `VNC_RELAY_NOVNC_ZIP`에 주고 무시된 시험만 실행한다.

   ```shell
   VNC_RELAY_NOVNC_ZIP=/mnt/d/vr-lab/installers/novnc-v1.7.0.zip cargo test --test websocket_browser -- --ignored
   ```

   ```powershell
   $env:VNC_RELAY_NOVNC_ZIP = 'D:\vr-lab\installers\novnc-v1.7.0.zip'
   cargo test --test websocket_browser -- --ignored
   ```

   기대 결과: 시험 1건이 통과한다. 시험은 압축 파일의 SHA-256이 고정값과 다르거나, 환경 변수가 없거나, 압축을 풀 수 없으면 실패한다. 조용히 건너뛰지 않는다.

4. 실행 결과를 완료 보고에 적는다. 대상 커밋, OS, 명령, 결과를 구분한다. 시나리오 상태는 `scenario-report.md`에서 확인한다. 실제 UltraVNC·noVNC 수동 상호운용 결과는 [호환성 검증 기록](../contracts/repeater-compat-record.md)에 남긴다.

### 3.2 빌드

3. 저장소 루트에서 고정 툴체인을 확인한다.

   ```shell
   rustc --version
   ```

   기대 결과: `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. 처음 실행하면 rustup이 툴체인을 먼저 내려받는다.

4. 빌드하고 실행파일을 확인한다.

   ```shell
   cargo build
   cargo run --quiet -- --version
   ```

   기대 결과: 빌드가 `Finished`로 끝나고 `vnc-relay <버전>`이 출력된다. `<버전>`은 루트 `Cargo.toml`의 `[workspace.package] version`이다. 형식은 [버전 규칙](release.md#11-버전-규칙)을 따른다.

### 상태 전이 검사

저장소 루트에서 Java 11 이상, Git과 uv로 실행한다. 처음 실행할 때 TLC 1.7.4를 내려받아 SHA-256을 확인한다. 상태 전이의 순서가 달라져도 약속한 동작을 지키는지 유한한 범위에서 탐색한다.

**일상적인 변경 검사**는 저장소 루트에서 다음 순서로 실행한다. 신뢰하는 변경에서만 실행한다. 첫 실행은 전부, 이후에는 입력이 달라졌거나 유효한 통과 기록이 없는 설계 묶음만 검사한다.

```shell
just formal --plan
just properties --plan
just formal-verify
```

- `--plan`은 선정 이유만 표시한다. `just formal --fresh`는 모두, `just formal --subsystem relay-stream`은 지정한 서브시스템만 강제 실행한다. 일부 실행으로 전체 통과를 판정하지 않는다.
- 설계 원본은 `tests/formal/<이름>/`에 둔다. `model/`에는 TLA+ 모델과 설정, 필요한 경우 표시용 `view.mjs`를 둔다. 상위에 `manifest.json`, `coverage.json`, `scratch.json`과 판독 안내 `README.md`를 둔다. 실행기는 안내가 없어도 모델을 찾는다. 묶음 바로 아래의 `README.md`만 고치면 실행 대상과 영향 분석에서 제외한다. 단, 명세의 `inputs`로 등록한 경우에는 검사 입력이다.
- 각 [실행 명세](../../tests/formal/relay-stream/manifest.json)는 [공통 v1 양식](../templates/formal-manifest.template.json)을 따른다. `inputs`에는 관련 스펙·실행 코드 등 설계 입력을, `commands`에는 기본 설정의 정상 검사 ID(`영역/설정명/속성`)별 명령을 적는다. [스키마](../templates/formal-manifest.v1.schema.json), 설정의 속성 목록, 규칙의 `check_policy`와 대조한다. `just formal-manifest tests/formal/relay-stream/manifest.json --check`로 명세 변경 필요 여부를 확인한다.
- 같은 묶음의 TLC 명령은 한 번만 실행한다. 속성별로 판정하되 같은 묶음이 공유하는 로그의 실행 시간은 한 번만 센다. `just formal-verify`는 설계 묶음을 최대 두 개씩 병렬로 실행하고, 묶음마다 결함 변형을 최대 세 개씩 검사한다. 기본 설정과 모델 결함 변형을 함께 검사하고, 정상 속성별 결과만 집계한다. `Full.cfg`와 실제 코드 변형은 아래 별도 명령으로 검사한다.
- `coverage.json`의 `covers`에는 파일별 함수·타입을, `sync_commit`에는 모델과 일치함을 확인한 커밋을 기록한다. `just formal-sync --subsystem relay-stream`으로 호출자 후보를 함께 검토한다. 제품 코드만 바뀌면 모델을 다시 탐색하지 않지만, 마지막 대조 이후 코드 차이가 있으면 결과를 재사용해도 완료할 수 없다. `README.md`의 대응표를 따라 모델의 전이·잠금 경계와 새 호출자·상태 소유자를 실제 코드와 대조한 뒤에만 `sync_commit`을 갱신한다. 검사기가 제품 파일을 직접 읽으면 명세의 `inputs`에도 넣는다.
- [선택 기준](AGENTS.md#형식-검증-선택-실행)에 따라 묶음의 모델·설정·명세, 등록한 입력, 공통 스키마와 도구·환경을 비교한다. 어느 묶음에도 등록하지 않은 파일이 바뀌면 `미분류 <경로>`를 표시하고 전체를 실행한다. 내용은 그대로 두고 한 묶음의 `inputs`에 등록하면 그 묶음만 다시 실행한다. 공통 스키마가 바뀌면 전체를 실행한다.
- `just formal`과 `just formal-coverage`는 같은 `uvx` 환경을 쓴다. 입력 디렉터리의 일부만 읽으면 해당 파일만 등록한다. 하위 프로세스가 쓰는 도구는 `tools`에 직접 적고, `.env`나 실제 DB 대신 [격리된 임시 설정과 데이터](AGENTS.md#검사를-만들-때)를 쓴다.
- `.work/reports/formal/verify-이름/last.json`과 `1.log`가 근거다. TLC는 임시 폴더에서 복사한 모델과 설정으로 실행하고 파싱한 모듈을 확인한다. 불변식은 TLC가 평가한 명제 이름과 대조한다. 매칭의 동작 속성은 불변식별 평가 횟수가 나오지 않으므로 설정의 속성 목록과 탐색 결과로 판정한다. 읽은 입력이 불명확하면 재사용하지 않는다. 실패·중단·근거 손상 후에는 원인을 해결하고 `just formal`을 다시 실행한다.
- 종료 코드 1은 검사 실패, 2는 입력 오류 또는 코드 대조 필요다. 동기화 커밋은 자동으로 옮기지 않는다. `--current`는 현재 지문에 맞는 결과만 집계하며 `--check`는 보고서를 덮어쓰지 않고 비교한다. 집계는 실행이나 코드 대조를 대신하지 않는다.

**재사용 없이 직접 검사**하려면 아래 명령을 쓴다. 직접 실행 결과와 선택 실행 기록은 별개다.

```shell
uv run --script scripts/formal_tlc.py
```

이름을 나열하면 해당 영역만 검사한다(예: `uv run --script scripts/formal_tlc.py matching reload`). `--full`은 매칭의 연결 5개 범위도 포함한다. 재로드의 `Patch.cfg`·`Files.cfg`, 로그의 `Rotation.cfg`, 대시보드의 `Focus.cfg`는 기본 검사에 포함된다.

**실제 코드의 결함 검출 확인**: 위 명령에 `--scratch`를 붙인다. Rust 빌드 환경이 필요하고 대시보드는 Chromium, 트레이는 Windows가 필요하다. 검사기는 현재 작업 파일을 임시 작업 공간에 복사한다. 각 `scratch.json`에 지정한 변경을 하나만 적용해 해당 Cargo 시험을 실행하고, 사본을 원복한 뒤 같은 시험을 다시 실행한다. 지정한 시험이 변형에서 실패하고 원복 뒤 통과해야 한다. 빌드 오류, 시간 초과, 시험 누락은 검출 성공이 아니다. 모델의 고장과 소스 변형은 사람이 대응시킨다. 모델을 소스에서 자동 생성하지 않는다.

종료 코드 0은 해당 범위 통과, 1은 정상 모델의 위반 또는 검사 실패, 2는 검사에 통과했지만 동기화 커밋과 다른 파일이 있다는 뜻이다. 미커밋 변경도 대조 대상이다. `--scratch`는 차이가 있어도 실행한다. `.work/tmp/verification/<영역>/<고장>/`의 `mutant.log`, `restored.log`, `tlc.log`에서 각각 변형 시험, 원복 시험, 모델 반례를 확인한다. 검사 결과와 별도 Cargo 빌드 캐시 `target/verification/`는 검토 후 지워도 된다. `statechart`로 읽을 때 해당 `model/`에 `view.mjs`가 있으면 한국어 상태·전이 이름을 사용한다. 이 파일은 정상 설정의 표시용이며 고장 변형에는 쓰지 않는다.

**모델 선택과 결과 판독**

1. `just formal-impact --path crates/tray/src/worker.rs`처럼 변경할 파일을 지정한다. 아래 표에서 관련 모델의 코드 대응표와 한계를 읽는다. 새 호출자는 기록에 없을 수 있으므로 호출받는 쪽도 확인한다.
2. 설계 검증은 `formal-verification`을 따른다. `statechart`로 모든 TLC 결과를 읽는다. 통과하면 상태 간 이동을, 위반하면 첫 위반까지의 최단 경로를 코드의 함수·조건·잠금 순서로 설명한다.
3. 정상 모델의 위반이 실제 코드에서도 가능하면 반례를 보고하고 회귀 시험으로 재현한다. 코드에서 막는 순서라면 근거를 찾아 모델의 전이나 조건을 고친다. 고장 변형이 기대한 속성을 깨지 못하면 검출 방법을 고친다. 통과시키려고 속성을 약하게 만들지 않는다.
4. 의도한 동작 변경은 모델·대응표·고장 변형과 실제 코드 시험에 함께 반영한다. 실제 구현은 `property-testing`과 [구현 속성 테스트](#구현-속성-테스트)를 따른다. 모델 통과는 독립 시나리오의 조합, 외부 라이브러리 내부와 모든 입력 크기를 보장하지 않는다.

| 모델별 판독 안내 | 상태를 보존하는 동작 |
| --- | --- |
| [lifecycle](../../tests/formal/lifecycle/README.md) | 시작·준비·종료, 리스너와 Windows 서비스 |
| [accounts](../../tests/formal/accounts/README.md) | 계정 명령, 입력 취소, 파일 잠금과 교체 |
| [management](../../tests/formal/management/README.md) | 로그인 제한·세션 기한·종료 요청과 결과 |
| [ticket](../../tests/formal/ticket/README.md) | 접속 ticket의 검사·사용 기록과 정리 |
| [tls](../../tests/formal/tls/README.md) | 내장 TLS 수락, 협상과 입력 보관 |
| [websocket](../../tests/formal/websocket/README.md) | 요청 기한, 업그레이드, 프레임과 연결 유지 |
| [matching](../../tests/formal/matching/README.md) | 매칭·등록·차단·종료의 동시성 |
| [relay-stream](../../tests/formal/relay-stream/README.md) | 초기 교환, 대상 연결, 중계와 닫기 |
| [reload](../../tests/formal/reload/README.md) | 파일 감시, 재로드와 설정 편집 |
| [telemetry](../../tests/formal/telemetry/README.md) | 로그·메트릭·접속 출처·IP 정보 DB |
| [dashboard](../../tests/formal/dashboard/README.md) | 로그인·화면 이동·조회와 변경 요청 |
| [tray](../../tests/formal/tray/README.md) | 트레이 메시지·메뉴·작업 처리 |
| [tooling](../../tests/formal/tooling/README.md) | 개발·검사 도구와 도움말 |

### 구현 속성 테스트

전체 기본 검사는 Windows에서 실행한다. 서비스와 트레이는 Windows 전용이다. 먼저 `cargo fetch --locked`로 의존성을 받고, Chrome이나 Edge와 [mdBook 0.5.4](publish-help.md#21-mdbook-054-설치)를 설치한다. 브라우저가 기본 설치 경로에 없으면 `DASHBOARD_BROWSER`에 실행 파일의 절대 경로를 지정한다. 운영 중인 서버나 관리자 계정, 평소 쓰는 브라우저 프로필은 필요하지 않다.

[규칙 목록](../../formal-coverage.json)의 `properties.checks`에서 검사 ID를 찾는다. 예를 들어 `FV-220`은 `tls/generated`이므로 `just properties --subsystem tls`로 기본 검사를 실행하거나 `just properties-dev tls`로 시험만 재현한다. `tests/properties/<이름>/manifest.json`은 기본 명령과 입력을, 같은 폴더의 `extended.json`은 추가 입력과 확장 명령을 지정한다. `just formal-impact --rule FV-220`은 연결된 모델과 구현 검사를 함께 보여 준다. 한 번의 판정이 여러 규칙을 확인할 수 있으므로 분류별 건수는 더하지 않는다.

Windows에서 계정 파일의 상속 ACL을 확인해도 Unix의 소유자 전용 권한을 확인한 것은 아니다. Linux에서는 `cargo fetch --locked` 뒤 `python3 -B scripts/property_suite.py credentials --test accounts_contract`로 생성·교체 후 권한이 `0600`인지 검사한다. 이 진단은 Linux CI에서도 실행하지만 Windows 기본 검사 기록을 대신하지 않는다.

- [Rust 속성 시험](../../tests/properties/tls/manifest.json): [실행기](../../scripts/property_rust.py)가 작업 트리의 소스와 시험 자료를 `target/properties/`에 복사한다. 시험 첫 줄의 `// attach: 파일` 또는 `// attach: 파일::tests`가 가리키는 모듈에 자식 시험을 붙인다. 실제 비공개 함수와 상태를 검사하며 제품 소스나 배포 바이너리에 시험용 API를 넣지 않는다. Windows 서비스·트레이의 내부 판단을 검사해도 실제 서비스 등록이나 사용자 바탕 화면에서의 동작까지 보장하지는 않는다.
- `relay-stream`: [별도 파서 시험](../../tests/properties/relay-stream/handshake_split.rs)은 [초기 교환 계약](../contracts/repeater-handshake-v1.md)의 250바이트 요청에 대해 청크별 소비 길이·완료 여부와 불완전 요청의 거절, 후속 바이트 보존을 실제 `HandshakeParser`에서 확인한다. 이 시험 자체는 소켓 전달을 검사하지 않는다.
- `navigation`, `overview`, `settings`, `logs`, `trends`, `origins`, `help`: [임시 브라우저](../../scripts/property_browser.py)에서 실제 화면 모듈에 입력·응답 순서를 바꿔 준다. 제어한 응답을 쓰므로 실제 관리 서버와의 상호 운용성은 시스템 시험에서 따로 확인한다.
- `catalog`: [비교 도구 시험](../../tests/properties/catalog/suite.py)은 임시 Git 개체 저장소, 양쪽 파일을 쓰는 중의 오류, 검사 모드, 중첩 HTML을 검사한다. 진입 파일을 먼저 지워서 실패한 비교 화면으로 다시 들어가지 못하게 하고 양쪽을 다 쓴 뒤에만 새로 게시해야 한다.

| 명령 | 범위 |
| --- | --- |
| `just properties-dev tls` | 지정한 시험 폴더만 실행한다. 이름을 생략하면 `relay-stream`이다. 완료 근거를 쓰지 않는다. |
| `just properties` | 모든 기본 검사. `--subsystem tls`는 TLS 묶음만, `--subsystem logs`는 로그 화면만 실행한다. `--changed --plan`은 선정 사유만 본다. |
| `just properties-extended` | 기본 입력을 상속하고 확장 명령만 실행한다. 예를 들어 파서는 요청 8개와 추가 다분할 1,000건에서 요청 64개와 추가 다분할 20,000건으로 늘린다. 기본 결과를 대신하지 않는다. |
| `just properties-check` | Rust 속성 시험의 기본·확장 명세와 서식, 부착 위치, 독립 파서 시험의 린트를 검사한다. `cargo xtask gate`에서 이 시험들을 반복하지 않는다. |

Rust 자식 시험은 `target/properties/suites/<이름>/`에 제품 소스와 해당 폴더의 시험만 복사해 실행한다. 외부 의존성의 빌드 캐시는 공유하지만, 사본에만 적용하는 Cargo 기능으로 묶음마다 로컬 crate를 구분한다. 예를 들어 `auth` 시험 소스만 바꾸면 `just properties --changed --plan`은 `auth`만 선택한다. 공통 제품 소스와 설정이 바뀌면 이를 쓰는 묶음을 모두 선택한다. Rust 시험 파일을 추가·이동·삭제하면 `python scripts/property_rust.py --write-manifests`로 자식 시험의 두 명세를 다시 만들고 `just properties-check`로 확인한다.

완료 검사에서는 Chromium 프로세스 종료를 확인하는 `testkit/generated`와 미리보기 화면을 여는 `trends/generated`를 다른 검사와 겹치지 않게 실행한다. 같은 순서로 기본 검사만 실행하려면 `just properties --jobs 2 --serial testkit/generated --serial trends/generated`를 쓴다.

실패하면 `.work/reports/formal/properties.json`의 `evidence`가 가리키는 로그에서 시험 이름과 실패 입력을 찾는다. 같은 명령으로 재현하고 실패가 유지되는 최소 입력을 회귀 시험으로 남긴다. 빌드 실패·브라우저 시작 실패·미도달은 규칙 위반과 구분한다. 확장 로그는 `properties-extended/`에 있다. 루트 `target/properties/`는 실행 중이 아닐 때 지워도 다시 만든다. 릴리스 버전을 올리면 별도 파서 잠금 파일도 [갱신](release.md)한다.

### 형식 검증 커버리지

`just formal-coverage`는 검증기 없이 채택 시나리오와 [규칙 목록](../../formal-coverage.json)을 대조한다. `.work/reports/formal-coverage/summary.json`의 루트는 설계, `properties`는 구현 결과다. 규칙과 경계조건의 직접 대응률은 각각 계산한다. [시나리오 시험](../conventions/testing.md#7-테스트와-스펙-시나리오-연결), [라인 커버리지](measure-coverage.md), 실제 실행 성공 여부와 구분한다.

`just formal-coverage --current`로 등록한 범위와 이번 실행에서 확인한 범위를 함께 본다. 목록만 집계하면 이번 실행 근거가 없다. 아래 비율은 설계와 구현을 따로 계산하며, 분모가 없으면 `null`(해당 없음)이다.

| 지표 | 계산과 판독 방법 |
| --- | --- |
| 직접 대응률 | `summary.rules`와 `summary.boundaries`에서 각각 적용 대상 중 직접 대응으로 검토한 비율이다. 검사가 실패해도 대응 수준은 바뀌지 않는다. |
| 등록한 필수 조건의 하한 충족률 | `summary.conditions`에서 이번에 하한을 충족한 조건 수를 등록 조건 수로 나눈다. **요구사항의 모든 조건을 센 비율은 아니다.** 검사별 명제·상태·입력 분류, 시험별 입력 분류, 실제 탐색 깊이·시퀀스 길이 하한을 각각 한 번 센다. 같은 이름도 묶음 전체와 특정 시험의 하한은 별개다. `gaps`의 `observed`가 `null`이면 미확인, 숫자이면 하한 미달이다. `unspecified_checks`는 조건을 등록하지 않은 검사다. |
| 실제 실행 통과율 | `summary.execution`에서 이번에 통과한 검사 ID 수를 이번 통과와 실패의 합으로 나눈다. 여러 규칙이 공유하는 검사는 한 번만 센다. 미실행(`not_run`), 이전 결과(`previous`), 재사용(`reused`)은 이번 통과율과 하한 충족 건수에서 제외한다. 이전 결과 중 현재 입력에도 유효한 반례는 `previous_failures`에 따로 표시하며 해당 규칙의 실패 판정은 유지한다. |
| 결함 주입 검출률 | 정상 통과와 예상한 위반을 모두 확인한 변형 수를 전체 등록 변형 수로 나눈다. 미실행·미검출·판정 불가도 분모에 남는다. `tlc_faults`는 모델의 `fault:` 선언과 이번 TLC 실행을 대조한다. `mutations.summary`는 목록의 별도 등록 변형과 `--mutations`로 제출한 결과만 집계한다. 독립 실행한 `--scratch`의 실제 코드 검출률은 해당 명령의 출력에서 확인하며 다른 두 집계와 합산하지 않는다. |

예를 들어 `just formal --subsystem tls`와 `just properties --subsystem relay-stream`을 실행한 뒤 `just formal-coverage --current`로 집계하면 두 묶음이 판정한 조건만 도달 수에 들어간다. 실제 실행 통과율이 100%라도 전체 등록 검사를 실행했다는 뜻은 아니다.

- [목록 양식](../templates/formal-coverage.template.json)의 `revision`은 규칙·검사 연결 버전이다. `scenarios`에 채택된 `파일.md:ID`를 적고, 내부 규칙은 빈 배열과 `basis`를 쓴다. `just formal-impact --rule FV-005`로 관련 검사와 입력을 조회한다. 검사 ID는 두 방식에서 겹치지 않게 한다. `properties` 생략은 미분류이지 통과가 아니다. `check_policy`는 검사 종류·필수 명제나 시험 ID를, `minimums`는 하한을 정한다.
- `just formal-verify`는 등록된 설계 검사와 전체 기본 구현 검사를 거쳐 `--complete`로 판정한다. `.work/reports/formal/`의 `formal.json`, `properties.json`에 실행 ID, 입력·목록·로그 지문, 탐색 상태 수 또는 시험별 판정 건수를 남긴다. 실패·미실행, 필수 검사 누락, 시나리오 미검토는 완료를 막는다. 검사가 없는 규칙은 별도로 표시한다. 새 보호 기준이나 결함 주입 보고서의 승인을 추정하지 않는다.
- `just formal-coverage --complete --check`는 완료 보고서를 쓰지 않고 대조한다. `--current`는 입력 관찰이 완전한 결과만 연결한다. 기본 실행 원본을 다시 집계할 때는 `just formal-coverage --complete`를 쓴다. 확장 결과는 기본 검사 집계에 넣지 않는다.
- 파서 시험은 `native_inputs: rust`를 요구한다. 시험에서 수집한 두 crate의 소스와 빌드 설정을 Cargo의 빌드 메시지·잠금 파일·rustc 의존 파일 목록과 대조한다. 실행 시 읽는 별도 데이터는 없다. 새 의존성·빌드 스크립트·실행 중 읽는 파일을 추가하면 `record_inputs`와 명세를 함께 갱신한다. 관찰 누락은 `not_run`이며 완료 검사에서도 통과할 수 없다. 입력이 같은지 `just properties --changed --plan`으로 확인해도 완료 시 기본 시험은 전부 다시 실행한다.
- 공통 도구는 `../project-docs`의 `265fe9da580cd99fe668bebd02339603e199cfc4`를 기준으로 수동 병합한다. 제품용 `scripts/formal.py`·`formal_manifest.py`는 `formal_tlc.py`의 서브시스템별 묶음 실행과 동기화 대조를 유지한다. `formal.py`와 `formal_contract.py`는 네이티브 입력 관찰을 요구한 검사의 불완전한 원본도 통과에서 제외한다. `docs_check.py`는 도움말 자산과 HTML 앵커도 확인한다. 이 차이 때문에 원본 그대로인 사본에만 적용하는 도구 잠금은 쓰지 않는다. 갱신 시 공통 계약·스키마·어댑터·집계기와 `justfile`의 환경을 함께 대조하고 회귀 시험을 실행한다.

### 3.3 변경 범위별 검증

5. 바꾼 범위에 맞는 명령을 실행한다. 여러 범위에 걸치면 해당 행을 모두 적용하되 `just formal-verify`에 포함된 `just formal`·`just properties`·완료 집계와 `just verify`에 포함된 검사를 반복하지 않는다. Rust 작업 공간 전체 검사는 루트 작업 공간에, 독립 속성 시험 검사는 해당 시험 작업 공간에 적용한다.

   | 바꾼 범위 | 실행할 명령 | 성공 조건 |
   | --- | --- | --- |
   | Rust 코드·테스트 | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` | 모두 종료 코드 0, clippy 경고 없음 |
   | 시나리오 테스트(표식 추가·변경), 스펙 수용 테스트 표 | `cargo xtask scenarios` | 종료 코드 0, 보고서에 `오류`·`실패` 없음([테스트 컨벤션 5절](../conventions/testing.md#5-검증-명령과-통과-기준)) |
   | `Cargo.toml` 의존성, crate 추가 | `cargo xtask layers`, `cargo deny check licenses`([의존성 라이선스 검사](check-dependency-licenses.md)) | `레이어 검사: 통과`, `licenses ok` |
   | `docs/design/DESIGN.md` YAML, `web/dashboard/`, `web/help/` | [6단계의 `just verify`](#34-전체-완료-검증)로 디자인·제품 CSS·토큰·실제 브라우저 시험을 함께 실행한다. [화면 구현 검사](#332-화면-구현-검사)에 따라 변경한 화면과 상태도 대조한다. | `just verify` 종료 코드 0. 설명하지 못한 화면 차이가 없다. |
   | `docs/help/`, 도움말 도구(`xtask/src/help_site.rs`·`help_site/`·`help_serve.rs`·`static_server.rs`), `.github/workflows/help.yml` | `cargo xtask help-site`, `cargo test --test help_site`. `just verify`를 실행하면 그 안에서 사이트를 빌드하고 시험하므로 따로 실행하지 않는다. 워크플로를 바꾸면 push 뒤 `help` 실행 결과를 확인한다([도움말 게시 how-to](publish-help.md)) | `help-site: 통과`, 시험 17개 통과, 워크플로 변경 시 `help` 결론 `success` |
   | 배포 묶음(`xtask/src/package.rs`), GitHub Actions 워크플로(`.github/workflows/`), 작업 공간 버전 | `cargo xtask package`, `cargo test --package xtask`. 워크플로를 바꾸면 push 뒤 `ci` 실행 결과를 확인한다([릴리스 how-to](release.md)) | 종료 코드 0, `package:`·`sha256:` 줄, `ci` 결론 `success` |
   | [서브시스템별 상태 전이](#상태-전이-검사)와 잠금 경계, 설계 검증 입력 | `just formal --plan`, `just formal`. 선택 실행기를 바꾸면 `uv run --script scripts/test_formal.py`도 실행한다. Java 11 이상이 필요하다 | 종료 코드 0. 실패·미실행·코드 대조 필요 여부를 확인한다 |
   | [구현 속성 시험](#구현-속성-테스트)과 생성기 | `just properties-check properties`로 기본 검사를 실행한다. 확장 범위를 바꾸면 `just properties-extended`도 실행한다. | 필수 시험 ID와 판정 건수·입력 분류 하한 충족 |
   | [형식 검증 규칙 목록과 집계 도구](#형식-검증-커버리지) | `just formal-coverage`. 도구를 바꾸면 `uv run --script scripts/test_formal_coverage.py`도 실행한다. | 종료 코드 0. 규칙·경계조건을 분리하며 이전 실행을 통과로 세지 않는다. |
   | 라인 커버리지 도구(`xtask/src/coverage.rs`), `scenarios` 시험 실행(`xtask/src/scenarios/test_run.rs`) | `cargo test --package xtask`, 이어 [라인 커버리지 측정 how-to](measure-coverage.md) 3절 3단계의 `cargo xtask coverage` | 종료 코드 0, `라인 커버리지:` 줄과 `coverage: 통과` |
   | 시험용 접속 ticket 도구(`xtask/src/ticket.rs`) | `cargo test --package xtask`. 실제 VNC Relay로 확인할 때는 [수동 운영 안내 3.10.1절](operate-relay.md#3101-시험용-키와-ticket으로-확인하기)을 따른다 | 종료 코드 0, 3.10.1절의 기대 결과 |
   | 문서 링크·목록, PRD 요구사항과 스펙 수용 테스트의 연결, 문서 검사 도구 | `just docs-check`([문서 검사](#331-문서-검사)) | 종료 코드 0, `오류 0개` |
   | `docs/design/`(DESIGN.md, 시각 카탈로그 원본, HTML 시안, 디자인 목록), 화면 스펙의 선택 표·화면 상태, 디자인 검사 도구 | `just design-catalog`로 카탈로그를 다시 만든 뒤 `just design-check`를 실행한다. CSS 검사기를 바꾸면 `uv run --script scripts/test_design_implementation.py`도 실행한다. | [문서와 카탈로그](#331-문서-검사) 대조, [제품 CSS](#332-화면-구현-검사) 검사와 해당 회귀 시험이 모두 통과한다. |

   한 crate만 빠르게 확인할 때는 `cargo test --package <패키지 이름>`을 쓸 수 있다. Rust 코드 변경의 완료를 보고하기 전에는 6단계를 실행해야 한다.

설정 예시·시험용 파일을 v4에 맞출 때는 [설정 계약 3.3절](../contracts/config-v4.md#33-v3-파일을-v4로-옮기기)의 매핑을 따른다. TCP 키는 그대로다. WS·WSS의 공통 리스너 키와 역할 키는 분리한다. 별도 버전 키는 넣지 않는다. 운영 파일 이관·대체 포트 검증·롤백은 [수동 운영 안내 3.2.2절](operate-relay.md#322-v3-파일을-v4로-옮기기)을 따른다.

#### 3.3.1 문서 검사

`git`, `just`, `uv`가 필요하다. `uv`는 Python 3.11 이상과 스크립트에 지정한 패키지를 사용한다. 처음 실행할 때 필요한 런타임이나 패키지를 내려받을 수 있다.
Windows에서는 `just 1.59.0`, `uv 0.12.2`로 확인했다.

저장소 루트에서 `just docs-check`를 실행한다. 이 명령은 Git이 관리하거나 무시하지 않는 Markdown의 로컬 링크·이미지 경로·제목 앵커와 `docs/`의 유형별 목록을 검사한다. PRD 요구사항 표의 `관련 스펙 시나리오`와 스펙 수용 테스트 표의 `요구사항 ID`가 양쪽에서 맞는지도 검사한다([요구사항과 시나리오 연결](../AGENTS.md#요구사항과-시나리오-연결)). 문서를 수정하지 않는다. `scripts/docs_check.py`나 `scripts/design_check.py`를 바꾸면 `uv run --script scripts/test_docs_checks.py`도 실행한다.

디자인 문서·시안·화면 스펙의 선택 표를 바꾸면 `just design-catalog`로 `docs/design/catalog/`를 다시 만든 뒤 `just design-check`를 실행한다. `design-check`는 `docs-check`를 먼저 실행하므로 따로 반복하지 않는다. 이어 디자인 선택·시안 채택 범위(`design-check:` 줄)와 카탈로그·원본 일치(`design-catalog:` 줄)를 대조하고 [제품 CSS](#332-화면-구현-검사)를 검사한다. 검사 통과는 디자인 채택이 아니다. 채택은 [디자인 목록](../design/README.md)의 기록을 따른다.

오류가 없으면 `오류 0개`를 출력하고 종료 코드 0을 반환한다. 오류가 있으면 파일과 줄 번호를 출력하고 종료 코드 1을 반환한다. 도움말의 글꼴 라이선스 링크는 [저장소 원본](../../web/dashboard/fonts/LICENSE.txt)으로 대조한다. 게시 결과의 링크는 [도움말 빌드 검사](publish-help.md)에서 확인한다.

문서 링크·목록 검사만 해당하면 `cargo xtask gate`는 실행하지 않는다. 스펙의 수용 테스트 표나 도움말 원본처럼 위 표의 다른 범위도 바뀌면 해당 검사도 실행한다.

#### 3.3.2 화면 구현 검사

대시보드(`web/dashboard/`)나 도움말 사이트(`web/help/`)의 구현을 바꿨으면 저장소 루트에서 [6단계의 `just verify`](#34-전체-완료-검증)를 실행한다. 같은 검사를 따로 반복하지 않는다. 문서·CSS 검사만 통과했다면 브라우저 시험과 화면 대조는 미실행이다.

| 확인 항목 | 검사 범위와 실패 조건 |
| --- | --- |
| 색상·간격과 공통 스타일 | `just design-check`의 마지막 단계인 `just design-implementation`은 [설정](../../design-check.toml)의 대시보드·로그인 CSS와 도움말 책·사이트 루트 CSS를 읽는다. 색상 리터럴, `margin`·`padding`·`gap` 계열의 0이 아닌 길이·백분율, `!important`, 공통 클래스 규칙과 토큰 재정의가 새로 생기면 실패한다. 설정·대상 파일·기준 커밋을 읽지 못해도 실패한다. |
| 토큰·생성 복사본 | `gate`의 `cargo xtask tokens --check`가 [토큰·글꼴·공통 원본과 생성물](../conventions/frontend.md#2-토큰-적용과-재사용)을 대조하고 두 제품의 CSS를 검사한다. 이 명령은 CI의 `check`에서도 실행한다. |
| 공통 요소 | `gate`의 `cargo xtask scenarios`가 Chromium으로 [대시보드](verify-dashboard-frontend.md#33-브라우저-테스트와-보고서)와 [도움말](publish-help.md#33-브라우저-시험)을 연다. 필수 요소가 없거나 공통 클래스가 빠졌거나 해당 요소에 인라인 스타일이 있으면 실패한다. |
| 화면 차이 | [대시보드](verify-dashboard-frontend.md#34-폭별-스크린샷과-시안-대조-수동)와 [도움말](publish-help.md#41-시안-대조)의 화면을 같은 OS·브라우저·글꼴·폭·언어·상태·데이터에서 수동 대조한다. 새 화면과 구성이 바뀐 부분은 채택 당시 시안과 대조한다. 기존 화면의 회귀 여부는 변경 전 구현과 비교한다. 변경 전 화면이 없으면 이전 버전에서 재현한다. 재현도 못 하면 대체 근거를 채택받기 전까지 판정을 보류한다. |

[디자인 목록](../design/README.md)에서 스펙 경로·화면 ID·상태·영역이 맞는 `Accepted` 행을 찾는다. `시안 버전`의 HTML과 글꼴을 같은 커밋에서 꺼내 상대 경로를 유지한다. 예를 들어 빈 `.work/tmp/design-review/`에서 검토하려면 저장소 루트에서 `git archive 907ee84b6b86 docs/design/mockups web/dashboard/fonts | tar -x -C .work/tmp/design-review`를 실행한다. 검토 후 임시 파일을 지운다. 채택본을 읽을 수 없으면 최신 시안이나 구현으로 대신하지 않고 해당 대조만 보류한다.

`only = "css"`는 기본 검사기에서 CSS만 쓴다는 뜻이다. 공통 스타일 원본과 생성 복사본은 기존 토큰 검사에서 확인한다. `css_base`는 검사 도입 전 커밋의 전체 해시다. 로컬 Git에 그 커밋이 있어야 한다. 같은 파일·선택자·선언이 기준에 있던 횟수만큼은 `기존 선언`으로 따로 센다. 값·범위를 바꾸거나 같은 선언을 더 복제하면 새 선언이다. 기준을 현재 작업본으로 덮거나 기존 선언을 승인 예외로 간주하지 않는다.

클래스가 같아도 공통 코드의 재사용이 입증되지는 않는다. 변경한 화면에서 컴포넌트 호출과 공통 스타일 원본까지 따라간다. 예를 들어 최근 로그의 자동 갱신·상세 버튼은 `logs.js`가 직접 만들므로 `createButton` 호출로 세지 않는다. 시안과 다른 부분은 [채택 범위](../design/README.md) 및 실제 사용처와 대조한다. CSS 예외는 [DESIGN.md](../design/DESIGN.md#예외)의 ID·화면·범위와 일치하고 실제 사용처의 대조 근거가 있는 선언만 허용한다.

Windows 트레이는 운영체제의 메뉴·아이콘을 쓰므로 웹 검사 대신 [트레이 확인 목록](#83-트레이-확인-목록)을 따른다. 중계 서비스와 CLI에는 웹 화면 검사를 추가하지 않는다.

### 3.4 전체 완료 검증

`Cargo.lock`이 바뀌었으면 6단계 전에 각 호스트에서 [의존성 라이선스 검사 3.1절](check-dependency-licenses.md#31-배포-고지-생성과-대조) 1단계로 두 대상의 crate를 받는다. `cargo xtask scenarios`가 실행하는 고지 시험(`tests/dependency_notices.rs`)은 네트워크 없이 실행되므로, 받지 않은 crate가 있으면 실패한다.

6. 저장소 루트에서 변경 범위에 맞는 명령 하나를 실행한다. **디자인 토큰 원본이나 대시보드·도움말 화면을 바꿨으면** 다음 명령을 쓴다.

   ```shell
   just verify
   ```

   [디자인 문서·카탈로그](#331-문서-검사)와 [제품 CSS](#332-화면-구현-검사), `just properties-check`, `just formal-verify`, `cargo xtask gate` 순서로 한 번씩 실행한다. 화면과 토큰을 바꾸지 않은 Rust 작업은 `just properties-check formal-verify`와 `cargo xtask gate`를 실행한다. 어느 단계든 실패하면 멈추고 [5절](#5-중단-조건)을 따른다.

   `cargo xtask gate`의 여섯 검사는 다음 순서다. 같은 명령을 따로 실행해도 결과는 같다.

   | 검사 | 명령 |
   | --- | --- |
   | 1 | `cargo fmt --all --check` |
   | 2 | `cargo clippy --workspace --all-targets -- -D warnings` |
   | 3 | `cargo xtask layers` |
   | 4 | `cargo xtask tokens --check` |
   | 5 | `cargo xtask scenarios` |
   | 6 | `cargo deny check licenses` |

   기대 결과: 마지막에 `gate: 통과 (6검사, mm:ss)`가 나온다. 종료 코드 0. 터미널 여부와 관계없이 검사마다 `[n/6] <명령>` 줄과 `[n/6] 통과 (mm:ss)` 줄도 나온다. 5번 검사 `cargo xtask scenarios`가 `cargo test --workspace --no-fail-fast`를 함께 실행하므로 따로 실행하지 않는다. 대시보드 브라우저 테스트도 이때 실행되며 Chromium이 없으면 실패한다(2절). 도움말 브라우저 시험도 이때 실행되며 mdBook 0.5.4가 없으면 실패한다(2절). 5번 검사의 출력 마지막에 `판정: 통과`, 6번 검사의 마지막 줄에 `licenses ok`가 나온다. 보고서에 남은 `부분`·`미실행`·`미연결`은 자동 검사의 범위를 뜻한다. 해당 범위는 [4절의 수동 근거](#4-검증)와 대조하고, 확인하지 않은 분기는 통과로 합치지 않는다. `cargo xtask scenarios --require-all`은 완료 명령이 아니다. 남은 시나리오 수를 세는 진단용이며, 그런 시나리오가 하나라도 있으면 판정 실패와 종료 코드 1로 끝난다([테스트 컨벤션 5절](../conventions/testing.md#5-검증-명령과-통과-기준)).

   진행 표시: 표준 오류가 터미널이면 5번 검사에서 `[5/6] 시험 412/1030 (40%) · 실패 0 · 08:12 · …` 형식으로 마지막 줄을 덮어쓴다. 터미널이 아니면 gate 시작 시 `시험 진행: 0% · 전체 수 확인 전`을 쓴다. 시험이 시작되면 `시험 진행: 40% · 완료 412/1030 · 실패 0 · 08:12 · …` 형식으로 시험 완료 수, 전체 수, 실패 수, 시험 실행 경과 시간, 시험 파일을 표시한다. 새 줄은 시험 시작, 완료 비율 5%p 경계 통과, 직전 진행 줄 뒤 30초 경과 때 나온다. 남은 시간은 표시하지 않는다. 브라우저 시험 몇 개가 전체 시간의 대부분을 차지하기 때문이다.

   omp의 작업 위젯에서 시험 완료율을 보려면 비동기 bash로 실행하고 `시험 진행:` 줄의 `%` 값을 읽도록 작업 설명에 적는다. `[n/6]`은 전체 검사 순서다. 두 수치는 서로 다르다([설계 근거](../architectures/xtask.md#7-설계-선택)).

7. 결과를 기록한다. 시나리오 보고서는 저장소 루트의 `.work/reports/scenario-report.md`다. Windows와 WSL이 같은 작업 트리를 쓰면 나중에 실행한 쪽이 보고서를 덮어쓴다. 각 OS의 결과는 실행 직후 기록한다. 완료 보고에는 대상 커밋, OS, 명령, 판정을 적는다([검증 기록](../AGENTS.md#검증-기록)).

   WSL에서 Windows 작업 트리를 쓰면 줄 끝(CRLF·LF) 차이 때문에 보고서의 대상 커밋에 `+ 미커밋 변경`이 붙을 수 있다. 이때는 Windows의 `git status`로 실제 변경 여부를 확인한다.

## 4. 검증

반복할 검증은 3.3절(변경 범위별), 3.4절(전체 완료), 8절(Windows 서비스·트레이)이다. 자동 검사 결과는 `cargo xtask scenarios`가 `.work/reports/scenario-report.md`에 만드는 보고서와 CI에서 확인하고, 이번 실행의 결과는 작업 보고에 남긴다. 이 절에는 자동 검사로 다시 얻을 수 없는 수동 근거와 미실행 범위만 둔다. 4.1절은 도구 설치, 4.2절은 다른 문서에 둔 수동 근거의 위치, 4.3절은 Windows 서비스·트레이의 근거와 남은 확인이다. 기록 방법은 [검증 기록](../AGENTS.md#검증-기록)을 따른다.

### 4.1 도구 설치 확인

| 확인 대상 | 날짜·대상 | 환경·방법 | 실제 결과 |
| --- | --- | --- | --- |
| Windows Build Tools 설치 | 2026-10-20, 커밋 `e1cfc4f` 기반 작업 트리 | Windows 11 Pro 10.0.26200 x64. 3.1절의 winget 설치 명령을 UAC 승인 뒤 실행하고 `vswhere`로 확인했다 | 통과. VCTools 작업 부하가 있는 Build Tools 2022 17.14.37806.7을 찾았다. NASM 없이 `AWS_LC_SYS_PREBUILT_NASM=1`을 사용했다 |
| Ubuntu Chrome 설치 | 2026-10-22, 커밋 `df3b5b2` | Ubuntu 24.04.4 LTS x86_64(WSL2, 커널 6.6.87.2-microsoft-standard-WSL2). Windows의 root 셸에서 아래 명령으로 설치했다 | 통과. `command -v google-chrome`은 `/usr/bin/google-chrome`, `dpkg-query -W google-chrome-stable`은 `156.0.8078.47-1`이었다 |
| rustup 설치 | 두 OS의 3.1절 설치 절차 | 검증 환경에 rustup이 이미 설치되어 있었다 | 미실행. 설치 명령 자체는 확인하지 않았다 |

Chrome 설치에 사용한 명령은 다음과 같다.

```powershell
wsl -d Ubuntu -u root -- bash -lc 'cd /tmp && wget -q https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb && DEBIAN_FRONTEND=noninteractive apt-get install -y -q ./google-chrome-stable_current_amd64.deb'
```

### 4.2 수동 근거 위치와 판정 범위

다음 확인은 각 문서의 최신 수동 기록을 따른다. 대상·환경·방법·날짜·결과는 연결한 기록에서 확인한다. 같은 확인의 결과를 이 문서에 중복해서 옮기지 않는다.

| 확인 대상 | 근거 위치·범위 |
| --- | --- |
| DASH-015·023의 실제 키 입력·브라우저 흐름과 화면 시안 대조 | [대시보드 프런트엔드 검증](verify-dashboard-frontend.md). 실제 Safari, 최신 안정판 브라우저, 실기기, 스크린 리더의 확인 범위를 구분한다 |
| OPS-017·018의 성능 측정 | [성능 측정](measure-performance.md). v4 설정의 재측정은 미실행이다 |
| OPS-020, RLY-006·010·011, WS-025의 실제 UltraVNC·noVNC 상호운용 | [호환성 검증 기록](../contracts/repeater-compat-record.md), [UltraVNC 수동 확인](verify-ultravnc-manually.md). Windows VNC Relay와 UltraVNC 1.8.3.0·noVNC 1.7.0의 확인 범위를 따른다. Ubuntu VNC Relay와 실제 UltraVNC, WS·WSS 서버 역할의 실제 클라이언트 조합은 미실행이다 |
| OPS-021의 출처·프로젝트 LICENSE 수동 검토 | [의존성 라이선스 검사](check-dependency-licenses.md). 자동 고지 대조와 수동 검토를 구분한다 |
| OPS-031의 배포 묶음 운영, 설정 이관·롤백, 접속 ticket 운영 | [수동 운영 안내](operate-relay.md). v3→v4 이관은 Windows에서 관리 재로그인을 빼고 실행했다. 롤백과 Ubuntu 이관은 미실행이다. ticket 켜기·공개 키 교체·끄기는 두 OS의 Release `v2026.11.3` 묶음으로 실행했다 |
| OPS-096·097의 실제 IP 정보 DB 파일 읽기 | [수동 운영 안내 4절](operate-relay.md#4-검증). Windows debug 실행파일로 DB-IP Lite, IPinfo Lite 견본, GeoLite 시험 파일 조합의 시작 시 읽기를 확인했다. IPinfo Lite·GeoLite 전체 파일, 실행 중 교체(OPS-097), Release 묶음, Ubuntu는 미실행이다 |
| 도움말 사이트의 시안 대조·게시 수동 확인 | [도움말 게시](publish-help.md). 실제 Safari·Edge·Firefox·실기기·스크린 리더, 사람이 하는 시안 비교와 Pages 끄기는 미실행이다 |

자동 시험의 OS별 관찰 범위도 구분한다. Windows에서는 큐가 찬 `listen()`이 WSAECONNREFUSED로 거절되어 연결 중 대상 소켓을 만들 수 없다. 따라서 OPS-023·RLY-009의 해당 경계는 Ubuntu 시험으로 확인한다. RLY-025·026의 실제 DROP은 3.1절의 Linux 전용 시험으로 확인한다. OPS-044는 Windows 전용이다. OPS-040의 IPv6 경계는 단위 시험으로 확인한다.

OPS-050의 Windows 시험은 수락·대상 소켓의 K 값을 다시 읽어 대조하지 못한다. socket2 0.6.5의 `tcp_keepalive_time`·`tcp_keepalive_interval`·`tcp_keepalive_retries`가 Windows를 지원하지 않기 때문이다. 두 OS의 수락 쪽 K는 같은 `admit` 경로가 같은 설정 세대에서 복사한다. Ubuntu 시험은 실제 값을 대조하고 Windows 대상 시험은 keepalive 켜짐을 확인한다.

다음 수동 확인에는 별도 환경이나 승인이 필요하다. 담당은 프로젝트 관리자이며, 저장소 밖의 연결 확인은 사용처 담당자가 맡는다.

- Nginx 실제 배치의 TLS 종료, 공유 WSS 뷰어·서버, 최근 로그 운영 절차.
- 두 OS의 뷰어 경로 이전·롤백과 사용처 페이지의 접속 URL 변경 뒤 실제 연결.
- 실제 발급 쪽과 noVNC·VNC 서버 클라이언트가 ticket을 보내는 연결.
- 별도 서비스 로그온 계정의 설정 디렉터리 생성·쓰기·교체 권한. 자동 시험은 시험 실행 계정에서만 확인한다.

### 4.3 Windows 서비스·트레이 수동 근거

- 날짜·대상: 2026-11-18, 기반 커밋 `6e5cb2d` 위의 미커밋 Windows 서비스·트레이 구현 작업 트리다. 구현·시험·배포 고지 변경을 포함한다. 관리자 시험은 정리 가드 강화 전의 실행이다. PE 헤더 확인 대상은 커밋 `738d068`의 코드로 만든 실행파일이다.
- 환경: 한국어 Windows 11 Pro 빌드 26200, 로컬 관리자 계정이다. 일반 터미널은 실제 UAC 필터링 세션의 Medium IL(`S-1-16-8192`)이다. 트레이는 debug 빌드다.
- 방법: 관리자 시험은 [8.1절](#81-자동-시험과-안전-조건)의 빌드와 시험 실행파일 직접 실행을 썼다. 수동 시험은 실제 일반 터미널의 CLI·`sc.exe`와 서비스 상태 조회를 썼다. 트레이는 UI Automation과 Win32 메뉴 메시지로 관찰했다.
- 범위: 아래 개별 결과만 기록한다. 전체 게이트·Release 검증이나 모든 시나리오 통과를 뜻하지 않는다. AC-57~59는 미실행 분기가 남아 부분 충족이다.

| 확인 대상 | 실제 결과·증거 |
| --- | --- |
| 관리자 권한의 실제 SCM 시험(OPS-074~077·080) | 통과. 사용자 승인으로 `--ignored --test-threads=1 --nocapture`로 실행한 관리자 권한 시험 4개가 모두 통과했다(정리 가드 강화 전). 등록 속성·운영자 권한·설치 실패 정리·SCM 시작과 유예 종료·시작 실패 종료 코드를 확인했다. 시작 실패의 서비스 종료 코드는 3·3·4·5였다. 실행 중 전 상태는 `[StartPending]`, 중지 중 두 번째 요청은 `exit Some(1061)`이었다 |
| 최종 정리 가드의 관리자 실행 | 미실행. 위 실행 뒤 fixture 정리 가드를 실행파일 토큰 정확 일치 조건으로 강화했다. 최종 가드로 등록·정리하는 관리자 실행 결과는 없다 |
| 서비스 운영자(OPS-079) | 통과. `--operator`로 지정한 사용자의 실제 일반 터미널에서 `sc.exe stop`은 0 뒤 STOPPED, `sc.exe start`는 0 뒤 RUNNING이었다. UAC 창은 없었다 |
| 일반 세션 설치(OPS-075) | 통과. `vnc-relay.exe service install --config relay.toml`은 종료 코드 1과 `error[service_access_denied]: 서비스를 다룰 권한이 없다. 관리자 권한 터미널에서 실행한다.`였다 |
| 일반 세션 해제(OPS-080) | 통과. 실행 중 `service uninstall`은 종료 코드 1과 같은 권한 오류였다. 서비스는 RUNNING을 유지했다 |
| 운영자 지정 없음(OPS-079) | 통과(비상승 관리자 세션 범위). `--operator` 없이 설치한 서비스는 트레이에 `시작 실패: 권한 없음`·`중지 실패: 권한 없음`을 표시했다. 관리자 권한 시작은 성공했다 |
| 실제 표준 사용자 | 미실행. PC에 해당 계정이 없다. 비상승 관리자 세션의 거절로 대체하지 않는다 |
| 로그오프·재시작(OPS-078) | 미실행. Windows 로그오프·재시작이 필요하다. 시스템 종료 시간 제한(OPS-TBD-014)도 관찰하지 못했다 |
| 기본 파일 접근 | 통과(관찰 환경). 관리자가 `%ProgramData%` 아래 만든 폴더에 별도 허용을 주지 않아도 서비스가 설정·계정을 읽고 로그를 만들고 썼다. 일반 세션 사용자도 설정을 읽어 트레이를 썼다. 기본 ACL에서 서비스 RUNNING을 확인했다. 로컬 사용자에게 비밀 파일도 읽힐 수 있으므로 [파일 접근 제한](operate-relay.md#331-windows-서비스와-트레이-앱)을 권장한다 |

OPS-074가 기록한 기본 서비스 보안 설명자(SDDL)는 다음과 같다. IU(대화형 사용자)는 상태·구성 조회만 할 수 있고 시작·중지는 할 수 없다. `--operator`는 시작·중지·상태 조회·구성 조회를 추가한다.

```text
D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)S:(AU;FA;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;WD)
```

트레이 관찰 결과는 다음과 같다. 시간은 클릭·설치 완료 같은 측정 기준점부터 잰 값이다.

| 시나리오 | 결과 | 실제 관찰·미실행 이유 |
| --- | --- | --- |
| TRAY-001 | 통과 | 상태 줄, 시작, 중지, 대시보드 열기, 로그 파일 위치 열기, 설정 파일 위치 열기, 로그인할 때 시작, 트레이 끝내기 순서다. 다시 시작과 UAC 창은 없었다. `vnc-relay-tray.exe`의 PE 헤더 Subsystem 값은 2(GUI), 같은 빌드의 `vnc-relay.exe`는 3(콘솔)이었다 |
| TRAY-002 | 통과 | 두 번째 프로세스는 실행 시간을 포함해 약 1.1초에 종료 코드 0으로 끝났다. 아이콘 하나·프로세스 하나였다 |
| TRAY-003 | 통과(관찰한 상태·켜짐), 미실행(실제 503·반영 시간) | 중지됨·시작 중·실행 중·실행 중(준비 안 됨)·중지 중·중지됨 (종료 코드 3)을 확인했다. 준비 안 됨은 설정의 상태 주소를 미사용 포트로 바꾼 연결 실패다. 실제 `/readyz`는 200이었다. 잘못된 설정의 시작 실패는 SCM `WIN32_EXIT_CODE` 1066, `SERVICE_EXIT_CODE` 3이었다. 켜짐은 스펙 4절과 같았다. 실제 503과 상태 변화의 다음 조회 반영 시간은 확인하지 못했다 |
| TRAY-004 | 통과 | 클릭 뒤 시작 중까지 약 1.5초, 실행 중까지 약 2.9초였다. UAC 창은 없었다 |
| TRAY-005 | 통과 | TCP Mode II 활성 세션 1개와 G=10초에서 클릭 뒤 0.3초에 중지 중, 10.2초에 중지됨이었다. 확인 대화상자는 없었다. `shutdown_started`의 `trigger`는 `requested`, `grace_secs`는 10, `active_sessions`는 1이었다. 이어 `shutdown_forced`의 `remaining_sessions`는 1이고 `server_stopped`를 기록했다 |
| TRAY-006 | 통과(시작·중지 거절), 미실행(조회 거절·실제 표준 사용자) | 운영자가 아닌 일반 세션에서도 기본 IU 조회 권한으로 상태가 보였다. 시작·중지 권한 실패 뒤 서비스 상태는 그대로였고 다른 동작을 고르면 실패 줄이 사라졌다. 기본 SDDL이 조회를 허용하므로 조회 거절 분기는 만들지 못했다. 실제 표준 사용자 계정은 없었다 |
| TRAY-007 | 통과(서비스 없음 메뉴·해제 반영·해제 지연 없음), 판정 보류(설치 반영 시간) | 서비스 없음에서 시작·중지·대시보드·두 위치 열기는 꺼졌다. 해제 완료 06:22:50.276→서비스 없음 06:22:50.726은 0.45초다. 트레이 실행 중 해제는 81~86ms로 지연되지 않았다. 설치 완료 06:22:56.437→중지됨 06:22:58.734는 2.30초다. 관찰기의 표본 간격이 0.3~0.5초라서 실제 표시 시각은 설치 완료 뒤 1.8~2.3초 사이로만 좁혀진다. 기준은 다음 조회(시작 기준 2초 간격)에서의 반영이다. 표시에는 조회 시간과 최대 0.1초의 UI 대기가 더해진다. 조회 시간을 재지 않아 통과 여부를 확정하지 못했다. 정밀 측정에는 관리자 권한 설치와 사용자 승인이 필요하다 |
| TRAY-008 | 미실행(실제 브라우저) | 사용자의 기본 브라우저를 열게 되므로 실행하지 않았다. 실제 브라우저 열기까지 확인한 것은 아니다 |
| TRAY-009 | 통과 | 실행 중·중지됨에서 읽기 거절→`설정을 읽지 못함: 권한 없음`, 삭제→`설정을 읽지 못함: 파일 없음`, 잘못된 파일→`설정을 읽지 못함: 설정 오류`였다. 실행 중 상태는 실행 중(준비 안 됨)이었다. 대시보드·로그 위치는 꺼지고 설정 위치는 켜졌다. 원인을 없애면 다음 갱신에서 정상으로 돌아왔다 |
| TRAY-010 | 통과(파일 있음), 미실행(로그 없음) | 설정 위치는 탐색기에서 `relay.toml`, 로그 위치는 `relay.log`를 선택했다. 로그 파일이 없는 경우의 디렉터리 열기는 확인하지 못했다 |
| TRAY-011 | 통과(Run 값), 미실행(다시 로그인) | 값 없음은 체크 꺼짐이었다. 켜면 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`의 `vnc-relay-tray` 값에 따옴표 친 실행파일 경로를 쓰고 체크됐다. 끄면 지웠다. 다른 경로 값은 체크 꺼짐이고 켜면 현재 실행파일 경로로 덮어썼다. 시험 뒤 원래의 값 없음으로 복구했다. 다시 로그인은 실행하지 않아 실제 자동 실행은 확인하지 못했다 |
| TRAY-012 | 미실행(표시 언어 전환) | Windows 표시 언어 변경과 다시 로그인이 필요하다. 언어별 실제 메뉴는 확인하지 못했다 |
| TRAY-013 | 통과(종료·서비스·Run 값), 미실행(요청·파일 열기 관찰) | 서비스 실행 중과 로그인할 때 시작 켜짐에서 트레이 끝내기를 골랐다. 아이콘이 사라지고 프로세스는 0으로 끝났다. 서비스는 RUNNING이고 Run 값은 남았다. 시험 뒤 그 값을 지웠다. 짧은 `/readyz` 연결을 표본 수집으로 잡지 못해 네트워크·파일 열기 관찰은 완료하지 못했다. 코드 검토로만 worker가 상태 리스너에 연결하고 설정 파일만 읽는 것을 확인했다 |

트레이 프로세스가 확인 중 한 번 끝난 관찰은 원인 미확인으로 남아 있다. 대상은 1077 표시 수정 전 빌드다. Windows Error Reporting 사건은 없었고 종료 코드는 수집하지 못했다. 이후 세 번 실행에서는 구분선 클릭을 포함해 재현하지 못했다. 정상 종료나 해결된 문제로 처리하지 않는다.

설치 직후 SCM 값 1077을 종료 코드 없음으로 다루는 빌드에서는 `중지됨`을 확인했다. 이는 부팅 뒤 아직 시작하지 않은 서비스의 표시다. 모든 시작 실패를 숨기는 예외는 아니다.

남은 Windows 수동 확인 담당은 프로젝트 관리자다. 최종 정리 가드의 관리자 실행, TRAY-007 정밀 측정, 로그오프·재시작, 실제 표준 사용자, 표의 미실행 분기를 확인해야 한다. 절차는 [8절](#windows-서비스-시험)을 따른다.


## 5. 중단 조건

- 1단계 Build Tools 설치가 1602로 끝나면 이후 단계를 진행하지 않는다. UAC를 승인할 수 있을 때 다시 실행한다.
- 3단계 버전이 `rustc 1.99.1`이 아니면 진행하지 않는다. `rust-toolchain.toml`과 `rustup show active-toolchain` 출력을 확인한다.
- 6단계 `cargo xtask gate`가 검사 하나라도 실패하면 완료로 보고하지 않는다. 실패한 검사의 출력을 고친 뒤 6단계를 처음부터 다시 실행한다. 이때 마지막 줄 `gate: 실패 — [n/6] <명령>`이 실패한 검사를 알려 준다.

## 6. 롤백 또는 복구

빌드 결과와 보고서는 소스에서 다시 만든다. 지워도 소스는 바뀌지 않는다.

1. 시나리오 보고서와 임시 파일을 지우려면 저장소 루트의 `.work/reports/`와 `.work/tmp/`를 지운다. `.work/evals/`는 사용자가 결과를 검토하기 전에는 지우지 않는다. 다른 하위 폴더의 지우는 시점은 [루트 지침의 부수 파일 위치](../../AGENTS.md#부수-파일-위치)를 따른다.
2. 빌드 결과가 꼬였다고 의심되면 저장소 루트에서 `cargo clean`을 실행한다. Cargo 대상 디렉터리(`target/`, `CARGO_TARGET_DIR`을 정했으면 그 위치)를 지운다. 지우기 전에 `cargo clean --dry-run`으로 지울 파일 수와 크기를 확인할 수 있다. `--dry-run`은 파일을 지우지 않는다.
3. Cargo가 내려받은 의존성 캐시(Cargo 홈의 `registry/`)는 `cargo clean`이 지우지 않는다. 지우면 다음 빌드에서 다시 내려받는다. 디스크가 모자랄 때만 지운다.
4. 절차 4단계를 다시 실행해 `vnc-relay <버전>`이 나오는지 확인한다.

## 7. 해결되지 않을 때 전달할 대상

- 전달 대상: vnc-relay 프로젝트 관리자
- 보존할 증거: 실패한 명령과 전체 출력, OS와 `rustc --version` 출력, 대상 커밋, `scenario-report.md`
- 비밀 값 제외 규칙: 검증 명령은 비밀 값을 다루지 않는다. 환경 변수 전체를 붙여 넣지 않는다.

<a id="windows-서비스-시험"></a>

## 8. Windows 서비스 시험

Windows 11 x64에서 실제 서비스 등록과 트레이 앱을 확인한다. 기준은 [운영 스펙 3.7절](../specs/operations.md#37-windows-서비스-실행), [CLI 계약 1.9절](../contracts/cli-v1.md#19-windows-서비스-실행), [Windows 트레이 앱 스펙](../specs/windows-tray.md)이다. 운영 배치는 [수동 운영 안내 3.3.1절](operate-relay.md#331-windows-서비스와-트레이-앱)을 따른다.

### 8.1 자동 시험과 안전 조건

`tests/windows_service.rs`의 관리자 권한 시험 4개는 PC의 실제 서비스 `vnc-relay`를 등록한다. 그래서 기본 실행에서는 `#[ignore]`로 제외한다. 기본 시험은 터미널의 `service run`이 종료 코드 2로 끝나고 파일·리스너를 열지 않는지만 확인한다.

운영 서비스가 있는 PC에서는 관리자 권한 시험을 실행하지 않는다. 시험은 기존 `vnc-relay` 서비스나 같은 fixture 디렉터리가 있으면 시작하지 않는다. 관리자 권한 시험의 fixture는 `%ProgramData%\vnc-relay-tests\<pid>-<name>`에 둔다. 정리할 때는 등록 명령의 실행파일 토큰이 자기 복사본과 정확히 일치하는 서비스만 지운다. 이름만 보고 기존 서비스를 지우지 않는다.

1. Windows PowerShell에서 기존 서비스 유무를 확인한다. 서비스가 있으면 이 절차를 중단한다.

   ```powershell
   sc.exe query vnc-relay
   ```

   기대 결과: 서비스 없음(1060)이다.

2. 저장소 루트의 개발 터미널에서 시험 실행파일을 빌드한다. NASM이 없으면 3.2절의 환경 변수 설정을 먼저 적용한다.

   ```powershell
   cargo test --locked --test windows_service --no-run
   ```

3. 관리자 권한 PowerShell에서 빌드 출력에 나온 시험 실행파일을 실행한다. `<시험 실행파일 절대 경로>`는 출력의 실제 경로로 바꾼다.

   ```powershell
   & "<시험 실행파일 절대 경로>" --ignored --test-threads=1 --nocapture
   ```

   기대 결과: 관리자 권한 시험 4개가 통과한다. 등록 속성·운영자 권한·설치 실패 정리·SCM 시작과 유예 종료·시작 실패 종료 코드를 확인한다.

4. 시험 뒤 서비스가 남지 않았는지 확인한다.

   ```powershell
   sc.exe query vnc-relay
   ```

   기대 결과: 서비스 없음(1060)이다. 예상 밖의 등록이 있으면 실행파일 경로와 소유 관계를 먼저 확인한다. 다른 서비스는 삭제하지 않는다.

### 8.2 실제 일반 터미널 확인

관리자 권한 프로세스에서 `runas /trustlevel:0x20000`로 만든 프로세스를 일반 터미널의 대용으로 쓰지 않는다. UAC로 필터링된 실제 일반 세션에서 확인해야 한다. 시험용 서비스의 설정·계정·로그 파일은 운영 파일과 분리한다.

1. 관리자 권한 터미널에서 [서비스 설치 절차](operate-relay.md#331-windows-서비스와-트레이-앱)에 따라 시험 사용자를 `--operator "<사용자>"`로 지정한다.
2. 실제 일반 터미널에서 토큰의 무결성 수준을 확인한다.

   ```powershell
   whoami /groups
   ```

   기대 결과: Medium IL(`S-1-16-8192`)이다.

3. 같은 일반 터미널에서 서비스를 시작한다.

   ```powershell
   sc.exe start vnc-relay
   ```

4. `sc.exe query vnc-relay`로 `RUNNING`을 확인한다.
5. 같은 일반 터미널에서 서비스를 중지한다.

   ```powershell
   sc.exe stop vnc-relay
   ```

6. `sc.exe query vnc-relay`로 `STOPPED`를 확인한다.
7. 같은 일반 터미널에서 설치 명령을 실행한다.

   ```powershell
   .\vnc-relay.exe service install --config "<시험 설정 파일 경로>"
   ```

   기대 결과: UAC 창 없이 종료 코드 1과 `service_access_denied`다.

8. 서비스를 다시 시작한다.
9. 같은 일반 터미널에서 해제 명령을 실행한다.

   ```powershell
   .\vnc-relay.exe service uninstall
   ```

   기대 결과: 종료 코드 1과 `service_access_denied`다. 서비스는 계속 실행 중이다.

10. 관리자가 서비스를 중지한다.
11. 관리자가 서비스를 해제한다.
12. 운영자 지정 없는 권한 시험은 다음 순서로 진행한다.

    1. 관리자가 `--operator` 없이 서비스를 다시 설치한다.
    2. 같은 일반 사용자로 트레이의 `시작`을 고른다.
    3. 관리자가 서비스를 시작한다.
    4. 같은 일반 사용자로 트레이의 `중지`를 고른다.

   기대 결과: `시작 실패: 권한 없음`·`중지 실패: 권한 없음`이며 서비스 상태는 바뀌지 않는다. 실제 표준 사용자 계정에서도 별도로 확인한다.

13. 시험이 끝나면 관리자가 시험 서비스를 중지한다.
14. 관리자가 시험 서비스를 해제한다.

### 8.3 트레이 확인 목록

일반 세션에서 Windows 묶음의 `vnc-relay-tray.exe`를 실행한다. 아래 목록은 [트레이 수용 테스트](../specs/windows-tray.md#7-수용-테스트)의 확인 순서다. 비밀 파일은 사용하지 않는다. 로그인·표시 언어를 바꾸는 확인은 사용자 승인을 받은 환경에서 한다.

- [ ] TRAY-001: 아이콘 하나, 콘솔·UAC 창 없음, 메뉴 순서와 다시 시작 항목 없음을 확인한다.
- [ ] TRAY-002: 두 번째 실행이 종료 코드 0으로 끝나고 아이콘이 하나인지 확인한다.
- [ ] TRAY-003: 각 서비스 상태와 종료 코드, `/readyz` 200·503·연결 실패의 표시 및 메뉴 켜짐을 확인한다.
- [ ] TRAY-004: `시작` 뒤 시작 중→실행 중을 확인한다.
- [ ] TRAY-005: 활성 세션이 있을 때 `중지` 뒤 유예와 종료 로그를 확인한다.
- [ ] TRAY-006: 운영자가 아닌 사용자의 시작·중지 거절과 다음 동작 때 실패 줄이 사라짐을 확인한다. 조회 거절도 별도로 확인한다.
- [ ] TRAY-007: 서비스 없음의 비활성 메뉴, 설치·해제 반영 시간, 트레이가 해제를 늦추지 않음을 확인한다.
- [ ] TRAY-008: IPv4·IPv6, wildcard·루프백, HTTP·HTTPS 조합에서 기본 브라우저로 여는 URL을 확인한다.
- [ ] TRAY-009: 설정 읽기 거절·파일 없음·설정 오류의 표시와 복구 뒤 다음 갱신을 확인한다.
- [ ] TRAY-010: 설정·로그 파일 선택과 로그 파일이 없을 때 디렉터리 열기를 확인한다.
- [ ] TRAY-011: `로그인할 때 시작`의 기본 꺼짐·켜기·다시 로그인·끄기·다른 경로 덮어쓰기를 확인한다.
- [ ] TRAY-012: 한국어·영어·일본어 표시 언어에서 로그인한 뒤 메뉴 언어를 확인한다.
- [ ] TRAY-013: `트레이 끝내기` 뒤 서비스와 Run 값이 그대로인지 확인한다. 네트워크 요청과 파일 열기 범위도 관찰한다.

## 9. 생성 파일과 정리

이 문서의 빌드·검증 절차가 `.work/` 밖에 만드는 빌드 결과와 캐시다. `.work/` 안의 부수 파일은 [루트 지침](../../AGENTS.md#부수-파일-위치)을 따른다. 정리 순서는 [6절](#6-롤백-또는-복구)이 정한다. 아래 표는 그 위치만 가리킨다.

2절의 Chrome 설치 파일 `google-chrome-stable_current_amd64.deb`는 `wget`을 실행한 디렉터리에 남는다. 저장소 안에서 받았다면 설치한 뒤 지운다.

| 위치 | 만드는 명령·도구 | 정리 방법 | `.work/` 밖에 두는 이유 |
| --- | --- | --- | --- |
| `target/`. `CARGO_TARGET_DIR`을 정했으면 그 위치다. `cargo xtask package`의 `target/package/`와 `cargo xtask help-site`의 `target/help-site/`도 여기에 있다. | `cargo build`, `cargo test`, `cargo xtask` | [6절](#6-롤백-또는-복구) 2단계 | Cargo가 위치를 정한다. |
| Cargo 홈의 `registry/` | Cargo가 의존성을 내려받는다. | [6절](#6-롤백-또는-복구) 3단계 | Cargo가 위치를 정한다. |

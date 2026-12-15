# CLI와 관리자 계정 파일 v1 계약

`vnc-relay` 실행파일의 하위 명령·옵션·종료 코드·출력 규칙과, `vnc-relay admin` 명령이 쓰고 `vnc-relay serve`가 읽는 관리자 계정 파일 형식을 정한다. VNC Relay 실행과 관리자 계정 준비는 같은 실행파일의 서로 다른 하위 명령이다. Windows 11의 서비스 설치·해제·실행 하위 명령도 정한다(1.9절). 외부 동작은 [운영 스펙](../specs/operations.md)이 정하고, 설정 파일 키는 [설정 파일 계약](config-v4.md)이 정한다.

이 계약은 Active다. 실행 명령은 `serve`, `admin add|passwd|remove|list`, `--help`·`--version`과 Windows 전용 `service install|uninstall|run`(1.9절)이다. 6절에는 아직 남은 확인·채택 항목을 둔다.

| 항목 | 값 |
| --- | --- |
| 이름과 버전 | `vnc-relay-cli` 1.8.0. 이전 버전과의 차이는 [3절 버전 표](#3-호환성-규칙)에 있다. |
| 상태 | Active |
| 채택 근거 | 사용자 확정(2026-10-16) — 명령행과 관리자 계정 파일 형식. [Windows 서비스 결정](../decisions/ADR-0010-windows-service-and-tray.md)과 [6절의 미채택 제안](#6-초안을-확정하기-전에-해결할-사항)을 구분한다. |
| 소유자 | vnc-relay 프로젝트 관리자 |
| 만드는 쪽(Producer) | `vnc-relay` 실행파일. 명령행 출력·종료 코드·계정 파일을 만든다. |
| 사용하는 쪽(Consumer) | 운영자와 스크립트(명령행 출력·종료 코드), `vnc-relay serve`(계정 파일), Windows 서비스 제어 관리자(SCM: `service run`의 시작·중지와 서비스 종료 코드), Windows 트레이 앱(서비스 이름과 등록 명령의 `--config`) |
| 방향 | 운영자가 `admin` 명령을 실행하면 계정 파일이 바뀐다. `serve`는 시작 때 계정 파일을 읽는다. 운영자가 `service install`을 실행하면 SCM에 서비스가 등록되고, SCM은 등록 명령으로 `service run`을 시작한다. |
| 스키마 기준 파일 | 없음. 이 문서의 Markdown 표가 형식의 기준이다. |
| 기준 스펙 | [운영 스펙 3.1절](../specs/operations.md#31-설정-검증과-시작), [3.2절](../specs/operations.md#32-로컬-cli-계정-준비), [3.4절](../specs/operations.md#34-정상-종료와-재시작), [3.7절](../specs/operations.md#37-windows-서비스-실행), [Windows 트레이 앱 스펙](../specs/windows-tray.md) |
| 관련 요구사항 | [PRD](../requirements/PRD.md) FR-06·FR-07·FR-10, [7절 보안 및 신뢰 경계](../requirements/PRD.md#7-보안-및-신뢰-경계) |
| 호환성 범위 | Windows 11 x64·Ubuntu 24.04 LTS x64의 `vnc-relay` 1.x. Windows Server는 제외한다. 계정 파일 `version = 1`. `service` 하위 명령은 Windows 11 x64에만 있다. |
| 관련 테스트 | [운영 스펙 수용 테스트](../specs/operations.md#7-수용-테스트) OPS-001~002·OPS-007~010·OPS-019·OPS-029~031·OPS-039·OPS-042·OPS-044·OPS-074~081. 시험 연결은 5절을 따른다. Windows 서비스의 수동 확인 범위는 [Windows 서비스 시험](../how-to/set-up-and-verify.md#windows-서비스-시험)을 따른다. |

용어는 [VNC Relay 용어집](../../GLOSSARY.md)을 따른다. 설정 파일 키는 [설정 파일 계약](config-v4.md)을 따른다. 이 문서에서 "계정"은 관리자 계정이다.

관련 문서: [설정 파일 계약](config-v4.md)(`[admin]` 테이블, 설정 오류 코드), [운영 정보 계약](ops-info-v2.md)(`serve`가 쓰는 로그, 시작 실패 사건), [관리 API 계약](management-api-v1.md)(로그인이 쓰는 계정명 규칙), [ADR-0003 단일 인스턴스·메모리 상태](../decisions/ADR-0003-single-instance-memory-state.md), [ADR-0010 Windows 서비스와 트레이 앱](../decisions/ADR-0010-windows-service-and-tray.md).

## 1. 형식과 의미

### 1.1 하위 명령과 옵션

실행파일 이름은 `vnc-relay`다. 아래 명령 외의 하위 명령·옵션은 사용법 오류다.

| 명령 | 하는 일 | 입력 | stdout |
| --- | --- | --- | --- |
| `vnc-relay serve --config <path>` | VNC Relay를 포그라운드로 실행한다(1.8절). | 설정 파일, 계정 파일 | 운영 로그(`log.output = "stdout"`일 때만) |
| `vnc-relay admin add <account> --config <path>` | 계정을 추가한다. | 숨김 입력: 비밀번호, 비밀번호 확인 | 성공 문장 한 줄 |
| `vnc-relay admin passwd <account> --config <path>` | 기존 계정의 비밀번호를 바꾼다. | 숨김 입력: 새 비밀번호, 확인 | 성공 문장 한 줄 |
| `vnc-relay admin remove <account> [--yes] --config <path>` | 계정을 삭제한다. | 확인 입력(`--yes`로 생략할 수 있다) | 성공 문장 한 줄 |
| `vnc-relay admin list --config <path>` | 계정 이름을 나열한다. | 없음 | 이름을 줄마다 하나, 이름순 |
| `vnc-relay service install --config <path> [--operator <name>]...` | Windows 11 전용. 서비스 `vnc-relay`를 등록한다(1.9절). 관리자 권한 터미널에서 실행한다. | 설정 파일, 계정 파일, 인증서·개인키·접속 ticket 공개 키 파일(검사만) | 성공 문장 한 줄 |
| `vnc-relay service uninstall` | Windows 11 전용. 중지된 서비스 `vnc-relay`를 지운다(1.9절). 관리자 권한 터미널에서 실행한다. | 없음 | 성공 문장 한 줄 |
| `vnc-relay service run --config <path>` | Windows 11 전용. SCM이 서비스를 시작할 때 쓰는 명령이다. 운영자가 직접 실행하지 않는다(1.9절). | 설정 파일, 계정 파일 | 없음 |

| 옵션 | 규칙 |
| --- | --- |
| `--config <path>` | `service uninstall`을 뺀 모든 명령에서 필수다. `service uninstall`에서는 쓰지 않는다. `--config=<path>`로도 쓸 수 있다. 한 번만 쓸 수 있다. 설정 파일 경로다. |
| `--yes` | `admin remove`에서만 쓴다. 삭제 확인을 생략한다. 스크립트용이다. |
| `--operator <name>` | `service install`에서만 쓴다. 서비스를 시작·중지할 Windows 사용자나 그룹 이름이다(예: `PC01\alice`, `PC01\relay-operators`). `--operator=<name>`로도 쓸 수 있다. 여러 번 쓸 수 있다. 생략하면 관리자만 시작·중지할 수 있다. |
| `--help`, `-h` | 사용법을 stdout에 쓰고 종료 코드 0으로 끝난다. 다른 인수와 같이 쓰지 않는다. |
| `--version`, `-V` | 버전을 stdout에 한 줄로 쓰고 종료 코드 0으로 끝난다. 다른 인수와 같이 쓰지 않는다. |

- 계정 이름은 위치 인수 하나다. 비밀번호를 명령행 인수·URL·환경 변수로 받지 않는다. 이 실행파일은 설정을 위해 환경 변수를 읽지 않는다.
- `admin` 명령은 설정 파일에서 `[admin]` 테이블(`accounts_file`, `argon2`)만 읽고 검사한다. 구문은 전체를 검사한다. 다른 테이블의 키·값은 검사하지 않는다. 설정 파일을 끝까지 쓰기 전에도 계정을 준비할 수 있게 하기 위해서다.
- `accounts_file`의 상대 경로는 설정 파일이 있는 디렉터리를 기준으로 푼다([설정 파일 계약 1.1절](config-v4.md#11-파일-규칙)).
- `service` 하위 명령은 Windows 11에만 있다. Ubuntu에서는 알 수 없는 하위 명령이므로 `usage_error`다.

### 1.2 계정 이름과 비밀번호 규칙

| 대상 | 규칙 |
| --- | --- |
| 계정 이름 | 1~32자. 소문자 영문(`a-z`)·숫자(`0-9`)·점(`.`)·밑줄(`_`)·하이픈(`-`)만 쓴다. 대소문자를 구분한다. 이름은 로그(관리자 종료 사건)에 기록되므로 ASCII로 제한한다. 규칙 위반은 `account_name_invalid`다. |
| 비밀번호 길이 | 12~128자(문자 수), UTF-8로 512바이트 이하. 짧거나 길면 `password_invalid`다. |
| 비밀번호 문자 | 줄바꿈 등 제어 문자를 받지 않는다. 입력 바이트를 정규화하지 않고 그대로 해시한다. 로그인 입력도 같은 방식이다. ASCII 출력 가능 문자를 권장한다. |
| 확인 입력 | `add`·`passwd`는 비밀번호를 두 번 입력한다. 두 값이 다르면 `password_mismatch`다. |

### 1.3 계정 파일 형식

TOML이다. UTF-8 텍스트 한 파일이다. 경로는 설정 파일의 `admin.accounts_file`이다. 파일에는 해시만 있고 평문 비밀번호는 없다.

| 필드 | 자료형 | 필수 여부 | 의미·제약 |
| --- | --- | --- | --- |
| `version` | 정수 | 필수 | 계정 파일 형식 버전. 값은 `1`이다. |
| `[[account]]` | 테이블 배열 | 아님. 없으면 계정 0개 | 계정마다 테이블 하나. |
| `account.name` | 문자열 | 필수 | 계정 이름(1.2절). 파일 안에서 유일하다. |
| `account.password_hash` | 문자열 | 필수 | Argon2id 해시 문자열(1.4절). |

- 알 수 없는 키, 중복 이름, 자료형 오류, 이름 규칙 위반, 해시 문자열 오류는 파일 오류 `accounts_file_invalid`다. 파일을 일부만 읽지 않는다. UTF-8이 아닌 파일과 TOML 구문 오류도 형식 오류이므로 `accounts_file_invalid`다.
- 진단의 `key`: 파일 안의 오류는 계정 파일 안의 경로를 쓴다. 배열은 0부터 센 `[i]` 첨자다(예: `version`, `account[1].name`, `account[1].password_hash`). 중복 이름은 뒤에 나온 계정에 보고한다. 구문 오류·UTF-8 오류는 `key`를 생략한다. 파일 단위 오류(`accounts_file_missing`, `accounts_file_unreadable`, `accounts_none`, `accounts_file_locked`, `accounts_file_write_failed`)와 경고(`accounts_file_permissive`, `last_account_removed`, `accounts_file_cleanup_failed`)는 설정 키 `admin.accounts_file`을 쓴다.
- 저장할 때 `[[account]]`를 이름순으로 쓴다. 주석은 보존하지 않는다.
- 계정이 0개인 파일은 형식상 유효하다. `serve`는 이 파일로 시작하지 않는다.

### 1.4 해시 문자열 형식

PHC 문자열 형식이다.

```text
$argon2id$v=19$m=<memory_kib>,t=<iterations>,p=<parallelism>$<솔트>$<해시>
```

| 부분 | 규칙 |
| --- | --- |
| 알고리즘·버전 | `argon2id`, `v=19`만 받는다. |
| `m`·`t`·`p` | 이 순서의 십진수. 메모리(KiB)·반복·병렬이다. 범위는 승인값이며 [설정 파일 계약 1.2절](config-v4.md#12-키-표)의 `admin.argon2.memory_kib`·`iterations`·`parallelism`과 같다. 하한 미만은 `serve`에서 `accounts_hash_below_minimum`이다. `admin` 명령은 하한 미만 해시를 오류·경고 없이 받는다. 그 계정의 해시를 `admin passwd`로 다시 만들 수 있어야 하기 때문이다. 상한 초과는 승인 범위 밖의 해시 문자열이므로 `accounts_file_invalid`다. `admin`은 상한 초과가 있으면 다른 매개변수가 하한 미만이어도 `accounts_file_invalid`로 거절한다. 같은 해시를 `serve`는 하한 미만(`accounts_hash_below_minimum`)으로 보고한다. 다른 매개변수(`keyid`·`data`)가 있으면 `accounts_file_invalid`다. |
| 솔트 | 운영체제 난수원으로 만든 16바이트. 읽을 때는 16바이트 이상을 받는다. |
| 해시 | 32바이트. 솔트·해시의 인코딩은 패딩 없는 표준 Base64다. |

- 새 해시는 설정의 `admin.argon2` 값으로 만든다. 생략하면 설정 계약의 기본값을 쓴다.
- VNC Relay는 저장된 해시의 `m`·`t`·`p`로 검증한다. 설정 값이 바뀌어도 기존 해시는 그대로 검증된다. VNC Relay는 해시를 다시 쓰지 않는다.
- 이 문서의 예제 해시는 자리표시자다. 실제 해시를 문서에 넣지 않는다.

### 1.5 입력과 출력 규칙

| 항목 | 규칙 |
| --- | --- |
| 표준 출력(stdout) | 명령 결과 데이터만 쓴다. `admin list`의 이름, 성공 문장, `--help`·`--version` 텍스트가 해당한다. `serve`는 `log.output = "stdout"`일 때 운영 로그(JSON Lines)만 쓴다. 로그 줄이 아닌 텍스트를 stdout에 섞지 않는다. |
| 표준 오류(stderr) | 입력 안내 문구(프롬프트), 오류, 경고, 안내(`notice`)를 쓴다. |
| 오류·경고 줄 | `error[<code>] key=<key>: <message>` 또는 `warning[<code>] key=<key>: <message>`. 대상 키가 없으면 ` key=<key>`를 생략한다. `code`와 `key`는 안정적이다. `message`는 사람이 읽는 문장이며 바뀔 수 있다. 줄마다 오류 하나다. |
| 보고 범위 | `serve` 시작과 `admin` 명령은 같은 단계의 오류를 모두 모아 보고한다. 종료 코드는 처음 실패한 단계의 코드다(1.8절). |
| 비밀 | 비밀번호·해시·개인키 내용을 stdout·stderr·로그에 쓰지 않는다. `admin list`는 이름만 쓴다. |
| 숨김 입력 | 입력한 글자를 화면에 표시하지 않는다. 표준 입력이 터미널이어야 한다. 터미널이 아니면 입력을 받지 않고 `not_interactive`로 끝난다. 종료할 때(취소 포함) 터미널의 표시 설정을 되돌린다. Windows에서는 입력을 읽기 전에 콘솔 입력 모드를 저장하고, 끝날 때(취소 포함) 저장한 모드로 되돌린다. 저장하거나 되돌리지 못하면 `runtime_unavailable`로 끝나고 계정 파일을 바꾸지 않는다(2.2절, 6절). |
| 취소 | 비밀번호 입력 중 Ctrl+C 또는 입력 끝(EOF)은 취소다. `input_canceled`로 끝나고 계정 파일을 바꾸지 않는다. Windows 숨김 입력의 입력 끝 키는 Ctrl+D다. 빈 입력에서 Ctrl+D를 누르면 취소다. Ctrl+Z 뒤 Enter는 입력 끝이 아니다. 빈 줄로 받아 `password_invalid`(종료 코드 1)로 끝나고 계정 파일을 바꾸지 않는다. |
| 삭제 확인 | `admin remove`는 `계정 '<account>'을(를) 삭제할까요? [y/N]`을 stderr에 쓰고 한 줄을 읽는다. `y` 또는 `yes`(대소문자 무시)만 승인이다. 그 밖의 입력은 취소다. `--yes`가 있으면 묻지 않는다. 터미널이 아니고 `--yes`도 없으면 `not_interactive`다. |
| 반영 안내 | 계정을 바꾸는 명령은 성공한 뒤 stderr에 `notice`를 한 줄 쓴다: `실행 중인 VNC Relay에는 반영되지 않는다. VNC Relay를 정상 종료하고 다시 시작해야 한다.` (1.7절) |
| 마지막 계정 삭제 | 허용한다. 삭제 뒤 계정이 0개면 경고 `last_account_removed`를 stderr에 쓴다. VNC Relay는 이 상태로 시작하지 않는다. |
| 계정 파일이 없을 때 | `add`는 새 파일을 만든다. 상위 디렉터리는 만들지 않는다. `list`는 stdout을 비우고 stderr에 안내 한 줄을 쓰며 종료 코드 0이다. `passwd`·`remove`는 `account_not_found`다. `serve`는 `accounts_file_missing`이다. |
| 글자 인코딩 | UTF-8. Windows 숨김 입력은 UTF-8 바이트를 쓴다. 콘솔 코드 페이지 949에서의 한글 오류 출력은 [수동 실행 기록](#계약-테스트-실행-기록)을 따른다. 파이프·파일 출력은 UTF-8 바이트다. 읽는 쪽은 UTF-8로 해석해야 한다(PowerShell은 `[Console]::OutputEncoding`을 UTF-8로 맞춘다). |

명령별 순서:

1. `add`: 이름 검사 → 설정 읽기 → 계정 파일 읽기 → 같은 이름이 있으면 `account_exists` → 비밀번호 두 번 입력과 검사 → Argon2id 해시 → 저장(1.6절) → 성공 문장.
2. `passwd`: 이름 검사 → 설정 읽기 → 계정 파일 읽기 → 이름이 없으면 `account_not_found` → 비밀번호 두 번 입력과 검사 → 해시 → 저장 → 성공 문장. 현재 비밀번호는 묻지 않는다. 계정 파일을 쓸 수 있는 운영자가 로컬 권한을 가진다.
3. `remove`: 이름 검사 → 설정 읽기 → 계정 파일 읽기 → 이름이 없으면 `account_not_found` → 삭제 확인 → 저장 → 성공 문장.
4. `list`: 설정 읽기 → 계정 파일 읽기 → 이름순 출력.

저장하기 전에 실패하면(입력 취소·검증 실패·파일 오류) 계정 파일을 바꾸지 않는다. 성공 문장은 저장이 끝난 뒤에만 쓴다.

### 1.6 저장과 파일 권한

계정 파일의 변경은 읽고 고치고 교체하는 한 번의 작업이다. 모든 단계를 지킨다.

1. 계정 파일 옆에 잠금 파일 `<계정 파일 이름>.lock`을 독점으로 만든다. 이미 있으면 기다리지 않고 `accounts_file_locked`로 끝난다. 끝나면 지운다. 명령이 강제로 끝나면 잠금 파일이 남을 수 있다. 실행 중인 `admin` 명령이 없으면 운영자가 지운다. `accounts_file_locked` 메시지가 잠금 파일 경로와 이 조건을 알린다. 잠금 파일을 만들 수 없으면(디렉터리 없음·권한 없음) `accounts_file_write_failed`다.
2. 계정 파일을 읽고 1.3절 검사를 한다. 실패하면 `accounts_file_invalid` 등으로 끝나고 아무것도 쓰지 않는다.
3. 같은 디렉터리에 임시 파일을 새로 만든다. 만든 즉시 소유자만 읽고 쓰도록 권한을 제한한 뒤 내용을 쓴다.
4. 임시 파일 내용을 디스크에 반영한다. 다시 읽어 1.3절 검사를 통과하는지 확인한다.
5. 임시 파일로 대상 파일을 한 번에 교체한다. 같은 볼륨의 원자적 교체 OS 호출을 쓴다. 대상을 먼저 지우고 쓰지 않는다.
6. Unix에서는 디렉터리 내용도 디스크에 반영한다.
7. 잠금 파일을 지운다.

4단계까지 어느 단계가 실패해도 임시 파일을 지우고 대상 파일은 그대로다. 5단계가 실패해도 대상 파일은 원래 내용이다. 이때 종료 코드는 5, 코드는 `accounts_file_write_failed`다. 교체가 끝난 뒤 실패한 단계(6·7)는 경고 `accounts_file_cleanup_failed`를 쓰고 성공으로 끝난다.

교체가 실패한 뒤 잠금 파일을 지우지 못하면 원래 오류가 결과다. 종료 코드와 코드는 그대로다. 이때 경고 `accounts_file_cleanup_failed`를 함께 쓴다.

파일 권한(권장):

| OS | 권장 |
| --- | --- |
| Ubuntu 24.04 LTS | 계정 파일 권한 `0600`, 소유자는 VNC Relay를 실행하는 OS 계정. 상위 디렉터리를 다른 계정이 쓰지 못하게 한다. CLI는 새 파일을 `0600`으로 만든다. 읽을 때 그룹·기타 권한이 있으면 경고 `accounts_file_permissive`를 쓴다. 경고만 하고 계속한다. |
| Windows 11 | VNC Relay를 실행하는 OS 계정과 관리자만 읽고 쓰도록 운영자가 디렉터리의 접근 제어 목록을 제한한다. CLI는 접근 제어 목록을 바꾸지 않고 권한 경고도 쓰지 않는다. 새 파일은 디렉터리의 접근 제어 목록을 물려받는다. |

설정 파일의 `key_file`도 같은 원칙으로 권한을 제한하기를 권장한다. 계정 파일·개인키 파일은 버전 관리에 넣지 않는다.

### 1.7 VNC Relay 실행 중 계정 파일 변경

- `serve`는 시작 때 listener를 열기 전에 계정 파일을 한 번 읽는다. 읽은 계정 집합을 메모리에 둔다.
- VNC Relay는 계정 파일을 감시하지 않는다. 운영 스펙의 재로드 범위에 계정이 없다([운영 스펙 3.3절](../specs/operations.md#33-파일-변경-자동-감지와-부분-재로드)). 실행 중에 계정을 바꾸는 네트워크 API도 없다([운영 스펙 3.2절](../specs/operations.md#32-로컬-cli-계정-준비)).
- 따라서 계정 추가·삭제·비밀번호 변경은 VNC Relay를 정상 종료하고 `admin` 명령을 실행한 뒤 다시 시작해야 적용된다. 실행 중 `admin` 명령은 파일을 안전하게 교체하지만 실행 중인 VNC Relay에는 반영되지 않는다.
- 삭제한 계정으로 이미 발급된 관리 세션과 바꾸기 전 비밀번호로 만든 관리 세션은 VNC Relay를 재시작하기 전까지 유효하다. 재시작하면 모든 관리 세션이 무효가 된다([관리 스펙 3.0절](../specs/management.md#30-관리자-로그인과-세션)). 즉시 막으려면 VNC Relay를 재시작해야 한다.
- 계정 파일 변경은 설정 재로드 후보 비교에 영향을 주지 않는다. 계정 파일 경로(`admin.accounts_file`) 값의 변경만 재시작 필요 변경이다.

### 1.8 수동 시작과 종료

수동 시작·종료 방식이다.

| 항목 | 규칙 |
| --- | --- |
| 시작 | 터미널에서 `vnc-relay serve --config <path>`를 실행한다. 프로세스는 종료 때까지 돌아오지 않는다. 백그라운드 전환(daemon)과 PID 파일은 하지 않는다. `serve`는 OS 서비스로 등록하지 않는다. Windows 11의 서비스 실행은 1.9절을 따른다. |
| 시작 순서 | (1) 설정 읽기·검증과 로그 출력 열기, (2) 계정 파일 읽기·검증, (3) 파일 변경 감지 준비, (4) 리스너·TLS 준비. 다음 단계는 앞 단계가 성공해야 한다. 처음 실패한 단계에서 멈추고 확보한 자원을 회수한다. 1단계는 설정 검증이 끝난 뒤 `log.output`의 로그 파일을 연다. 열지 못하면 `log_file_unavailable`(종료 코드 3)로 멈춘다. 4단계는 먼저 비동기 런타임과 종료 신호 처리기를 준비하고, 시작 키(RelayIdKey·SessionIdKey)를 운영체제 난수원으로 생성한다. 둘 중 하나라도 준비하거나 생성하지 못하면 `runtime_unavailable`(종료 코드 1)로 멈춘다. 이어 인증서·개인키 파일 검사(`tls_file_invalid`, 종료 코드 3)와 접속 ticket 공개 키 파일 검사(`ticket_keys_invalid`, 종료 코드 3)를 리스너 바인드(`listener_bind_failed`, 종료 코드 4)보다 먼저 한다. 접속 ticket 공개 키 파일 검사는 [설정 파일 계약 1.11절](config-v4.md#111-접속-ticket-공개-키-파일-형식)을 따른다. 인증서·개인키·접속 ticket 공개 키 파일 오류가 있으면 종료 코드는 3이고, 그 오류가 없을 때의 바인드 실패만 4다. 모두 성공하면 준비됨이다([운영 스펙 2절](../specs/operations.md#2-상태와-검증-매개변수)). 각 단계의 실패는 stderr의 오류 줄과 함께 운영 로그의 `startup_failed`로도 기록한다([운영 정보 계약 1.5절](ops-info-v2.md#15-사건-목록)). |
| 종료 요청 | Ctrl+C와 SIGTERM을 정상 종료 요청으로 처리한다. Ubuntu는 SIGINT(Ctrl+C)와 SIGTERM이다. Windows 11은 Ctrl+C와 Ctrl+Break다. Windows에는 SIGTERM이 없다. Windows 콘솔 창 닫기는 종료 요청과 두 번째 종료 요청을 함께 받은 것으로 처리한다. G 없이 남은 세션을 즉시 강제 정리하고, OS가 창을 닫은 뒤 기본 5초 안에 프로세스를 끝내기 전에 종료 기록을 마친다([운영 스펙 3.4절](../specs/operations.md#34-정상-종료와-재시작)). |
| 종료 절차 | 정상 종료 요청을 받으면 [운영 스펙 3.4절](../specs/operations.md#34-정상-종료와-재시작)을 따른다. 유예 시간은 `timeouts.shutdown_grace_secs`다. 유예가 끝나 남은 세션을 강제 정리하는 경우도 정상 종료 요청에 따른 종료이며 종료 코드 0이다. 이때 세션의 종료 원인은 아직 정리를 시작하지 않은 세션에만 `server_shutdown`을 기록하고, 이미 정리를 시작한 세션은 최초 정리 시작 원인을 유지한다. |
| 실행 중 리스너 장애 | 복구 불가능 수락 오류는 `shutdown_started(trigger=fatal_error)`와 기존 G·정리 절차로 끝낸다. 종료 코드는 1이다. stderr에는 `error[listener_failed]`와 해당 `listen` 키를 쓴다. 바인드 실패(4)나 `startup_failed`가 아니다. [운영 정보 계약 1.12절](ops-info-v2.md#112-상태-리스너와-엔드포인트)을 따른다. |
| 두 번째 종료 요청 | 종료 유예 중 두 번째 종료 요청(Ctrl+C·SIGTERM 등)을 받으면 남은 유예를 건너뛰고 남은 세션을 즉시 강제 정리한다. 세션의 종료 원인은 아직 정리를 시작하지 않은 세션에만 `server_shutdown`을 기록하고, 이미 정리를 시작한 세션은 최초 정리 시작 원인을 유지한다. 정상 종료 요청에 따른 종료이므로 정리가 끝나면 종료 코드 0이다. 외부 동작은 [운영 스펙 3.4절](../specs/operations.md#34-정상-종료와-재시작)이 정한다. |
| 강제 종료 | SIGKILL, 작업 관리자의 프로세스 종료, 전원 장애는 정상 유예를 보장하지 않는다. 터미널에서 실행한 `serve`에서는 Windows 로그오프·시스템 종료도 강제 종료다. 이 신호는 서비스만 받고 대화형 콘솔 프로그램은 그 전에 OS가 끝낸다([Microsoft HandlerRoutine 문서](https://learn.microsoft.com/en-us/windows/console/handlerroutine)). Windows 서비스로 실행하면 시스템 종료 알림을 받는다(1.9절). |
| 두 번째 인스턴스 | 이미 사용 중인 리스너 주소로 시작하면 4단계에서 `listener_bind_failed`가 난다. 종료 코드 4다. 시작 중 확보한 자원을 회수하고 첫 번째 프로세스의 대기·활성 세션에 영향을 주지 않는다. 다른 주소를 쓰는 설정의 프로세스는 막지 않는다. 두 OS 모두에서 주소 공유를 허용하지 않는 방식으로 바인드해야 한다. 특히 Windows의 주소 재사용 동작은 관찰로 확인 필요다. |

두 번째 인스턴스 시작 실패의 출력 예(stderr). 종료 코드는 4다. `log.output = "stdout"`이면 stdout에는 운영 로그 줄(`server_starting`, `startup_failed`)만 있다. 로그 파일을 쓰면 stdout은 비어 있다.

```text
error[listener_bind_failed] key=relay.tcp_viewer.listen: 0.0.0.0:15901에 바인드할 수 없다. 이미 사용 중이다.
```

### 1.9 Windows 서비스 실행

Windows 11에서 `vnc-relay`를 Windows 서비스로 등록하고 실행하는 규칙이다. 외부 동작은 [운영 스펙 3.7절](../specs/operations.md#37-windows-서비스-실행)이 정한다. 제안 상태인 규칙은 각 행과 6절에 표시한다.

| 항목 | 규칙 |
| --- | --- |
| 서비스 이름 | `vnc-relay`로 고정한다. 한 PC에 서비스 하나만 둔다. 표시 이름은 `VNC Relay`다(제안). |
| 실행 계정 | 가상 계정 `NT SERVICE\vnc-relay`. |
| 시작 유형 | 자동(지연 시작). |
| 복구 동작 | 없음. 실패 뒤 다시 시작하지 않는다. |
| 등록 명령 | `<vnc-relay.exe 절대 경로> service run --config <설정 파일 절대 경로>`. 설치는 `--config`를 절대 경로로 바꿔 등록한다. 인수가 비어 있거나 공백·탭·줄 바꿈(LF)·수직 탭(VT)·큰따옴표를 포함할 때만 그 인수를 큰따옴표로 감싼다. 감싼 인수 안에서는 큰따옴표 앞의 역슬래시를 두 배로 쓰고 큰따옴표를 `\"`로 쓴다. 인수 끝의 역슬래시도 두 배로 쓴다. 따라서 공백 등이 없는 경로에는 따옴표가 없다. 트레이 앱은 따옴표가 있는 형식과 없는 형식 모두에서 `--config` 값을 읽는다. 경로 처리·인용 규칙과 트레이 앱의 경로 추출은 제안이다. |
| 접근 권한 | 기본 접근 권한은 그대로 두고, `--operator`로 지정한 사용자·그룹마다 시작·중지 권한을 더한다. 트레이 앱이 상태와 등록 명령을 읽도록 같은 사용자·그룹에 상태 조회·구성 조회 권한도 더한다(제안). Windows 11의 기본 서비스 보안 설명자와 대화형 사용자의 조회 권한은 [운영 스펙 3.7절](../specs/operations.md#37-windows-서비스-실행)을 따른다. 승격한 관리자는 기본 권한으로 시작·중지할 수 있다. UAC 때문에 승격하지 않은 관리자 터미널은 Administrators 그룹 권한을 쓰지 못한다. 그런 사용자가 승격 없이 시작·중지하려면 그 사용자나 그 사용자가 속한 일반 그룹을 `--operator`로 지정해야 한다. |
| 설치 순서 | (1) SCM을 서비스 만들기 권한으로 연다. 권한이 없으면 `service_access_denied`다. (2) 같은 이름의 서비스가 있으면 `service_exists`다. (3) `--operator` 이름을 Windows 계정으로 바꾼다. 찾지 못하면 `service_operator_unknown`이다. (4) `--config` 경로를 절대 경로로 바꾸고 파일을 검사한다. 검사는 1.8절 시작 순서의 1·2단계와 4단계의 인증서·개인키·접속 ticket 공개 키 파일 검사이며 오류 코드도 같다. 로그 파일은 열지 않는다. `log.output = "stdout"`이면 1단계의 설정 오류로 `service_log_stdout`을 함께 보고한다. (5) 서비스를 등록하고 지연 시작을 설정한다. (6) 서비스 운영자 권한을 더한다. (7) 성공 문장을 쓴다. 등록 뒤 설정 단계가 실패하면 만든 서비스를 지우고 `service_failed`를 보고한다. 지우기도 실패하면 같은 오류에 그 OS 오류 번호와 관리자 권한 터미널에서 `sc.exe delete vnc-relay`로 지우라는 안내를 더한다. 설치는 서비스를 시작하지 않는다. 검사 범위·되돌리기·시작하지 않음은 제안이다. |
| 해제 순서 | (1) SCM을 연다. (2) 서비스가 없으면 `service_not_found`, 지울 권한이 없으면 `service_access_denied`다. (3) 서비스가 중지됨이 아니면 `service_running`이다. (4) 서비스를 지우고 성공 문장을 쓴다. 다른 프로그램이 서비스 핸들을 열고 있으면 Windows는 그 핸들이 닫힌 뒤 등록을 지운다. 그 사이에 다시 설치하면 `service_failed`다. 설정·계정·로그 파일은 지우지 않는다. 중지됨만 지우는 규칙은 제안이다. |
| `service run` | SCM이 시작한 프로세스에서만 동작한다. SCM이 시작한 프로세스가 아니면(터미널에서 직접 실행) 리스너를 열지 않고 stderr에 `error[service_controller_unavailable]`을 쓰고 종료 코드 2로 끝난다. 그 밖의 서비스 디스패처 실패는 stdout·stderr를 쓰지 않고 종료 코드 1로 끝난다. SCM 아래에서는 stdout·stderr를 쓰지 않는다. 종료 요청은 SCM의 중지·시스템 종료 제어로만 받는다. 1.8절의 콘솔 종료 신호(Ctrl+C·Ctrl+Break·콘솔 창 닫기)는 종료 요청으로 쓰지 않는다(제안). 그 밖의 시작 순서는 1.8절과 같다. |
| 상태 보고 | 시작 순서 동안 시작 중, 준비됨에 들어간 뒤 실행 중, 종료 유예와 정리 동안 중지 중, 프로세스가 끝나기 직전 중지됨을 보고한다. 관리자 종료나 리스너 장애로 VNC Relay가 스스로 종료를 시작해도 중지 중을 보고한다. 일시 중지는 받지 않는다. 시작 중·중지 중에는 1초마다 진행 표시(checkpoint)를 올린다. 이 행은 제안이다. |
| 서비스 종료 코드 | 2.1절의 CLI 종료 코드가 0이면 오류 없음으로, 0이 아니면 그 값을 서비스 고유 종료 코드로 보고한다. `sc.exe query vnc-relay`의 `SERVICE_EXIT_CODE`에서 볼 수 있다(제안). |
| 중지 요청 | 정상 종료 요청이다. `shutdown_started(trigger=requested)`를 쓰고 `timeouts.shutdown_grace_secs`(G)를 적용한다. 중지 중에는 시스템 종료 제어만 받는다. 두 번째 중지 요청은 SCM이 오류 1061(`ERROR_SERVICE_CANNOT_ACCEPT_CTRL`)로 거절하므로 서비스에 전달되지 않는다. 따라서 서비스 중지에는 1.8절의 "두 번째 종료 요청"이 없다. 시스템 종료 알림이 없으면 유예는 활성 세션 종료나 G 경과로 끝난다. |
| 시스템 종료 알림 | 1.8절의 콘솔 창 닫기와 같다. G 없이 남은 세션을 즉시 강제 정리하고, OS가 프로세스를 끝내기 전에 종료 기록을 마친다. 사건 순서는 [운영 정보 계약 1.5절](ops-info-v2.md#15-사건-목록)의 순서 규칙을 따른다. 시간 한도는 [운영 스펙 OPS-TBD-014](../specs/operations.md#8-미결정-사항)다. 사용자 로그오프는 서비스를 멈추지 않는다(제안). |
| 로그 | `log.output`은 파일 경로여야 한다. `stdout`이면 `service_log_stdout`(종료 코드 3)으로 시작하지 않는다. 로그 파일을 열기 전의 오류는 서비스 종료 코드로만 남는다. |
| 출력 | `service install`은 성공하면 stdout에 `서비스 'vnc-relay'를 설치했다.`를 쓴다. `service uninstall`은 `서비스 'vnc-relay'를 제거했다.`를 쓴다(제안). 오류는 1.5절의 오류 줄 형식으로 stderr에 쓴다. |

## 2. 오류

### 2.1 종료 코드

| 코드 | 이름 | 의미 |
| --- | --- | --- |
| `0` | 성공 | 명령이 끝났다. `serve`는 정상 종료 요청의 정리가 끝났다(유예 만료·두 번째 종료 요청으로 강제 정리한 경우 포함). `--help`·`--version`·`admin list`(계정 0개 포함)도 해당한다. |
| `1` | 실행 중 오류 | 명령을 실행하는 중에 실패했다. 입력 취소, 비밀번호 검사 실패, 계정 중복·없음, 변경 감지 준비 불가, 비동기 런타임·종료 신호 처리기 준비 불가, VNC Relay가 계속 운영할 수 없는 실패, 정리 실패가 해당한다. Windows 서비스 명령의 권한 없음, 같은 이름 있음, 서비스 없음, 서비스 실행 중, 그 밖의 SCM 호출 실패도 해당한다(1.9절). |
| `2` | 사용법 오류 | 알 수 없는 하위 명령·옵션, `--config` 누락·중복, 인수 개수 오류, 계정 이름 규칙 위반, 터미널이 아닌 입력. Ubuntu의 `service` 하위 명령, SCM 밖에서 실행한 `service run`, 찾지 못한 `--operator` 이름도 해당한다(1.9절). 사용법은 `usage_error`일 때만 stderr에 쓴다. |
| `3` | 설정 오류 | 설정 파일의 읽기·구문·키·값 오류 전체, 인증서·개인키 파일 오류(경로·형식 오류, 인증서와 개인키가 맞지 않음), 접속 ticket 공개 키 파일 오류, 로그 파일을 열 수 없음, Windows 서비스의 `log.output = "stdout"`. 시작 실패 포함. 코드는 [설정 파일 계약 2.1절](config-v4.md#21-설정-오류와-준비-실패)의 `config_*`·`tls_file_invalid`·`ticket_keys_invalid`·`log_file_unavailable`과 이 문서의 `service_log_stdout`이다. |
| `4` | 리스너 준비 실패 | 리스너 바인드 실패(이미 사용 중인 주소 포함). |
| `5` | 계정 파일 오류 | 계정 파일을 읽을 수 없거나 형식·해시 하한이 맞지 않거나, 파일이 없거나(`serve`), 계정이 하나도 없거나, 잠금·저장에 실패했다. |

### 2.2 오류 코드

| 오류 코드 | 의미·형식 | 종료 코드 | 관련 스펙 시나리오 |
| --- | --- | --- | --- |
| `usage_error` | 사용법 오류(1.1절). | 2 | OPS-030 |
| `account_name_invalid` | 계정 이름이 1.2절 규칙을 어겼다. | 2 | OPS-030 |
| `not_interactive` | 표준 입력이 터미널이 아니라 숨김 입력·확인 입력을 받을 수 없다. | 2 | OPS-029 |
| `account_exists` | `add`: 같은 이름이 이미 있다. | 1 | OPS-029 |
| `account_not_found` | `passwd`·`remove`: 이름이 없다. | 1 | OPS-029 |
| `password_invalid` | 비밀번호가 1.2절 규칙을 어겼다. | 1 | OPS-030 |
| `password_mismatch` | 두 번 입력한 비밀번호가 다르다. | 1 | OPS-030 |
| `input_canceled` | 입력 취소(Ctrl+C·EOF)·삭제 확인 거절. 계정 파일은 그대로다. | 1 | OPS-030 |
| `watch_unavailable` | `serve`: 파일 변경 감지를 준비할 수 없다. 묵시적으로 끄고 시작하지 않는다. 로그 디렉터리 알림 등록만 실패한 경우는 해당하지 않는다. | 1 | OPS-028 |
| `runtime_unavailable` | `serve`: 비동기 런타임이나 종료 신호 처리기를 준비할 수 없거나, 운영체제 난수원으로 시작 키(RelayIdKey·SessionIdKey)를 만들 수 없다. `admin`: 입력 취소(Ctrl+C) 감지기를 준비할 수 없거나, 운영체제 난수원·해시 계산 메모리를 쓸 수 없다. 비밀번호·확인 입력을 읽는 스레드를 만들 수 없거나 그 스레드가 결과 없이 끝난 경우도 이 코드다. Windows에서 숨김 입력 전에 콘솔 입력 모드를 읽지 못하거나 입력 뒤에 되돌리지 못한 경우도 이 코드다(제안, 6절). 이때 계정 파일은 바뀌지 않는다. 운영체제 자원(스레드·이벤트 대기 핸들) 부족 같은 실행 환경 문제다. 키는 없다. | 1 | 없음 |
| `accounts_file_missing` | `serve`: 계정 파일이 없다. | 5 | OPS-001 |
| `accounts_file_unreadable` | 계정 파일이 있으나 읽을 수 없다(권한·입출력 오류). | 5 | OPS-030 |
| `accounts_file_invalid` | 계정 파일 형식 오류(1.3절)와 해시 문자열 형식 오류(1.4절). | 5 | OPS-030 |
| `accounts_hash_below_minimum` | `serve`: 저장된 해시의 `m`·`t`·`p` 중 하나가 승인된 하한 미만이다. `admin` 명령은 이 해시를 받는다(1.4절). | 5 | OPS-029 |
| `accounts_none` | `serve`: 읽은 계정이 하나도 없다. 시작 실패다. `admin add`로 준비한 뒤 다시 시작한다. | 5 | OPS-001 |
| `accounts_file_locked` | 다른 `admin` 명령이 계정 파일을 고치는 중이다(1.6절). | 5 | OPS-030 |
| `accounts_file_write_failed` | 잠금 파일 만들기, 임시 파일 쓰기·검증, 교체에 실패했다. 기존 계정 파일은 그대로다. | 5 | OPS-030 |
| `listener_bind_failed` | 리스너 주소에 바인드하지 못했다. 이미 사용 중인 경우를 포함한다. `key`는 해당 `listen` 키다. | 4 | OPS-002, OPS-039 |
| `listener_failed` | `serve`: 실행 중 필수 리스너의 복구 불가능 수락 오류. `key`는 해당 `listen` 키다. 원시 OS 코드와 리스너 이름만 진단에 넣는다. | 1 | OPS-046 |
| `tls_file_invalid` | 인증서·개인키 경로·형식 오류. 의미는 [설정 파일 계약 2.1절](config-v4.md#21-설정-오류와-준비-실패)이 정한다. 시작 때 4단계에서 보고하지만 종료 코드는 설정 오류와 같다. | 3 | OPS-002 |
| `ticket_keys_invalid` | 접속 ticket 공개 키 파일 오류. 의미는 [설정 파일 계약 2.1절](config-v4.md#21-설정-오류와-준비-실패)이 정한다. 시작 때 4단계에서 보고하지만 종료 코드는 설정 오류와 같다. | 3 | OPS-070 |
| `log_file_unavailable` | `serve`: `log.output`의 로그 파일을 열 수 없다. 의미는 [설정 파일 계약 2.1절](config-v4.md#21-설정-오류와-준비-실패)이 정한다. `key`는 `log.output`이다. | 3 | 없음 |
| `config_*` | 설정 오류. 이름은 [설정 파일 계약](config-v4.md#21-설정-오류와-준비-실패)을 따른다. | 3 | OPS-001 |
| `service_access_denied` | `service install`·`service uninstall`: SCM이나 서비스에 필요한 권한이 없다. 관리자 권한 터미널이 아니면 이 코드다. | 1 | OPS-075, OPS-080 |
| `service_exists` | `service install`: 같은 이름의 서비스가 이미 있다. | 1 | OPS-075 |
| `service_not_found` | `service uninstall`: 서비스가 없다. | 1 | OPS-080 |
| `service_running` | `service uninstall`: 서비스가 중지됨이 아니다. | 1 | OPS-080 |
| `service_operator_unknown` | `service install`: `--operator` 이름을 Windows 사용자나 그룹으로 찾지 못했다. 메시지에 그 이름을 넣는다. | 2 | OPS-075 |
| `service_log_stdout` | `service install`·`service run`: `log.output`이 `stdout`이다. 서비스 실행에는 로그 파일이 필요하다. `key`는 `log.output`이다. | 3 | OPS-075, OPS-077 |
| `service_controller_unavailable` | `service run`: SCM이 시작한 프로세스가 아니다. 리스너를 열지 않는다. | 2 | OPS-081 |
| `service_failed` | 위 코드에 해당하지 않는 SCM 호출 실패. 원시 OS 오류 번호를 메시지에 넣는다. 설치의 등록 뒤 설정 단계에서 실패하면 만든 등록을 지운다. 지우기도 실패하면 그 오류 번호와 `sc.exe delete vnc-relay` 안내를 더한다. | 1 | OPS-075 |

경고(종료 코드에 영향 없음): `accounts_file_permissive`, `last_account_removed`, `accounts_file_cleanup_failed`(`admin`: 계정 파일을 교체한 뒤 디렉터리 반영이나 잠금 파일 삭제에 실패했다. 교체가 실패한 뒤 잠금 파일 삭제에 실패해도 오류와 함께 나온다. 1.6절), `log_write_failed`(`serve`: 운영 로그 줄을 쓰지 못했다. 처음 한 번만 쓴다. `key`는 `log.output`이다. [운영 정보 계약 1.1절](ops-info-v2.md#11-로그-일반-규칙)). 설정 경고는 [설정 파일 계약 2.2절](config-v4.md#22-경고)을 따른다.

## 3. 호환성 규칙

- 데이터를 사용하는 쪽은 알 수 없는 하위 명령·옵션을 `usage_error`로 거절해야 한다. `serve`는 계정 파일의 알 수 없는 키·알 수 없는 `version`·허용하지 않는 해시 알고리즘을 `accounts_file_invalid`로 거절해야 한다. 스크립트는 종료 코드와 `error[<code>]`의 `code`로 판단하고 `message` 문구에 의존하지 않아야 한다.
- 호환 변경(minor 올림): 새 하위 명령, 새 선택 옵션, 새 오류·경고 코드 추가, 메시지 문구 변경. 새 오류 코드는 기존 종료 코드 안에서만 쓴다.
- 호환성을 깨는 변경(새 major 버전): 하위 명령·옵션 이름 변경이나 삭제, 종료 코드 숫자·의미 변경, `admin list` 출력 형식 변경, 계정 파일 `version`·필드·해시 형식 변경, 입력 방식(숨김 입력) 완화. 새 major는 `vnc-relay-cli` 2.0.0으로 올리고 마이그레이션(v1 계정 파일을 v2로 바꾸는 방법)과 롤백(v2 파일을 v1로 되돌리는 방법) 계획을 함께 작성한다. 지금은 v1만 있어 계획이 없다.
- 해시 알고리즘·매개변수 하한을 올리는 일은 새 major가 아니라 설정·계정 파일의 값 변경이다. 하한을 올리면 기존 해시가 거절되므로 `admin passwd`로 새 해시를 만들어야 한다는 안내를 함께 낸다.

v1의 버전별 차이는 다음과 같다. 모두 위 규칙의 호환 변경이며 계정 파일은 `version = 1` 그대로다.

| 버전 | 더한 것 | 같은 기능으로 바뀐 다른 계약·결정 |
| --- | --- | --- |
| 1.1.0 | 오류 코드 `runtime_unavailable` | 없음 |
| 1.2.0 | `log_file_unavailable`(종료 코드 3), 경고 `log_write_failed` | 없음 |
| 1.3.0 | 경고 `accounts_file_cleanup_failed`, `admin`에도 `runtime_unavailable` 적용 | 없음 |
| 1.4.0 | Windows 콘솔 입력 모드 저장·복원과 입력 끝 키, 교체 실패 뒤 잠금 파일 삭제 실패 경고 명시 | 없음 |
| 1.5.0 | 시작 키(RelayIdKey·SessionIdKey) 생성 실패에 `runtime_unavailable`(종료 코드 1) 적용 | 없음 |
| 1.6.0 | Windows 콘솔 창 닫기의 즉시 강제 정리와 로그오프·시스템 종료의 강제 종료 명시 | 없음 |
| 1.7.0 | `ticket_keys_invalid`(종료 코드 3) | 접속 ticket([ADR-0009](../decisions/ADR-0009-optional-relay-access-ticket.md)): 설정 4.1.0, WebSocket 중계 2.1.0, 운영 정보 2.1.0, 관리 API 1.1.0 |
| 1.8.0 | Windows 전용 `service install`·`service uninstall`·`service run`, `--operator`, 서비스 오류 코드 8개(1.9절) | Windows 서비스와 트레이 앱([ADR-0010](../decisions/ADR-0010-windows-service-and-tray.md)): 새 사건·필드·값이 없어 운영 정보는 2.1.0을 그대로 쓴다. 서비스 실행에서는 설정의 `log.output`이 파일 경로여야 한다(1.9절) |

## 4. 버전과 지원 단계

| 상태 | 조건 | 지원 종료·대체 |
| --- | --- | --- |
| Draft | 채택 전 상태. | 해당 없음 |
| Active | 현재 1.8.0. 자동 시험 결과는 5절의 방법으로 확인한다. Windows 서비스의 수동 확인 범위는 [Windows 서비스 시험](../how-to/set-up-and-verify.md#windows-서비스-시험)을 따른다. | v2가 Active가 된 뒤 Deprecated로 바꾼다. |
| Deprecated | 대체 계약이 Active이다. | 지원 종료 날짜는 대체 계약에서 정한다. |
| Retired | 지원 종료. | 새 구현의 근거로 쓰지 않는다. |

## 5. 예제와 계약 테스트

예제에 비밀번호·해시 값은 없다. 해시 칸은 자리표시자다. 경로·이름은 임의 값이다.

계정 추가(stderr에 프롬프트와 안내, stdout에 성공 문장). 입력한 글자는 화면에 보이지 않는다.

```text
$ vnc-relay admin add alice --config ./relay.toml
비밀번호:
비밀번호 확인:
계정 'alice'을(를) 추가했다.
notice: 실행 중인 VNC Relay에는 반영되지 않는다. VNC Relay를 정상 종료하고 다시 시작해야 한다.
```

```text
$ vnc-relay admin list --config ./relay.toml
alice
```

계정 파일(자리표시자 해시):

```toml
version = 1

[[account]]
name = "alice"
password_hash = "$argon2id$v=19$m=19456,t=2,p=1$<솔트 Base64>$<해시 Base64>"
```

실패 예(stderr, 종료 코드 2):

```text
error[account_name_invalid]: 계정 이름은 소문자 영문·숫자·점·밑줄·하이픈 1~32자여야 한다.
```

계약 시험은 `src/cli.rs`, `tests/cli.rs`·`tests/serve.rs`·`tests/admin.rs`, `crates/adapters/tests/accounts_contract.rs`, `crates/domain/src/account.rs`, `crates/app/src/accounts.rs`, `crates/adapters/src/accounts_file/hasher.rs`에 있다. 현재 자동 시험 결과는 `cargo xtask scenarios`가 만드는 `scenario-report.md`와 CI에서 확인한다. 실행 방법과 판정 기준은 [테스트 규칙](../conventions/testing.md)을 따른다.

지원 조합별 근거는 다음과 같다. 명령행 출력·계정 파일의 Producer와 Consumer는 같은 실행파일이므로 조합은 OS와 같은 릴리스의 하위 명령 사이에서 정한다. 계정 파일은 `version = 1`만 있어 버전 사이 조합은 해당 없음이다.

| 지원 조합 | 주체·테스트 위치 | 확인할 계약 규칙 | 검증 근거 |
| --- | --- | --- | --- |
| `vnc-relay` 1.8.0 ↔ 운영자·스크립트, Windows 11 x64·Ubuntu 24.04 LTS x64 | Producer: `src/cli.rs`, `tests/cli.rs`, `tests/admin.rs`, `tests/serve.rs`. OS 전용 시험은 아래 표에 `(Ubuntu)`·`(Windows)`로 표시한다 | 1.1·1.5·1.8절, 2절 | 각 OS에서 만든 시나리오 보고서와 CI. OS 전용 시험은 다른 OS의 결과로 대신하지 않는다 |
| 같은 릴리스의 `admin`(Producer) ↔ `serve`(Consumer)의 계정 파일 v1 | `crates/adapters/tests/accounts_contract.rs`, `tests/admin.rs`, `tests/serve.rs`, `tests/management_session.rs` | 1.2~1.4·1.6·1.7절 | 시나리오 보고서와 CI |
| Windows 콘솔(코드 페이지 949)의 숨김 입력·취소 | `tests/windows_console.rs`(ConPTY) | 1.5절 | 자동 시험은 시나리오 보고서. 한글 입력 바이트와 입력 모드 복원은 아래 수동 기록이다 |
| `service` 하위 명령 ↔ Windows SCM·트레이 앱, Windows 11 x64만 | `tests/windows_service.rs`. 실제 서비스를 등록하는 관리자 권한 시험 4개는 `#[ignore]`라 기본 보고서에서 `미실행`이다 | 1.9절, 2절 | 절차는 [Windows 서비스 시험](../how-to/set-up-and-verify.md#windows-서비스-시험), 관리자 시험·일반 터미널·트레이의 결과와 미실행 분기(로그오프·재시작, 실제 표준 사용자 등)는 [개발 환경·검증 how-to 4절](../how-to/set-up-and-verify.md#4-검증)에 있다. 미실행 분기 때문에 해당 수용 기준은 부분 충족이다 |
| release 묶음의 계정 준비·시작·종료, 두 OS([OPS-031](../specs/operations.md#7-수용-테스트)) | `tests/distribution.rs`, `tests/windows_console.rs`(debug 실행파일의 부분 증거) | 1.1·1.5·1.8절 | 아래 수동 기록과 [수동 운영 안내 4절](../how-to/operate-relay.md#4-검증) |

| 주체·테스트 위치 | 확인할 계약 규칙 |
| --- | --- |
| Producer·`tests/admin.rs` OPS-029 테스트 `list_prints_account_names_in_name_order`·`list_without_an_account_file_prints_a_notice_and_exits_0`·`list_accepts_a_hash_below_the_serve_minimum`·`list_warns_when_others_can_read_the_account_file`(Ubuntu)·`remove_with_yes_deletes_one_account_and_keeps_the_others`·`removing_the_last_account_warns_and_list_shows_none`·`account_commands_without_a_terminal_exit_2_without_usage_text`·`existing_and_unknown_names_fail_before_any_password_prompt`·`tables_other_than_admin_are_not_checked`·`add_saves_two_accounts_with_argon2id_hashes_from_hidden_input`(Ubuntu)·`passwd_replaces_only_the_named_hash`(Ubuntu) | 계정 두 개 이상 준비, 숨김 입력, 솔트 포함 Argon2id 해시(1.4절), 하한 이상, 모든 계정이 같은 권한. [OPS-029](../specs/operations.md#7-수용-테스트) |
| Producer·`tests/admin.rs` OPS-030 테스트 `config_problems_exit_3_with_their_codes`·`broken_account_files_exit_5_and_are_not_changed`·`an_account_path_that_is_a_directory_exits_5`·`a_lock_file_stops_account_changes_and_is_left_in_place`·`a_failed_save_exits_5_and_keeps_the_account_file`·`rejected_password_entries_exit_1_and_keep_the_account_file`(Ubuntu)·`ctrl_c_at_the_password_prompt_cancels_and_restores_the_terminal`(Ubuntu)·`remove_confirmation_accepts_only_yes_and_ctrl_c_cancels`(Ubuntu)·`every_failed_preparation_keeps_the_account_file_and_prints_no_secret`(Ubuntu, PTY), `tests/windows_console.rs`의 같은 이름 시험(Windows, ConPTY) | 입력 취소·검증 실패·저장 실패에서 기존 계정 파일 유지, 출력·로그에 비밀 없음(1.5·1.6절). [OPS-030](../specs/operations.md#7-수용-테스트) |
| Producer·`src/cli.rs` 단위 테스트, `tests/cli.rs` | `serve --config`(`=` 형식 포함)·`--help`·`--version` 파싱, `--config` 누락·중복·빈 값, 알 수 없는 하위 명령·옵션의 `usage_error`와 종료 코드 2, 사용법을 stderr에 씀, 도움말·버전은 stdout과 종료 코드 0, 진단 줄의 ` key=` 생략(1.1·1.5·2.1절) |
| Producer·`src/cli.rs` 단위 테스트 `parses_admin_subcommands_with_their_own_options`, `crates/domain/src/account.rs` 단위 테스트 `accepts_names_inside_the_rule_only`·`accepts_passwords_inside_the_rule_and_names_the_broken_part`, `tests/admin.rs` `invalid_account_names_exit_2_and_create_no_file`·`account_commands_without_a_terminal_exit_2_without_usage_text`, `tests/cli.rs` `usage_errors_exit_with_code_2_and_usage_on_stderr` | `admin` 하위 명령·옵션 파싱, 비밀번호 규칙, `account_name_invalid`(1.1·1.2·2절). 사용법은 `usage_error`일 때만 stderr에 쓴다. `not_interactive`와 `account_name_invalid`는 종료 코드 2이지만 사용법을 쓰지 않는다(2.1절). [OPS-030](../specs/operations.md#7-수용-테스트) |
| Producer·`crates/adapters/tests/accounts_contract.rs` 쓰기 테스트 `creates_a_missing_file_in_name_order_and_leaves_no_lock_or_temporary_file`·`keeps_the_file_when_the_change_fails_the_lock_exists_or_writing_fails`·`a_failed_change_returns_its_error_and_warns_when_the_lock_cannot_be_removed`·`fails_to_write_when_the_directory_does_not_exist`·`admin_reads_hashes_below_the_minimum`·`admin_refuses_an_above_maximum_parameter_even_with_a_below_minimum_one`, `crates/adapters/src/accounts_file/hasher.rs` 단위 테스트 `makes_salted_argon2id_hashes_that_verify_the_password`, `crates/app/src/accounts.rs` 단위 테스트 `adds_an_account_after_two_matching_entries_and_creates_a_missing_file`·`checks_the_name_before_asking_and_again_under_the_lock`·`stops_before_saving_on_invalid_mismatched_or_canceled_input`·`changes_only_the_hash_of_the_named_account`·`removes_only_after_y_or_yes_and_warns_when_none_is_left`·`passes_on_cleanup_warnings_after_saving`·`lists_names_in_name_order_and_tells_a_missing_file` | 저장 순서(1.6절): 잠금 파일 독점 생성, 다시 읽기, 임시 파일 쓰기와 교체, 잠금 파일 삭제. 잠금 파일이 있으면 `accounts_file_locked`다. 저장 실패 때 대상 파일과 다른 임시 파일은 그대로다. 디렉터리가 없으면 `accounts_file_write_failed`다. 교체가 실패한 뒤 잠금 파일 삭제도 실패하면 원래 오류와 경고 `accounts_file_cleanup_failed`를 함께 낸다(1.6절). 이름순 쓰기(1.3절). 솔트 포함 Argon2id 해시(1.4절). 명령별 순서(1.5절): 이름 검사 뒤 입력, 취소·검증 실패 때 저장하지 않음, 정리 경고 뒤 성공. |
| Consumer·계정 파일 읽기 계약 테스트 7건(Ubuntu. Windows에서는 Unix 권한 테스트 1건을 뺀 6건), `crates/domain/src/account.rs` 단위 테스트(`checks_parameters_against_approved_ranges` 포함) | 계정 파일 형식(1.3절): `version`, 알 수 없는 키, 자료형, 이름 규칙(1.2절), 중복 이름, 파일 안 경로의 `key`. 해시 문자열 형식(1.4절)과 하한 미만·상한 초과 구분. 구문·UTF-8 오류, 파일 없음·읽기 불가. 메시지에 해시가 없음. Ubuntu 권한 경고(1.6절) |
| Consumer·`tests/serve.rs` `refuses_to_start_without_a_usable_account_with_exit_code_5` | 계정 없음·계정 파일 없음·형식 오류·해시 하한 미만은 시작 실패(종료 코드 5), 리스너를 열기 전에 멈춤, 출력에 해시 없음. [OPS-001](../specs/operations.md#7-수용-테스트), [OPS-029](../specs/operations.md#7-수용-테스트)의 하한 부분 |
| Consumer·`tests/management_session.rs` `cli_prepared_admins_have_hidden_salted_credentials_and_equal_relay_rights`(Linux, PTY), `tests/windows_console.rs`의 같은 이름 시험(Windows, ConPTY) | `admin add`로 계정 두 개를 준비할 때 비밀번호를 화면에 보이지 않음, 계정 파일에 평문 비밀번호 없음, 계정마다 다른 솔트의 Argon2id 해시(`m=19456,t=2,p=1`), 두 계정 모두 로그인·조회·중계 세션 종료 가능, 다른 계정의 비밀번호는 `login_failed`(1.2~1.4절). Linux는 파일 권한 `0600`과 디렉터리의 다른 사용자 권한 없음도 확인한다. Windows 계정 파일 ACL은 1.6절에 따라 운영자 책임이다. [OPS-029](../specs/operations.md#7-수용-테스트) |
| Consumer·`tests/serve.rs` `second_instance_fails_with_exit_code_4_and_leaves_the_first_running`, `fails_before_ready_and_frees_every_port_when_a_port_is_taken_or_tls_fails` | 두 번째 인스턴스 시작 실패(종료 코드 4)와 리스너마다 `listener_bind_failed`, 앞서 바인드한 리스너 회수, 첫 인스턴스의 리스너 유지(1.8절). 내장 TLS 준비 실패는 리스너를 바인드하기 전에 종료 코드 3으로 멈춘다. [OPS-039](../specs/operations.md#7-수용-테스트), [OPS-002](../specs/operations.md#7-수용-테스트) |
| Consumer·`tests/relay_entry_scenarios.rs` `second_instance_releases_resources_without_disturbing_waiting_or_active_sessions` | 두 번째 인스턴스 시작 때 첫 인스턴스의 대기·활성 세션 유지(1.8절). [OPS-039](../specs/operations.md#7-수용-테스트) |
| Consumer·`tests/serve.rs` `stops_with_exit_code_0_on_interrupt_and_terminate`, `second_instance_fails_with_exit_code_4_and_leaves_the_first_running` | Ctrl+C(SIGINT)·SIGTERM을 받으면 리스너를 닫고 종료 코드 0(1.8절). 세션이 없는 경우만 확인한다. |
| Consumer·`src/serve/listener_tests.rs` `listener_failures_retry_then_drive_fatal_grace_cleanup_and_preserve_requested_races` | 실행 중 리스너 장애가 먼저이면 G·정리 뒤 1, 정상 요청이 먼저이면 기존 0과 유예 보존(1.8·2.1절). 실제 TCP·상태 HTTP와 `serve` 감독 함수를 쓴다. [OPS-046](../specs/operations.md#7-수용-테스트). |
| Consumer·`tests/serve.rs` `fails_with_exit_code_3_when_the_log_file_cannot_be_opened`, `warns_once_when_log_writes_fail_and_keeps_running`, `writes_the_log_to_the_configured_file_from_start_to_stop` | 시작 순서 1단계의 로그 출력 열기: 열 수 없으면 `error[log_file_unavailable] key=log.output`과 종료 코드 3, 실패 줄은 stdout에 쓴다. `log.output`이 파일이면 stdout은 비어 있다. 로그 쓰기 실패는 `warning[log_write_failed]`를 한 번만 쓰고 계속 실행한다(1.5·1.8·2절). |
| Consumer·`tests/unix_shutdown.rs`와 `tests/windows_console.rs`의 `stop_unfinished_work`·`active_session_finishes_in_grace`·`grace_expiry_cleans_session`·`restart_has_fresh_state`·`second_request_forces_cleanup`. Windows는 `ctrl_c_stops_gracefully_with_exit_code_zero`·`ctrl_break_stops_gracefully_with_exit_code_zero`·`console_close_forces_cleanup`도 확인한다. | 유예 안 자발 종료·유예 만료, 유예 중 두 번째 종료 요청의 즉시 강제 정리, Windows의 Ctrl+C·Ctrl+Break, Windows 콘솔 창 닫기의 즉시 강제 정리(1.8절). [OPS-007](../specs/operations.md#7-수용-테스트)~[OPS-010](../specs/operations.md#7-수용-테스트), [OPS-042](../specs/operations.md#7-수용-테스트), [OPS-044](../specs/operations.md#7-수용-테스트). [OPS-019](../specs/operations.md#7-수용-테스트)는 두 OS의 종료 부분만 이 행에 해당한다. |
| Consumer·`tests/reload.rs` `restart_only_change_applies_at_the_next_start`(계정 파일 경로 변경), `tests/management_session.rs` `account_file_content_changes_apply_only_after_restart`(같은 경로의 내용 변경) | 실행 중 계정 파일 변경이 VNC Relay에 반영되지 않고 재시작 뒤 반영(1.7절). [OPS-003](../specs/operations.md#7-수용-테스트), [OPS-029](../specs/operations.md#7-수용-테스트) |
| Producer·`tests/distribution.rs` `repository_example_loads_without_secrets`, `example_cli_account_relay_reload_and_graceful_stop`(Linux), `tests/windows_console.rs`의 같은 실행파일 시험(Windows), [수동 운영 안내](../how-to/operate-relay.md) 두 OS 실행 기록 | 배포 예시에 실제 비밀값·기본 비밀번호가 없다. 실제 터미널의 숨김 입력으로 `admin add`를 실행한 뒤 예시 복사본으로 시작·중계·재로드·정상 종료한다. 자동 시험은 debug 실행파일의 부분 증거다. release 묶음과 안내 전체는 두 OS 수동 기록으로 판정한다. [OPS-031](../specs/operations.md#7-수용-테스트) |
| Consumer / 접속 ticket 시작 실패 계약 시험 | 접속 ticket 공개 키 파일 오류를 리스너 바인드 전에 `ticket_keys_invalid`와 종료 코드 3으로 보고한다(1.8·2.1·2.2절). 파일 내용은 진단에 넣지 않는다. [OPS-070](../specs/operations.md#7-수용-테스트) |
| Producer·Consumer / Windows 서비스 계약 시험 | `service install`·`service uninstall`·`service run`의 순서·권한·오류 코드·종료 코드, 서비스 상태 보고와 서비스 종료 코드, 중지 요청과 시스템 종료 알림(1.9·2.1·2.2절). [OPS-074](../specs/operations.md#7-수용-테스트)~[OPS-081](../specs/operations.md#7-수용-테스트) |

### 계약 테스트 실행 기록

수동 관찰과 운영 절차의 증거만 보관한다. 자동 시험 결과는 위 보고서에서 확인한다. 두 OS release 묶음의 계정 준비·관리 로그인·로그 회전과 Ubuntu 시작·중계·재로드 결과는 [수동 운영 안내 4절](../how-to/operate-relay.md#4-검증)에 있다. 아래에는 그 기록에 없는 관찰만 둔다.

| 날짜 | 대상 | 환경 | 방법 | 실제 결과 |
| --- | --- | --- | --- | --- |
| 실행일 미기록 | `ed68104` 기반 관리자 CLI 작업 트리 | Windows 11 Pro 10.0.26200 x64, 콘솔 코드 페이지 949 | 새 콘솔에서 `WriteConsoleInputW`로 한글 비밀번호 입력. argon2-cffi로 UTF-8·cp949·UTF-16LE 바이트 대조 | UTF-8 바이트 검증만 통과했다. cp949·UTF-16LE 검증은 실패했다. 한글 오류 줄은 콘솔에서 바르게 보였다. |
| 2026-10-21 | `f21a6bc`와 같은 콘솔 코드를 쓰는 `ec2e6e6` 실행파일 | Windows 11 Pro 10.0.26200 x64, 코드 페이지 949, cmd·PowerShell | `CREATE_NEW_CONSOLE`, `AttachConsole`, `WriteConsoleInputW`, `GenerateConsoleCtrlEvent`로 입력. 실행 전후 `GetConsoleMode(CONIN$)`와 계정 파일 SHA-256 측정 | 취소 18회(Ctrl+C 16회·빈 입력 Ctrl+D 2회)는 `input_canceled`, 종료 코드 1, 계정 파일 불변, 0.56~0.62초였다. 정상 입력 1회는 종료 코드 0이었다. 19회 모두 입력 모드가 시작 값(cmd `0x1E7`, PowerShell `0x1E4`)으로 돌아왔다. |
| 실행일 미기록 | `1aed781` 기반 관리자 CLI 작업 트리 | Windows 11 Pro 10.0.26200 x64, `target\debug\vnc-relay.exe` | 새 cmd 콘솔에서 `WriteConsoleInputW`로 Ctrl+Z·Ctrl+D 뒤 Enter 입력 | 숨김 입력의 Ctrl+Z는 2회 모두 `password_invalid`(1), Ctrl+D는 2회 모두 `input_canceled`(1)였다. 삭제 확인의 Ctrl+Z는 3회 모두 `input_canceled`(1)였다. 계정 파일은 모두 불변이었다. |
| 2026-11-05 | 커밋 `1c7c7a9`의 release 묶음(`vnc-relay 0.1.0`, SHA-256 `120f319ae67bc1907a3f1e7fcfdb7d5f425e84778a554e8747c8dfbf3e667278`). 묶음: 실행파일, `relay.toml`(예시 그대로), `docs/how-to/operate-relay.md`, `THIRD-PARTY-NOTICES.txt`. `LICENSE` 없음 | Windows 11 Pro 10.0.26200 x64, Rust 1.99.1(`x86_64-pc-windows-msvc`) | [운영 안내](../how-to/operate-relay.md) 3.1~3.8절. 숨김 입력은 도구의 의사 터미널로 입력했다. Ctrl+C는 도우미 프로세스가 VNC Relay 콘솔에 붙어 `GenerateConsoleCtrlEvent(CTRL_C_EVENT)`로 보냈다 | 통과. 계정 준비·로그인·로그 회전은 운영 안내 4절과 같다. 그 밖에: `cargo xtask notices --check` 통과. `/livez` 200 `{"status":"alive"}`, `/readyz` 200 `{"status":"ready"}`. `check-relay.py`: `Mode II: both directions passed`. `relay.tcp_viewer.allow` 저장 뒤 0.6초 안에 `reload_change_detected`(`os_notify`)→`reload_applied`(`relay.tcp_viewer.allow`), 중계 재확인 통과. Ctrl+C: `shutdown_started`(`trigger=requested`, `grace_secs=30`, `active_sessions=0`)→`server_stopped`, 종료 코드 0. 종료 코드는 독립 콘솔에서 읽었다. 도구의 의사 터미널 안에서는 래퍼가 512를 보고해 VNC Relay의 값으로 쓰지 않았다 |
| 2026-11-05 | 같은 커밋의 release 묶음(SHA-256 `dc7da5485cbf722381aaa8932051c34bb0cc58b475999e313107904c21749c40`). 묶음 디렉터리 `~/bundle-wsl`은 `0700` | Ubuntu 24.04.4 LTS x86_64(WSL2), Rust 1.99.1 | 위와 같은 절차. 브라우저 로그인은 Windows 브라우저가 WSL localhost 전달로 접속했다 | 통과. 고지 검사 통과. 계정 준비·로그인·로그 회전·중계·재로드·SIGINT 종료(종료 코드 0)는 운영 안내 4절과 같다. `/proc/<pid>/status`의 `SigCgt`가 SIGINT·SIGTERM을 잡았다(debug 실행파일도 같음). 원인 미확인 관찰: 첫 종료 시도에서 `$!`가 subshell PID여서 SIGINT는 subshell이 무시하고 SIGTERM은 subshell만 끝냈다(`143`). 이때 VNC Relay 종료 기록은 없었는데 그 뒤 남은 VNC Relay 프로세스도 없었다. VNC Relay가 끝난 원인은 확인하지 못했다 |

## 6. 초안을 확정하기 전에 해결할 사항

- Windows에서 다른 프로그램이 주소 공유 옵션으로 같은 주소를 쓰는 경우의 바인드 동작은 관찰이 필요하다. 소유자는 프로젝트 관리자다.
- Windows 콘솔 입력 모드를 읽거나 되돌리지 못할 때 `runtime_unavailable`(종료 코드 1)을 쓰는 규칙은 제안이다. 계정 파일은 바꾸지 않는다. 채택 여부는 프로젝트 소유자가 정한다.
- Windows 서비스의 다음 규칙은 제안이다: `service run` 이름, 오류 코드 8개와 종료 코드 배정, 표시 이름 `VNC Relay`, 성공 문장, 등록 명령의 경로 처리·인용, 트레이 앱의 설정 경로 추출, 운영자 상태·구성 조회 권한, 설치 검사 범위·되돌리기·설치 후 미시작, 중지됨만 해제, 콘솔 종료 신호 미사용, 상태 보고·1초 진행 표시, 서비스 종료 코드 보고, 로그오프 중 서비스 유지. 채택 여부는 프로젝트 소유자가 정한다.
- 시스템 종료 시간 한도는 [운영 스펙 OPS-TBD-014](../specs/operations.md#8-미결정-사항)를 따른다. 소유자는 프로젝트 소유자다.

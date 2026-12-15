# 스펙 목록

스펙은 시스템 밖에서 관찰할 수 있는 동작, 상태 전이, 오류와 보장 범위를 정한다.

| 문서 | 상태 | 외부 동작 | 관련 요구사항 |
| --- | --- | --- | --- |
| [TCP 중계와 연결 매칭](relay.md) | Active | 초기 교환, 진입점별 IP 검사, Mode I·II, 바이트 보존, 끊긴 연결 감지, 대기·종료. WS·WSS 서버도 같은 Mode II·중복 ID 규칙 적용. 접속 ticket 연결의 중계 ID 대조와 세션 만료 | FR-01~04·FR-05 |
| [WS·WSS 전송](websocket.md) | Active | 공유 리스너 경로별 뷰어·서버, 수락 합집합·업그레이드 역할별 IP·Origin 검사, 역할별 선택형 접속 ticket 확인, 내장 TLS와 중계 프록시 TLS 종료, 프레임·오류·종료 | FR-05, 보안 |
| [관리 조회와 세션 종료](management.md) | Active | 내장 로그인·관리 세션·실패 제한, 설정 보기·편집, 조회·전송량·양쪽 전송 경로·전달 주소, 최근 종료 목록·최근 로그, 메트릭·접속 출처 조회, 정리 후 응답하는 관리자 종료 | FR-06·FR-08 |
| [운영 대시보드 화면](dashboard.md) | Active | 정적 HTML·JS, 데스크톱·모바일, 로그인·현황·상세·설정 보기·편집·SCR-006 로그·SCR-007 메트릭·SCR-008 접속 출처와 주소 차단·해제, 폴링·필터·검색·JSON Lines 내려받기 | FR-06 |
| [설정·프로세스 수명·운영 보안](operations.md) | Active | 로컬 계정 준비, 단일 인스턴스, 상태·연결 상한, 설정 v4 이전, 44개 키 재로드·38개 키 편집, 접속 ticket 설정 검증·경고, 최근 로그 보관, 메트릭, IP 정보 DB 읽기와 접속 출처 통계, 출발지 IP 차단 목록, [운영 로그와 상태 엔드포인트](../contracts/ops-info-v2.md), 시작·종료·부하·배포, Windows 서비스 설치·실행·해제 | FR-06~08·FR-10, PRD 7~9절 |
| [도움말 사이트 화면](help-site.md) | Active | GitHub Pages의 한국어·영어 도움말, 언어 선택·목차·검색·언어 전환·코드 복사·이전과 다음·없는 페이지 | FR-09 |
| [Windows 트레이 앱](windows-tray.md) | Draft | 알림 영역 아이콘과 메뉴, 서비스 상태 표시와 갱신, 시작·중지, 대시보드 열기, 로그·설정 파일 위치 열기, 로그인할 때 시작, 메뉴 언어 | FR-10 |

작성 규칙은 [AGENTS.md](AGENTS.md)를 따른다.

## 적용 범위와 추적

- [PRD 확정 기준](../requirements/PRD.md#확정-기준)을 적용한다. 각 스펙의 상태와 적용 범위를 구분하며, 채택 여부를 검증 완료로 간주하지 않는다.
- 각 문서의 규칙 ID는 독립적인 동작을, 시나리오 ID는 그 동작의 수용 조건을 가리킨다. PRD FR ID와 AC ID는 유지한다.
- PRD의 각 요구사항 행([기능](../requirements/PRD.md#6-기능-요구사항), [보안](../requirements/PRD.md#보안-시나리오-연결), [비기능](../requirements/PRD.md#8-비기능-요구사항), [호환성](../requirements/PRD.md#9-호환성-조사와-독립-구현-원칙), [수용 기준](../requirements/PRD.md#10-검증-및-수용-기준))은 수용 시나리오를 링크한다. 스펙의 `요구사항 ID`는 같은 링크를 역방향으로 기록하며, `관련 규칙`은 세부 기준을 가리킨다.
- 업무 용어는 루트 [용어집](../../GLOSSARY.md)을 따른다.
- 수용 테스트 표는 시나리오와 기대 결과만 정의한다. 시나리오와 테스트의 연결은 테스트 소스 코드의 메타 정보로, 커버리지·결과는 메타 정보에서 생성한 보고서로 관리한다([검증 기록](../AGENTS.md#검증-기록)). 메타 정보 문법과 보고 명령은 [테스트 컨벤션](../conventions/testing.md)이 정한다. 보고서는 `cargo xtask scenarios`가 저장소 루트의 `.work/reports/scenario-report.md`로 만든다. 시나리오별 연결과 결과는 이 보고서에서 확인하며 이 문서에는 적지 않는다. 테스트와 연결되지 않은 시나리오는 보고서에 `미연결`로 나온다. 문서 검증을 통신·UI·호환성 테스트 통과로 간주하지 않는다.
- 교환 계약 7건은 [계약 목록](../contracts/README.md)에 Active로 등록되어 있다. 정확한 형식과 호환성은 각 계약이 정한다. 계약 테스트의 연결과 실행 방법도 각 계약에서 관리한다. 기본값·유효 범위·기본 포트는 [설정 계약](../contracts/config-v4.md), Rust 라이브러리는 [PRD 확정 기준](../requirements/PRD.md#확정-기준)의 "구현 기술" 행이 기준이다. rustls 암호 모듈은 aws-lc-rs이며 허용 암호 스위트는 그 모듈의 rustls 기본 목록이다. 시각 기준은 [디자인 기준](../design/DESIGN.md)을 따른다.
- v4 설정을 쓰는 VNC Relay는 v3 설정 파일을 거절한다. 설정 이전·롤백은 [설정 계약 3.3절](../contracts/config-v4.md#33-v3-파일을-v4로-옮기기)을 따른다. 고정 상호운용 대상과 관찰 결과는 [호환성 검증 기록](../contracts/repeater-compat-record.md), 성능 합격 기준은 [운영 스펙 6절](operations.md#6-비기능호환성출처-수용-조건), 출처·MIT 고지는 [라이선스 검토 기록](../how-to/check-dependency-licenses.md)을 따른다.

| 수용 범위 | 시나리오 | PRD 연결 |
| --- | --- | --- |
| 공유 리스너·서버·신뢰 프록시 | [WS-028~036](websocket.md#7-수용-테스트), [RLY-028](relay.md#7-수용-테스트) | AC-44~45 |
| 설정 v4·신뢰 목록 재로드·최근 로그 보관·로그 v2 | [OPS-065~069](operations.md#7-수용-테스트) | AC-13·AC-45~47 |
| 최근 로그 API·양쪽 전송 경로·전달 주소 | [MGT-046~051](management.md#7-수용-테스트) | AC-45~46·AC-48 |
| 최근 로그 화면·기존 화면의 양쪽 전송 경로 | [DASH-054~063](dashboard.md#7-수용-테스트) | AC-46·AC-48 |
| 역할별 접속 ticket 확인 | [WS-037~046](websocket.md#7-수용-테스트) | AC-49 |
| ticket 연결의 중계 ID 대조와 세션 만료 | [RLY-029~032](relay.md#7-수용-테스트) | AC-50 |
| ticket 설정 검증·경고·재로드·비노출 | [OPS-070~073](operations.md#7-수용-테스트) | AC-51 |
| 종료 원인 `session_expired`와 ticket 설정 보기·편집 | [MGT-052~053](management.md#7-수용-테스트) | AC-52 |
| 도움말 사이트 | [HELP-001~012·014~018](help-site.md#7-수용-테스트) | AC-53·AC-55 |
| 대시보드 도움말 링크 | [DASH-064](dashboard.md#7-수용-테스트) | AC-54 |
| 대기·최근 종료 목록의 주소·전송 경로·지속 시간 API | [MGT-054~055](management.md#7-수용-테스트) | AC-56 |
| 대기·최근 종료 목록의 열과 세션 로그 링크 | [DASH-065~066](dashboard.md#7-수용-테스트) | AC-56 |
| 접속 출처: IP 정보 DB 읽기·통계 API·화면 | [OPS-095~099](operations.md#7-수용-테스트), [MGT-062~064](management.md#7-수용-테스트), [DASH-082~088](dashboard.md#7-수용-테스트) | AC-63~65 |
| 출발지 IP 차단 목록: 판정·끊기·설정·API·화면 | [OPS-100~101](operations.md#7-수용-테스트), [RLY-033~034](relay.md#7-수용-테스트), [WS-047~048](websocket.md#7-수용-테스트), [MGT-065~066](management.md#7-수용-테스트), [DASH-089~091](dashboard.md#7-수용-테스트) | AC-66~68 |

Windows 서비스 명령은 [CLI 계약 1.9절](../contracts/cli-v1.md#19-windows-서비스-실행), 서비스 동작은 [운영 스펙 3.7절](operations.md#37-windows-서비스-실행), 트레이 동작은 [Windows 트레이 앱 스펙](windows-tray.md)을 따른다. 수동 확인 범위와 남은 시험은 [Windows 서비스 시험](../how-to/set-up-and-verify.md#windows-서비스-시험)에 있다. 트레이 앱 스펙은 메뉴·상태 문구가 미결정이므로 Draft다.

| 수용 범위 | 시나리오 | PRD 연결 |
| --- | --- | --- |
| 서비스 설치·해제·설정 검사·명령 오용 | [OPS-074~075](operations.md#7-수용-테스트), [OPS-080~081](operations.md#7-수용-테스트) | AC-57 |
| 서비스 시작·중지·시스템 종료·시작·중지 권한 | [OPS-076~079](operations.md#7-수용-테스트) | AC-58 |
| 트레이 앱 | [TRAY-001~013](windows-tray.md#7-수용-테스트) | AC-59 |

## 문서 검증 기록

현재 링크와 요구사항·시나리오 연결은 [문서 검사](../how-to/set-up-and-verify.md#331-문서-검사)로 확인한다. [2026-11-19 문서 정리 당시의 대조 기록](https://github.com/kayden-kim/vnc-relay/blob/d27fc51371c745dcec233047f0b4ec6ce774af39/docs/specs/README.md#문서-검증-기록)은 당시의 ID 변경과 검사 한계를 확인할 때만 쓴다.


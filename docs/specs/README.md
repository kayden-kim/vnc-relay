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

[PRD 확정 기준](../requirements/PRD.md#확정-기준)과 위 표의 상태를 함께 확인한다. Windows 서비스는 [운영 스펙 3.7절](operations.md#37-windows-서비스-실행)과 [CLI 계약 1.9절](../contracts/cli-v1.md#19-windows-서비스-실행)을 따른다. 트레이 앱은 [메뉴·상태 문구](windows-tray.md#8-미결정-사항)가 미결정인 초안이며 AC-59는 미채택이다.

| 찾는 내용 | 기준과 확인 방법 |
| --- | --- |
| 요구사항에서 시나리오 찾기 | PRD의 [기능](../requirements/PRD.md#6-기능-요구사항)·[보안](../requirements/PRD.md#보안-시나리오-연결)·[비기능](../requirements/PRD.md#8-비기능-요구사항)·[호환성](../requirements/PRD.md#9-호환성-조사와-독립-구현-원칙)·[수용 기준](../requirements/PRD.md#10-검증-및-수용-기준)에서 `관련 스펙 시나리오`를 연다. |
| 시나리오에서 요구사항 찾기 | 각 스펙 7절의 `요구사항 ID`가 상위 요구사항을, `관련 규칙`이 세부 동작을 가리킨다. 용어는 [용어집](../../GLOSSARY.md)을 따른다. |
| 형식·호환성·시각 기준 | [계약 목록](../contracts/README.md)에서 형식과 양쪽 계약 테스트를 찾는다. v3 설정은 v4에서 거절하므로 [설정 이전·롤백](../contracts/config-v4.md#33-v3-파일을-v4로-옮기기)을 확인한다. 화면은 [디자인 기준](../design/DESIGN.md)과 [채택된 시안](../design/README.md)을 따른다. |
| 자동 검증 | [테스트 컨벤션 7절](../conventions/testing.md#7-테스트와-스펙-시나리오-연결)에 따라 `cargo xtask scenarios`로 `.work/reports/scenario-report.md`를 만든다. 표식이 없는 시나리오는 `미연결`이다. 채택이나 문서 검사 통과를 동작 시험 통과로 보지 않는다. |
| 수동 확인과 측정 | [상호운용](../contracts/repeater-compat-record.md) · [성능과 잔여 자원](../how-to/measure-performance.md) · [출처·라이선스](../how-to/check-dependency-licenses.md) · [Windows 서비스·트레이](../how-to/set-up-and-verify.md#windows-서비스-시험) · [대시보드](../how-to/verify-dashboard-frontend.md#4-검증) · [도움말 게시](../how-to/publish-help.md#4-검증) |

## 문서 검증 기록

현재 링크와 요구사항·시나리오 연결은 [문서 검사](../how-to/set-up-and-verify.md#331-문서-검사)로 확인한다. [2026-11-19 문서 정리 당시의 대조 기록](https://github.com/kayden-kim/vnc-relay/blob/d27fc51371c745dcec233047f0b4ec6ce774af39/docs/specs/README.md#문서-검증-기록)은 당시의 ID 변경과 검사 한계를 확인할 때만 쓴다.


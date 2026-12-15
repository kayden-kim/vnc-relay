# how-to 목록

how-to는 특정 개발·운영 작업을 안전하게 완료하기 위한 절차다.

`Verified`도 해당 문서에서 확인한 환경과 절차에만 적용한다. 도구 버전과 실행 조건은 각 문서의 전제 조건을, 수동 확인 범위와 미실행 사유는 검증 절을 따른다.

| 문서 | 대상 작업 | 상태 | 확인 범위와 한계 |
| --- | --- | --- | --- |
| [개발 환경과 검증](set-up-and-verify.md) | Windows·Ubuntu 환경 준비, 변경 범위별 검사, 전체 게이트 | Draft | [도구 설치·수동 근거](set-up-and-verify.md#4-검증), [Windows 서비스 시험](set-up-and-verify.md#windows-서비스-시험) |
| [의존성 라이선스](check-dependency-licenses.md) | 의존성 허용 여부, 배포 고지 생성·대조, 독립 구현 출처 검토 | Verified | [출처·라이선스 검토](check-dependency-licenses.md#4-검증) |
| [실행파일 묶음과 수동 운영](operate-relay.md) | 두 OS의 배포·이관, 계정·설정, 시작·종료, Windows 서비스·트레이 | Draft | [배치별 수동 확인](operate-relay.md#4-검증) |
| [실제 UltraVNC로 TCP 중계 확인](verify-ultravnc-manually.md) | 분리 VM에서 Mode I·II 화면과 입력 확인, 사용자 캡처 검토 | Draft | [Windows 수동 확인](verify-ultravnc-manually.md#41-수동-실행-기록). Ubuntu는 미실행 |
| [중계 성능과 잔여 자원](measure-performance.md) | OPS-017·018과 AC-08의 루프백 부하, 지연·CPU·RSS·핸들·fd 측정 | Draft | [정식 측정과 스모크 구분](measure-performance.md#4-검증-기록) |
| [라인 커버리지 측정](measure-coverage.md) | 계측 도구 설치, `cargo xtask coverage` 실행, 보고서 확인과 정리 | Verified | [OS별 설치·측정 범위](measure-coverage.md#4-검증) |
| [대시보드 프런트엔드 검증](verify-dashboard-frontend.md) | 토큰·정적 파일·브라우저 시험과 시각·접근성 대조 | Draft | [도구로 확인한 범위와 사람의 검토가 필요한 항목](verify-dashboard-frontend.md#4-검증) |
| [도움말 빌드와 게시](publish-help.md) | mdBook 빌드·미리보기, 화면 캡처, GitHub Pages 게시와 복구 | Verified | [사이트와 시안 대조](publish-help.md#4-검증) |
| [릴리스 묶음과 배포](release.md) | 버전 규칙, OS별 패키지와 SHA-256, GitHub Actions와 태그 릴리스 | Verified | [배포본 확인 범위](release.md#4-검증) |

작성 규칙은 [AGENTS.md](AGENTS.md)를 따른다.

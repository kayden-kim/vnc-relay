# how-to 목록

how-to는 특정 개발·운영 작업을 안전하게 완료하기 위한 절차다.

| 문서 | 대상 작업 |
| --- | --- |
| [개발 환경과 검증](set-up-and-verify.md) | Windows·Ubuntu 개발 환경 준비, 범위별 검사와 전체 게이트, [Windows 서비스 시험](set-up-and-verify.md#windows-서비스-시험) |
| [의존성 라이선스](check-dependency-licenses.md) | 두 OS의 의존성 허용 여부, 배포 고지 생성·대조, 독립 구현 출처 검토 |
| [실행파일 묶음과 수동 운영](operate-relay.md) | Windows·Ubuntu 배포와 이관, 계정·설정, 시작·종료, Windows 서비스와 트레이 운영 |
| [실제 UltraVNC로 TCP 중계 확인](verify-ultravnc-manually.md) | 격리 VM에서 Mode I·II 화면·입력 확인과 판정 캡처 검토 |
| [중계 성능과 잔여 자원](measure-performance.md) | Windows·WSL2 Ubuntu에서 OPS-017·018과 AC-08의 루프백 부하, 지연·CPU·RSS·핸들·fd 측정 |
| [라인 커버리지 측정](measure-coverage.md) | 계측 도구 설치, `cargo xtask coverage` 실행, 보고서 확인과 정리 |
| [대시보드 프런트엔드 검증](verify-dashboard-frontend.md) | 토큰·정적 파일·브라우저 시험과 화면·접근성 대조 |
| [도움말 빌드와 게시](publish-help.md) | mdBook 빌드·미리보기, 화면 캡처, GitHub Pages 게시와 복구 |
| [릴리스 묶음과 배포](release.md) | 버전 규칙, OS별 패키지와 SHA-256, GitHub Actions와 태그 릴리스 |

검증 상태·환경·버전과 최종 검증일은 각 문서의 머리말에서 확인한다. `Verified`는 해당 문서 4절에서 확인한 환경과 절차에만 적용한다. 미실행 항목과 수동 판정의 한계도 그 절에 있다.

작성 규칙은 [AGENTS.md](AGENTS.md)를 따른다.

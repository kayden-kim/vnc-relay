---
name: verify-dashboard
description: 대시보드 앱(`web/dashboard/app`), 로그인 화면(`web/dashboard/login`), 컴포넌트 미리보기의 상태 기계를 TLA+ 모델로 검사한다. 라우터·로그아웃, 조회 폴링과 늦은 응답, 세션 종료, 설정 검토·저장, 로그 필터·자동 갱신·내려받기, 메트릭·접속 출처의 기간 전환, 주소 차단·해제, 로그인, 언어, 대화상자를 바꾼 뒤 쓴다. "로그아웃 뒤에 화면이 다시 뜬다", "종료 요청이 두 번 나간다", "자동 갱신이 멈춘다", "저장 결과를 모르는데 다시 적용된다"를 조사할 때, 이 모델이 아직 코드와 맞는지 확인할 때도 쓴다.
---

# 대시보드 상태 기계 검사

대시보드는 늦게 온 응답, 이전 화면의 응답, 확인되지 않은 변경을 화면과 다음 요청에 반영하지 않아야 한다. 깨지면 운영자가 끝난 세션을 살아 있다고 보거나, 결과를 모르는 채 종료·설정 저장을 다시 보내거나, 다른 관리자의 차단 항목을 지운다.

요청과 응답, 타이머, 클릭, 화면 이동의 순서는 브라우저 시험이 몇 가지만 고를 수 있어 TLA+ 모델(`Dashboard.tla`)로 정해진 범위를 모두 탐색한다.

## 실행

검증 원본은 `tests/formal/dashboard/`에 있다.

- 모델·설정: [`Dashboard.tla`](../../../tests/formal/dashboard/model/Dashboard.tla), [`Dashboard.cfg`](../../../tests/formal/dashboard/model/Dashboard.cfg), [`DenyEdit.cfg`](../../../tests/formal/dashboard/model/DenyEdit.cfg), [`Focus.cfg`](../../../tests/formal/dashboard/model/Focus.cfg), [`view.mjs`](../../../tests/formal/dashboard/model/view.mjs)
- 실행 명세 [`manifest.json`](../../../tests/formal/dashboard/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/dashboard/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/dashboard/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

저장소 루트에서 실행한다. Java 11 이상과 `uv`가 필요하다.

```shell
uv run --script scripts/formal_tlc.py dashboard
```

| 종료 코드 | 뜻 | 할 일 |
| ---: | --- | --- |
| 0 | 모든 속성이 통과하고, 고장마다 기대한 속성이 깨지며, 대상 코드가 그대로다 | 없음 |
| 1 | 속성이 깨졌거나 고장을 잡지 못했다 | [실패를 읽는 법](#실패를-읽는-법) |
| 2 | 모델은 통과했지만 대상 파일이 바뀌었다 | [코드가 바뀌었을 때](#코드가-바뀌었을-때) |

통과든 위반이든 모든 결과는 `statechart` 스킬로 읽는다. 위반은 그 상태에 이르는 가장 짧은 경로로, 통과는 상태 사이의 이동 그림으로 설명한다.

## 지켜야 할 속성

모델의 `sc`는 서로 겹치지 않는 시나리오를 고른다. 괄호는 그 속성을 깨뜨리는 `Break` 값이다.

| 시나리오 | 속성 | 뜻 | 깨지면 |
| --- | --- | --- | --- |
| `route` | `RouteHeldDuringSignOut` (`mount_during_signout`) | 로그아웃 중에는 새 화면을 띄우지 않는다 | 끝나 가는 세션으로 조회하고 로그아웃 결과를 덮는다 |
| `route` | `DisposedScreenSilent` (`disposed_screen_renders`) | 치운 화면의 응답은 그리지 않는다 | 다른 화면 위에 이전 데이터가 나타난다 |
| `route` | `AppliedNoticeOnce` (`applied_not_consumed`) | "n개 적용" 알림은 저장 직후 화면에만 나온다 | 저장하지 않았는데 저장했다고 보인다 |
| `route` | `MountedRouteMatchesHash` (`hash_change_ignored`) | 정착한 화면은 URL의 화면이다 | 주소와 다른 화면을 조작한다 |
| `route` | `SignOutOutcomeHonest` (`signout_reports_success`) | 확인 못 한 로그아웃은 확인 못 했다고 알린다 | 세션이 남았는데 끝났다고 믿는다 |
| `session` | `NoTerminateAfterLeave` (`token_epoch_skipped`) | 화면을 떠나거나 로그아웃한 뒤 종료 요청을 새로 보내지 않는다 | 취소했다고 여긴 종료가 나간다 |
| `session` | `NoResendBeforeReread` (`recheck_not_required`) | 완료 답이 없던 종료 뒤에는 상세를 다시 읽기 전에 또 보내지 않는다 | 결과를 모른 채 종료를 반복한다 |
| `session` | `OnlyNewestReadApplies` (`stale_read_applied`) | 최신 조회의 응답만 반영한다 | 오래된 상태가 새 상태를 덮는다 |
| `session` | `GoneStopsPolling` (`gone_keeps_polling`) | 없는 세션은 데이터와 폴링이 없다 | 끝난 세션이 살아 있는 것처럼 보인다 |
| `session` | `SessionPollAlive` (`session_no_reschedule`) | 살아 있는 상세 화면은 조회나 타이머가 있다 | 화면이 조용히 멈춘다 |
| `ops` | `OneRequestPerQuery` (`no_inflight_guard`) | 조회마다 요청은 하나다 | 요청이 겹치고 순서가 뒤바뀐다 |
| `ops` | `PollHeaderMatchesOrigin` (`poll_without_header`) | 자동 조회만 `X-Relay-Poll`을 보낸다 | 열어 둔 화면이 유휴 만료를 막는다 |
| `ops` | `OpsPollAlive` (`ops_no_reschedule`) | 실패해도 폴링이 이어진다 | 운영 현황이 멈춘다 |
| `ops` | `EndedHoldsNoData` (`keep_data_on_end`) | 끝난 화면은 보호 데이터와 타이머가 없다 | 만료 뒤에도 데이터가 남는다 |
| `settings` | `NoPatchAfterUnverifiedSave` (`review_ignores_notice`) | 결과 불명·충돌·거절 뒤에는 다시 읽기 전에 저장하지 않는다 | 낡은 값으로 다시 쓴다 |
| `settings` | `NoPatchOnStaleConfig` (`review_while_failed`) | 새로고침에 실패한 설정으로 저장하지 않는다 | 낡은 값으로 쓴다 |
| `settings` | `EmptyChangeSendsNothing` (`patch_empty_changes`) | 바뀐 것이 없으면 PATCH가 없다 | 불필요한 설정 파일 쓰기 |
| `settings` | `RejectedSaveKeepsEdit` (`error_resets_inputs`) | 검증·쓰기 실패 뒤 입력이 남는다 | 편집 내용을 잃는다 |
| `settings` | `SingleConfigRead` (`no_load_guard`) | 설정 조회는 하나다 | 늦은 조회가 입력을 덮는다 |
| `settings` | `NoNavigationAfterLeave` (`settings_late_reply`) | 떠난 화면의 저장 응답은 이동하지 않는다 | 운영자가 보던 화면이 바뀐다 |
| `logs` | `ShownLogsMatchFilter` (`stale_logs_applied`) | 완성된 목록은 현재 필터의 것이다 | 다른 조건의 로그를 결과로 읽는다 |
| `logs` | `NoMixedFilters` (`poll_ignores_snapshot`) | 다른 필터의 결과를 합치지 않는다 | 목록에 조건 밖 로그가 섞인다 |
| `logs` | `LogsPollAlive` (`logs_no_reschedule_after_download`) | 자동 갱신이 켜져 있으면 조회나 타이머가 있다 | "켜짐"인데 갱신이 없다 |
| `logs` | `PausedSendsNoPoll` (`toggle_keeps_polling`, `restart_while_paused`) | 끄면 타이머가 울리거나 재시작을 감지해도 자동 조회를 시작하지 않는다 | 끈 화면이 계속 요청한다 |
| `logs` | `DownloadUsesOneFilter` (`filters_enabled_during_download`) | 내려받기 중에는 필터가 그대로다 | 파일과 화면 조건이 다르다 |
| `period` | `DataMatchesSelection` (`period_reply_applied`) | 기간을 바꾸기 전 요청의 응답은 버린다 | 1시간 값을 24시간으로 읽는다 |
| `period` | `SinglePeriodRequest` (`period_no_inflight_guard`) | 요청은 하나다 | 응답 순서가 뒤바뀐다 |
| `period` | `RejectedStopsAutoPoll` (`poll_after_rejection`) | 400·405 뒤 자동 조회를 멈춘다 | 거절되는 요청을 반복한다 |
| `period` | `PeriodPollAlive` (`dropped_period_not_reasked`) | 버린 응답 뒤에도 다시 묻는다 | 화면이 로딩·옛 값에 머문다 |
| `period` | `HistoryOneProcess` (`old_process_points_kept`) | 추이에 두 프로세스의 점이 섞이지 않는다 | 재시작 전 값을 현재 추이로 읽는다 |
| `deny` | `NoLostDenyEntry` (`ignore_file_differs`) | 차단·해제가 다른 관리자의 항목을 지우지 않는다 | 차단이 풀린다 |
| `deny` | `SingleDenyChange` (`deny_no_busy_guard`) | 차단·해제 요청은 겹치지 않는다 | 목록이 서로 덮인다 |
| `deny` | `RequeryNotLost` (`drop_pending_requery`) | 변경 뒤 그 변경을 반영할 조회가 진행 중이거나 이전 요청 뒤에 예약돼 있다 | 앞선 자동 조회로 새 조회를 대신한다 |
| `deny` | `MissingCallerGetsResultFocus` (`skip_result_focus`) | 두 번째 저장을 반영한 행에서 호출 버튼이 사라지면 결과 알림에 초점을 요청한다 | 사라진 버튼을 찾고 끝낸다 |
| `denyEdit` | `EligibleDenyAction` (`allow_mixed_range`, `ignore_row_permission`) | 편집 가능하고 로컬이 아닌 행에서만 빈 목록은 차단, 단일 항목만 있으면 해제를 허용한다 | 단일 주소와 범위가 겹친 행에도 해제 버튼이 생긴다 |
| `denyEdit` | `DenyConfigGate` (`patch_pending_deny`, `reject_other_pending`) | 설정 읽기 실패·편집 불가·차단 목록 적용 대기면 PATCH 금지. 다른 키만 대기 중이면 실제 변경을 보낸다 | 적용 대기 항목을 지우거나 가능한 변경을 막는다 |
| `denyEdit` | `NoOpDenyRefresh` (`nothing_as_done`, `nothing_no_refresh`) | 같은 주소 차단은 성공, 지울 항목이 없는 해제는 경고다. 둘 다 PATCH 없이 재조회한다 | 해제하지 못했는데 성공으로 보이거나 행이 낡은 채 남는다 |
| `denyEdit` | `DenyPatchOutcome` (`unknown_as_success`, `unknown_no_refresh`) | 응답 유실은 결과 불명으로 알리고 재조회한다. 명시적 충돌은 충돌로 알리고 자동 조회하지 않는다 | 운영자가 결과를 잘못 판단한다 |
| `denyEdit` | `OnePatchPerConfirm` (`retry_unknown`) | 한 번 확인하면 PATCH는 최대 한 번이다 | 응답을 못 받은 변경을 다시 보낸다 |
| `deny` | `FindingDenyFocusAfterOwnRows` (`settle_older_deny`, `Focus.cfg`) | 앞선 재조회가 나중 변경의 초점 대상을 지우지 않는다 | 호출 버튼이 사라져도 결과 알림에 초점이 가지 않는다 |
| `login` | `SingleLoginRequest` (`login_double_submit`) | 로그인 요청은 하나다 | 실패 횟수가 두 배로 쌓여 잠긴다 |
| `login` | `NoEmptyCredentials` (`login_sends_empty`) | 빈 값은 보내지 않는다 | 불필요한 로그인 실패 |
| `login` | `WrongPasswordCleared` (`login_keeps_password`) | 401 뒤 비밀번호를 지운다 | 화면에 비밀번호가 남는다 |
| `login` | `UnconfirmedNoticeOnce` (`login_keeps_notice_query`) | 로그아웃 미확인 알림은 새로고침 뒤 다시 나오지 않는다 | 지난 알림을 현재 일로 읽는다 |
| `lang` | `SavedLanguageWins` (`preferences_override_saved`) | 저장한 언어가 브라우저 선호보다 앞선다 | 새로고침마다 언어가 돌아간다 |
| `lang` | `LanguageChangeSendsNothing` (`language_change_refetches`) | 언어 변경은 요청을 만들지 않는다 | 언어만 바꿨는데 세션이 연장되고 입력이 바뀐다 |
| `dialog` | `BusyDialogStaysOpen` (`escape_closes_busy`) | 요청 중 대화상자는 Escape로 닫히지 않는다 | 진행 중인 변경이 취소된 것처럼 보인다 |
| `preview` | `PreviewPassOnlyClean` (`preview_ignores_failures`, `preview_stale_pass`) | 판정 전후에 확인된 실패가 있으면 `data-result`가 `pass`가 아니다 | 깨진 컴포넌트가 통과한다 |

## 차단·해제 한 건

`DenyEdit.cfg`는 [Active 스펙 SCR-008과 5.5절](../../../docs/specs/dashboard.md#주소-차단과-해제)의 한 번의 확인을 검사한다. 두 번 저장하는 `Dashboard.cfg`와 별개다. `EditOpen`은 마지막 출처 조회의 항목을 보관한다. `EditGet`은 그 뒤에 바뀔 수 있는 현재 설정을 읽는다. 응답을 분류하는 단계와 `confirmDeny`가 그 결과를 받는 단계를 나누므로 그 사이에 앞선 조회가 끝날 수 있다.

- DASH-090: 단일 주소 `x`가 있는 행에서 해제 → GET에는 그 주소를 덮는 CIDR만 남음 → 뺄 글자가 없음 → CPY-324와 재조회. `nothing_as_done`은 여기서 해제 성공을, `nothing_no_refresh`는 재조회 누락을 드러낸다. 차단 쪽의 같은 글자는 CPY-311이다.
- DASH-089·090: 비어 있는 행에서 차단 → GET에서 차단 목록이 적용 대기 → `patch_pending_deny`이면 PATCH를 보낸다. 다른 키만 대기 중이면 반대로 `reject_other_pending`이 정당한 PATCH를 막는다.
- 변경 가능한 GET → PATCH → 응답 유실 → CPY-317 → 진행 중인 자동 조회가 있으면 예약하고 없으면 바로 수동 조회한다. `retry_unknown`은 다시 확인하지 않았는데 두 번째 PATCH를 보낸다. `409 config_conflict`는 CPY-313이며 새로고침을 기다린다. `403 config_edit_disabled`와 GET의 편집 꺼짐은 재조회한다.

## 연속 차단 뒤 초점

[대시보드 스펙](../../../docs/specs/dashboard.md)의 "주소 차단과 해제"는 다시 조회로 호출 버튼이 사라지면 초점을 결과 알림으로 돌리라고 한다. `Focus.cfg`는 이때 필요한 초점 대상이 너무 일찍 지워지지 않는지 따로 검사한다.

1. 첫 주소를 차단한 뒤 재조회가 끝나기 전에 다른 행의 차단을 확정한다. 두 번째 변경이 끝나면 `finishDeny`가 두 번째 버튼을 `deny.focus`에 기록하고 재조회를 예약한다.
2. 첫 재조회가 성공하든 실패하든 `settleDeny`는 `pendingRequery`가 있으면 초점 대상과 `requerying`을 그대로 둔다. `load`의 `finally`가 예약한 조회를 시작한다.
3. 두 번째 조회가 성공하면 새 행에서 두 번째 버튼을 찾고, 없으면 두 번째 결과 알림에 초점을 둔다.

`DenySrcEnds`는 성공과 실패 모두에서 초점 대상을 언제 지우는지 검사한다. `Dashboard.cfg`는 두 번째 저장 뒤 새 행에서 버튼이 사라진 경우 결과 알림을 초점 대상으로 고르는지도 검사한다. DOM이 실제로 초점을 받는지는 DASH-089에서 확인한다.

## 대상 코드와 모델

| 파일 | 심볼 | 모델 동작 | 한 단계의 경계 |
| --- | --- | --- | --- |
| `web/dashboard/app/router.js` | `mountRouter` (`show`, `navigate`, `holdLinks`), `routeOf` | `RouteClick`, `RouteHistory`, `RouteApply`, `RouteShow` | `hashchange` 처리기 하나 |
| `web/dashboard/app/shell.js` | `signOutUrl`, `isSigningOut` | `RouteSignOut`, `RouteSignOutEnds` | 토큰 조회와 DELETE를 결과 하나로 합침 |
| `web/dashboard/app/api.js` | `exchange`, `isUnauthorized`, `getQuery`, `terminateSession` | 응답의 `ok`·401·404·실패 갈래 | 시간 초과·통신 오류·해석 실패는 실패 하나 |
| `web/dashboard/app/session.js` | `bootstrap`, `runQuery`, `onRefresh`, `terminateSessionNow`, `sendTerminate`, `markGone`, `signOut`, `dispose` | `Boot*`, `Sess*`, `Read*`, `Confirm`, `TokenOk`, `TermEnd` | `await` 사이의 코드 |
| `web/dashboard/app/operations.js` | `runQuery`, `schedule`, `refreshAll`, `bootstrap`, `endSession` | `Ops*`, `Start` | 네 조회를 `a`·`b` 둘로 대표 |
| `web/dashboard/app/query.js` | `beginQuery`, `endQuery`, `showBusy` | `cur`·`reads`·`out`의 진행 중 여부 | 표시 지연은 모델 밖 |
| `web/dashboard/app/settings.js` | `load`, `review`, `showReview`, `save`, `dispose` | `Set*` | PATCH 결과 갈래마다 한 단계 |
| `web/dashboard/app/settings-model.js` | `canEdit`, `inspectInputs` | `editable`, `edit`, `EditGet`의 `gate` | 입력 검사는 "바뀜/안 바뀜"만. 차단은 파일 상태·편집 가능 여부를 GET의 분기별로 대표 |
| `web/dashboard/app/logs.js` | `fetchInitialLogs`, `pollNewLogs`, `loadOlder`, `downloadJsonLines`, `schedulePoll`, `onRefresh` | `Fetch`, `Log*` | `epoch`가 같은 요청이 `cur`, 중단됐지만 처리기가 남은 요청이 `old` |
| `web/dashboard/app/metrics.js` | `load`, `schedulePoll`, `onRefresh`, `onPeriodChange` | `Load`, `Per*` | 세션 조회와 메트릭 조회를 한 요청으로 |
| `web/dashboard/app/metrics-model.js` | `isNewProcess`, `mergeHistory`, `historyAfter` | `PerOk`의 `newProc`, `points` | 점은 프로세스 번호로만 |
| `web/dashboard/app/sources.js` | `load`, `onPeriodChange`, `denyStatusCell`, `openDeny`, `confirmDeny`, `finishDeny`, `settleDeny`, `focusDenyCaller` | `Per*`, `Deny*`, `EditOpen`, `EditConfirm`, `EditFinish`, `EditReadEnds`, `Finish`, `Drain` | 클릭, 확인 후 GET 시작, 결과를 받은 뒤 알림과 조회 예약, 조회 응답과 `finally`의 예약 실행을 각각 한 단계로 둠 |
| `web/dashboard/app/sources-deny.js` | `changeDenyList`, `patchNotice` | `DenyGet`, `DenyPatch`, `EditGet`, `EditPatch`, `NoChange`, `NeedsRows` | GET 응답 처리와 PATCH 전송은 한 단계. 두 응답 사이 다른 편집 가능. `denyEdit`은 반환과 화면 반영도 구분 |
| `web/dashboard/app/sources-model.js` | `denyCell`, `isRangeEntry`, `listForBlock`, `listForUnblock` | `EditCell`, `EditGet`, `DenyGet`의 `next` | 행 항목과 GET 목록은 따로 둠. `deny`는 주소 `x`·`z`, 다른 관리자 항목 `y` |
| `web/dashboard/login/login.js` | `mountLogin`, `submit`, `sendLogin` | `Login*` | 요청 하나에 답 하나 |
| `web/dashboard/app/language.js` | `chooseLanguage`, `saveLanguage` | `Choose`, `LangSwitch`, `LangReload` | 동기 코드 |
| `web/dashboard/login/language.js` | `chooseLanguage` | `Choose` | 위 파일의 생성 사본 |
| `web/dashboard/app/components/dialog.js` | `createDialog`, `setBusy` | `Dlg*` | DOM 이벤트 하나 |
| `web/dashboard/preview/preview.js` | `run`, `finish`, `fail`, `publishResult` | `PreviewFail`, `PreviewFinish` | 렌더 한 번. 판정 뒤 도착한 CSP 위반도 실패로 반영(`preview_stale_pass`) |

`just formal --subsystem dashboard`로 강제 실행하고 `just formal-sync --subsystem dashboard`로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

## 범위와 빠진 것

- 유한 범위: 화면 이동 4번, 세션 상세의 사용자·타이머 조회는 `gen` 3까지와 종료 2번, 운영 현황 조회 2개와 동작 2번, 설정 조회 2번과 PATCH 2번, 로그 필터 변경 2번과 기타 동작 2번, 기간 변경 2번과 조회 3번, 재시작 1번, 차단 목록 변경 2번, 로그인 동시 요청 2개. 통과는 이 범위 안의 결과다.
- `denyEdit`은 편집 허용·로컬 여부와 단일 주소·CIDR·하이픈 범위의 모든 조합을 보고, 한 행에서 확인 한 번과 설정 GET 한 번을 다룬다. 현재 목록은 단일 주소와 CIDR의 조합이다. 설정 GET 실패·편집 꺼짐·파일 부적합·키 편집 불가·차단 키 대기·다른 키 대기·정상, PATCH 적용·충돌·편집 꺼짐·결과 불명을 대표로 쓴다. 재조회 완료는 성공·실패를 합치며, 응답 도착 자체나 결과 불명 시 서버가 적용했는지는 보장하지 않는다.
- `deny`는 변경 간 경합에 집중한다. 행 자격을 다시 계산하지 않고 허용된 행동을 입력으로 보며 설정 결과와 `finishDeny`를 합친다. 두 모델 모두 기간 고정, 화면과 인증 유지가 전제다. 주소 문자열 파싱·중복·정렬, 실제 HTTP 헤더, 401·개별 진단, 재조회한 표의 내용과 DOM은 검사하지 않는다.
- 로그·메트릭·접속 출처의 첫 세션 조회는 성공한 것으로 본다. 그 조회가 실패하면 폴링 간격이 없어 자동 재시도 없이 새로고침을 기다린다.
- `LogRestart`는 순번 되돌림이 확인된 응답에서 재조회를 시작할지 검사한다. 순번 비교, 버퍼 유실 감지(`gapNotice`), 여러 페이지 `after` 읽기와 내려받기 반복은 넣지 않았다.
- 운영 현황과 상세의 늦은 응답은 효과만 모델링한다. 화면 이탈 시 읽기 중단과 타이머 해제는 `navigation/generated`, 로그의 초점·첫 성공 전 표시는 `logs/generated`에서 실제 브라우저로 검사한다.
- 조회 중 배지의 1초 지연, 연속 차단의 초점 대상 외의 초점·접근성, 문구, 서식, `parse*` 형태 검사, 상태 없는 컴포넌트(`badge`, `alert`, `card`, `stat`, `gauge`, `data-table`, `navbar`, `link`, `button`, `text-field`, `language-select`)는 넣지 않았다.
- 브라우저의 강제 대화상자 닫기(연속 Escape), bfcache, 여러 탭, 서버의 동작은 가정 밖이다.
- 도움말 사이트(`web/help`)와 시험 코드(`web/dashboard/tests`)는 대상이 아니다.

## 실패를 읽는 법

1. `statechart` 스킬로 가장 짧은 경로를 얻고 `sc`와 동작 이름을 위 표의 함수로 옮긴다.
   - 한 행은 `tests/formal/dashboard/model/Dashboard.tla --config tests/formal/dashboard/model/DenyEdit.cfg --view tests/formal/dashboard/model/view.mjs`를 쓴다. 연속 차단의 조기 초점 해제는 같은 명령에서 `--config`만 `tests/formal/dashboard/model/Focus.cfg`로 바꾼다. 고장은 해당 설정 사본에서 `Break`를 표의 값으로 바꾼다. `denyEdit`은 `entries`(지난 행)와 `current`(GET), `reply`와 `notice`, `patches`, `src.deny`와 `pending`을 순서대로 비교한다. `deny`에서는 `ver`와 `src.v`가 다르면 앞선 조회다.
2. 각 단계를 코드에서 확인한다. 모든 `await` 뒤의 `epoch`·`ended`·`selection` 검사와 처리기를 막는 `disabled`를 먼저 본다.
3. 코드에서 그 순서가 불가능하면 모델 오류다. 코드의 근거에 맞게 동작의 조건을 고친다. 속성을 약하게 만들지 않는다.
4. 가능하면 코드 결함이다. 경로를 코드 용어로 보고하고, 제품 코드는 요청 없이 고치지 않는다.
5. "고장을 잡지 못함"은 해당 `Is("...")` 갈래에 범위 안에서 도달하지 못한다는 뜻이다. 동작의 조건과 횟수 상한을 확인한다.
6. TLC가 교착(deadlock)을 보고하면 끝나지 않은 상태에서 아무 일도 일어날 수 없다는 뜻이다. `Terminal`은 화면이 사라진 상태만 담는다.

## 코드가 바뀌었을 때

1. 동기화 커밋 이후의 대상 파일 diff를 읽고, 위 표의 동작이 여전히 코드의 조건과 순서를 말하는지 대조한다. 새 상태, 새 요청, 새 타이머는 동작과 속성, 고장 줄(`\* fault: 이름 속성`)을 함께 추가한다. 자세한 절차는 `formal-verification` 스킬을 따른다.
2. 위 명령을 실행하고 결과를 `statechart` 스킬로 읽는다.
3. 모델이 새 코드를 설명한다고 확인한 뒤에만 동기화 커밋을 옮긴다.

## 변형 확인

`scratch.json`은 `web/dashboard/app/sources.js`의 `settleDeny`에서 `if (state.deny.pendingRequery) return;`을 지운다. 이때 첫 재조회가 두 번째 버튼의 초점 대상을 지운다. 모델에서는 `settle_older_deny`가 `Focus.cfg`의 `FindingDenyFocusAfterOwnRows`를 깨야 한다.

`--scratch`는 격리된 사본에서 `dashboard_browser`의 `sources_block_dialog_sends_one_patch_and_queries_again_in_browser`를 실행한다. `web/dashboard/tests/sources-scenarios.js`의 DASH-089는 `denyServer`로 첫 조회의 응답을 두 번째 차단이 끝날 때까지 미룬다. 첫 조회가 첫 차단만 담은 행을 돌려주거나 실패한 뒤, 두 번째 조회가 두 주소의 차단을 표시하면 `document.activeElement`가 `resultRegion()`이어야 한다. 변형에서 이 검사가 실패하고 복원 뒤 통과해야 한다.

추가 변형 `patch_pending_deny`는 `sources-deny.js`에서 `config_keys`의 차단 키 검사를 지운다. `sources_unblock_range_local_edit_off_and_error_states_in_browser`의 `pendingDenyList`가 차단 키 대기 중 PATCH 0건, 다른 키만 대기 중이면 1건을 차단·해제 각각에서 확인한다. 변형은 `090 block with relay.deny.sources pending: 0 PATCH`에서 실패하고 복원 뒤 통과해야 한다.

```shell
uv run --script scripts/formal_tlc.py dashboard --scratch
```

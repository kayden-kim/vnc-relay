export function state(v) {
  if (v.pc === 'done') return v.committed ? '교체 완료' : '변경 없이 종료';
  if (v.pc === 'release') return v.committed ? '저장됨' : '저장 중단';
  return {precheck:'계정 확인',prompt:'입력',restore:'터미널 복구',confirm:'입력 확인',save:'취소 확인',lock:'잠금 대기',read:'최신 계정 확인',temporary:'임시 파일',reread:'파일 검증',rename:'교체 준비',sync:'저장 동기화'}[v.pc];
}
export const step = (a, f, t) => t.pc === 'done' && a !== 'Release' ? '중단' : ({Precheck:'진행 가능',Input:'입력 완료',Restore:'확인',Save:'저장 요청',Acquire:'잠금 획득',Read:'최신 계정으로 판정',Write:'파일 쓰기',Check:'검증 결과',Fail:'오류',Publish:'파일 교체',Sync:'동기화 시도',Release:'잠금 정리'})[a] ?? a;

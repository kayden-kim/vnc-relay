export function state(v) {
  const files = `파일 ${v.disk.cfg} · 실행 ${v.pub.c}`;
  if (v.sc === 'edit') return `${files} · ${{off:'편집 전', ready:'버전 확인', check:'저장 준비', rename:'교체 대기', commit:'게시 대기', done:'편집 완료'}[v.ppc]}`;
  const aux = v.disk.a1 === 'bad' ? '보조 파일 오류' : '보조 파일 정상';
  const phase = {idle: v.proc.cfg === v.disk.cfg ? '변경 없음으로 판단' : '검사 전', quiet:'저장 대기', gap:'안정성 확인', validate:'내용 기록', commit:'검증 완료', refresh:'감시 목록 갱신 전'};
  return `${files} · ${aux} · ${phase[v.wpc] ?? v.wpc}`;
}
export function step(action, f, t) {
  if (action === 'External') return f.disk.cfg !== t.disk.cfg ? `외부에서 ${t.disk.cfg} 저장` : t.disk.a1 === 'bad' ? '보조 파일 변경' : '보조 파일 복원';
  return {PatchGet:'설정 조회', PatchStart:'편집 요청 검증', PatchCheck:'버전 재확인', PatchRename:'파일 교체', PatchCommit:'준비한 값 게시',Tick:'폴링으로 변경 감지',Quiet:'저장이 멈춤',ApplyRead:'비교할 내용 읽기',ApplyValidate:'보조 파일 다시 읽기',ApplyCommit:'후보 거절',Refresh:'처음 읽은 내용으로 비교 기준 갱신'}[action] ?? action;
}

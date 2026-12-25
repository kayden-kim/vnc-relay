export function state({m}) {
  if (m.earlyFocus) return '이전 조회가 두 번째 초점 대상을 지움';
  if (m.pending) return '두 번째 조회 대기';
  const action = {idle: m.ver ? '첫 조회 진행 중' : '차단 전', dialog:'확인 창', get:'설정 조회', patch:'변경 요청'};
  return `저장 ${m.ver}건 · ${action[m.stage]}`;
}
export function step(action, {m:f}, {m:t}) {
  if (t.earlyFocus) return '첫 번째 조회 응답';
  if (t.ver > f.ver) return '차단 저장 성공';
  return {dialog:'차단 선택',get:'확인',patch:'목록 수신'}[t.stage] ?? action;
}

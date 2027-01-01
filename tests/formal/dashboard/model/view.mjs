const outcomes = {
  failed: '설정 조회 실패', disabled: '편집 꺼짐', file: '파일 편집 불가',
  applied: '적용 확인', conflict: '충돌', unknown: '결과 불명', done: '성공', nothing: '지울 항목 없음',
};

function editState(m) {
  if (m.patches > 1) return '자동 재전송';
  if (m.stage === 'row') {
    if (!m.editable) return '편집 꺼진 행';
    if (m.local) return '로컬 주소';
    if (m.entries.some(entry => entry !== 'x')) return m.entries.includes('x') ? '단일·범위 중복' : '범위 차단';
    return m.entries.length ? '단일 차단' : '차단 안 됨';
  }
  if (m.stage === 'dialog') return m.action === 'block' ? '차단 확인 창' : '해제 확인 창';
  if (m.stage === 'get') return '설정 조회';
  if (m.stage === 'patch') return m.gate === 'pending' ? '적용 대기 중 변경 요청' : '변경 요청';
  if (m.stage === 'reply') return `응답 · ${outcomes[m.reply]}`;
  const refresh = m.pending ? '조회 예약' : m.src.deny ? '재조회 중' : m.refreshed ? '재조회 종료' : '재조회 없음';
  return `${outcomes[m.notice]} · ${refresh}`;
}

export function state({sc, m}) {
  if (sc === 'denyEdit') return editState(m);
  if (m.missedResult) return '버튼이 사라졌지만 결과에 초점 없음';
  if (m.earlyFocus) return '이전 조회가 두 번째 초점 대상을 지움';
  if (m.pending) return '두 번째 조회 대기';
  const action = {idle: m.ver ? '첫 조회 진행 중' : '차단 전', dialog:'확인 창', get:'설정 조회', patch:'변경 요청'};
  return `저장 ${m.ver}건 · ${action[m.stage]}`;
}
export function step(action, {m:f}, {sc, m:t}) {
  if (sc === 'denyEdit') {
    if (t.patches > f.patches && t.patches > 1) return '다시 전송';
    if (t.stage === f.stage) return t.src.on && !f.src.on ? '자동 조회 시작' : '조회 종료';
    if (f.stage === 'get') return {pending:'차단 목록 적용 대기', other:'다른 키 적용 대기'}[t.gate] ?? '설정 조회 종료';
    return {dialog:'선택', get:'확인', reply:'변경 요청 종료', idle:'결과 표시'}[t.stage] ?? action;
  }
  if (t.missedResult) return '새 행에서 호출 버튼 사라짐';
  if (t.earlyFocus) return '첫 번째 조회 응답';
  if (t.ver > f.ver) return '차단 저장 성공';
  return {dialog:'차단 선택',get:'확인',patch:'목록 수신'}[t.stage] ?? action;
}

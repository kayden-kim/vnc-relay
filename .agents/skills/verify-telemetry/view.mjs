export function state({scen, s}) {
  if (scen !== 'log') return scen;
  const target = s.handle === 2 ? '새 파일' : s.path === 2 ? '기존 파일 유지' : '원본 파일';
  const record = s.files[2][1]?.[1] === 'nl' ? '첫 줄이 비어 있음' : s.torn ? '줄바꿈 대기' : '정상';
  return `${target} · ${record}${Object.values(s.pc).includes('ready') ? ' · 기록 준비' : ''}`;
}
export function step(action, {s:f}, {s:t}) {
  if (f.handle !== t.handle) return '새 파일 열기';
  if (f.path !== t.path) return '로그 회전';
  if (!f.torn && t.torn) return '일부만 쓰고 실패';
  if (f.torn && !t.torn) return f.nextSeq === t.nextSeq ? '같은 파일을 다시 열고 줄바꿈' : '줄바꿈 후 다음 기록 쓰기';
  return '이벤트 준비';
}

export const state = v => v.phase === 'handshake' ? ['협상 시작','입력 일부 보관','첫 레코드 보관'][v.size] : ({accept:'연결 수락 전',established:'협상 성공',failed:'협상 실패',closed:'종료'})[v.phase];
export const step = (a,f,t) => ({Accept:t.phase === 'failed' ? '설정 없음' : '수락 시 설정 선택',Read:'입력 수신',Succeed:'협상 완료',Fail:'오류',Shutdown:'종료 요청'})[a] ?? a;

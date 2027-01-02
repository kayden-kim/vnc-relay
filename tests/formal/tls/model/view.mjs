export const state = v => {
    if (v.phase === 'handshake') return ['협상 시작', '입력 일부 보관', '첫 레코드 보관', '보관 한도 초과'][v.size];
    if (v.phase === 'httpRead' || v.phase === 'httpWrite') {
        return v.used === 'none' ? '평문 HTTP 전달' : 'TLS로 HTTP 전달';
    }
    return {accept:'연결 수락 전', established:'협상 성공', failed:'협상 실패', refused:'HTTP 차단', closed:'종료'}[v.phase];
};
export const step = (a,f,t) => ({
    Accept: t.phase === 'failed' ? '설정 없음' : '수락 시 설정 선택',
    Read:'입력 수신', Succeed:'협상 완료', Fail:'오류',
    ApplicationIO: t.phase === 'refused' ? '읽기·쓰기 거절' : '요청 읽기 또는 응답 쓰기',
    Shutdown:'종료 요청'
})[a] ?? a;

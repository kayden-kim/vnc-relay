// Chromium can ignore history updates after 200 changes in 10 seconds.
// Reserve a whole case before starting it, so its navigation order stays intact.
export function createHistoryPacer() {
  const stamps = [];
  const schedule = window.setTimeout.bind(window);
  return async function pace(count = 1) {
    for (;;) {
      const now = performance.now();
      while (stamps.length > 0 && now - stamps[0] > 10500) stamps.shift();
      if (stamps.length + count <= 180) break;
      await new Promise((resolve) => schedule(resolve, stamps[0] + 10500 - now + 5));
    }
    for (let i = 0; i < count; i += 1) stamps.push(performance.now());
  };
}

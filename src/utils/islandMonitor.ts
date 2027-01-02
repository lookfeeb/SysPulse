export type Monitor = {
  ready: boolean;
  last: number[];
  date: number;
  failures: number;
  limits: number;
  retries: number;
};
export function totals(m: Monitor) {
  return "今日失败 " + m.failures + " · 限流 " + m.limits + " · 重试 " + m.retries;
}

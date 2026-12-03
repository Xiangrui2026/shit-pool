export function positiveRouteNumber(value: string | null): number | null {
  if (!value || !/^\d+$/.test(value)) return null;
  const number = Number(value);
  return number > 0 && number <= 2147483647 ? number : null;
}

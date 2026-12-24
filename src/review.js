// The array index is the status type in Ramus and the row in the frame.
export const statuses = [
  "Разрабатывается",
  "Черновик",
  "Рекомендовано",
  "Публикация",
  "Другое",
];

export function calendarDate(value = new Date()) {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return "";
  const pad = (n) => String(n).padStart(2, "0");
  return [date.getFullYear(), pad(date.getMonth() + 1), pad(date.getDate())].join("-");
}

export function visibleReaders(readers = []) {
  return [...readers].sort((a, b) => a.date.localeCompare(b.date)).slice(-3);
}

export function reviewError(readers) {
  const seen = new Set();
  for (const { name, date } of readers) {
    if (typeof name !== "string" || !name.trim()) return "Укажите имя читателя";
    if (typeof date !== "string" || !date || calendarDate(date + "T12:00:00") !== date)
      return "Укажите дату для каждого читателя";
    const key = date + ":" + name.trim();
    if (seen.has(key)) return "Этот читатель уже добавлен на выбранную дату";
    seen.add(key);
  }
  return "";
}

/* From Telegram Web A (github.com/Ajaxy/telegram-tt, GPL-3.0-or-later), src/util/iteratees.ts at commit ebbfd41:
   only the two the call code uses (DECISIONS G49). */
export function unique<T>(array: T[]): T[] {
  return Array.from(new Set(array))
}

export function isLiteralObject(value: unknown): value is AnyLiteral {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

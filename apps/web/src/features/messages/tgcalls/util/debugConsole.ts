/* Demido's stand-in for Telegram Web A's debug console (DECISIONS G49): the call code's log, to the browser's. */
export type DebugLevel = 'log' | 'error' | 'warn' | 'info' | 'debug'

export function logDebugMessage(level: DebugLevel, ...args: unknown[]) {
  console[level](...args)
}

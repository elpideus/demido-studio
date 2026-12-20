/* Telegram Web A's gramjs SecurityError, as the call code throws it (DECISIONS G49). */
export class SecurityError extends Error {
  constructor(message = 'Security error') {
    super(message)
    this.name = 'SecurityError'
  }
}

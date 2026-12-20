/* The two global types of Telegram Web A that its call code uses (DECISIONS G49). */
export {}

declare global {
  type NoneToVoidFunction = () => void
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  type AnyLiteral = Record<string, any>
}

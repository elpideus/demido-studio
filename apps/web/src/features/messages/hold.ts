/* What is being read stays where it is on the screen while the chat changes above it: older messages that come by
   themselves or are asked for, what fills a gap, a picture whose height nobody knew. The browser is not left to it
   (`overflow-anchor`): not every one does it, and it fights with a chat that is kept at its newest. */

/** Where each message stood in its conversation, the first one first. */
export type Stood = Map<HTMLElement, { top: number; bottom: number }>

const topOf = (view: HTMLElement) => view.firstElementChild?.getBoundingClientRect().top ?? 0

export function stand(view: HTMLElement): Stood {
  const from = topOf(view)
  return new Map([...view.querySelectorAll<HTMLElement>('[id^="m-"]')].map((row) => {
    const { top, bottom } = row.getBoundingClientRect()
    return [row, { top: top - from, bottom: bottom - from }]
  }))
}

/** How far the first message in view has moved since. One that is gone does not count. */
export function moved(view: HTMLElement, stood: Stood): number {
  const from = topOf(view)
  const seenFrom = view.getBoundingClientRect().top - from
  for (const [row, was] of stood) if (was.bottom > seenFrom && row.isConnected) return row.getBoundingClientRect().top - from - was.top
  return 0
}

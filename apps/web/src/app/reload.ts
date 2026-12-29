/* Loading the window again, only when there is something to load it from. While Demido is away (starting again, a
   network that dropped) the browser would put its own error page here instead, which never comes back by itself, and
   what was only in this page would be gone with it. */

/** Whether what served this page answers. */
const answers = () => fetch('/', { cache: 'no-store', signal: AbortSignal.timeout(5000) }).then((r) => r.status < 500, () => false)

/** Loads the window again. False: Demido does not answer, and the window stays as it is. */
export async function reloadWindow(how = () => window.location.reload()): Promise<boolean> {
  if (!(await answers())) return false
  how()
  return true
}

const LAST = 'demido.reloadedForParts'
let asking = false
/** A part of the window that is loaded when first needed (the editor, a chart) did not come. It can be gone: the core
    was updated while this window stayed open, and its files have new names. The window then loads the new build once,
    instead of showing nothing. Not twice within a minute, so a part that is truly missing does not loop. */
export async function partMissing(how?: () => void) {
  if (asking) return
  let last = 0
  try { last = Number(sessionStorage.getItem(LAST) ?? 0) } catch { /* no storage: reload anyway */ }
  if (Date.now() - last < 60_000) return
  asking = true
  await reloadWindow(() => {
    try { sessionStorage.setItem(LAST, String(Date.now())) } catch { /* as above */ }
    ;(how ?? (() => window.location.reload()))()
  })
  asking = false
}

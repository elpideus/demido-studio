/* The chart as a picture, to save or to paste somewhere: the drawing's looks are written into a copy of it, which is then
   drawn on the page's own background. Nothing leaves the computer. */
const LOOKS = ['fill', 'fill-opacity', 'stroke', 'stroke-width', 'stroke-dasharray', 'stroke-linejoin', 'stroke-linecap', 'opacity', 'font-size', 'font-weight', 'text-anchor', 'color', 'stop-color', 'stop-opacity', 'visibility']

export async function pictureOf(svg: SVGSVGElement, title: string): Promise<Blob> {
  const copy = svg.cloneNode(true) as SVGSVGElement
  const from = [svg, ...svg.querySelectorAll('*')], to = [copy, ...copy.querySelectorAll('*')]
  from.forEach((el, i) => {
    const seen = getComputedStyle(el), out = (to[i] as SVGElement).style
    for (const k of LOOKS) out.setProperty(k, seen.getPropertyValue(k))
    if (el.tagName === 'text') out.setProperty('font-family', 'ui-monospace, monospace')
  })
  copy.querySelectorAll('.mk__cross, .mk__hit').forEach((el) => el.remove())
  copy.setAttribute('xmlns', 'http://www.w3.org/2000/svg')
  const w = svg.clientWidth || Number(svg.getAttribute('width')), h = svg.clientHeight || Number(svg.getAttribute('height')), HEAD = 36
  const url = URL.createObjectURL(new Blob([new XMLSerializer().serializeToString(copy)], { type: 'image/svg+xml' }))
  try {
    const img = new Image()
    await new Promise<void>((ok, no) => { img.onload = () => ok(); img.onerror = () => no(new Error('The picture could not be drawn.')); img.src = url })
    const canvas = document.createElement('canvas')
    canvas.width = w * 2; canvas.height = (h + HEAD) * 2
    const c = canvas.getContext('2d')
    if (!c) throw new Error('This browser draws no pictures.')
    const page = getComputedStyle(svg.closest('.scr__main') ?? document.body), words = getComputedStyle(svg)
    c.scale(2, 2)
    c.fillStyle = page.backgroundColor; c.fillRect(0, 0, w, h + HEAD)
    c.fillStyle = words.color; c.font = `600 14px ${words.fontFamily}`; c.fillText(title, 12, 23)
    c.drawImage(img, 0, HEAD, w, h)
    return await new Promise<Blob>((ok, no) => canvas.toBlob((b) => (b ? ok(b) : no(new Error('The picture could not be made.'))), 'image/png'))
  } finally { URL.revokeObjectURL(url) }
}
export function save(blob: Blob, name: string) {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = name
  a.click()
  setTimeout(() => URL.revokeObjectURL(a.href), 5000)
}

/* A file to send, read in the window: its kind, a preview, a small JPEG for its thumbnail, its size and length. */
export interface Pending { file: File; kind: 'image' | 'video' | 'gif' | 'voice' | 'audio' | 'document' | 'sticker'; preview?: string; thumb?: string; width?: number; height?: number; seconds?: number; waveform?: string }
export async function prepare(file: File): Promise<Pending> {
  const kind: Pending['kind'] = file.type.startsWith('image/') && file.type !== 'image/svg+xml' ? 'image' : file.type.startsWith('video/') ? 'video' : file.type.startsWith('audio/') ? 'audio' : 'document'
  if (kind !== 'image' && kind !== 'video') return { file, kind }
  const preview = URL.createObjectURL(file)
  const element = await new Promise<HTMLImageElement | HTMLVideoElement>((resolve, reject) => {
    if (kind === 'image') { const i = new Image(); i.onload = () => resolve(i); i.onerror = () => reject(new Error('It could not be read.')); i.src = preview }
    else { const v = document.createElement('video'); v.muted = true; v.preload = 'auto'; v.onloadeddata = () => { v.currentTime = Math.min(0.5, v.duration / 2 || 0) }; v.onseeked = () => resolve(v); v.onerror = () => reject(new Error('It could not be read.')); v.src = preview }
  }).catch(() => null)
  if (!element) return { file, kind, preview }
  const width = element instanceof HTMLImageElement ? element.naturalWidth : element.videoWidth
  const height = element instanceof HTMLImageElement ? element.naturalHeight : element.videoHeight
  const scale = Math.min(1, 96 / Math.max(width, height, 1))
  const canvas = document.createElement('canvas')
  canvas.width = Math.max(1, Math.round(width * scale)); canvas.height = Math.max(1, Math.round(height * scale))
  canvas.getContext('2d')?.drawImage(element, 0, 0, canvas.width, canvas.height)
  const thumb = canvas.toDataURL('image/jpeg', 0.6).split(',')[1]
  return { file, kind, preview, thumb, width, height, seconds: element instanceof HTMLVideoElement ? Math.round(element.duration) : undefined }
}

/** At most this many go in one message. */
const TOGETHER = 10
/** Which of some files go in one message. Telegram puts photos and videos together, files with files, and music with music;
    a Discord message takes any; on WhatsApp each is a message of its own, which its apps show together. */
export function bundled(service: string, files: Pending[]): Pending[][] {
  const kind = (f: Pending) => (service === 'discord' ? (f.kind === 'voice' ? null : 'any') : service !== 'telegram' ? null : f.kind === 'image' || f.kind === 'video' ? 'seen' : f.kind === 'document' || f.kind === 'audio' ? f.kind : null)
  const out: Pending[][] = []
  for (const f of files) {
    const last = out.at(-1)
    if (last && kind(f) !== null && kind(last[0]!) === kind(f) && last.length < TOGETHER) last.push(f)
    else out.push([f])
  }
  return out
}

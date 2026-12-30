/* What a file is, in words and as a sign: by its name, as every file manager tells it. */
import type { LucideIcon } from 'lucide-react'
import { AppWindow, BookText, Database, File, FileArchive, FileBraces, FileCode, FileSpreadsheet, FileText, FileType, Film, Folder, HardDrive, Image, Music, Presentation, SquareTerminal } from 'lucide-react'
import type { FolderEntry, ShownAs } from '@/data/session-files'

/** A name's ending, in small letters and without its dot; none for a name that only begins with a dot. */
export const extOf = (name: string) => { const at = name.lastIndexOf('.'); return at > 0 ? name.slice(at + 1).toLowerCase() : '' }
/** A name without its ending: what a person changes when they rename. */
export const stemOf = (name: string) => { const at = name.lastIndexOf('.'); return at > 0 ? name.slice(0, at) : name }
export const nameOf = (path: string) => path.slice(path.lastIndexOf('/') + 1)
export const parentOf = (path: string) => path.split('/').slice(0, -1).join('/')
export const joined = (folder: string, name: string) => (folder ? `${folder}/${name}` : name)
/** Of a folder further up, the one in it that leads to where one was; null when it does not. */
export const onTheWay = (was: string, up: string): string | null => (was !== up && (!up || was.startsWith(`${up}/`)) ? joined(up, was.slice(up ? up.length + 1 : 0).split('/')[0]!) : null)

/** What a name may hold that does not show, or that turns the letters around it: controls, marks of direction, and the core's
    letters for bytes that are no text (`folder/named.rs`). */
const NOT_SEEN = /[\u0000-\u001f\u007f-\u009f\u061c\u200b\u200e\u200f\u2028-\u202e\u2060-\u2069\ufeff\u{10f000}-\u{10f7ff}]|^ | $| (?= )/gu
/** A name as it is drawn: what would not show is a sign in its place, so that two names never look the same, and none looks like
    another's. The name itself is never changed. */
export const seen = (name: string) => name.replace(NOT_SEEN, (c) => {
  const n = c.codePointAt(0)!
  return n === 0x20 ? '\u2423' : n < 0x20 ? String.fromCodePoint(0x2400 + n) : n === 0x7f ? '\u2421' : '\ufffd'
})
const FROM_THE_RIGHT = /[\p{Script=Arabic}\p{Script=Hebrew}\p{Script=Syriac}\p{Script=Thaana}\p{Script=Nko}]/u
/** A name inside a sentence: one that is written from right to left keeps its letters together. */
export const told = (name: string) => { const s = seen(name); return FROM_THE_RIGHT.test(s) ? `\u2068${s}\u2069` : s }

/** How the window shows a file, by its name: for a file named in an address, before the core has listed it. */
export function shownAsOf(name: string): ShownAs {
  const ext = extOf(name)
  if (ext === 'md' || ext === 'markdown') return 'markdown'
  if (ext === 'html' || ext === 'htm') return 'html'
  if (['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'avif', 'ico', 'tif', 'tiff'].includes(ext)) return 'image'
  if (ext === 'svg') return 'svg'
  if (ext === 'pdf') return 'pdf'
  if (['mp4', 'webm', 'mov', 'mkv', 'ogv'].includes(ext)) return 'video'
  if (['mp3', 'wav', 'm4a', 'ogg', 'flac'].includes(ext)) return 'audio'
  return 'text'
}
/** A file named by its path alone. */
export const entryAt = (path: string): FolderEntry => ({ name: nameOf(path), path, kind: 'file', shown_as: shownAsOf(path), size: 0, modified: null })

type Kind = [words: string, sign: LucideIcon]
const of = (words: string, sign: LucideIcon, ...ends: string[]): [string, Kind][] => ends.map((e) => [e, [words, sign]])
const code = (words: string, ...ends: string[]) => of(words, FileCode, ...ends)
const KINDS = new Map<string, Kind>([
  ...of('Markdown', FileText, 'md', 'markdown'), ...of('Plain text', FileText, 'txt', 'text'), ...of('Log', FileText, 'log'), ...of('Rich text', FileText, 'rtf'),
  ...of('Word document', FileType, 'doc', 'docx', 'odt'), ...of('Pages document', FileType, 'pages'), ...of('PDF', FileType, 'pdf'), ...of('Book', BookText, 'epub', 'mobi'),
  ...of('Table', FileSpreadsheet, 'csv', 'tsv'), ...of('Spreadsheet', FileSpreadsheet, 'xls', 'xlsx', 'ods', 'numbers'), ...of('Slides', Presentation, 'ppt', 'pptx', 'odp', 'key'),
  ...of('JSON', FileBraces, 'json', 'jsonc', 'json5', 'jsonl', 'ndjson'), ...of('YAML', FileBraces, 'yaml', 'yml'), ...of('TOML', FileBraces, 'toml'), ...of('XML', FileBraces, 'xml'),
  ...of('Settings', FileBraces, 'ini', 'conf', 'cfg', 'env', 'properties'), ...of('Database', Database, 'db', 'sqlite', 'sqlite3'), ...of('SQL', Database, 'sql'),
  ...of('Archive', FileArchive, 'zip', 'gz', 'tgz', 'tar', 'xz', 'txz', 'zst', 'tzst', 'bz2', 'tbz', 'tbz2', '7z', 'rar'), ...of('Shell script', SquareTerminal, 'sh', 'bash', 'zsh', 'fish', 'bat', 'ps1'),
  ...code('Web page', 'html', 'htm'), ...code('Style sheet', 'css', 'scss', 'less'), ...code('JavaScript', 'js', 'mjs', 'cjs', 'jsx'), ...code('TypeScript', 'ts', 'tsx'),
  ...code('Python', 'py'), ...code('Rust', 'rs'), ...code('Go', 'go'), ...code('Java', 'java'), ...code('Kotlin', 'kt'), ...code('Swift', 'swift'), ...code('C', 'c', 'h'),
  ...code('C++', 'cpp', 'hpp', 'cc'), ...code('C#', 'cs'), ...code('Ruby', 'rb'), ...code('PHP', 'php'), ...code('Lua', 'lua'), ...code('Notebook', 'ipynb'), ...code('Chart', 'mmd', 'mermaid'),
  ...of('Canvas', Presentation, 'canvas'), ...of('Font', FileType, 'ttf', 'otf', 'woff', 'woff2'),
  ...of('Program', AppWindow, 'exe', 'msi', 'appimage', 'deb', 'rpm', 'dmg', 'apk'), ...of('Library', File, 'so', 'dll', 'dylib', 'a', 'o'), ...of('Disk image', HardDrive, 'iso', 'img'),
])
const BY_SHOWN: Record<ShownAs, Kind> = {
  markdown: ['Markdown', FileText], html: ['Web page', FileCode], text: ['Text', FileText], image: ['Picture', Image], svg: ['Drawing', Image], pdf: ['PDF', FileType],
  video: ['Video', Film], audio: ['Sound', Music], other: ['File', File],
}
type Thing = Pick<FolderEntry, 'name' | 'kind' | 'shown_as'>

export function signOf(e: Thing): LucideIcon {
  if (e.kind === 'folder') return Folder
  return KINDS.get(extOf(e.name))?.[1] ?? BY_SHOWN[e.shown_as ?? 'other'][1]
}
/** What it is, in one or two words: "Folder", "Markdown", "PNG picture". */
export function kindOf(e: Thing): string {
  if (e.kind === 'folder') return 'Folder'
  const ext = extOf(e.name), known = KINDS.get(ext)
  if (known) return known[0]
  const [words] = BY_SHOWN[e.shown_as ?? 'other']
  if (!ext || ext.length > 5) return words
  return e.shown_as === 'image' || e.shown_as === 'video' || e.shown_as === 'audio' || e.shown_as === 'other' || !e.shown_as ? `${ext.toUpperCase()} ${words.toLowerCase()}` : words
}

/** Text that reads as prose, whose long lines are wrapped. Code is not. */
export const PROSE = /\.(txt|text|log)$/i
/** A chart by itself, in Mermaid. */
export const CHART = /\.(mmd|mermaid)$/i
/** Rows and columns, shown as a table. */
export const TABLE = /\.(csv|tsv)$/i
/** A picture no browser draws, but the core makes small. */
export const TIFF = /\.tiff?$/i
/** What Demido unpacks. */
export const ARCHIVE = /\.(zip|tar|tgz|tbz2?|txz|tzst|gz|bz2|xz|zst)$/i
/** Cards on a board: JSON Canvas, as Obsidian writes them. */
export const CANVAS = /\.canvas$/i
/** A picture that can be the wallpaper (DECISIONS I12). */
export const WALLPAPER = /\.(jpe?g|png|webp|avif|gif|bmp)$/i

/** A name no other thing in the folder has: "plan copy.md", then "plan copy 2.md"; without a word, "plan 2.md". */
export function freeName(name: string, taken: ReadonlySet<string>, word = 'copy'): string {
  if (!taken.has(name)) return name
  const stem = stemOf(name), end = name.slice(stem.length)
  for (let n = word ? 1 : 2; ; n++) {
    const next = `${stem}${word && ` ${word}`}${n > 1 ? ` ${n}` : ''}${end}`
    if (!taken.has(next)) return next
  }
}

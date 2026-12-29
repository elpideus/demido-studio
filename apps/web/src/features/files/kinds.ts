/* What a file is, in words and as a sign: by its name, as every file manager tells it. */
import type { LucideIcon } from 'lucide-react'
import { BookText, Database, File, FileArchive, FileBraces, FileCode, FileSpreadsheet, FileText, FileType, Film, Folder, Image, Music, Presentation, SquareTerminal } from 'lucide-react'
import type { FolderEntry, ShownAs } from '@/data/session-files'

/** A name's ending, in small letters and without its dot; none for a name that only begins with a dot. */
export const extOf = (name: string) => { const at = name.lastIndexOf('.'); return at > 0 ? name.slice(at + 1).toLowerCase() : '' }
/** A name without its ending: what a person changes when they rename. */
export const stemOf = (name: string) => { const at = name.lastIndexOf('.'); return at > 0 ? name.slice(0, at) : name }
export const nameOf = (path: string) => path.slice(path.lastIndexOf('/') + 1)
export const parentOf = (path: string) => path.split('/').slice(0, -1).join('/')
export const joined = (folder: string, name: string) => (folder ? `${folder}/${name}` : name)

/** How the window shows a file, by its name: for a file named in an address, before the core has listed it. */
export function shownAsOf(name: string): ShownAs {
  const ext = extOf(name)
  if (ext === 'md' || ext === 'markdown') return 'markdown'
  if (ext === 'html' || ext === 'htm') return 'html'
  if (['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'avif'].includes(ext)) return 'image'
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
  ...of('Archive', FileArchive, 'zip', 'gz', 'tgz', 'tar', 'xz', 'zst', 'bz2', '7z', 'rar'), ...of('Shell script', SquareTerminal, 'sh', 'bash', 'zsh', 'fish', 'bat', 'ps1'),
  ...code('Web page', 'html', 'htm'), ...code('Style sheet', 'css', 'scss', 'less'), ...code('JavaScript', 'js', 'mjs', 'cjs', 'jsx'), ...code('TypeScript', 'ts', 'tsx'),
  ...code('Python', 'py'), ...code('Rust', 'rs'), ...code('Go', 'go'), ...code('Java', 'java'), ...code('Kotlin', 'kt'), ...code('Swift', 'swift'), ...code('C', 'c', 'h'),
  ...code('C++', 'cpp', 'hpp', 'cc'), ...code('C#', 'cs'), ...code('Ruby', 'rb'), ...code('PHP', 'php'), ...code('Lua', 'lua'), ...code('Notebook', 'ipynb'), ...code('Chart', 'mmd', 'mermaid'),
  ...of('Canvas', Presentation, 'canvas'), ...of('Font', FileType, 'ttf', 'otf', 'woff', 'woff2'),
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

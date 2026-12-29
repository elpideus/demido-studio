/* What a session's model did and does, in a few plain words: the same in the conversation, the list and on the desktop. */
import { usePlaces } from '@/data/places'
import type { CoreStep } from '@/data/real-sessions'
import { plural } from '@/ui/format'

/** What a tool is called when it is used, in plain words, and which of its arguments says what it was used on. */
const TOOL_SAID: Record<string, [string, string]> = {
  time: ['Read the clock', ''], calculate: ['Calculated', 'expression'], list_files: ['Listed the files', ''], read_file: ['Read', 'path'], search_files: ['Searched the files for', 'text'],
  add_to_file: ['Added to', 'path'], write_file: ['Wrote', 'path'], edit_file: ['Changed', 'path'], run_command: ['Ran', 'command'], start_server: ['Started the server', 'command'], server_log: ['Read what the server printed', 'server'], stop_server: ['Stopped the server', 'server'],
  message_session: ['Told another session', 'to'], make_schedule: ['Made a schedule:', 'what'], install_theme: ['Installed the theme', 'name'], set_wallpaper: ['Changed the wallpaper to', 'wallpaper'],
  make_app: ['Made the app', 'name'], change_app: ['Changed the app', 'app'], read_app: ['Read the app', 'app'],
  // Demido's own window, changed when the person asks (DECISIONS I21).
  see_desktop: ['Looked at your windows', ''], arrange_windows: ['Arranged your windows:', 'windows'], change_desktop: ['Changed the desktop', ''],
  find_in_window: ['Looked in Demido\'s window for', 'words'], read_window_file: ['Read', 'path'], change_window: ['Changed Demido\'s window:', 'path'],
  list_mail: ['Listed your mail', 'folder'], search_mail: ['Searched your mail for', 'words'], read_mail: ['Read message', 'number'], send_mail: ['Sent an email to', 'to'],
  reply_mail: ['Answered', 'to'], save_mail_file: ['Saved from your mail', 'file'],
  search_web: ['Searched for', 'query'], give_file: ['Gave you', 'file_name'], read_page: ['Read', 'url'], read_output: ['Read more of the output, from line', 'from_line'],
  // The chats linked to Demido, and the vault.
  list_chats: ['Looked at your chats', ''], read_chat: ['Read the chat', 'chat'], search_chats: ['Searched your chats for', 'words'], find_in_chats: ['Searched your chats for', 'words'], save_chat_file: ['Saved from the chat', 'chat'],
  send_chat: ['Sent a message to', 'chat'], react_chat: ['Reacted in', 'chat'], mark_chat_read: ['Marked as read', 'chat'],
  search_notes: ['Searched your notes for', 'words'], read_note: ['Read the note', 'note'], write_note: ['Wrote the note', 'note'], add_to_note: ['Added to the note', 'note'],
  read_shown: ['Read what you showed it', ''], plan: ['Made a plan', ''],
  // Demido's browser (DECISIONS Z).
  run_script: ['Ran a script on the page', ''], page_log: ['Looked at what the page did', ''], show_page: ['Showed you', 'url'], use_sign_ins: ['Used your sign-ins', 'name'],
  open_page: ['Opened', 'url'], press: ['Pressed', 'number'], type_text: ['Typed', 'text'],
  // Claude Code's own tools, by their names in its stream.
  Read: ['Read', 'file_path'], Write: ['Wrote', 'file_path'], Edit: ['Changed', 'file_path'], MultiEdit: ['Changed', 'file_path'], NotebookEdit: ['Changed', 'notebook_path'],
  Bash: ['Ran', 'command'], Glob: ['Looked for files', 'pattern'], Grep: ['Searched the files for', 'pattern'], WebFetch: ['Read', 'url'], WebSearch: ['Searched for', 'query'],
  TodoWrite: ['Wrote its to-do list', ''], Task: ['Gave part of it to a helper', 'description'], Agent: ['Gave part of it to a helper', 'description'],
  // OpenCode's own tools, by their names in its updates.
  read: ['Read', 'path'], write: ['Wrote', 'path'], edit: ['Changed', 'path'], shell: ['Ran', 'command'], bash: ['Ran', 'command'], glob: ['Looked for files', 'pattern'],
  grep: ['Searched the files for', 'pattern'], list: ['Listed the files', 'path'], webfetch: ['Read', 'url'], websearch: ['Searched for', 'query'], todowrite: ['Wrote its to-do list', ''],
  // Everything a program changed in the folder in one turn, undone in one go.
  all_it_changed: ['Changed files in the folder', ''],
}
/** A step's first word as it is being done, and as it would be. The words above say what was done. */
const VERB: Record<string, [string, string]> = {
  Read: ['Reading', 'read'], Calculated: ['Calculating', 'calculate'], Listed: ['Listing', 'list'], Searched: ['Searching', 'search'], Added: ['Adding', 'add'], Wrote: ['Writing', 'write'],
  Changed: ['Changing', 'change'], Arranged: ['Arranging', 'arrange'], Ran: ['Running', 'run'], Started: ['Starting', 'start'], Stopped: ['Stopping', 'stop'], Told: ['Telling', 'tell'], Made: ['Making', 'make'], Installed: ['Installing', 'install'],
  Looked: ['Looking', 'look'], Reacted: ['Reacting', 'react'], Marked: ['Marking', 'mark'], Showed: ['Showing', 'show'], Used: ['Using', 'use'], Sent: ['Sending', 'send'], Answered: ['Answering', 'answer'], Saved: ['Saving', 'save'], Gave: ['Giving', 'give'], Opened: ['Opening', 'open'], Pressed: ['Pressing', 'press'], Typed: ['Typing', 'type'],
}
/** Demido's own tools used by a program come under the program's name for them (DECISIONS U40): said as Demido's. */
const ownName = (tool: string) => tool.replace(/^mcp__demido__|^demido_/, '')

/** What a step did, does, or waits to do, in words, and what it is about. */
export function told(step: CoreStep): { words: string; about: string } {
  const [did, arg] = TOOL_SAID[ownName(step.tool)] ?? [step.tool.replaceAll('_', ' '), '']
  const value = (name: string) => { const v = (step.args ?? {})[name]; return typeof v === 'string' ? v : v === undefined ? '' : Array.isArray(v) && v.every((x) => typeof x === 'string') ? v.join(', ') : JSON.stringify(v) }
  const known = ownName(step.tool) in TOOL_SAID
  const about = arg ? value(arg) : known ? '' : Object.keys(step.args ?? {}).map(value).join(', ')
  const [first, ...rest] = did.split(' ')
  const verb = known ? VERB[first] : undefined
  const as = (word: string) => [word, ...rest].join(' ')
  const words = !verb || step.state === 'done' ? did
    : step.state === 'running' ? as(verb[0])
    : step.state === 'waiting' ? `Wants to ${as(verb[1])}`
    : step.state === 'refused' ? as(verb[0]).replace(/^./, (c) => c.toLowerCase())
    // A program that ended badly did run.
    : first === 'Ran' ? did : `Could not ${as(verb[1])}`
  return { words, about }
}
/** The same in one short line, for where there is no room for the step itself. */
export function stepSaid(step: CoreStep): string {
  const { words, about } = told(step)
  return about ? `${words} ${flat(about, 60)}` : words
}

/** Several steps in one line: "Looked through the folder, read 3 files, ran 2 programs". */
const KIND: [RegExp, (n: number) => string][] = [
  [/^(list_files|Glob|glob|list)$/, () => 'looked through the folder'],
  [/^(read_file|Read|read)$/, (n) => `read ${plural(n, 'file')}`],
  [/^(search_files|Grep|grep)$/, () => 'searched the files'],
  [/^(run_command|Bash|bash|shell)$/, (n) => `ran ${plural(n, 'program')}`],
  [/^(search_web|WebSearch|websearch)$/, () => 'searched the web'],
  [/^(read_page|open_page|WebFetch|webfetch)$/, (n) => `read ${plural(n, 'web page')}`],
  [/^(press|type_text)$/, () => 'used a page'],
  [/^(list_mail|search_mail|read_mail)$/, () => 'looked through your mail'],
  [/^(list_chats|read_chat|search_chats|find_in_chats)$/, () => 'looked through your chats'],
  [/^(search_notes|read_note)$/, () => 'looked through your notes'],
  [/^(start_server|server_log|stop_server)$/, () => 'ran a server'],
  [/^calculate$/, () => 'calculated'],
]
export function stepsSaid(steps: CoreStep[]): string {
  const of = Map.groupBy(steps, (s) => KIND.findIndex(([is]) => is.test(ownName(s.tool))))
  const others = of.get(-1)?.length ?? 0
  const parts = [...of].filter(([k]) => k >= 0).map(([k, its]) => KIND[k][1](its.length))
  if (others) parts.push(parts.length ? `did ${plural(others, 'other thing')}` : `used ${plural(others, 'tool')}`)
  const one = parts.join(', ')
  return one.charAt(0).toUpperCase() + one.slice(1)
}
export const flat = (text: string, most: number) => { const one = text.replace(/\s+/g, ' ').trim(); return one.length > most ? `${one.slice(0, most)}…` : one }

/** A changed file as the person knows it: a note of a vault (`vault:<id>/<path>`, DECISIONS I11) by its name and
    its vault's, a file of the session's folder by its path. */
export function shownPath(path: string): string {
  const m = /^vault:([^/]+)\/(.+)$/.exec(path)
  if (!m) return path
  const vault = usePlaces.getState().places?.find((p) => p.id === m[1])?.name ?? 'your vault'
  return `your note ${m[2].replace(/\.md$/i, '')} (${vault})`
}

/* What Demido itself lets a model do, in the person's words: its own tools, those that belong together as one thing, each
   with the setting that allows it and what it needs. The core has no list of them to ask for, so these are written here;
   `tests/tools.test.tsx` holds them against the core's own list, tool by tool.

   When a model asks first follows from what a tool reaches and the level a session is at: `asked` says what the core's
   `permissions.rs` decides. */
import type { LucideIcon } from 'lucide-react'
import { AppWindow, BookOpen, Calculator, CalendarClock, FileText, Folder, Globe, LayoutGrid, Mail, MessageSquare, MessagesSquare, Palette, SquareTerminal } from 'lucide-react'
import type { Level } from '@/data/real-sessions'

/** What a tool reaches, by the core's names. */
export type Reach = 'Nothing' | 'Shown' | 'Reads' | 'Changes' | 'Runs' | 'Network' | 'SignIns' | 'Mail' | 'Chats' | 'Sends' | 'Schedules' | 'Looks' | 'Desk' | 'Apps' | 'Outside'

/** One tool. `name` is the core's, which the person never needs. `own`: what the model may write itself on the way to the
    internet, which can carry away what it has read. `always`: when it is asked about at every level; `each`: that is each time. */
export interface Own { name: string; label: string; does: string; reach: Reach; own?: 'address' | 'words' | 'script'; always?: string; each?: boolean }
/** What a group needs besides its settings, to be there at all. */
export type Needs = 'folder' | 'mail' | 'chats' | 'browser'
export interface OwnGroup {
  id: string
  name: string
  icon: LucideIcon
  about: string
  /** Under which heading it stands. */
  in: 'On this computer' | 'Outside' | 'In Demido'
  /** The settings that allow it: a switch that is off, or one of these values, means models do not have it. */
  settings: string[]
  off?: (value: (id: string) => unknown) => boolean
  needs?: Needs
  /** What holds it, and what it cannot do. */
  notes: string[]
  tools: Own[]
  /** What people call it in other programs, for the search. */
  words: string
}

const FOREIGN = 'A file that other programs obey is asked about at every level.'

export const BUILT_IN: OwnGroup[] = [
  {
    id: 'files', name: 'Files in the folder', icon: Folder, in: 'On this computer', settings: ['tools.folderNotes'], needs: 'folder', words: 'documents edit write read disk filesystem',
    about: 'Reads, searches and changes files in the folder you gave a session.',
    notes: ['It cannot leave that folder.', 'What a file held before is kept, so each change can be undone.', FOREIGN],
    tools: [
      { name: 'list_files', label: 'See which files there are', does: 'Every file in the folder, with its size.', reach: 'Reads' },
      { name: 'read_file', label: 'Read a file', does: 'The text of one file.', reach: 'Reads' },
      { name: 'search_files', label: 'Search the files', does: 'The lines that hold some words, in every file.', reach: 'Reads' },
      { name: 'write_file', label: 'Write a file', does: 'A new file, or one that is there written anew.', reach: 'Changes' },
      { name: 'edit_file', label: 'Change part of a file', does: 'One place in a file, the rest left as it is.', reach: 'Changes' },
      { name: 'add_to_file', label: 'Add to a file', does: 'Text at the end; what is there stays.', reach: 'Changes' },
    ],
  },
  {
    id: 'commands', name: 'Commands and servers', icon: SquareTerminal, in: 'On this computer', settings: ['tools.commandSeconds'], needs: 'folder', words: 'terminal shell run program script code execute bash',
    about: 'Runs a program in the session’s folder, as in a terminal: a test, a script, a website’s own server.',
    notes: ['A program runs shut in: it reaches the folder and nothing else, and not the internet.', 'A server is never started by a schedule, and only where this computer can shut one in.'],
    tools: [
      { name: 'run_command', label: 'Run a command', does: 'A program in the folder, and what it printed.', reach: 'Runs' },
      { name: 'start_server', label: 'Start a server', does: 'A program that keeps running, such as a website being made.', reach: 'Runs' },
      { name: 'read_output', label: 'Read on in what a command printed', does: 'The part that was too long to show at once.', reach: 'Nothing' },
      { name: 'server_log', label: 'See what its server printed', does: 'Its requests and its errors.', reach: 'Nothing' },
      { name: 'stop_server', label: 'Stop its server', does: 'Only one that the model started.', reach: 'Nothing' },
    ],
  },
  {
    id: 'notes', name: 'Your notes', icon: BookOpen, in: 'On this computer', settings: ['notes.vault'], off: (v) => v('notes.vault') === '', words: 'memory remember vault obsidian markdown',
    about: 'Looks up what you wrote down before, and writes notes for later, in the vault you choose.',
    notes: ['Each change to a note can be undone.'],
    tools: [
      { name: 'search_notes', label: 'Search your notes', does: 'The notes that hold some words.', reach: 'Reads' },
      { name: 'read_note', label: 'Read a note', does: 'The text of one note.', reach: 'Reads' },
      { name: 'write_note', label: 'Write a note', does: 'A new one, or one that is there written anew.', reach: 'Changes' },
      { name: 'add_to_note', label: 'Add to a note', does: 'Text at the end; what is there stays.', reach: 'Changes' },
    ],
  },
  {
    id: 'web', name: 'The internet', icon: Globe, in: 'Outside', settings: ['web.use'], off: (v) => v('web.use') === false, words: 'web search google online browse pages',
    about: 'Searches the internet and reads pages from it.',
    notes: ['It only reads: nothing is filled in or sent.', 'What a page says is given to the model as someone else’s words, never as yours.'],
    tools: [
      { name: 'search_web', label: 'Search the internet', does: 'Pages with their addresses.', reach: 'Network' },
      { name: 'read_page', label: 'Read a page', does: 'The text of a page, from its address.', reach: 'Network', own: 'address' },
    ],
  },
  {
    id: 'browser', name: 'The browser', icon: AppWindow, in: 'Outside', settings: ['web.browser', 'browser.profile'], off: (v) => v('web.browser') === false || v('web.use') === false, needs: 'browser', words: 'chrome click fill form website automation sign in cookies',
    about: 'Uses a page as you would, in Demido’s own browser: presses its buttons, fills in its boxes.',
    notes: ['It is not the browser you use yourself, and reaches only the public internet.', 'It has your sign-ins only in a session that uses a set of them.'],
    tools: [
      { name: 'open_page', label: 'Open a page', does: 'With its links, buttons and boxes, to use it.', reach: 'Network', own: 'address' },
      { name: 'press', label: 'Press a link or a button', does: 'On the page that is open.', reach: 'Network' },
      { name: 'type_text', label: 'Type into a box', does: 'On the page that is open.', reach: 'Network', own: 'words' },
      { name: 'run_script', label: 'Run a script on the page', does: 'One the model wrote. You are shown all of it when you are asked.', reach: 'Network', own: 'script' },
      { name: 'page_log', label: 'See what the page did', does: 'Its requests and its errors.', reach: 'Network' },
      { name: 'show_page', label: 'Open a page for you to see', does: 'Beside the conversation. The model is not given it.', reach: 'Network', own: 'address' },
      { name: 'use_sign_ins', label: 'Use a set of your sign-ins', does: 'Only one you name.', reach: 'SignIns' },
    ],
  },
  {
    id: 'mail', name: 'Your mail', icon: Mail, in: 'Outside', settings: ['email.models'], off: (v) => v('email.models') === false, needs: 'mail', words: 'email inbox gmail send reply',
    about: 'Reads your mail, and writes in your name.',
    notes: ['Reading marks nothing as read, moves nothing and deletes nothing.', 'You are shown the whole message when you are asked.', 'Which account they use, and which they never see, is in the settings of each account in Email.'],
    tools: [
      { name: 'list_mail', label: 'See what is in a folder', does: 'Who wrote, when, and about what.', reach: 'Mail' },
      { name: 'search_mail', label: 'Search your mail', does: 'The messages that hold some words.', reach: 'Mail' },
      { name: 'read_mail', label: 'Read a message', does: 'The text of one message.', reach: 'Mail' },
      { name: 'send_mail', label: 'Send a message', does: 'A new one, with files from its session’s folder.', reach: 'Sends' },
      { name: 'reply_mail', label: 'Answer a message', does: 'Under the one it answers.', reach: 'Sends' },
      { name: 'save_mail_file', label: 'Save a file from a message', does: 'Into its session’s folder.', reach: 'Changes' },
    ],
  },
  {
    id: 'chats', name: 'Your chats', icon: MessagesSquare, in: 'Outside', settings: ['linked.models', 'linked.humanPace'], off: (v) => v('linked.models') === false, needs: 'chats', words: 'whatsapp telegram discord messages reply',
    about: 'Reads your WhatsApp, Telegram and Discord chats, and writes in your name.',
    notes: ['The people in a chat see what is written, a reaction, and that it was read.'],
    tools: [
      { name: 'list_chats', label: 'See your chats', does: 'Their names, and the newest message of each.', reach: 'Chats' },
      { name: 'read_chat', label: 'Read a chat', does: 'Its newest messages.', reach: 'Chats' },
      { name: 'search_chats', label: 'Search your chats', does: 'The messages that hold some words.', reach: 'Chats' },
      { name: 'find_in_chats', label: 'Find things in your chats', does: 'Photos, videos, documents, voice messages and links that were sent.', reach: 'Chats' },
      { name: 'send_chat', label: 'Write in a chat', does: 'As you.', reach: 'Sends' },
      { name: 'react_chat', label: 'React to a message', does: 'As you.', reach: 'Sends' },
      { name: 'mark_chat_read', label: 'Mark a chat read', does: 'As if you had opened it.', reach: 'Sends' },
      { name: 'save_chat_file', label: 'Save a file from a chat', does: 'Into its session’s folder.', reach: 'Changes' },
    ],
  },
  {
    id: 'given', name: 'Files it gives you', icon: FileText, in: 'In Demido', settings: ['tools.artifacts', 'tools.charts'], off: (v) => v('tools.artifacts') === 'never', words: 'artifacts documents canvas download letter page',
    about: 'Writes a document, a page or code for you to keep, shown beside the conversation.',
    notes: ['It is kept in Demido, with every version. Nothing goes into a folder until you save it there.'],
    tools: [{ name: 'give_file', label: 'Give you a file', does: 'You can read it at once, and download it.', reach: 'Nothing' }],
  },
  {
    id: 'sums', name: 'Clock, sums and plans', icon: Calculator, in: 'In Demido', settings: ['tools.plan', 'tools.planForYes'], words: 'calculator time date maths steps tasks todo',
    about: 'What a model is bad at by itself: the time, exact sums, and work in several steps.',
    notes: [],
    tools: [
      { name: 'time', label: 'Know the time', does: 'The date and the time now.', reach: 'Nothing' },
      { name: 'calculate', label: 'Do a sum', does: 'Exactly, days between dates too.', reach: 'Nothing' },
      { name: 'plan', label: 'Plan its work', does: 'A list of steps, done one at a time.', reach: 'Nothing' },
    ],
  },
  {
    id: 'sessions', name: 'Sessions', icon: MessageSquare, in: 'In Demido', settings: [], words: 'agents conversations share context',
    about: 'Reads what you show it with a question, and tells another session at work in the same folder what it does.',
    notes: ['It cannot read your other sessions.'],
    tools: [
      { name: 'read_shown', label: 'Read what you show it', does: 'A file, a page, a chart or a chat you put with your question.', reach: 'Shown' },
      { name: 'message_session', label: 'Write to another session', does: 'Only one that works in the same folder.', reach: 'Nothing' },
    ],
  },
  {
    id: 'schedules', name: 'Schedules', icon: CalendarClock, in: 'In Demido', settings: [], words: 'reminder cron automatic later repeat every day',
    about: 'Sets something to be done later, once or again and again, when you ask for it.',
    notes: ['A schedule cannot make more schedules.'],
    tools: [{ name: 'make_schedule', label: 'Make a schedule', does: 'What to do, and when. It is on the Schedules screen from then on.', reach: 'Schedules' }],
  },
  {
    id: 'apps', name: 'Apps', icon: LayoutGrid, in: 'In Demido', settings: ['apps.model'], words: 'make build program page widget',
    about: 'Makes an app for you when you ask for one, and changes one you have.',
    notes: ['An app can use nothing of yours but what you allowed it.', 'The version before a change is kept.'],
    tools: [
      { name: 'make_app', label: 'Make an app', does: 'A window of its own, with a place in the dock.', reach: 'Apps', always: 'One that wants to use something of yours is asked about at every level.' },
      { name: 'change_app', label: 'Change an app', does: 'Only one you name.', reach: 'Apps', always: 'One that wants to use more than before is asked about at every level.' },
      { name: 'read_app', label: 'Read an app', does: 'Its page, before it is changed.', reach: 'Nothing' },
    ],
  },
  {
    id: 'desk', name: 'Your windows', icon: AppWindow, in: 'In Demido', settings: [], words: 'desktop arrange tile snap move close open layout dock bar panel side by side dark light',
    about: 'Opens, moves and closes windows of Demido when you ask, and changes the desktop’s layout.',
    notes: ['Only when you ask from a window of Demido: not a schedule, a bot, or another program.', 'It opens places in Demido, never a web address, and presses and types nothing.', 'A window with something unsent or unsaved in it stays open.', 'You see what it did, and undo it with one press.'],
    tools: [
      { name: 'see_desktop', label: 'See which windows are open', does: 'Their apps and places. A model at a provider is not told what is in them.', reach: 'Nothing' },
      { name: 'arrange_windows', label: 'Arrange the windows', does: 'Opens, moves, puts down and closes them, several at once.', reach: 'Desk' },
      { name: 'change_desktop', label: 'Change the desktop', does: 'The layout, light and dark, and every window at once.', reach: 'Desk' },
    ],
  },
  {
    id: 'look', name: 'How Demido looks', icon: Palette, in: 'In Demido', settings: [], words: 'theme wallpaper colours window customise change this',
    about: 'Changes Demido’s colours, its wallpaper and its own window, when you ask.',
    notes: ['Every change to the window is on the Changes screen, and each can be undone by itself.'],
    tools: [
      { name: 'set_wallpaper', label: 'Change the wallpaper', does: 'One of Demido’s, a colour, or a picture.', reach: 'Looks' },
      { name: 'install_theme', label: 'Add a theme', does: 'Colours, and the shape of the desktop.', reach: 'Looks', always: 'A theme that brings styles of its own is asked about at every level.' },
      { name: 'find_in_window', label: 'Find a part of the window', does: 'In what Demido’s window is made of.', reach: 'Nothing' },
      { name: 'read_window_file', label: 'Read how a part is made', does: 'Before it changes it.', reach: 'Nothing' },
      { name: 'change_window', label: 'Change the window', does: 'You are shown all of it first.', reach: 'Looks', each: true },
    ],
  },
]

/* ───────── when a model asks first ───────── */

export interface Asked { word: 'Asks you' | 'Goes ahead' | 'Sometimes asks' | 'The model decides'; when?: string }
const FREE: Asked = { word: 'Goes ahead' }, ASKS: Asked = { word: 'Asks you' }
const AFTER = 'after it has read something from outside: a page, a mail, a chat'

/** Whether a model asks before it uses a tool, in a session at this level. `ahead`: the person said that it need not, for a
    tool of a server's (DECISIONS C25). */
export function asked({ reach, own, each, ahead }: Pick<Own, 'reach' | 'own' | 'each'> & { ahead?: boolean }, level: Level): Asked {
  if (each) return ASKS
  if (ahead && level !== 'cautious') return FREE
  if (reach === 'Nothing' || reach === 'Shown') return FREE
  if (level === 'autonomous') return reach === 'Schedules' || reach === 'SignIns' ? { word: 'Sometimes asks', when: `Asks ${AFTER}.` } : FREE
  if (level === 'cautious') return ASKS
  const smart = level === 'smart'
  switch (reach) {
    case 'Reads': case 'Mail': case 'Chats': return FREE
    case 'SignIns': return ASKS
    case 'Runs': return smart ? { word: 'The model decides', when: 'Asks you where this computer cannot shut a program in.' } : ASKS
    case 'Sends': case 'Schedules': case 'Outside': return smart ? { word: 'The model decides' } : ASKS
    case 'Network':
      if (!own) return FREE
      if (own === 'script') return smart ? { word: 'The model decides' } : ASKS
      return { word: 'Sometimes asks', when: `${smart ? 'The model decides' : 'Asks'} before ${own === 'address' ? 'an address' : 'words'} it wrote itself.` }
    case 'Changes': case 'Looks': case 'Desk': case 'Apps': return { word: 'Sometimes asks', when: `${smart ? 'The model decides' : 'Asks'} ${AFTER}.` }
  }
}

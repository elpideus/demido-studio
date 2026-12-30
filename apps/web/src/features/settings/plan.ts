/* How the settings are laid out: which categories there are, in what order and under what name, what stands together in
   one, and the sign of each setting. The settings themselves come from the core and from the features; one that is not
   named here is shown all the same, at the end of its category, and a category that is not is under "Demido". */
import type { LucideIcon } from 'lucide-react'
import {
  Box,
  ALargeSmall, AppWindow, AudioLines, BellRing, Blocks, BookOpen, Brain, CalendarClock, ChartCandlestick, ChartNoAxesColumn, Clock, Cloud, Coins, Contrast, Cpu, Download, Eye, FileBadge,
  FileKey, FileText, FlaskConical, FolderCog, FolderDown, FolderOpen, Gauge, GitFork, Globe, History, House, IdCard, Image, Keyboard, KeyRound, Languages, LayoutPanelLeft, ListChecks, ListTodo, Mail, MailOpen,
  MemoryStick, MessageCircle, MessageSquare, Mic, Monitor, MonitorUp, MoveRight, Network, NotebookText, Palette, PanelsTopLeft, Pencil, PenLine, Pin, Power, RefreshCw, Replace, Rocket, Ruler, Scaling,
  ScanEye, ScrollText, Search, SearchCheck, Server, Share2, Shield, ShieldCheck, SlidersHorizontal, Sparkles, SquareTerminal, Sun, SwatchBook, Tag, Timer, Users, Wrench,
  MessagesSquare, Undo2,
} from 'lucide-react'

export interface Category {
  id: string
  icon: LucideIcon
  /** Its name here, where the core's own is longer or in the core's words. */
  title?: string
  /** All it holds is the way to a window of its own: choosing it opens that window. */
  leads?: string
  /** What stands together, under a heading of its own. Those left out come first, without one. */
  parts?: { title: string; ids: string[] }[]
}

export const GROUPS: { title: string; categories: Category[] }[] = [
  {
    title: 'You',
    categories: [
      {
        id: 'appearance', icon: Palette,
        parts: [
          { title: 'Colour and text', ids: ['appearance.theme', 'appearance.accent', 'appearance.textSize'] },
          { title: 'Desktop', ids: ['appearance.desktop', 'appearance.home', 'appearance.wallpaperFit', 'appearance.wallpaperDim'] },
        ],
      },
      { id: 'sessions', icon: MessageSquare },
      { id: 'signin', icon: ShieldCheck, leads: '/signing-in' },
    ],
  },
  {
    title: 'Models',
    categories: [
      {
        id: 'models', icon: Cpu,
        parts: [
          { title: 'Memory', ids: ['models.idleUnload', 'models.reserve', 'models.context'] },
          { title: 'Where they are', ids: ['models.downloadTo', 'models.folders', 'models.downloadsAtOnce', 'models.newer'] },
          { title: 'What they can do', ids: ['models.describedBy', 'models.tryTools'] },
          { title: 'For other programs', ids: ['models.give', 'models.giveBeyond', 'models.giveLoads', 'models.giveOrigins'] },
        ],
      },
      { id: 'permissions', icon: Shield, title: 'When to ask you' },
      { id: 'context', icon: Brain, title: 'Long conversations' },
      {
        id: 'tools', icon: Wrench,
        parts: [
          { title: 'Tools', ids: ['tools.use', 'tools.auto_update', 'tools.audit'] },
          { title: 'What a model is shown and may make', ids: ['tools.folderNotes', 'tools.charts', 'tools.artifacts', 'tools.commandSeconds'] },
          { title: 'Tasks', ids: ['tools.plan', 'tools.planForYes'] },
        ],
      },
      {
        id: 'agents', icon: GitFork,
        parts: [
          { title: 'Copying work', ids: ['agents.freshContext', 'agents.choose', 'agents.fastForCopying', 'agents.copyingModel'] },
          { title: 'Thinking work', ids: ['agents.thinkingModel'] },
          { title: 'What agents may use', ids: ['agents.models', 'agents.providers', 'agents.monthlyLimit', 'agents.swapAtMost'] },
        ],
      },
      { id: 'providers', icon: Cloud },
    ],
  },
  {
    title: 'Apps',
    categories: [
      {
        id: 'web', icon: Globe,
        parts: [
          { title: 'Reading', ids: ['web.use', 'web.name', 'web.local'] },
          { title: 'Where a model searches', ids: ['web.engines', 'web.exa', 'web.duckduckgo', 'web.mwmbl', 'web.wikipedia', 'web.language'] },
          { title: 'With a key or a server of yours', ids: ['web.brave', 'web.exaKey', 'web.tavily', 'web.searxng'] },
        ],
      },
      { id: 'browser', icon: AppWindow },
      { id: 'email', icon: Mail },
      { id: 'linked', icon: MessageCircle, title: 'Chats' },
      { id: 'notes', icon: BookOpen, title: 'Notes' },
      { id: 'markets', icon: ChartCandlestick },
      { id: 'voice', icon: AudioLines },
      { id: 'apps', icon: Blocks, title: 'Apps of your own' },
    ],
  },
  {
    title: 'Demido',
    categories: [
      { id: 'desktop', icon: Monitor, title: 'On this computer' },
      {
        id: 'server', icon: Server, title: 'From elsewhere',
        parts: [
          { title: 'This computer', ids: ['server.address', 'server.startWithComputer'] },
          { title: 'Other devices', ids: ['server.remote', 'server.names', 'server.tls', 'server.acmeEmail', 'server.tlsCert', 'server.tlsKey'] },
        ],
      },
      { id: 'updates', icon: RefreshCw },
      { id: 'events', icon: ScrollText, title: 'The log' },
    ],
  },
]
/** For a category nobody has placed yet. */
export const OTHER: LucideIcon = SlidersHorizontal

/** What a setting is about, at a glance. */
export const SIGNS: Record<string, LucideIcon> = {
  'appearance.theme': Sun, 'appearance.accent': SwatchBook, 'appearance.textSize': ALargeSmall, 'appearance.desktop': PanelsTopLeft, 'appearance.home': House, 'appearance.wallpaperFit': Scaling,
  'appearance.wallpaperDim': Contrast, 'appearance.look': Palette, 'appearance.layout': LayoutPanelLeft, 'appearance.dock': Pin, 'appearance.wallpaper': Image,
  'sessions.model': Box, 'sessions.name': Tag, 'signin.open': KeyRound,
  'models.idleUnload': Timer, 'models.reserve': MemoryStick, 'models.context': Ruler, 'models.downloadTo': FolderDown, 'models.folders': FolderOpen, 'models.describedBy': ScanEye, 'models.tryTools': FlaskConical,
  'models.downloadsAtOnce': Download, 'models.newer': History, 'models.give': Share2, 'models.giveBeyond': Network, 'models.giveLoads': Power, 'models.giveOrigins': AppWindow,
  'permissions.level': Shield, 'context.autoCompact': Replace, 'context.compactAt': Gauge,
  'tools.use': Wrench, 'tools.auto_update': RefreshCw, 'tools.audit': ShieldCheck, 'tools.folderNotes': FolderCog, 'tools.charts': ChartNoAxesColumn, 'tools.artifacts': FileText, 'tools.commandSeconds': SquareTerminal,
  'tools.plan': ListTodo, 'tools.planForYes': ListChecks,
  'agents.freshContext': Sparkles, 'agents.choose': SearchCheck, 'agents.fastForCopying': Rocket, 'agents.copyingModel': MoveRight, 'agents.thinkingModel': Brain, 'agents.models': Cpu, 'agents.providers': Cloud,
  'agents.monthlyLimit': Coins, 'agents.swapAtMost': Clock,
  'providers.monthlyLimit': Coins, 'providers.answerLimit': BellRing,
  'web.use': Globe, 'web.name': IdCard, 'web.local': Network, 'web.engines': Search, 'web.exa': Search, 'web.duckduckgo': Search, 'web.mwmbl': Search, 'web.wikipedia': BookOpen, 'web.language': Languages,
  'web.brave': KeyRound, 'web.exaKey': KeyRound, 'web.tavily': KeyRound, 'web.searxng': Server, 'web.browser': AppWindow, 'browser.profile': Users, 'browser.robots': Eye,
  'email.models': Mail, 'linked.models': MessageCircle, 'linked.humanPace': PenLine, 'notes.vault': NotebookText, 'apps.model': Cpu, 'voice.tidy': Pencil,
  'markets.candles': ChartCandlestick, 'markets.colours': SwatchBook, 'voice.bargeIn': Mic, 'email.read_on_open': MailOpen, 'email.as_text': FileText, 'email.check': RefreshCw, 'email.tell': BellRing, 'email.undoSeconds': Undo2, 'email.pictures': Image, 'email.conversations': MessagesSquare,
  'desktop.startWithComputer': Power, 'desktop.askKey': Keyboard, 'server.address': Network, 'server.startWithComputer': Power, 'server.remote': MonitorUp, 'server.names': IdCard, 'server.tls': FileBadge, 'server.acmeEmail': Mail, 'server.tlsCert': FileBadge,
  'server.tlsKey': FileKey, 'updates.check': CalendarClock, 'updates.auto': Download, 'updates.channel': GitFork, 'updates.open': RefreshCw, 'events.keepDays': History,
}

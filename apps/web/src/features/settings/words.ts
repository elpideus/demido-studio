/* What else people call a setting, so that Settings finds it by their word for it. By the setting's id; its name, its
   description and its section are searched as they are. */
export const OTHER_WORDS: Record<string, string> = {
  'appearance.theme': 'dark mode night mode black white bright day system colours', 'appearance.look': 'skin style design colours theme macos windows look',
  'appearance.layout': 'taskbar position sidebar panel bar dock desktop arrangement where assistant jarvis', 'appearance.dock': 'taskbar start menu icons pin pinned unpin shortcuts launcher apps order',
  'appearance.home': 'start page dashboard desktop widgets welcome today', 'appearance.accent': 'color highlight tint green', 'appearance.accentCustom': 'color own highlight tint',
  'appearance.wallpaper': 'background picture image photo desktop', 'appearance.wallpaperFit': 'background stretch fill size picture', 'appearance.wallpaperDim': 'background darker brightness opacity picture',
  'appearance.textSize': 'font size bigger larger smaller zoom scale letters accessibility', 'desktop.startWithComputer': 'autostart boot login startup launch open automatically',
  'models.idleUnload': 'free memory vram ram sleep timeout close model', 'models.reserve': 'vram memory games gaming graphics card gpu free', 'models.context': 'length memory window tokens how long remembers',
  'models.folders': 'where path directory gguf disk location', 'models.downloadTo': 'where path directory disk location save', 'models.describedBy': 'pictures images describe vision see', 'models.tryTools': 'test function calling',
  'sessions.name': 'title rename chat automatic', 'context.autoCompact': 'summarise summary shorten long chat memory', 'context.compactAt': 'summarise when full shorten long chat',
  'tools.use': 'functions actions agent', 'tools.charts': 'graphs diagrams plots', 'tools.audit': 'check safety review skills scan', 'tools.folderNotes': 'agents.md claude.md instructions project rules', 'tools.plan': 'todo steps list',
  'tools.planForYes': 'approve confirm ask first steps', 'tools.artifacts': 'documents pages canvas preview html', 'tools.commandSeconds': 'timeout terminal time limit shell', 'notes.vault': 'memory remember obsidian knowledge',
  'agents.freshContext': 'subagents helpers memory', 'agents.choose': 'subagents helpers which model automatic', 'agents.fastForCopying': 'subagents helpers speed', 'agents.models': 'subagents helpers which', 'agents.providers': 'subagents helpers cloud claude openai',
  'agents.monthlyLimit': 'money budget spend cost subagents', 'agents.swapAtMost': 'subagents memory switch', 'agents.copyingModel': 'subagents helpers small', 'agents.thinkingModel': 'subagents helpers big smart',
  'web.use': 'internet online google search', 'web.name': 'user agent identity bot', 'web.browser': 'chrome chromium firefox pages', 'web.brave': 'key search engine', 'web.exaKey': 'key search engine', 'web.tavily': 'key search engine', 'web.searxng': 'own search engine address',
  'web.engines': 'google bing search order which', 'web.exa': 'search engine', 'web.duckduckgo': 'search engine', 'web.wikipedia': 'encyclopedia search', 'web.language': 'region country results', 'web.mwmbl': 'search engine', 'web.local': 'localhost lan network own computer pages',
  'browser.profile': 'cookies logins signed in sign-ins accounts', 'browser.robots': 'robots.txt allowed crawling', 'email.models': 'mail read privacy who', 'linked.models': 'whatsapp telegram discord read privacy chats who', 'linked.humanPace': 'whatsapp discord ban speed typing slow',
  'providers.monthlyLimit': 'money budget spend cost price cap', 'providers.answerLimit': 'money budget spend cost price cap one', 'permissions.level': 'safety ask approve allow yolo careful trust security',
  'server.address': 'port ip network lan', 'server.remote': 'phone tablet other device outside lan access', 'server.tls': 'https encryption secure certificate', 'server.tlsCert': 'https file certificate', 'server.tlsKey': 'https file certificate', 'server.acmeEmail': "let's encrypt https certificate", 'server.names': 'domain host address',
  'server.startWithComputer': 'autostart boot service background', 'events.keepDays': 'log history delete old activity', 'updates.check': 'upgrade new version', 'updates.auto': 'upgrade new version automatically install', 'updates.channel': 'beta stable preview version',
  'voice.tidy': 'dictation ehm filler words clean up microphone', 'apps.model': 'own programs ai cost which',
}

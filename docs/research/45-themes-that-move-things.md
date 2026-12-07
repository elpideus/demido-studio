# 45. Themes that move things

Written 2026-12-07, for wave B of the desktop (research note 44), at the owner's word: "It should be theme-able and
themes should be able to move or resize things." Read the same day: KDE Plasma's global themes (its documentation,
the Userbase tutorial on a layout made by script, and its bug reports on layouts), Obsidian's theme guide and the
Style Settings plugin, JetBrains' Islands theme keys (note 44), and Demido's own tokens (`brand/tokens`), the window's
content security policy (`core/crates/demido-core/src/ui.rs`) and the desktop (DECISIONS I). How sure: **Read**.

## What others do (Read)

- **KDE Plasma's global themes** carry, beside colours, icons and a splash screen, a *layout*: a script
  (`contents/layouts/org.kde.plasma.desktop-layout.js`) that places panels (`panel.location = "top"`, a height in grid
  units) and fills them. Their bug reports name what goes wrong: a layout made on one screen size overshoots on another
  (a 4K theme on 1440p), panels meant for several screens all land on one, and what the exporter forgets (floating,
  opacity) is lost. A script is code: Plasma runs it.
- **Obsidian's themes** are a `manifest.json` and a `theme.css`: CSS variables under `.theme-dark` and `.theme-light`,
  and any CSS besides. The Style Settings plugin reads settings a theme declares in a CSS comment (numbers, colours,
  classes on the body) and lets the person change them. Free CSS can change anything, layout included.
- **JetBrains' themes** are JSON: colours and named UI keys (`Island.arc` for the islands' radius), with a parent theme
  to start from. No code, no free CSS.

## What Demido can let a theme do

- **Demido's look is already tokens** (`--d-color-*`, radii, spacing, type, motion), dark by default and light under
  `data-theme="light"` or the system's preference: a theme gives the same names other values, a set for dark and one
  for light, and nothing else needs to know.
- **The desktop's shape is a few numbers and choices**: the dock's side (left, right, bottom, top) and size, the gap
  between islands, the islands' radius, the title bars' height and on which side their buttons are, the windows' shadow,
  and the windows a fresh desktop opens with and where (as snaps or as shares of the desktop, never pixels, so that a
  theme fits any screen: Plasma's lesson).
- **Free CSS can do the rest, and is the one risk.** The window's policy lets inline styles in but images and fonts only
  from Demido itself or inline data, so a theme's CSS cannot reach the network or tell anyone anything. It can still
  make Demido lie by its looks: hide a warning, or dress "Deny" as "Allow" on a question Demido asks before acting (T).
  So a theme's own CSS is taken only when the person says yes to it, told so plainly, and a theme without it needs no
  such yes. No script, ever: a theme is data.

## What follows

A theme is a JSON file (`demido-theme/1`): its name and author, its tokens (each a `--d-` name and a value checked to
be a value and nothing more), its layout (each a number within bounds or one of a few words), and, only if the person
accepts it, CSS. Themes the person adds are kept by the core, checked there and again in the window; the chosen one is
a setting the core keeps, the same in every window. Demido's own come with the window: Islands (today's), and others
that move and resize things, to show what a theme can do. A theme can be saved as a file, to share it or to start one's
own from it.

Asked the same day (the owner): a theme's CSS is looked at before the yes. Code reads what code can, which of Demido's
parts a rule reaches and what it does to them, and says it in Demido's own words; a model the person picks, on this
computer or at a provider, is asked what it makes of the whole, given the theme alone and without its comments. A
model asked to install a theme looks at it the same way first, unless the person said not to. (DECISIONS I7.)

Sources: [KDE's Global Theme](https://docs.kde.org/stable_kf6/en/plasma-workspace/kcontrol/lookandfeel/),
[a Plasma layout by script](https://userbase.kde.org/Plasma/How_to_create_a_Unity-like_look_and_feel_theme_using_Plasma’s_Desktop_Scripting_API),
[the Defaults group for panels](https://commits.kde.org/plasma-workspace/9fa4d9417ca0b9ef98691af698d9b071cff90fc5),
[Obsidian: build a theme](https://docs.obsidian.md/Themes/App+themes/Build+a+theme),
[Style Settings](https://github.com/mgmeyers/obsidian-style-settings),
[JetBrains: supporting Islands](https://plugins.jetbrains.com/docs/intellij/supporting-islands-theme.html).

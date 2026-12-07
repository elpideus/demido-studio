# 46. Files and a vault

Written 2026-12-07, for wave C of the desktop (research note 44), at the owner's word: "Start wave C", after the
request for "an integrated File Manager + Obsidian-like brain/vault with graph viewer … Obsidian import & sync". Read
the same day: Obsidian's help on internal links, properties, tags and its Files and links settings, and its developer
reference (`getFirstLinkpathDest`); the documentation of `notify-debouncer-full` 0.8 (with `notify` 9); and what
Demido has (`folder.rs`, `tools/files.rs`, the Files screen, the session's folder panel). How sure: **Read**, except
where marked **Inferred**.

## What an Obsidian vault is (Read)

- **A folder of files.** Notes are Markdown; anything else is an attachment. Obsidian keeps its own settings in
  `.obsidian/` (and deleted files, when the person chose so, in `.trash/`), which other editors leave alone.
- **Links.** `[[Name]]` or `[[Name.md]]`; `[[Folder/Name]]` from the vault's root, with `/` on every system;
  `[text](Folder/Name%20two.md)` in Markdown's form, its address URL-encoded. A heading: `[[Name#Heading]]`, several
  levels `#A#B`; a block: `[[Name#^id]]`, the id written after the block as ` ^id` (letters, digits, dashes). Shown
  text: `[[Name|text]]`, else the name (with ` > Heading`). A link to a file that is not a note keeps its extension
  (`[[Figure 1.png]]`). A link to a note that does not exist is still a link: following it makes the note, in the
  link's folder when it has one. `# | ^ : %% [[ ]]` do not work in a link's name.
- **Embeds.** The same with `!` before it: a note, a heading or a block shown inside the note, a picture shown
  (`![[a.png|300]]`, a width).
- **Properties** are YAML between `---` lines at the very top: text, list, number, checkbox, date (`2020-08-21`),
  date and time (`2020-08-21T10:30:00`), and tags; one type per name across the vault (kept in `.obsidian/types.json`,
  **Inferred** from the Properties view). `tags`, `aliases` and `cssclasses` are Obsidian's own. **A link in a property
  is a link** (`link: "[[Episode IV]]"`, quoted). Nested properties and Markdown in properties are not supported.
- **Tags**: `#tag` in the text, or the `tags` property as a list. Letters, digits, `_`, `-`, `/` for nesting
  (`#inbox/to-read`, found by `tag:inbox`), other Unicode, at least one character not a digit (`#1984` is no tag); no
  spaces; the same whatever their capitals.
- **Renaming** updates the links to the note by default ("Automatically update internal links").
- **Its settings** that matter to anyone else writing in the vault: where new notes go, where attachments go, the form
  of new links (the shortest unique path, relative to the note, or from the root), wikilinks or Markdown links, and
  what deleting does (the system's trash, the vault's `.trash`, or for good). In `.obsidian/app.json`, by the names
  `newFileLocation`, `newFileFolderPath`, `attachmentFolderPath`, `newLinkFormat`, `useMarkdownLinks`,
  `alwaysUpdateLinks`, `trashOption` (**Inferred**: the file is not documented; these are the names Obsidian writes).
- **Which note a name means** when several have it: Obsidian's reference names the function (`getFirstLinkpathDest`,
  "the best match for a linkpath", given the linking note) and not its rules. **Inferred**, and Demido's from here
  on: the path as written from the root; then from the linking note's folder; then by name, the same whatever its
  capitals, the one in the linking note's folder first, then the one with the shortest path.

## What follows for Demido

- **Files reaches only the places the person adds** (note 44's fourth choice, recommended), their home folder offered
  first, besides each session's folder and the vaults. A place is a folder Demido remembers; forgetting it touches
  nothing in it. Everything Files does goes through the same checked paths as a session's folder (`folder.rs`), and a
  file deleted from Files is kept for thirty days, as one deleted from a session's folder is.
- **A vault is a place whose Markdown Demido reads as Obsidian does**: links of both forms, headings and blocks,
  embeds, properties (their links among the links), tags with nesting. Demido keeps an index of it in memory, read
  again for each file that changes on disk (`notify` 9, through `notify-debouncer-full`, which pairs renames and
  sends one event for a folder removed), and from it answers: the notes, their links both ways, the graph, the tags,
  and a search.
- **Obsidian's vault can be opened where it is** (Demido writes as Obsidian's settings say, and leaves `.obsidian/`
  alone), **imported** (copied into a vault in Demido's folder, without `.obsidian/` and `.trash/`), or **kept in step
  both ways** with a vault in Demido's folder (note 44's fifth choice, both, the person choosing per vault): each side's
  changes copied to the other as they happen, a file changed on both sides since they were last the same kept as both
  (the other side's as "Name (conflict, date).md"), and a file deleted on one side moved to the other's trash, never
  deleted outright.
- **The graph** is drawn on a canvas, force-directed (force-graph, MIT, canvas: note 44 found SVG failing past a few
  thousand nodes), from the index, never by reading the files again.
- **The editor** is the CodeMirror Demido has, with Markdown's grammar (Lezer) and Demido's own live preview: the marks
  hidden away from the line being written, links and tags drawn as what they are, callouts and pictures shown; the
  properties above it, edited as a form and written back as YAML that keeps what it did not change (`yaml`, which keeps
  a document's comments and order).

Sources: [Internal links](https://obsidian.md/help/links), [Properties](https://obsidian.md/help/properties),
[Tags](https://obsidian.md/help/tags), [Settings](https://obsidian.md/help/settings),
[getFirstLinkpathDest](https://docs.obsidian.md/Reference/TypeScript+API/MetadataCache/getFirstLinkpathDest),
[notify-debouncer-full 0.8](https://docs.rs/notify-debouncer-full/0.8.0/notify_debouncer_full/).

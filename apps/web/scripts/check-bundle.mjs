// The window that was built holds none of the data once invented for it. Until the end of 2026 every screen existed twice, once with made-up
// data, and everyone downloaded both. A few telling words of each screen's made-up data, looked for in every file of the
// build (its maps and the source it ships too): one found means some of it came back.
// And each of its style files says first which layer goes over which (`layers` in vite.config.ts).
//     node scripts/check-bundle.mjs [a built folder]        (`pnpm app:build` runs it)
import { readdirSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const INVENTED = [
  // sessions, agents, schedules, characters, models
  's-sweater', 'tax-2026', 'Move session code to session.rs', '38 of 2,104 lines', 'Check the nightly backup', 'Listed mail since yesterday', 'SmolLM2 1.7B', 'Aya Expanse 8B',
  // the browser, mail, markets, voice, settings
  'merino-crew-navy', 'pricewidget.example', 'ads.adnet.example', 'mara@client.example', 'digest@news.example', 'Swing setup', 'US dollar / Canadian dollar', 'You went on speaking. Demido held', 'Your KDE accent today', 'scripted preview',
  // the chats
  'Hausverwaltung Nord', 'demido_home_bot', 'Hotel Baixa, booking', 'I will bring the big table cloth', 'the new box idles at 38 watts',
]

const dist = process.argv[2] ?? join(dirname(fileURLToPath(import.meta.url)), '..', 'dist')
const texts = readdirSync(dist, { recursive: true, withFileTypes: true }).filter((f) => f.isFile() && /\.(js|css|html|json|map)$/.test(f.name)).map((f) => join(f.parentPath, f.name))
if (!texts.some((f) => f.endsWith('index.html'))) throw new Error(`No built window in ${dist}.`)
const found = texts.flatMap((f) => { const text = readFileSync(f, 'utf8'); return INVENTED.filter((w) => text.includes(w)).map((w) => `${f}: "${w}"`) })
if (found.length) {
  console.error(`The built window holds made-up data:\n  ${found.join('\n  ')}`)
  process.exit(1)
}
const LAYERS = ['demido.base', 'demido.components', 'demido.app']
/** The layers in the order in which a file first names them, which is the order they get if this file is loaded first. */
const named = (css) => [...new Set([...css.matchAll(/@layer ([^{;]+)[{;]/g)].flatMap((m) => m[1].split(',').map((n) => n.trim())))]
const unsaid = texts.filter((f) => f.endsWith('.css') && named(readFileSync(f, 'utf8')).some((n, i) => n !== LAYERS[i]))
if (unsaid.length) {
  console.error(`These style files do not say first which layer goes over which:\n  ${unsaid.join('\n  ')}`)
  process.exit(1)
}
console.log(`None of the made-up data it knows is in the built window (${texts.length} files read).`)

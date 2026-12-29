/* A session with a character before anything is said (DECISIONS E10): its face, what it greets the person with, and what they
   can begin with, each said for them at a press. */
import { useState } from 'react'
import { pictureOf, type Character } from '@/data/characters'
import { say } from '@/data/real-sessions'
import { Button } from '@/ui'
import { Face } from '@/ui/list'
import './characters.css'

export function Begin({ character: c, session }: { character: Character; session: string }) {
  // One press says one: the session has something in it as soon as the core took it.
  const [saying, setSaying] = useState(false)
  const begin = async (words: string) => { setSaying(true); await say(session, words); setSaying(false) }
  return (
    <>
      <Face size="xl" name={c.name} seed={c.id} picture={pictureOf(c)} />
      <h2 className="d-type-title-2">{c.name}</h2>
      {(c.greeting || c.about) && <p className="chr-greets" dir="auto">{c.greeting || c.about}</p>}
      {c.starters.length > 0 && (
        <div className="chr-starters" role="group" aria-label="What you can begin with">
          {c.starters.map((s) => <Button key={s} disabled={saying} onClick={() => void begin(s)}><span dir="auto">{s}</span></Button>)}
        </div>
      )}
    </>
  )
}

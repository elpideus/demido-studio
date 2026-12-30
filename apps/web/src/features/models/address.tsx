/* A model by its web address: what is there is looked at first and said, and only then is it downloaded. An address on this
   computer or its own network is asked for only after the person says so (DECISIONS H13). */
import { useCallback, useEffect, useRef, useState } from 'react'
import { Download as DownloadIcon, ShieldCheck, ShieldQuestion } from 'lucide-react'
import { lookAt, startAddress, type HubPlace, type LinkFile, type Looked } from '@/data/hub'
import { Button, Dialog, Icon, Signal, Skeleton } from '@/ui'
import { plural, shortSize } from '@/ui/format'
import { Fact, FactList } from '@/ui/list'
import { gb, tokens } from './words'

const FITS = { fits: 'fits on the graphics card', slow: 'only partly on the graphics card: slow', no: 'too big for this computer' } as const

function FileFound({ f }: { f: LinkFile }) {
  const kind = [f.architecture, f.size_label, f.quant].filter(Boolean).join(' · ')
  return (
    <div className="mdl-seen">
      <b dir="auto">{f.title ?? f.local_id}</b>
      <FactList>
        <Fact name="From" title={f.address}>{f.host}</Fact>
        <Fact name="Size">{shortSize(f.size)}{f.parts > 1 ? ` in ${plural(f.parts, 'file')}` : ''}</Fact>
        {kind && <Fact name="It says it is">{kind}</Fact>}
        {f.context_length !== null && <Fact name="Can hold">{tokens(f.context_length)}</Fact>}
        <Fact name="Here">{f.fits === 'no' ? FITS.no : `${FITS[f.fits]}, about ${gb(f.needs_mb)}`}</Fact>
        <Fact name="Kept as">{f.local_id}</Fact>
      </FactList>
      <p className="mdl-sure"><Icon icon={f.checksum ? ShieldCheck : ShieldQuestion} size="sm" /><span>{f.checksum
        ? 'Its checksum is given there. What is downloaded is compared with it.'
        : 'No checksum is given there. Demido can tell that it is whole and that it is a model, not that it is what its maker made.'}{!f.resumes && ' If it breaks off, it begins again.'}</span></p>
      {!f.encrypted && <Signal level="caution">What comes from there is not encrypted: somebody on the way could change it.</Signal>}
    </div>
  )
}

export function AddressDialog({ address: first = '', onClose, onModel, onHere }: {
  address?: string
  onClose: () => void
  /** It is a model on Hugging Face or ModelScope: its page here shows it. */
  onModel: (place: HubPlace, repo: string) => void
  onHere: (id: string) => void
}) {
  const [typed, setTyped] = useState(first)
  const [seen, setSeen] = useState<Looked | null>(null)
  const [own, setOwn] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const turn = useRef(0)
  const found = useRef(onModel)
  found.current = onModel
  const look = useCallback(async (address: string, ownNetwork = false) => {
    if (!address.trim()) return
    const mine = ++turn.current
    setBusy(true); setError(null); setSeen(null); setOwn(ownNetwork)
    try {
      const got = await lookAt(address.trim(), ownNetwork)
      if (mine !== turn.current) return
      if (got.what === 'model' && got.repo) found.current(got.place, got.repo)
      else setSeen(got)
    } catch (e) {
      if (mine === turn.current) setError((e as Error).message)
    }
    if (mine === turn.current) setBusy(false)
  }, [])
  useEffect(() => { if (first) void look(first); return () => { turn.current++ } }, [first, look])
  const f = seen?.file
  const type = (text: string) => { turn.current++; setTyped(text); setSeen(null); setError(null); setBusy(false) }
  const get = async () => {
    setBusy(true)
    // As it was written: the address that is shown leaves out what follows its ?, which may be a key the place asks for.
    const begun = await startAddress(typed.trim(), own)
    setBusy(false)
    if (begun) onClose()
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="A model from an address"
      text="Its page on Hugging Face or ModelScope, or the address of a GGUF file anywhere. Demido looks at what is there first, and downloads nothing yet."
      actions={<>
        <Button onClick={onClose}>Cancel</Button>
        {f?.on_disk ? <Button variant="primary" onClick={() => onHere(f.local_id)}>Open it</Button>
          : f ? <Button variant="primary" disabled={busy} onClick={() => void get()}><Icon icon={DownloadIcon} size="sm" />{busy ? 'Starting…' : `Download · ${shortSize(f.size)}`}</Button>
            : <Button variant="primary" disabled={busy || !typed.trim()} onClick={() => void look(typed)}>{busy ? 'Looking…' : 'Look'}</Button>}
      </>}>
      <form className="mdl-add" onSubmit={(e) => { e.preventDefault(); if (!f) void look(typed) }}>
        <input className="d-input" autoFocus type="text" inputMode="url" autoComplete="off" spellCheck={false} aria-label="The model’s address" placeholder="https://…" value={typed} onChange={(e) => type(e.target.value)} />
      </form>
      {busy && !f && <Skeleton rows={3} />}
      {error && <Signal level="caution">{error}</Signal>}
      {seen?.what === 'own_network' && <Signal level="caution" actions={<Button size="sm" onClick={() => void look(typed, true)}>Yes, look there</Button>}>{seen.says} Nothing was asked there yet.</Signal>}
      {f?.on_disk && <Signal level="note">You have it already.</Signal>}
      {f && <FileFound f={f} />}
    </Dialog>
  )
}

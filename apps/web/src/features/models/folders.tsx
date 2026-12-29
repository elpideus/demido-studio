/* The folders models are found in (DECISIONS K38): Demido's own, the person's others, and where downloads go. */
import { useEffect, useState } from 'react'
import { FolderOpen, HardDrive } from 'lucide-react'
import { readFolders, setFolders, type ModelFolders } from '@/data/local-models'
import { Button, Dialog, Icon, Select, Signal, Skeleton } from '@/ui'
import { plural } from '@/ui/format'

export function FoldersDialog({ onClose }: { onClose: () => void }) {
  const [now, setNow] = useState<ModelFolders | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [folders, setFoldersHere] = useState<string[]>([])
  const [downloadTo, setDownloadTo] = useState('')
  const [adding, setAdding] = useState('')
  const [saving, setSaving] = useState(false)
  useEffect(() => { readFolders().then((f) => { setNow(f); setFoldersHere(f.folders.map((x) => x.path)); setDownloadTo(f.download_to ?? '') }, (e: Error) => setProblem(e.message)) }, [])
  const known = (path: string) => now?.folders.find((f) => f.path === path)
  const add = () => { const p = adding.trim(); if (p && !folders.includes(p)) setFoldersHere([...folders, p]); setAdding('') }
  const save = async () => {
    setSaving(true)
    const typed = adding.trim()
    const kept = await setFolders(typed && !folders.includes(typed) ? [...folders, typed] : folders, downloadTo || null)
    setSaving(false)
    if (kept) onClose()
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Folders of models"
      text="Demido also finds models in folders of yours: on another disk, or shared with other programs. It only reads there, and never deletes a model of yours."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={saving || !now} onClick={() => void save()}>{saving ? 'Keeping…' : 'Keep'}</Button></>}>
      {problem ? <Signal level="caution">The folders could not be read. {problem}</Signal> : !now ? <Skeleton rows={2} lead /> : (
        <div className="app-stack">
          <ul className="mdl-folders">
            <li><Icon icon={HardDrive} /><span title={now.own}>{now.own}</span><small>Demido’s own</small></li>
            {folders.map((f) => (
              <li key={f}><Icon icon={FolderOpen} /><span title={f}>{f}</span>
                <small>{known(f) ? (known(f)!.there ? plural(known(f)!.models, 'model') : 'not there now') : 'new'}</small>
                <Button size="sm" variant="ghost" onClick={() => { setFoldersHere(folders.filter((x) => x !== f)); if (downloadTo === f) setDownloadTo('') }}>Take away</Button>
              </li>
            ))}
          </ul>
          <form className="mdl-add" onSubmit={(e) => { e.preventDefault(); add() }}>
            <input className="d-input" autoFocus aria-label="A folder of yours, its whole path" placeholder="Another folder, its whole path: /mnt/disk/models" spellCheck={false} value={adding} onChange={(e) => setAdding(e.target.value)} />
            <Button type="submit" disabled={!adding.trim()}>Add</Button>
          </form>
          <label className="mdl-into"><span>Download models into</span>
            <Select label="Download models into" value={downloadTo} onChange={setDownloadTo} options={[{ value: '', label: 'Demido’s own folder' }, ...folders.map((f) => ({ value: f, label: f }))]} /></label>
        </div>
      )}
    </Dialog>
  )
}

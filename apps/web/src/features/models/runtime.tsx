/* The program that runs the models, and what holds for all of them. */
import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { FolderOpen, Settings } from 'lucide-react'
import { showSettings } from '@/app/settings-at'
import { readFolders, useLocal, type ModelFolders } from '@/data/local-models'
import { useSettings } from '@/data/settings'
import { CoreRow } from '@/features/settings/rows'
import { Runtime } from '@/features/setup/runtime'
import { Button, Icon, Section, SettingRow, Signal } from '@/ui'
import { plural } from '@/ui/format'
import { Main } from '@/ui/screen'
import { runtimeName } from './words'

/** The settings of models a person looks for here: the same rows as in Settings, so they never say two things. */
const HERE = ['models.context', 'models.reserve', 'models.idleUnload', 'models.tryTools', 'models.describedBy']

export function RuntimeMain({ onFolders }: { onFolders: () => void }) {
  const go = useNavigate()
  const engine = useLocal((s) => s.list?.engine)
  const folder = useLocal((s) => s.list?.folder)
  const core = useSettings((s) => s.core)
  const [folders, setFolders] = useState<ModelFolders | null>(null)
  useEffect(() => { readFolders().then(setFolders, () => {}) }, [folder])
  const others = folders?.folders.length ?? 0
  return (
    <Main title="Runtime" sub={engine ? (engine.runtime ? `${runtimeName(engine.runtime)} · ${engine.running ? 'running' : 'starts when a model is needed'}` : 'None here that starts') : undefined}
      actions={<Button size="sm" variant="ghost" onClick={() => showSettings(go, 'models')}><Icon icon={Settings} size="sm" />All settings</Button>}>
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow mdl-page">
        {engine && !engine.runtime && <Signal level="caution">Models cannot run yet. Get the build marked for this computer below.</Signal>}
        <div className="app-cols">
        <div><Runtime /></div>
        <div><Section title="For every model">
          <div className="d-settings">
            {HERE.flatMap((id) => (core[id] ? [<CoreRow key={id} entry={core[id]!} />] : []))}
            <SettingRow icon={FolderOpen} label="Folders of models" desc={folder ? <><span className="d-mono">{folder}</span>{others > 0 ? `, and ${plural(others, 'other folder')}` : ''}</> : 'Where models are found, and where downloads go.'}>
              <Button size="sm" onClick={onFolders}>Folders…</Button>
            </SettingRow>
          </div>
        </Section></div>
        </div>
      </div></div>
    </Main>
  )
}

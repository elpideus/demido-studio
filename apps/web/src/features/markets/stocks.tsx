/* The person's Tiingo token, for stocks: given once, kept in the vault (M21). */
import { useState } from 'react'
import { coreSend } from '@/data/core'
import { change } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog } from '@/ui'
import type { Stocks } from './kept'

export function StocksKey({ onClose }: { onClose: () => void }) {
  const [value, setValue] = useState('')
  const [busy, setBusy] = useState(false)
  const keep = async () => {
    if (value.trim().length < 8 || busy) return
    setBusy(true)
    try {
      const kept = await coreSend<Stocks>('PUT', '/markets/stocks/key', { value: value.trim() })
      change<Stocks>('/markets/stocks', () => kept)
      toast('Stocks and ETFs can be found now.', undefined, 'task-done')
      onClose()
    } catch (e) { toast(`The token was not kept. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Stocks, with your Tiingo token"
      text="Stock prices need a key. Tiingo gives one for free, for your own use. It answers 50 requests an hour, so Demido keeps a stock’s prices 5 to 30 minutes. The token is kept in Demido’s vault and sent only to Tiingo."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || value.trim().length < 8} onClick={() => void keep()}>{busy ? 'A moment…' : 'Keep the token'}</Button></>}>
      <form className="mkr__form" onSubmit={(e) => { e.preventDefault(); void keep() }}>
        <label className="d-field">
          <span className="d-field__label">Tiingo API token</span>
          <input className="d-input d-input--mono" type="password" autoComplete="off" spellCheck={false} autoFocus placeholder="Paste the token" value={value} onChange={(e) => setValue(e.target.value)} />
          <span className="d-field__help">At <a className="app-link" href="https://www.tiingo.com/account/api/token" target="_blank" rel="noreferrer noopener">tiingo.com</a>, once signed up: Account, API Token.</span>
        </label>
      </form>
    </Dialog>
  )
}

/* A theme, looked at (DECISIONS I7; the core's themes/audit.rs): what Demido's code found in it, and what a model made
   of it. Shown in the warning about a theme's CSS (Settings) and in the question a model's install asks (Sessions). */
/** What Demido's code found in a theme, and what a model made of it. */
export interface Found { what: string; rule: string; serious: boolean }
export interface Audit { verdict: '' | 'fine' | 'doubtful' | 'unsafe' | 'unclear'; summary: string; findings: string[]; demido: Found[]; model: string | null }
const VERDICT: Record<Exclude<Audit['verdict'], ''>, { words: string; tone?: 'caution' | 'danger' }> = {
  fine: { words: 'Fine' },
  doubtful: { words: 'Doubtful', tone: 'caution' },
  unsafe: { words: 'Unsafe', tone: 'danger' },
  unclear: { words: 'Could not tell', tone: 'caution' },
}

/** A theme as it was looked at: Demido's own reading first, in its own words; then the model's, marked as the model's
    words, which it wrote having read only the theme. Shown in the warning about a theme's CSS and in the question a
    model's install asks. */
export function AuditShown({ audit, of = 'theme' }: { audit: Audit; of?: 'theme' | 'app' | 'change' }) {
  const said = audit.verdict ? VERDICT[audit.verdict] : null
  return (
    <div className="audit">
      <p className="audit__head">What Demido's own reading of it found</p>
      {audit.demido.length ? (
        <ul className="audit__list">
          {audit.demido.map((f) => (
            <li key={`${f.what}${f.rule}`} data-serious={f.serious ? '' : undefined}>
              <span>{f.what}</span>
              <code>{f.rule}</code>
            </li>
          ))}
        </ul>
      ) : (
        <p className="audit__none">{of === 'app' ? 'Nothing that reaches past its frame, hides what it does, or asks for what it does not declare.' : of === 'change' ? 'Nothing that touches how Demido asks you, reaches outside Demido, or hides what it does.' : 'Nothing that hides, covers, rewrites or stops any part of Demido.'}</p>
      )}
      {audit.model && said && (
        <>
          <p className="audit__head">
            {audit.model} looked at it, having read only the {of}
            <span className="d-badge" data-tone={said.tone}>{said.words}</span>
          </p>
          {audit.summary && <p className="audit__said">“{audit.summary}”</p>}
          {audit.findings.length > 0 && <ul className="audit__list audit__list--said">{audit.findings.map((f) => <li key={f}><span>{f}</span></li>)}</ul>}
        </>
      )}
    </div>
  )
}

/** Files a change does not take: what swaps changes in, the entry, and the registry the build fills in; and what a password
    is typed into, what covers the window of a browser that was signed out, and what says how Demido is started. */
export const FIXED = [
  'src/app/swap.tsx', 'src/main.tsx', 'src/app/registry.ts',
  ...['box.tsx', 'index.tsx', 'page.tsx', 'password.tsx', 'security.ts', 'signin.css', 'webauthn.ts'].map((f) => `src/features/signin/${f}`),
  ...['gate.tsx', 'gate.css', 'away.tsx', 'away.css', 'command.tsx', 'command.css'].map((f) => `src/app/${f}`),
]

/* Signing in from elsewhere (DECISIONS F24 to F28). `SignInBox` is what a browser that is not let in sees; the screen sets
   up the ways in and takes them back. */
import { useNavigate } from 'react-router'
import { ShieldCheck } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { Button } from '@/ui'
import { SignInPage } from './page'

export { SignInBox } from './box'

function OpenSignIn() {
  const navigate = useNavigate()
  return <Button onClick={() => navigate('/signing-in')}>Open Signing in</Button>
}

export const feature: Feature = {
  id: 'signin', title: 'Signing in', icon: ShieldCheck, group: 'system', order: 7, path: 'signing-in', Page: SignInPage,
  // Reached from Settings.
  nav: [],
  settings: [
    {
      id: 'signin', title: 'Signing in', order: 8,
      settings: [
        { id: 'signin.open', type: 'custom', label: 'Signing in from elsewhere', desc: 'Passkeys, a password with a code, paired computers, and the browsers signed in.', Control: OpenSignIn },
      ],
    },
  ],
}

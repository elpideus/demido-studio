/* WhatsApp, Telegram and Discord, each with its own entry in the navigation (DECISIONS G12 to G16). */
import { Navigate, Route, Routes, useParams } from 'react-router'
import { MessagesSquare } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { ChatApp } from './linked'
import { SERVICES } from './services'

function OfService() {
  const { service } = useParams()
  const svc = SERVICES.find((s) => s.id === service)
  return svc ? <ChatApp key={svc.id} svc={svc} /> : <Navigate to="/messages/whatsapp" replace />
}

export function MessagesPage() {
  return (
    <Routes>
      <Route path=":service" element={<OfService />} />
      <Route path="*" element={<Navigate to="/messages/whatsapp" replace />} />
    </Routes>
  )
}

export const feature: Feature = {
  id: 'messages', title: 'Messages', icon: MessagesSquare, group: 'connect', order: 2, path: 'messages', Page: MessagesPage,
  // One feature, three places in the navigation: each service is browsed on its own.
  nav: SERVICES.map((s) => ({ title: s.name, icon: s.icon, path: `messages/${s.id}` })),
}

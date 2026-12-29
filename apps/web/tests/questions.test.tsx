import { render, screen } from '@testing-library/react'
import { expect, test } from 'vitest'
import { Asking } from '@/features/sessions/real'
import type { PermissionRequest } from '@/data/real-sessions'
import { TooltipProvider } from '@/ui'

const asks = (over: Partial<PermissionRequest>): PermissionRequest => ({ id: 'r', session_id: 's', message_id: 'm', tool: 'write_file', args: {}, reach: 'changes', what: 'Write a file', why: 'Because.', asked_at: 0, ...over })
const shown = (over: Partial<PermissionRequest>) => { const { unmount } = render(<TooltipProvider><Asking request={asks(over)} /></TooltipProvider>); const head = document.querySelector('.d-permission__risk')?.textContent; const always = screen.queryByText('Always here'); unmount(); return [head, Boolean(always)] }

test('each question says what it is about, and one that is asked each time offers no "always"', () => {
  expect(shown({})).toEqual(['Changes a file', true])
  expect(shown({ once_only: true })).toEqual(['Changes a file that other programs obey', false])
  expect(shown({ tool: 'send_mail', reach: 'sends', once_only: true })).toEqual(['Sends a message as you', false])
  expect(shown({ tool: 'make_schedule', reach: 'schedules', once_only: true })).toEqual(['Makes a schedule', false])
  expect(shown({ tool: 'open_page', reach: 'network', once_only: true })).toEqual(['An address the model wrote', false])
  expect(shown({ tool: 'open_page', reach: 'network', once_only: true, args: { url: 'http://s1-1a2b3c4d.localhost:4000/', hosts: ['example.com'] } })).toEqual(["A server's page wants to reach the internet", false])
  expect(shown({ tool: 'change_window', reach: 'looks', once_only: true })).toEqual(["Changes Demido's window", false])
})

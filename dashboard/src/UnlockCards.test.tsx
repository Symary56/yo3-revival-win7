import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { afterEach, expect, test, vi } from 'vitest'
import { UnlockCards } from './UnlockCards'

afterEach(() => vi.unstubAllGlobals())
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
const mount = () =>
  render(
    <QueryClientProvider
      client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}
    >
      <UnlockCards />
    </QueryClientProvider>,
  )

test('it says what it gives, asks first, and a retry keeps its request ID', async () => {
  let state = { cards: 5432, new: 5432, unlocked: false, players: 2 }
  const keys: (string | null)[] = []
  vi.stubGlobal(
    'fetch',
    vi.fn(async (_: string, init?: RequestInit) => {
      if ((init?.method ?? 'GET') === 'GET') return json(state)
      keys.push(new Headers(init?.headers).get('Idempotency-Key'))
      if (keys.length === 1) throw new TypeError('network')
      state = { ...state, new: 0, unlocked: true }
      return json({ request_id: 'r', players: 2, added: 32592, message: 'Unlocked every card.' })
    }),
  )
  mount()
  const user = userEvent.setup()
  expect(await screen.findByText('5,432 cards to unlock.')).toBeVisible()
  await user.click(screen.getByRole('button', { name: 'Unlock…' }))
  const dialog = await screen.findByRole('dialog', { name: 'Unlock all cards?' })
  expect(dialog).toHaveTextContent('2 players will own at least three of each of 5,432 cards')
  expect(keys).toHaveLength(0)
  await user.click(within(dialog).getByRole('button', { name: 'Unlock' }))
  expect(await within(dialog).findByRole('alert')).toHaveTextContent('nobody gets the cards twice')
  await user.click(within(dialog).getByRole('button', { name: 'Unlock' }))
  expect(await screen.findByText('Unlocked every card.')).toBeVisible()
  expect(keys[0]).toMatch(/^[A-Za-z0-9_-]{16,128}$/)
  expect(keys[1]).toBe(keys[0])
  await waitFor(() => expect(screen.getByRole('button', { name: 'Unlock…' })).toBeDisabled())
})

test('a server without it shows nothing', async () => {
  vi.stubGlobal(
    'fetch',
    vi.fn(async () => json({ code: 'not_found', message: 'no' }, 404)),
  )
  const { container } = mount()
  await waitFor(() => expect(container).toBeEmptyDOMElement())
})

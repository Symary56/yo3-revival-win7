import { screen, waitFor } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'

const PASS = 'ab'.repeat(32)
const answer = (body: unknown, status: number) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })

afterEach(() => {
  vi.unstubAllGlobals()
  vi.resetModules()
  window.history.replaceState(null, '', '/')
})

async function open(hash: string, fetcher: typeof fetch) {
  window.history.replaceState(null, '', `/${hash}`)
  vi.stubGlobal('fetch', fetcher)
  // Read again for each page: the pass is read when the page loads.
  const { StrictMode } = await import('react')
  const { render } = await import('@testing-library/react')
  const { MemoryRouter } = await import('react-router-dom')
  const { QueryClient, QueryClientProvider } = await import('@tanstack/react-query')
  const { default: ConnectedApp } = await import('./ConnectedApp')
  render(
    <StrictMode>
      <QueryClientProvider client={new QueryClient()}>
        <MemoryRouter>
          <ConnectedApp />
        </MemoryRouter>
      </QueryClientProvider>
    </StrictMode>,
  )
}

test('the pass leaves the address at once and is sent exactly once, before anything else', async () => {
  const fetcher = vi.fn<typeof fetch>(async (url) =>
    String(url).endsWith('/sign-in/owner')
      ? answer({ code: 'owner_pass_required', message: 'This link was already used.' }, 401)
      : answer({ code: 'owner_pass_required', message: 'Open it from the launcher.' }, 401),
  )
  await open(`#pass=${PASS}`, fetcher)
  expect(window.location.hash).toBe('')
  await waitFor(() =>
    expect(screen.getByRole('alert')).toHaveTextContent('This link was already used.'),
  )
  const sent = fetcher.mock.calls.filter(([url]) => String(url).endsWith('/sign-in/owner'))
  expect(sent).toHaveLength(1)
  expect(JSON.parse(String(sent[0][1]?.body))).toEqual({ pass: PASS })
  expect(String(fetcher.mock.calls[0][0])).toContain('/sign-in/owner')
  expect(screen.queryByLabelText('Password')).toBeNull()
})

test('your own server without a pass says where to open it instead of asking for a password', async () => {
  const fetcher = vi.fn<typeof fetch>(async () =>
    answer({ code: 'owner_pass_required', message: 'Open the dashboard from YO3 Revival.' }, 401),
  )
  await open('', fetcher)
  await waitFor(() =>
    expect(screen.getByRole('heading', { name: 'Open it from YO3 Revival' })).toBeVisible(),
  )
  expect(screen.queryByLabelText('Password')).toBeNull()
  expect(fetcher.mock.calls.some(([url]) => String(url).endsWith('/sign-in/owner'))).toBe(false)
})

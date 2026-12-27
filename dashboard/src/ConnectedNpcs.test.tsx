import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { vi, expect, test, afterEach } from 'vitest'
import { ConnectedNpcs } from './ConnectedNpcs'
import { addressOk, chosenLine, matching, uniqueName } from './npc-minds'
import type { StaffSession } from './api/generated/http/models'

afterEach(() => vi.unstubAllGlobals())

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })

const services = [
  {
    service: 'openai',
    label: 'OpenAI',
    address: 'https://api.openai.com/v1',
    keys_page: 'https://platform.openai.com/api-keys',
    needs_key: true,
  },
  {
    service: 'openrouter',
    label: 'OpenRouter',
    address: 'https://openrouter.ai/api/v1',
    keys_page: 'https://openrouter.ai/settings/keys',
    needs_key: true,
  },
  { service: 'compatible', label: 'OpenAI-compatible', needs_key: false },
]
const view = (over: object = {}) => ({
  configured: false,
  url: '',
  model: '',
  token_saved: false,
  token_unreadable: false,
  json_mode: null,
  default_model: 'qwen3',
  message: '',
  active: null,
  providers: [],
  services,
  ...over,
})
const entry = (over: object = {}) => ({
  id: 'compatible',
  name: 'Ollama',
  service: 'compatible',
  url: 'http://localhost:11434/v1',
  model: 'qwen3:8b',
  token_saved: true,
  token_unreadable: false,
  json_mode: null,
  missing: null,
  failing: 0,
  problem: null,
  ...over,
})
const listOf = (providers: object[], active: string | null = 'compatible') =>
  view({ configured: active !== null, active, providers })
const saved = listOf([entry()])
const setting = (name: string, value: string, input: object) => ({
  name,
  value,
  default_value: value,
  help: '',
  applies: 'from the next duel',
  overridden: false,
  input,
})
const settings = () => ({
  checked_at: new Date().toISOString(),
  settings: [
    setting('npc-llm-play', 'off', { kind: 'choice', choices: ['off', 'guided', 'free', 'own'] }),
    setting('npc-llm-chat', 'off', { kind: 'choice', choices: ['off', 'on'] }),
    setting('npc-llm-npcs', 'all', { kind: 'text', max_length: 1000 }),
    setting('npc-llm-seconds', '20', { kind: 'number', min: 1, max: 300 }),
    setting('npc-llm-turn-seconds', '90', { kind: 'number', min: 1, max: 3600 }),
    setting('npc-llm-calls', '200', { kind: 'number', min: 1, max: 100000 }),
    setting('npc-llm-blend', '100', { kind: 'number', min: 0, max: 100 }),
  ],
})
const session = (role: 'admin' | 'moderator') => ({ role }) as unknown as StaffSession

type Call = { url: string; method: string; body: unknown; key: string | null }
function server(provider: object, answers: Record<string, () => Response> = {}) {
  const calls: Call[] = []
  const fetcher = vi.fn(async (url: string, init?: RequestInit) => {
    const path = new URL(url, 'http://x').pathname
    const method = init?.method ?? 'GET'
    calls.push({
      url: path,
      method,
      body: init?.body ? JSON.parse(String(init.body)) : null,
      key: new Headers(init?.headers).get('Idempotency-Key'),
    })
    const custom = answers[`${method} ${path}`]
    if (custom) return custom()
    if (path.endsWith('/provider') && method === 'GET') return json(provider)
    if (path.endsWith('/settings') && method === 'GET') return json(settings())
    if (path.endsWith('/npcs')) return json({ names: ['Seto Kaiba', 'Dartz', 'Mai Valentine'] })
    if (path.endsWith('/provider/models'))
      return json({
        models: ['qwen3:8b', 'llama3.2'],
        listed: true,
        default_model: 'qwen3',
        message: '',
      })
    if (path.endsWith('/settings') && method === 'POST')
      return json({ message: 'ok', request_id: 'x', settings: settings() })
    return json({ code: 'not_found', message: 'no' }, 404)
  })
  vi.stubGlobal('fetch', fetcher)
  return calls
}
const mount = (role: 'admin' | 'moderator' = 'admin') =>
  render(
    <QueryClientProvider
      client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}
    >
      <ConnectedNpcs session={session(role)} />
    </QueryClientProvider>,
  )

test('the helpers read addresses, which NPCs are chosen and what a search keeps', () => {
  expect(addressOk('http://localhost:11434/v1') && addressOk(' HTTPS://x ')).toBe(true)
  expect(addressOk('ftp://x') || addressOk('http://') || addressOk('localhost:11434')).toBe(false)
  expect(chosenLine('all')).toBe('Every NPC.')
  expect(chosenLine('')).toBe('Every NPC.')
  expect(chosenLine('Dartz')).toBe('Dartz only.')
  expect(chosenLine('Dartz, Seto Kaiba, Yami Yugi, Mai Valentine')).toBe(
    'Dartz, Seto Kaiba and 2 more.',
  )
  const named = [
    { id: 'a', name: 'OpenAI' },
    { id: 'b', name: 'OpenAI 2' },
  ]
  expect(uniqueName(named, 'openai')).toBe('openai 3')
  expect(uniqueName(named, 'OpenAI', 'a')).toBe('OpenAI')
  expect(matching(['gpt-5', 'gpt-5-mini'], 'MINI')).toEqual(['gpt-5-mini'])
  expect(matching(['gpt-5', 'gpt-5-mini'], 'gpt-5')).toHaveLength(2)
})

test('a moderator is told it is admins only and nothing is asked of the server', () => {
  const calls = server(view())
  mount('moderator')
  expect(screen.getByText('Only administrators set up the language model.')).toBeVisible()
  expect(calls).toHaveLength(0)
})

const posts = (calls: Call[]) =>
  calls.filter((c) => c.url.endsWith('/provider') && c.method === 'POST')
const accepts = (provider: object = saved, changed: string | null = null) => ({
  'POST /panel/api/v1/provider': () =>
    json({ request_id: 'r', message: 'Provider saved', provider, changed }),
})
const line = (dialog: HTMLElement) => within(dialog).getByTestId('address-line')

test('a service of its own needs only its key: no address to type, its models once the key is there, the free ones first', async () => {
  const calls = server(view(), {
    ...accepts(),
    'POST /panel/api/v1/provider/models': () =>
      json({
        models: ['paid/one', 'free/one', 'free/two'],
        free: ['free/one', 'free/two'],
        listed: true,
        default_model: 'qwen3',
        message: '',
      }),
  })
  mount()
  const user = userEvent.setup()
  expect(await screen.findByRole('radio', { name: /None/ })).toBeChecked()
  expect(screen.queryByText('How NPCs use it')).toBeNull()
  await user.click(screen.getByRole('button', { name: 'Add…' }))
  const dialog = await screen.findByRole('dialog', { name: 'Add a language model' })
  expect(dialog).toHaveTextContent('NPCs send each duel’s state and the player’s chat')
  expect(within(dialog).getByLabelText('Name')).toHaveValue('OpenAI')
  expect(within(dialog).queryByLabelText('Address')).toBeNull()
  expect(line(dialog)).toHaveTextContent('Paste the API key to see its models.')
  const save = within(dialog).getByRole('button', { name: 'Save and use' })
  expect(save).toBeDisabled()
  expect(within(dialog).getByRole('link', { name: /Get a key/ })).toHaveAttribute(
    'href',
    'https://platform.openai.com/api-keys',
  )
  await user.type(within(dialog).getByLabelText('API key'), 'sk-new')
  expect(within(dialog).getByLabelText('API key')).toHaveAttribute('type', 'password')
  await waitFor(() => expect(line(dialog)).toHaveTextContent('3 models, 2 free'), { timeout: 3000 })
  const asked = calls.filter((c) => c.url.endsWith('/provider/models'))
  expect(asked).toHaveLength(1)
  expect(asked[0].body).toEqual({ service: 'openai', token: 'sk-new' })
  expect(within(dialog).getByLabelText('Model')).toHaveValue('free/one')
  await user.click(within(dialog).getByLabelText('Free ones only'))
  const models = within(dialog).getByRole('group', { name: 'Its models' })
  expect(within(models).queryByText('paid/one')).toBeNull()
  await user.click(within(models).getByRole('button', { name: 'free/two' }))
  await user.click(save)
  await waitFor(() => expect(posts(calls)).toHaveLength(1))
  expect(posts(calls)[0].body).toEqual({
    kind: 'save',
    name: 'OpenAI',
    service: 'openai',
    model: 'free/two',
    token: 'sk-new',
  })
  expect(posts(calls)[0].key).toMatch(/^[A-Za-z0-9_-]{16,128}$/)
})

test('a saved key is kept, replaced or removed on purpose, and never goes to another address', async () => {
  const calls = server(saved, {
    ...accepts(),
    'POST /panel/api/v1/provider/models': () =>
      json({ models: [], listed: false, default_model: 'qwen3', message: '' }),
  })
  mount()
  const user = userEvent.setup()
  const edit = async () => {
    await user.click(await screen.findByRole('button', { name: 'Edit Ollama' }))
    return screen.findByRole('dialog', { name: 'Edit Ollama' })
  }
  let dialog = await edit()
  expect(within(dialog).getByTestId('saved-key')).toHaveTextContent('Saved')
  expect(dialog.querySelector('input[type="password"]')).toBeNull()
  await waitFor(() => expect(line(dialog)).toHaveTextContent('lists no models'), { timeout: 3000 })
  const model = within(dialog).getByLabelText('Model')
  expect(model).toHaveValue('qwen3:8b')
  await user.clear(model)
  expect(model).toHaveAttribute('placeholder', 'qwen3')
  // Keeping the key: the request leaves the token out, so the server keeps it.
  await user.click(within(dialog).getByRole('button', { name: 'Save and use' }))
  await waitFor(() => expect(posts(calls)).toHaveLength(1))
  expect(posts(calls)[0].body).toEqual({
    kind: 'save',
    id: 'compatible',
    name: 'Ollama',
    service: 'compatible',
    url: 'http://localhost:11434/v1',
    model: 'qwen3',
  })
  // Removing the key sends an empty token.
  dialog = await edit()
  await user.click(within(dialog).getByRole('button', { name: 'Remove key' }))
  expect(within(dialog).getByTestId('removing-key')).toHaveTextContent('Removed at Save')
  await user.click(within(dialog).getByRole('button', { name: 'Save and use' }))
  await waitFor(() => expect(posts(calls)).toHaveLength(2))
  expect(posts(calls)[1].body).toMatchObject({ token: '' })
  // Another address: the saved key isn't offered for it, and a wrong one is said at once.
  dialog = await edit()
  const address = within(dialog).getByLabelText('Address')
  await user.clear(address)
  await user.type(address, 'ftp://x')
  expect(line(dialog)).toHaveTextContent('It starts with http://')
  expect(within(dialog).queryByTestId('saved-key')).toBeNull()
  expect(within(dialog).getByLabelText('API key')).toHaveValue('')
})

test('Test names the failing step with what to do, and shows the time of the one that answered', async () => {
  let answer: object = {
    reachable: true,
    token_accepted: false,
    model_answered: false,
    failed: 'token',
    message: 'The service refused the API key.',
    detail: 'Incorrect API key provided',
    recorded: false,
  }
  const calls = server(saved, { 'POST /panel/api/v1/provider/test': () => json(answer) })
  mount()
  const user = userEvent.setup()
  await user.click(await screen.findByRole('button', { name: 'Edit Ollama' }))
  const dialog = await screen.findByRole('dialog', { name: 'Edit Ollama' })
  await user.click(within(dialog).getByRole('button', { name: 'Test' }))
  const result = within(dialog).getByTestId('test-result')
  await waitFor(() => expect(result).toHaveTextContent('The service refused the API key.'))
  expect(result).toHaveTextContent('Incorrect API key provided')
  expect(calls.find((c) => c.url.endsWith('/provider/test'))!.body).toEqual({
    id: 'compatible',
    service: 'compatible',
    url: 'http://localhost:11434/v1',
    model: 'qwen3:8b',
    token: null,
  })
  answer = {
    reachable: true,
    token_accepted: true,
    model_answered: true,
    failed: null,
    ms: 1530,
    json_mode: 'json_object',
    message: 'ok',
    recorded: true,
    request: "curl 'https://api.example/v1' -H 'authorization: Bearer YOUR_API_KEY'",
  }
  await user.click(within(dialog).getByRole('button', { name: 'Test' }))
  await waitFor(() => expect(result).toHaveTextContent('The model answers (1.5 s)'))
  expect(within(result).getByText('Show the request')).toBeInTheDocument()
  expect(result).toHaveTextContent('Bearer YOUR_API_KEY')
  expect(result).not.toHaveTextContent('refused')
})

test('the list says which one NPCs use and what is wrong; picking, copying and removing happen in it', async () => {
  const two = [
    entry({
      failing: 3,
      problem: { sentence: 'The account has no credit left.', detail: 'Insufficient balance' },
    }),
    entry({
      id: 'openai',
      name: 'OpenAI',
      service: 'openai',
      url: 'https://api.openai.com/v1',
      model: 'gpt-5',
      token_saved: false,
      token_unreadable: true,
      missing: 'its API key again',
    }),
  ]
  const copy = entry({ id: 'compatible-2', name: 'Ollama 2' })
  const calls = server(listOf(two), accepts(listOf([...two, copy]), 'compatible-2'))
  mount()
  const user = userEvent.setup()
  const list = await screen.findByRole('list', { name: 'Language models' })
  expect(within(list).getByRole('radio', { name: /Ollama/ })).toBeChecked()
  expect(list).toHaveTextContent('Its last 3 answers failed. The account has no credit left.')
  expect(list).toHaveTextContent('Insufficient balance')
  // One that isn't ready opens instead of being used.
  await user.click(within(list).getByRole('radio', { name: /^OpenAI/ }))
  const dialog = await screen.findByRole('dialog', { name: 'Edit OpenAI' })
  expect(within(dialog).getByTestId('saved-key')).toHaveTextContent('it can’t be read: replace it')
  expect(within(dialog).queryByRole('button', { name: 'Remove key' })).toBeNull()
  expect(within(dialog).getByRole('button', { name: 'Save and use' })).toBeDisabled()
  await user.click(within(dialog).getByRole('button', { name: 'Cancel' }))
  expect(posts(calls)).toHaveLength(0)

  await user.click(within(list).getByRole('radio', { name: /None/ }))
  await waitFor(() => expect(posts(calls)).toHaveLength(1))
  expect(posts(calls)[0].body).toEqual({ kind: 'use', id: null })

  await user.click(await screen.findByRole('button', { name: 'Duplicate Ollama' }))
  const copied = await screen.findByRole('dialog', { name: 'Edit Ollama 2' })
  expect(posts(calls)[1].body).toEqual({ kind: 'duplicate', id: 'compatible' })
  await user.click(within(copied).getByRole('button', { name: 'Cancel' }))

  await user.click(screen.getByRole('button', { name: 'Remove Ollama' }))
  const asking = await screen.findByRole('dialog', { name: 'Remove Ollama?' })
  expect(asking).toHaveTextContent('Its key is deleted too. NPCs then play and speak as before.')
  expect(posts(calls)).toHaveLength(2)
  await user.click(within(asking).getByRole('button', { name: 'Remove' }))
  await waitFor(() => expect(posts(calls)).toHaveLength(3))
  expect(posts(calls)[2].body).toEqual({ kind: 'remove', id: 'compatible' })
})

test('the settings show once a provider is set up; NPCs are picked by name and only changed limits are saved', async () => {
  const calls = server(saved)
  mount()
  const user = userEvent.setup()
  expect(await screen.findByText('How NPCs use it')).toBeVisible()
  expect(await screen.findByTestId('chosen-npcs')).toHaveTextContent('Every NPC.')
  expect(screen.getByTestId('limits-line')).toHaveTextContent(
    '20 s a move, 90 s a turn, 200 answers a duel.',
  )
  const posted = () => calls.filter((c) => c.method === 'POST' && c.url.endsWith('/settings'))
  await user.click(screen.getByLabelText('NPCs talk with the model'))
  await waitFor(() => expect(posted()).toHaveLength(1))
  expect(posted()[0].body).toEqual({ kind: 'set', name: 'npc-llm-chat', value: 'on' })

  await user.click(screen.getByRole('button', { name: 'Choose…' }))
  const picker = await screen.findByRole('dialog', { name: 'Which NPCs' })
  const save = within(picker).getByRole('button', { name: 'Save' })
  await user.click(within(picker).getByLabelText('Every NPC, those an update adds too'))
  expect(save).toBeDisabled()
  expect(picker).toHaveTextContent('Tick at least one NPC, or every NPC.')
  await user.click(within(picker).getByLabelText('Seto Kaiba'))
  await user.click(within(picker).getByLabelText('Dartz'))
  await user.click(save)
  await waitFor(() => expect(posted()).toHaveLength(2))
  expect(posted()[1].body).toEqual({
    kind: 'set',
    name: 'npc-llm-npcs',
    value: 'Seto Kaiba, Dartz',
  })

  await user.click(
    within(screen.getByTestId('setting-npc-llm-limits')).getByRole('button', { name: 'Change…' }),
  )
  const limits = await screen.findByRole('dialog', { name: 'Limits' })
  const blend = within(limits).getByLabelText('The model’s weight')
  await user.clear(blend)
  await user.type(blend, '101')
  expect(within(limits).getByRole('button', { name: 'Save' })).toBeDisabled()
  await user.clear(blend)
  await user.type(blend, '70')
  await user.click(within(limits).getByRole('button', { name: 'Save' }))
  await waitFor(() => expect(posted()).toHaveLength(3))
  expect(posted()[2].body).toEqual({ kind: 'set', name: 'npc-llm-blend', value: '70' })
  expect(posted().map((c) => c.key)).toEqual(
    expect.arrayContaining([expect.stringMatching(/^[A-Za-z0-9_-]{16,}$/)]),
  )
})

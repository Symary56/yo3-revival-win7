import { useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { Check, CircleAlert, Clipboard, ExternalLink, LoaderCircle, X } from 'lucide-react'
import { Button, Field, Modal } from './components/ui'
import { Input, SelectControl, SelectOption } from './components/form-controls'
import {
  useChangeProvider,
  useListProviderModels,
  useTestProvider,
} from './api/generated/http/client'
import type {
  ProviderEntry,
  ProviderRequest,
  ProviderView,
  Service,
  TestResult,
} from './api/generated/http/models'
import { ApiHttpError } from './api/transport'
import { LIST_AFTER, SENT, addressOk, matching, uniqueName } from './npc-minds'

const errorText = (error: unknown) =>
  error instanceof ApiHttpError
    ? error.message
    : 'Could not reach the server. Check the connection and retry.'
const plain = (url: string) => url.trim().replace(/\/+$/, '')

type Tested =
  | { kind: 'idle' }
  | { kind: 'running' }
  | { kind: 'done'; result: TestResult }
  | { kind: 'failed'; why: string }

type Listing =
  | { state: 'nothing' }
  | { state: 'looking' }
  | { state: 'listed'; models: string[]; free: string[] }
  | { state: 'unlisted'; why: string }

/** One provider of the list, or a new one. Saving it makes NPCs use it. */
function CopyRequest({ request }: { request: string }) {
  const [said, setSaid] = useState('')
  return (
    <Button
      onClick={() =>
        void navigator.clipboard.writeText(request).then(
          () => setSaid('Copied'),
          () => setSaid('Select the text to copy it'),
        )
      }
    >
      <Clipboard size={15} /> <span aria-live="polite">{said || 'Copy'}</span>
    </Button>
  )
}

export function ProviderDialog({
  view,
  entry,
  onClose,
  onSaved,
}: {
  view: ProviderView
  entry: ProviderEntry | null
  onClose: () => void
  onSaved: (message: string) => void
}) {
  const services = view.services ?? []
  const providers = view.providers ?? []
  const [service, setService] = useState<Service>(entry?.service ?? 'openai')
  const about = services.find((s) => s.service === service)
  const [name, setName] = useState(entry?.name ?? uniqueName(providers, about?.label ?? ''))
  const [typedUrl, setTypedUrl] = useState(entry?.service === 'compatible' ? entry.url : '')
  const [key, setKey] = useState('')
  const [replacing, setReplacing] = useState(false)
  const [removingKey, setRemovingKey] = useState(false)
  const [model, setModel] = useState(entry?.model ?? '')
  // The list narrows to what is typed, not to the model already saved (its service may have dropped it).
  const [searching, setSearching] = useState(false)
  const [freeOnly, setFreeOnly] = useState(false)
  const [listing, setListing] = useState<Listing>({ state: 'nothing' })
  const [tested, setTested] = useState<Tested>({ kind: 'idle' })
  const check = useRef(0)
  const attempt = useRef<{ signature: string; id: string } | null>(null)
  const listModels = useListProviderModels()
  const test = useTestProvider()
  const change = useChangeProvider()
  const busy = change.isPending

  const needsKey = about?.needs_key ?? false
  const url = about?.address ?? typedUrl
  // A saved key goes only to its own service and address: anywhere else asks for one again.
  const savedKey =
    entry !== null &&
    (entry.token_saved || entry.token_unreadable) &&
    entry.service === service &&
    plain(entry.url) === plain(url)
  const typedKey = removingKey ? '' : key.trim()
  const hasKey =
    typedKey !== '' || (savedKey && !entry.token_unreadable && !replacing && !removingKey)
  // OpenRouter lists its models to anyone; the other named services ask for the key first.
  const canList = addressOk(url) && (hasKey || !needsKey || service === 'openrouter')
  const modelName = model.trim() || (about?.address ? '' : view.default_model)
  const missing = !name.trim()
    ? 'Name it.'
    : !addressOk(url)
      ? 'Type its address.'
      : needsKey && !hasKey
        ? 'Paste its API key.'
        : !modelName
          ? 'Pick a model.'
          : null
  const id = entry?.id
  const asked = {
    ...(id ? { id } : {}),
    service,
    ...(about?.address ? {} : { url: url.trim() }),
    token: typedKey || null,
  }

  // The provider is asked for its models once typing pauses; only the latest answer counts. With no new key the server
  // uses the saved one, at its own address only.
  const { mutate: ask } = listModels
  const question = canList ? JSON.stringify(asked) : ''
  useEffect(() => {
    const mine = ++check.current
    if (!question) return
    const timer = setTimeout(() => {
      setListing({ state: 'looking' })
      ask(
        { data: JSON.parse(question), headers: { 'Idempotency-Key': crypto.randomUUID() } },
        {
          onSuccess: (list) => {
            if (mine !== check.current) return
            const free = list.free ?? []
            if (list.listed && list.models.length > 0) {
              setListing({ state: 'listed', models: list.models, free })
              setModel((m) => (m.trim() ? m : (free[0] ?? list.models[0])))
            } else
              setListing({
                state: 'unlisted',
                why: 'It lists no models: type the model’s name.',
              })
          },
          onError: (error) => {
            if (mine !== check.current) return
            // The server explains a provider's refusal in its first line (the provider's own words follow it).
            const said =
              error instanceof ApiHttpError && error.status === 400
                ? error.message.split('\n')[0].trim()
                : ''
            setListing({
              state: 'unlisted',
              why: said || 'No answer from there yet: check the address.',
            })
          },
        },
      )
    }, LIST_AFTER)
    return () => clearTimeout(timer)
  }, [question, ask])

  /** Something the test and the list were about changed. */
  function edited(relist: boolean) {
    setTested({ kind: 'idle' })
    if (relist) setListing({ state: 'nothing' })
  }
  function pickService(next: Service) {
    if (next === service) return
    // A name that was the old service's follows the new one.
    const old = about?.label ?? ''
    if (!name.trim() || name.trim().replace(/ \d+$/, '').toLowerCase() === old.toLowerCase())
      setName(uniqueName(providers, services.find((s) => s.service === next)?.label ?? '', id))
    setService(next)
    setKey('')
    setReplacing(false)
    setRemovingKey(false)
    setModel('')
    setFreeOnly(false)
    edited(true)
  }
  function runTest() {
    setTested({ kind: 'running' })
    test.mutate(
      {
        data: { ...asked, model: modelName },
        headers: { 'Idempotency-Key': crypto.randomUUID() },
      },
      {
        onSuccess: (result) => setTested({ kind: 'done', result }),
        onError: (error) => setTested({ kind: 'failed', why: errorText(error).split('\n')[0] }),
      },
    )
  }
  function save(event: FormEvent) {
    event.preventDefault()
    if (missing || busy) return
    // An unconfirmed save retried with the same input keeps its ID; changed input gets a new one.
    const data: ProviderRequest = {
      kind: 'save',
      ...(id ? { id } : {}),
      name: name.trim(),
      service,
      ...(about?.address ? {} : { url: url.trim() }),
      model: modelName,
      ...(removingKey ? { token: '' } : typedKey ? { token: typedKey } : {}),
    }
    const signature = JSON.stringify(data)
    if (attempt.current?.signature !== signature)
      attempt.current = { signature, id: crypto.randomUUID() }
    change.mutate(
      { data, headers: { 'Idempotency-Key': attempt.current.id } },
      { onSuccess: (result) => onSaved(result.message) },
    )
  }

  const step = (ok: boolean, failed: boolean, text: string) => (
    <li className={ok ? 'step-met' : failed ? 'step-broken' : 'step-pending'}>
      {ok ? <Check size={15} /> : failed ? <X size={15} /> : <CircleAlert size={15} />}
      {text}
    </li>
  )
  const report = tested.kind === 'done' ? tested.result : null
  const wrongAddress = url.trim() !== '' && !addressOk(url)
  const listed = canList && listing.state === 'listed' ? listing : null
  const offered = listed
    ? matching(freeOnly ? listed.free : listed.models, searching ? model : '')
    : []

  let line: string | null = null
  if (wrongAddress) line = 'It starts with http:// or https://.'
  else if (!canList) line = needsKey ? 'Paste the API key to see its models.' : null
  else if (listing.state === 'looking') line = 'Asking for its models…'
  else if (listing.state === 'unlisted') line = listing.why
  else if (listed)
    line =
      (listed.models.length === 1 ? '1 model' : `${listed.models.length} models`) +
      (listed.free.length ? `, ${listed.free.length} free` : '')

  return (
    <Modal
      open
      onOpenChange={(value) => {
        if (!value && !busy) onClose()
      }}
      title={entry ? `Edit ${entry.name}` : 'Add a language model'}
      description={SENT}
    >
      <form id="provider-form" onSubmit={save} className="modal-body">
        <div className="provider-pair">
          <Field id="provider-service" label="Service">
            <SelectControl
              id="provider-service"
              value={service}
              disabled={busy}
              onValueChange={(value) => pickService(value as Service)}
            >
              {services.map((s) => (
                <SelectOption key={s.service} value={s.service}>
                  {s.label}
                </SelectOption>
              ))}
            </SelectControl>
          </Field>
          <Field id="provider-name" label="Name">
            <Input
              id="provider-name"
              value={name}
              maxLength={40}
              autoComplete="off"
              disabled={busy}
              onChange={(e) => setName(e.target.value)}
            />
          </Field>
        </div>
        {!about?.address && (
          <Field
            id="provider-url"
            label="Address"
            hint="Its OpenAI-compatible address, for example http://localhost:11434/v1 for Ollama."
          >
            <Input
              id="provider-url"
              value={typedUrl}
              placeholder="http://localhost:11434/v1"
              autoComplete="off"
              spellCheck={false}
              disabled={busy}
              onChange={(e) => {
                setTypedUrl(e.target.value)
                edited(true)
              }}
            />
          </Field>
        )}
        {savedKey && !replacing && !removingKey ? (
          <div className="provider-key" data-testid="saved-key">
            <span className="field-label-text">API key</span>
            <strong>
              {entry.token_unreadable ? 'Saved, but it can’t be read: replace it.' : 'Saved'}
            </strong>
            <div className="action-group">
              <Button
                disabled={busy}
                onClick={() => {
                  setReplacing(true)
                  edited(true)
                }}
              >
                Replace
              </Button>
              {!needsKey && (
                <Button
                  variant="danger"
                  disabled={busy}
                  onClick={() => {
                    setRemovingKey(true)
                    edited(false)
                  }}
                >
                  Remove key
                </Button>
              )}
            </div>
          </div>
        ) : removingKey ? (
          <div className="provider-key" data-testid="removing-key">
            <span className="field-label-text">API key</span>
            <strong>Removed at Save</strong>
            <Button
              onClick={() => {
                setRemovingKey(false)
                edited(false)
              }}
            >
              Keep it
            </Button>
          </div>
        ) : (
          <Field
            id="provider-key"
            label="API key"
            hint={`${needsKey ? '' : 'Only if the service needs one. '}It is kept on the server and never shown again.`}
          >
            <Input
              id="provider-key"
              type="password"
              value={key}
              autoComplete="new-password"
              disabled={busy}
              onChange={(e) => {
                setKey(e.target.value)
                edited(true)
              }}
            />
            {(about?.keys_page || replacing) && (
              <div className="provider-key-links">
                {about?.keys_page && (
                  <a href={about.keys_page} target="_blank" rel="noopener noreferrer">
                    Get a key <ExternalLink size={13} aria-hidden="true" />
                    <span className="sr-only">(opens in a new tab)</span>
                  </a>
                )}
                {replacing && savedKey && (
                  <button
                    type="button"
                    className="text-button"
                    disabled={busy}
                    onClick={() => {
                      setReplacing(false)
                      setKey('')
                      edited(true)
                    }}
                  >
                    Keep the saved one
                  </button>
                )}
              </div>
            )}
          </Field>
        )}
        <Field id="provider-model" label="Model">
          <Input
            id="provider-model"
            value={model}
            placeholder={
              listed ? 'Search its models, or type one' : about?.address ? '' : view.default_model
            }
            autoComplete="off"
            spellCheck={false}
            disabled={busy}
            onChange={(e) => {
              setModel(e.target.value)
              setSearching(true)
              edited(false)
            }}
          />
          {line && (
            <div className="provider-models-line">
              <p
                role="status"
                className={`provider-line${wrongAddress ? ' provider-line-broken' : ''}`}
                data-testid="address-line"
              >
                {line}
              </p>
              {listed && listed.free.length > 0 && (
                <label>
                  <input
                    type="checkbox"
                    checked={freeOnly}
                    onChange={(e) => setFreeOnly(e.target.checked)}
                  />
                  Free ones only
                </label>
              )}
            </div>
          )}
          {offered.length > 0 && (
            <div className="provider-models" role="group" aria-label="Its models">
              {offered.map((m) => (
                <button
                  type="button"
                  key={m}
                  aria-pressed={m === model}
                  disabled={busy}
                  onClick={() => {
                    setModel(m)
                    setSearching(false)
                    edited(false)
                  }}
                >
                  {m}
                  {m === model && <Check size={14} aria-hidden="true" />}
                </button>
              ))}
            </div>
          )}
        </Field>
        <div className="provider-test">
          <Button
            disabled={missing !== null || busy || tested.kind === 'running'}
            onClick={runTest}
          >
            {tested.kind === 'running' && <LoaderCircle size={16} className="animate-spin" />}
            Test
          </Button>
          <div aria-live="polite" data-testid="test-result">
            {tested.kind === 'idle' && (
              <p className="muted">{missing ?? 'Checks it answers before you save.'}</p>
            )}
            {tested.kind === 'running' && (
              <p className="muted">
                {about?.address ? 'Testing…' : 'Testing… a local model may take a while to load.'}
              </p>
            )}
            {tested.kind === 'failed' && (
              <p className="provider-line provider-line-broken">{tested.why}</p>
            )}
            {report && (
              <>
                <ul className="provider-steps" aria-label="Test result">
                  {step(report.reachable, report.failed === 'unreachable', 'It’s reachable')}
                  {step(report.token_accepted, report.failed === 'token', 'It takes the key')}
                  {step(
                    report.model_answered,
                    report.failed === 'model',
                    report.model_answered && report.ms != null
                      ? `The model answers (${(Math.max(report.ms, 100) / 1000).toFixed(1)} s)`
                      : 'The model answers',
                  )}
                </ul>
                {report.failed && (
                  <p className="muted">
                    {report.message}
                    {report.detail && <small className="provider-said">{report.detail}</small>}
                  </p>
                )}
                {report.request && (
                  <details className="provider-request">
                    <summary>Show the request</summary>
                    <pre tabIndex={0}>{report.request}</pre>
                    <CopyRequest request={report.request} />
                    <small>Put your key where it says YOUR_API_KEY to try it in a terminal.</small>
                  </details>
                )}
              </>
            )}
          </div>
        </div>
        {change.error && (
          <div role="alert" className="connected-error">
            <p>{errorText(change.error)}</p>
          </div>
        )}
      </form>
      <div className="modal-actions">
        <Button disabled={busy} onClick={onClose}>
          Cancel
        </Button>
        <Button
          variant="primary"
          type="submit"
          form="provider-form"
          disabled={missing !== null || busy}
        >
          {busy && <LoaderCircle size={16} className="animate-spin" />}
          Save and use
        </Button>
      </div>
    </Modal>
  )
}

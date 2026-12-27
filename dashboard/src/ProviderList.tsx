import { useState } from 'react'
import { Copy, LoaderCircle, Pencil, Trash2, TriangleAlert } from 'lucide-react'
import { Badge, Button, Modal } from './components/ui'
import { useChangeProvider } from './api/generated/http/client'
import type { ProviderEntry, ProviderRequest, ProviderView } from './api/generated/http/models'
import { ApiHttpError } from './api/transport'

const errorText = (error: unknown) =>
  error instanceof ApiHttpError
    ? error.message
    : 'Could not reach the server. Check the connection and retry.'

/** The providers set up: the one NPCs use is picked here, each is edited, copied or removed in its row. */
export function ProviderList({
  view,
  onEdit,
  onSaved,
}: {
  view: ProviderView
  onEdit: (entry: ProviderEntry) => void
  onSaved: (message: string) => void
}) {
  const change = useChangeProvider()
  const [removing, setRemoving] = useState<ProviderEntry | null>(null)
  const providers = view.providers ?? []
  const active = view.active ?? null
  const busy = change.isPending
  // While a pick is on its way its row shows as picked.
  const sent = change.variables?.data
  const used = busy && sent?.kind === 'use' ? (sent.id ?? null) : active

  function send(
    data: ProviderRequest,
    done?: (view: ProviderView, changed?: string | null) => void,
  ) {
    change.mutate(
      { data, headers: { 'Idempotency-Key': crypto.randomUUID() } },
      {
        onSuccess: (result) => {
          onSaved(result.message)
          done?.(result.provider, result.changed)
        },
      },
    )
  }
  function pick(entry: ProviderEntry | null) {
    // One that can't be used yet opens, to give what it needs: saving it uses it.
    if (entry?.missing) onEdit(entry)
    else if ((entry?.id ?? null) !== active) send({ kind: 'use', id: entry?.id ?? null })
  }
  const label = (service: string) =>
    view.services?.find((s) => s.service === service)?.label ?? service

  return (
    <>
      <ul className="provider-list" aria-label="Language models">
        <li className={used === null ? 'provider-used' : undefined}>
          <label>
            <input
              type="radio"
              name="provider"
              checked={used === null}
              disabled={busy}
              onChange={() => pick(null)}
            />
            <span>
              <strong>None</strong>
              <small>NPCs play and speak as before.</small>
            </span>
          </label>
        </li>
        {providers.map((p) => (
          <li key={p.id} className={used === p.id ? 'provider-used' : undefined}>
            <label>
              <input
                type="radio"
                name="provider"
                checked={used === p.id}
                disabled={busy}
                onChange={() => pick(p)}
              />
              <span>
                <strong>{p.name}</strong>
                <small>
                  {p.name.startsWith(label(p.service)) ? '' : `${label(p.service)} · `}
                  {p.model || 'No model yet'}
                </small>
              </span>
            </label>
            {p.missing && <Badge tone="amber">Needs {p.missing}</Badge>}
            <div className="provider-actions">
              <Button
                variant="ghost"
                className="icon-button"
                aria-label={`Edit ${p.name}`}
                title="Edit"
                disabled={busy}
                onClick={() => onEdit(p)}
              >
                <Pencil size={16} />
              </Button>
              <Button
                variant="ghost"
                className="icon-button"
                aria-label={`Duplicate ${p.name}`}
                title="Duplicate, with its key, to try another model"
                disabled={busy}
                onClick={() =>
                  send({ kind: 'duplicate', id: p.id }, (next, changed) => {
                    const copy = next.providers?.find((q) => q.id === changed)
                    if (copy) onEdit(copy)
                  })
                }
              >
                <Copy size={16} />
              </Button>
              <Button
                variant="ghost"
                className="icon-button danger-text"
                aria-label={`Remove ${p.name}`}
                title="Remove"
                disabled={busy}
                onClick={() => {
                  change.reset()
                  setRemoving(p)
                }}
              >
                <Trash2 size={16} />
              </Button>
            </div>
            {p.failing > 0 && p.problem && (
              <p className="provider-problem">
                <TriangleAlert size={15} aria-hidden="true" />
                <span>
                  {p.failing === 1 ? 'Its last answer' : `Its last ${p.failing} answers`} failed.{' '}
                  {p.problem.sentence}
                  {p.problem.detail && <small>{p.problem.detail}</small>}
                </span>
              </p>
            )}
          </li>
        ))}
      </ul>
      {change.error && !removing && (
        <p role="alert" className="connected-error">
          {errorText(change.error)}
        </p>
      )}
      <Modal
        open={removing !== null}
        onOpenChange={(open) => {
          if (!open && !busy) setRemoving(null)
        }}
        title={`Remove ${removing?.name ?? ''}?`}
        description={
          removing?.id === active
            ? 'Its key is deleted too. NPCs then play and speak as before.'
            : 'Its key is deleted too.'
        }
      >
        {change.error && (
          <div className="modal-body">
            <p role="alert" className="connected-error">
              {errorText(change.error)}
            </p>
          </div>
        )}
        <div className="modal-actions">
          <Button disabled={busy} onClick={() => setRemoving(null)}>
            Cancel
          </Button>
          <Button
            variant="danger"
            disabled={busy}
            onClick={() =>
              removing && send({ kind: 'remove', id: removing.id }, () => setRemoving(null))
            }
          >
            {busy && <LoaderCircle size={16} className="animate-spin" />}
            Remove
          </Button>
        </div>
      </Modal>
    </>
  )
}

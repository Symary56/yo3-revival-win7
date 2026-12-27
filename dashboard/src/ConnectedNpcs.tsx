import { useState } from 'react'
import type { FormEvent } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { BrainCircuit, Info, LoaderCircle, Plus, SlidersHorizontal } from 'lucide-react'
import { Button, Field, Modal, Panel, ReadOnlyNote, Refresh, Switch } from './components/ui'
import { Input, SelectControl, SelectOption } from './components/form-controls'
import {
  getGetProviderQueryKey,
  getListSettingsQueryKey,
  useChangeSettings,
  useGetProvider,
  useListNpcs,
  useListSettings,
} from './api/generated/http/client'
import type { ProviderEntry, SettingRow, StaffSession } from './api/generated/http/models'
import { ApiHttpError } from './api/transport'
import { ProviderDialog } from './ProviderDialog'
import { ProviderList } from './ProviderList'
import { PLAY, SENT, chosenLine } from './npc-minds'

const errorText = (error: unknown) =>
  error instanceof ApiHttpError
    ? error.message
    : 'Could not reach the server. Check the connection and retry.'

const find = (rows: SettingRow[] | undefined, name: string) => rows?.find((r) => r.name === name)
const numberRange = (row: SettingRow | undefined) =>
  row?.input.kind === 'number' ? { min: row.input.min, max: row.input.max } : { min: 0, max: 0 }

const limitFields = [
  { name: 'npc-llm-seconds', label: 'One move', unit: 'seconds' },
  { name: 'npc-llm-turn-seconds', label: 'One turn', unit: 'seconds' },
  { name: 'npc-llm-calls', label: 'Answers in a duel', unit: 'answers' },
  { name: 'npc-llm-blend', label: 'The model’s weight', unit: '' },
] as const

type Saver = (changes: [string, string][]) => Promise<void>

function NpcPicker({
  current,
  names,
  save,
  saving,
  error,
  onClose,
}: {
  current: string
  names: string[]
  save: Saver
  saving: boolean
  error: unknown
  onClose: () => void
}) {
  const chosen = current
    .split(',')
    .map((n) => n.trim())
    .filter(Boolean)
  const [every, setEvery] = useState(
    chosen.length === 0 || chosen.some((n) => n.toLowerCase() === 'all'),
  )
  // Names the setting lists that no NPC has are kept, ticked.
  const all = [
    ...names,
    ...chosen.filter(
      (n) => n.toLowerCase() !== 'all' && !names.some((m) => m.toLowerCase() === n.toLowerCase()),
    ),
  ]
  const [ticked, setTicked] = useState<string[]>(() =>
    every ? [] : all.filter((n) => chosen.some((c) => c.toLowerCase() === n.toLowerCase())),
  )
  // The NPCs in the list's order, whichever was ticked first.
  const value = every ? 'all' : all.filter((n) => ticked.includes(n)).join(', ')
  const flip = (name: string, on: boolean) => {
    // Under Every NPC every box shows ticked: unticking one leaves every NPC but that one.
    const base = every ? all : ticked
    setEvery(false)
    setTicked(on ? [...base.filter((n) => n !== name), name] : base.filter((n) => n !== name))
  }
  const count = every ? all.length : ticked.length
  return (
    <Modal
      open
      onOpenChange={(open) => {
        if (!open && !saving) onClose()
      }}
      title="Which NPCs"
      description="The NPCs the model plays and talks for; the others stay as they are. From the next duel."
      wide
    >
      <form
        id="npcs-form"
        className="modal-body"
        onSubmit={(e) => {
          e.preventDefault()
          if (value && !saving) void save([['npc-llm-npcs', value]]).then(onClose, () => undefined)
        }}
      >
        <label className="profile-role-confirm">
          <input
            type="checkbox"
            checked={every}
            disabled={saving}
            onChange={(e) => {
              setEvery(e.target.checked)
              if (e.target.checked) setTicked([])
            }}
          />
          Every NPC, those an update adds too
        </label>
        <ul className="npc-grid" aria-label="NPCs">
          {all.map((name) => (
            <li key={name}>
              <label>
                <input
                  type="checkbox"
                  checked={every || ticked.includes(name)}
                  disabled={saving}
                  onChange={(e) => flip(name, e.target.checked)}
                />
                {name}
              </label>
            </li>
          ))}
        </ul>
        <p className={`provider-line${value ? '' : ' provider-line-broken'}`} role="status">
          {every
            ? 'Every NPC'
            : count === 0
              ? 'Tick at least one NPC, or every NPC.'
              : count === 1
                ? '1 NPC'
                : `${count} NPCs`}
        </p>
        {Boolean(error) && (
          <div role="alert" className="connected-error">
            <p>{errorText(error)}</p>
          </div>
        )}
      </form>
      <div className="modal-actions">
        <div className="action-group">
          <Button disabled={saving} onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form="npcs-form" disabled={!value || saving}>
            {saving && <LoaderCircle size={16} className="animate-spin" />}
            Save
          </Button>
        </div>
      </div>
    </Modal>
  )
}

function LimitsDialog({
  rows,
  save,
  saving,
  error,
  onClose,
}: {
  rows: SettingRow[]
  save: Saver
  saving: boolean
  error: unknown
  onClose: () => void
}) {
  const [values, setValues] = useState<Record<string, string>>(() =>
    Object.fromEntries(limitFields.map((f) => [f.name, find(rows, f.name)?.value ?? ''])),
  )
  const valid = (name: string) => {
    const { min, max } = numberRange(find(rows, name))
    return (
      /^\d{1,6}$/.test(values[name]) && Number(values[name]) >= min && Number(values[name]) <= max
    )
  }
  const allValid = limitFields.every((f) => valid(f.name))
  function submit(event: FormEvent) {
    event.preventDefault()
    if (!allValid || saving) return
    // Only the values that changed, each one audited.
    const changes = limitFields
      .filter((f) => Number(values[f.name]) !== Number(find(rows, f.name)?.value))
      .map((f): [string, string] => [f.name, String(Number(values[f.name]))])
    if (changes.length === 0) onClose()
    else void save(changes).then(onClose, () => undefined)
  }
  return (
    <Modal
      open
      onOpenChange={(open) => {
        if (!open && !saving) onClose()
      }}
      title="Limits"
      description="Past these, the duel bot and the NPCs’ usual lines answer instead."
    >
      <form id="limits-form" className="modal-body" onSubmit={submit}>
        {limitFields.map((f) => {
          const { min, max } = numberRange(find(rows, f.name))
          return (
            <Field
              key={f.name}
              id={f.name}
              label={f.label}
              hint={`${min} to ${max}${f.unit ? ` ${f.unit}` : ''}${
                f.name === 'npc-llm-blend'
                  ? '. 100 plays the model’s pick, 0 the bot’s; between, how sure the model is decides.'
                  : ''
              }`}
            >
              <Input
                id={f.name}
                type="number"
                inputMode="numeric"
                min={min}
                max={max}
                step={1}
                required
                value={values[f.name]}
                disabled={saving}
                onChange={(e) => setValues({ ...values, [f.name]: e.target.value })}
              />
            </Field>
          )
        })}
        {Boolean(error) && (
          <div role="alert" className="connected-error">
            <p>{errorText(error)}</p>
          </div>
        )}
      </form>
      <div className="modal-actions">
        <div className="action-group">
          <Button disabled={saving} onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form="limits-form" disabled={!allValid || saving}>
            {saving && <LoaderCircle size={16} className="animate-spin" />}
            Save
          </Button>
        </div>
      </div>
    </Modal>
  )
}

export function ConnectedNpcs({ session }: { session: StaffSession }) {
  const client = useQueryClient()
  const admin = session.role === 'admin'
  const provider = useGetProvider({ query: { enabled: admin } })
  const settings = useListSettings({
    query: { enabled: admin && provider.data?.configured === true },
  })
  const npcs = useListNpcs({ query: { enabled: admin } })
  const [dialog, setDialog] = useState<'model' | 'npcs' | 'limits' | null>(null)
  const [editing, setEditing] = useState<ProviderEntry | null>(null)
  const [notice, setNotice] = useState('')
  const [failure, setFailure] = useState<unknown>(null)
  const change = useChangeSettings()
  const rows = settings.data?.settings
  const configured = provider.data?.configured === true
  const busy = change.isPending

  /** The dialog of a provider in the list, or of a new one. */
  function open(entry: ProviderEntry | null) {
    setNotice('')
    setEditing(entry)
    setDialog('model')
  }
  function providersChanged() {
    void client.invalidateQueries({ queryKey: getGetProviderQueryKey() })
    void client.invalidateQueries({ queryKey: getListSettingsQueryKey() })
  }
  const save: Saver = async (changes) => {
    setFailure(null)
    setNotice('')
    try {
      for (const [name, value] of changes)
        await change.mutateAsync({
          data: { kind: 'set', name, value },
          headers: { 'Idempotency-Key': crypto.randomUUID() },
        })
      setNotice('Saved: from the next duel.')
    } catch (error) {
      setFailure(error)
      throw error
    } finally {
      void client.invalidateQueries({ queryKey: getListSettingsQueryKey() })
    }
  }
  const quick = (name: string, value: string) => void save([[name, value]]).catch(() => undefined)

  if (!admin)
    return (
      <section aria-label="NPC language model" className="connected-npcs">
        <Panel title="Language model" description={SENT}>
          <ReadOnlyNote>Only administrators set up the language model.</ReadOnlyNote>
        </Panel>
      </section>
    )

  const p = provider.data
  const play = find(rows, 'npc-llm-play')
  const chat = find(rows, 'npc-llm-chat')
  const which = find(rows, 'npc-llm-npcs')
  const soon = ' The duel bot plays a move whenever the model is slow or fails.'
  return (
    <section aria-label="NPC language model" className="connected-npcs">
      {notice && (
        <p className="inline-notice notice-success" role="status">
          {notice}
        </p>
      )}
      <Panel
        icon={BrainCircuit}
        title="Language model"
        description="An AI model NPCs can play and talk with, online or on the server’s machine. The duel bot and the NPCs’ usual lines take over whenever it is slow or fails."
        action={
          <div className="action-group">
            <Button variant="primary" disabled={!p} onClick={() => open(null)}>
              <Plus size={16} /> Add…
            </Button>
            <Refresh
              label="Refresh language model"
              busy={provider.isFetching}
              onClick={() => void provider.refetch()}
            />
          </div>
        }
      >
        {provider.isPending && (
          <p role="status" className="connected-state">
            <LoaderCircle size={17} className="animate-spin" />
            Loading the language model…
          </p>
        )}
        {provider.error && (
          <p role="alert" className="connected-error">
            The language model could not be read. {errorText(provider.error)}
          </p>
        )}
        {p && (
          <ProviderList
            view={p}
            onEdit={open}
            onSaved={(message) => {
              setNotice(message)
              providersChanged()
            }}
          />
        )}
        <p className="provider-privacy">
          <Info size={15} aria-hidden="true" /> {SENT}
        </p>
      </Panel>

      {configured && (
        <Panel
          icon={SlidersHorizontal}
          title="How NPCs use it"
          description={`These apply from the next duel.${soon}`}
          className="npc-settings"
        >
          {settings.isPending && (
            <p role="status" className="connected-state">
              <LoaderCircle size={17} className="animate-spin" />
              Loading settings…
            </p>
          )}
          {settings.error && (
            <p role="alert" className="connected-error">
              The settings could not be read. {errorText(settings.error)}
            </p>
          )}
          {Boolean(failure) && dialog === null && (
            <p role="alert" className="connected-error">
              {errorText(failure)}
            </p>
          )}
          {rows && play && chat && which && (
            <>
              <div className="setting-row" data-testid="setting-npc-llm-play">
                <div>
                  <label htmlFor="npc-llm-play">How NPCs play</label>
                  <p>
                    Guided by the model, it picks among the moves the duel bot rates best; with the
                    model’s own choice, among every legal move; playing as the character, it decides
                    from the cards’ texts, its deck and the duel so far, with no word from the bot.
                    The duel bot plays a move whenever the model is slow or fails.
                  </p>
                </div>
                <div className="setting-control">
                  <SelectControl
                    id="npc-llm-play"
                    value={play.value}
                    disabled={busy}
                    onValueChange={(value) => quick('npc-llm-play', value)}
                  >
                    {(play.input.kind === 'choice' ? play.input.choices : []).map((c) => (
                      <SelectOption key={c} value={c}>
                        {PLAY[c] ?? c}
                      </SelectOption>
                    ))}
                  </SelectControl>
                </div>
              </div>
              <div className="setting-row" data-testid="setting-npc-llm-chat">
                <div>
                  <label htmlFor="npc-llm-chat">NPCs talk with the model</label>
                  <p>
                    NPCs speak in the duel’s chat in their own words and in character, and with
                    their usual lines when the model is slow or fails. Players see a note from
                    Server in the duel’s chat naming the NPC and the model’s host.
                  </p>
                </div>
                <div className="setting-control">
                  <Switch
                    id="npc-llm-chat"
                    checked={chat.value === 'on'}
                    disabled={busy}
                    onChange={(e) => quick('npc-llm-chat', e.target.checked ? 'on' : 'off')}
                  />
                </div>
              </div>
              <div className="setting-row" data-testid="setting-npc-llm-npcs">
                <div>
                  <strong>Which NPCs</strong>
                  <p>The NPCs the model plays and talks for; the others stay as they are.</p>
                </div>
                <div className="setting-control">
                  <span data-testid="chosen-npcs">{chosenLine(which.value)}</span>
                  <Button
                    disabled={busy || !npcs.data}
                    onClick={() => {
                      setFailure(null)
                      setNotice('')
                      setDialog('npcs')
                    }}
                  >
                    Choose…
                  </Button>
                </div>
              </div>
              <div className="setting-row" data-testid="setting-npc-llm-limits">
                <div>
                  <strong>Limits</strong>
                  <p>
                    How long the model may think about one move and one turn, how many answers one
                    duel may ask for, and how much its choice counts against the duel bot’s.
                  </p>
                </div>
                <div className="setting-control">
                  <span data-testid="limits-line">
                    {find(rows, 'npc-llm-seconds')?.value} s a move,{' '}
                    {find(rows, 'npc-llm-turn-seconds')?.value} s a turn,{' '}
                    {find(rows, 'npc-llm-calls')?.value} answers a duel.
                  </span>
                  <Button
                    disabled={busy}
                    onClick={() => {
                      setFailure(null)
                      setNotice('')
                      setDialog('limits')
                    }}
                  >
                    Change…
                  </Button>
                </div>
              </div>
            </>
          )}
        </Panel>
      )}

      {dialog === 'model' && p && (
        <ProviderDialog
          key={editing?.id ?? 'new'}
          view={p}
          entry={editing}
          onClose={() => setDialog(null)}
          onSaved={(message) => {
            setNotice(message)
            setDialog(null)
            providersChanged()
          }}
        />
      )}
      {dialog === 'npcs' && which && npcs.data && (
        <NpcPicker
          current={which.value}
          names={npcs.data.names}
          save={save}
          saving={busy}
          error={failure}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === 'limits' && rows && (
        <LimitsDialog
          rows={rows}
          save={save}
          saving={busy}
          error={failure}
          onClose={() => setDialog(null)}
        />
      )}
    </section>
  )
}

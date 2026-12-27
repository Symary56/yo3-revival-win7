import { useState } from 'react'
import type { FormEvent } from 'react'
import { Plus, Trash2 } from 'lucide-react'
import { z } from 'zod'
import { Input, SelectControl, SelectOption, Textarea } from './components/form-controls'
import { Button, Field, Switch } from './components/ui'
import type { SettingRow } from './api/generated/http/models'

/** Saves a value, or the default with `null`. Resolves to whether the server took it. */
export type SaveSetting = (value: string | null) => Promise<boolean>

const isSwitch = (s: SettingRow) =>
  s.input.kind === 'choice' &&
  s.input.choices.length === 2 &&
  ['on', 'off'].every((c) => s.input.kind === 'choice' && s.input.choices.includes(c))

function shown(s: SettingRow, value: string, choices?: Record<string, string>) {
  if (choices?.[value]) return choices[value]
  if (s.input.kind === 'regulation')
    return s.input.choices.find((c) => String(c.id) === value)?.name ?? (value || 'none')
  return value || 'none'
}

/** One setting, changed where it stands: a switch saves at once, anything else shows Save once it differs. */
export function SettingEditor({
  setting: s,
  words: { label, help = s.help, choices },
  locked,
  saving,
  message,
  failure,
  onSave,
}: {
  setting: SettingRow
  words: { label: string; help?: string; choices?: Record<string, string> }
  locked: boolean
  saving: boolean
  message?: string
  failure?: string
  onSave: SaveSetting
}) {
  const [draft, setDraft] = useState<string | null>(null)
  const value = draft ?? s.value
  const dirty = draft !== null && draft !== s.value
  const id = `setting-${s.name}`
  const disabled = locked || saving
  async function save(next: string | null) {
    if (await onSave(next)) setDraft(null)
  }
  function submit(event: FormEvent) {
    event.preventDefault()
    if (dirty && !disabled) void save(value)
  }
  const { input } = s
  return (
    <form className="setting-row" data-testid={id} onSubmit={submit}>
      <div>
        <label htmlFor={id}>{label}</label>
        <p id={`${id}-help`}>{help}</p>
        <p className="setting-applies">
          Applies {s.applies} · <code>{s.name}</code>
        </p>
      </div>
      <div className="setting-control">
        {isSwitch(s) ? (
          <Switch
            id={id}
            aria-describedby={`${id}-help`}
            checked={value === 'on'}
            disabled={disabled}
            onChange={(e) => void save(e.target.checked ? 'on' : 'off')}
          />
        ) : input.kind === 'choice' || (input.kind === 'regulation' && input.choices.length > 0) ? (
          <SelectControl
            id={id}
            aria-describedby={`${id}-help`}
            value={value}
            disabled={disabled}
            onValueChange={setDraft}
          >
            {input.kind === 'choice' ? (
              input.choices.map((c) => (
                <SelectOption key={c} value={c}>
                  {choices?.[c] ?? c}
                </SelectOption>
              ))
            ) : (
              <>
                <SelectOption value="">Server default</SelectOption>
                {value && !input.choices.some((c) => String(c.id) === value) && (
                  <SelectOption value={value}>{value}</SelectOption>
                )}
                {input.choices.map((c) => (
                  <SelectOption key={c.id} value={c.id}>
                    {c.name}
                  </SelectOption>
                ))}
              </>
            )}
          </SelectControl>
        ) : (
          <Input
            id={id}
            aria-describedby={`${id}-help`}
            type={input.kind === 'number' ? 'number' : 'text'}
            value={value}
            placeholder={input.kind === 'regulation' ? 'Server default' : 'Not set'}
            min={input.kind === 'number' ? input.min : undefined}
            max={input.kind === 'number' ? input.max : undefined}
            step={input.kind === 'number' ? 1 : undefined}
            maxLength={input.kind === 'text' ? input.max_length : undefined}
            required={input.kind === 'number'}
            disabled={disabled}
            onChange={(e) => setDraft(e.target.value)}
          />
        )}
        {dirty ? (
          <div className="action-group">
            <Button variant="primary" type="submit" disabled={disabled}>
              {saving ? 'Saving…' : 'Save'}
            </Button>
            <Button disabled={saving} onClick={() => setDraft(null)}>
              Cancel
            </Button>
          </div>
        ) : (
          s.overridden && (
            <p className="setting-default">
              Default: {shown(s, s.default_value, choices)}
              <button
                type="button"
                className="text-button"
                aria-label={`Reset ${label}`}
                disabled={disabled}
                onClick={() => void save(null)}
              >
                Reset
              </button>
            </p>
          )
        )}
        {message && !dirty && (
          <p role="status" className="setting-saved">
            {message}
          </p>
        )}
        {failure && (
          <p role="alert" className="field-error">
            {failure}
          </p>
        )}
      </div>
    </form>
  )
}

const newsSchema = z.array(z.object({ title: z.string(), body: z.string() })).max(10)
function readNews(value: string) {
  try {
    const news = newsSchema.safeParse(JSON.parse(value))
    return news.success ? news.data : null
  } catch {
    return null
  }
}

/** The game's Information list, edited on the page: it is long text, so no dialog. */
export function AnnouncementsEditor({
  setting,
  locked,
  saving,
  message,
  failure,
  onSave,
}: {
  setting: SettingRow
  locked: boolean
  saving: boolean
  message?: string
  failure?: string
  onSave: SaveSetting
}) {
  const saved = readNews(setting.value)
  const [draft, setDraft] = useState<z.infer<typeof newsSchema> | null>(null)
  const entries = draft ?? saved
  const disabled = locked || saving
  if (!entries)
    return (
      <p role="alert" className="connected-error">
        Could not read these announcements. Refresh to try again.
      </p>
    )
  const change = (index: number, patch: Partial<(typeof entries)[number]>) =>
    setDraft(entries.map((entry, i) => (i === index ? { ...entry, ...patch } : entry)))
  const dirty = draft !== null && JSON.stringify(draft) !== JSON.stringify(saved)
  async function save(next: string | null) {
    if (await onSave(next)) setDraft(null)
  }
  return (
    <form
      className="announcements"
      data-testid="setting-news"
      onSubmit={(event) => {
        event.preventDefault()
        if (dirty && !disabled) void save(JSON.stringify(entries))
      }}
    >
      {entries.map((entry, index) => (
        <fieldset className="announcement" key={index} disabled={disabled}>
          <legend className="sr-only">Announcement {index + 1}</legend>
          <Field id={`live-news-title-${index}`} label={`Title ${index + 1}`}>
            <Input
              id={`live-news-title-${index}`}
              value={entry.title}
              maxLength={128}
              required
              onChange={(e) => change(index, { title: e.target.value })}
            />
          </Field>
          <Field id={`live-news-body-${index}`} label={`Body ${index + 1}`}>
            <Textarea
              id={`live-news-body-${index}`}
              value={entry.body}
              maxLength={2048}
              rows={4}
              onChange={(e) => change(index, { body: e.target.value })}
            />
          </Field>
          <Button
            variant="ghost"
            className="icon-button danger-text"
            aria-label={`Remove announcement ${index + 1}`}
            title={entries.length === 1 ? 'The game needs at least one announcement' : 'Remove'}
            disabled={disabled || entries.length === 1}
            onClick={() => setDraft(entries.filter((_, i) => i !== index))}
          >
            <Trash2 size={16} />
          </Button>
        </fieldset>
      ))}
      <p className="field-hint">
        Markdown works in the launcher, where a progress block is a bar; the game shows the words
        alone. Up to 10 announcements.
      </p>
      {failure && (
        <p role="alert" className="connected-error">
          {failure}
        </p>
      )}
      {message && !dirty && (
        <p role="status" className="setting-saved">
          {message}
        </p>
      )}
      <div className="announcement-actions">
        <Button
          disabled={disabled || entries.length >= 10}
          onClick={() => setDraft([...entries, { title: '', body: '' }])}
        >
          <Plus size={15} /> Add announcement
        </Button>
        {setting.overridden && !dirty && (
          <Button variant="ghost" disabled={disabled} onClick={() => void save(null)}>
            Restore the default
          </Button>
        )}
        <div className="action-group">
          {dirty && (
            <Button disabled={saving} onClick={() => setDraft(null)}>
              Discard changes
            </Button>
          )}
          <Button variant="primary" type="submit" disabled={disabled || !dirty}>
            {saving ? 'Saving…' : 'Save announcements'}
          </Button>
        </div>
      </div>
    </form>
  )
}

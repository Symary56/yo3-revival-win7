import { useState } from 'react'
import type { FormEvent } from 'react'
import { Link } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { LoaderCircle, Megaphone, SlidersHorizontal, Wrench } from 'lucide-react'
import { z } from 'zod'
import {
  Accordion,
  AccordionItem,
  AccordionTrigger,
  AccordionContent,
} from './components/ui/accordion'
import { Input } from './components/form-controls'
import {
  Badge,
  Button,
  Field,
  Modal,
  Panel,
  ReadOnlyNote,
  Refresh,
  SearchField,
} from './components/ui'
import {
  getGetNewsHistoryQueryKey,
  getGetStaffSessionQueryKey,
  getListSettingsQueryKey,
  useChangeSettings,
  useListSettings,
} from './api/generated/http/client'
import type { ChangeSettingsMutationVariables } from './api/generated/http/client'
import type { NewsEntry, SettingsRequest, StaffSession } from './api/generated/http/models'
import {
  ChangeSettingsHeader,
  SettingsRequest as RequestSchema,
} from './api/generated/validation/schemas'
import { ApiHttpError } from './api/transport'
import { NewsHistory } from './NewsHistory'
import { readNews } from './news'
import { MaintenanceNotice, PlayersView } from './NewsPreview'
import { AnnouncementsEditor, SettingEditor } from './SettingEditors'
import type { SaveSetting } from './SettingEditors'
import { elsewhere, sections, wordsFor } from './setting-names'
import { shortTime } from './time'
import { UnlockCards } from './UnlockCards'

const pendingSchema = z.object({ data: RequestSchema, headers: ChangeSettingsHeader })
const errorText = (error: unknown) =>
  error instanceof ApiHttpError
    ? error.message
    : 'Could not reach the server. Retry this same change to confirm its outcome.'

type Change = SettingsRequest & { name?: string }
/** Which control a change belongs to: a setting's name, or the maintenance dialog. */
const owner = (data: Change) =>
  data.kind === 'set' || data.kind === 'reset' ? (data.name ?? '') : 'maintenance'

export function ConnectedSettings({
  session,
  view = 'all',
}: {
  session: StaffSession
  view?: 'all' | 'news' | 'registry'
}) {
  const client = useQueryClient()
  const list = useListSettings()
  const storageKey = `yo3:pending-settings:${session.user_id}`
  const [initial] = useState(() => {
    try {
      const raw = sessionStorage.getItem(storageKey)
      return { pending: raw ? pendingSchema.parse(JSON.parse(raw)) : null, error: '' }
    } catch {
      return {
        pending: null,
        error: 'Could not restore a settings change. Check the audit log before making another.',
      }
    }
  })
  // A change whose answer never came: kept, with its request ID, until the server confirms it.
  const [pending, setPending] = useState<ChangeSettingsMutationVariables | null>(initial.pending)
  const [storageError, setStorageError] = useState(initial.error)
  const [outcome, setOutcome] = useState<{ for: string; message?: string; failure?: string }>()
  const [maintenance, setMaintenance] = useState<'schedule' | 'cancel' | null>(null)
  const [minutes, setMinutes] = useState('30')
  const [notice, setNotice] = useState('')
  const [newsDraft, setNewsDraft] = useState<NewsEntry[] | null>(null)
  const [query, setQuery] = useState('')
  const [changedOnly, setChangedOnly] = useState(false)
  const [openGroups, setOpenGroups] = useState(
    sections.filter((section) => !section.advanced).map((section) => section.name),
  )
  const mutation = useChangeSettings()
  const admin = session.role === 'admin'
  const busy = mutation.isPending
  const sending = busy && mutation.variables ? owner(mutation.variables.data) : ''
  const locked = !admin || Boolean(pending || storageError) || busy || Boolean(list.error)
  const current = list.data

  async function send(variables: ChangeSettingsMutationVariables) {
    const target = owner(variables.data)
    setOutcome(undefined)
    try {
      const saved = await mutation.mutateAsync(variables)
      try {
        sessionStorage.removeItem(storageKey)
        setPending(null)
      } catch {
        setStorageError('The change was saved, but this browser could not clear its retry request.')
      }
      setOutcome({ for: target, message: saved.message })
      void client.invalidateQueries({ queryKey: getGetNewsHistoryQueryKey() })
      await client.invalidateQueries({ queryKey: getListSettingsQueryKey() })
      return true
    } catch (error) {
      setOutcome({ for: target, failure: errorText(error) })
      if (error instanceof ApiHttpError && [401, 403].includes(error.status))
        void client.invalidateQueries({ queryKey: getGetStaffSessionQueryKey() })
      // The server refused it, so nothing is in doubt: the value stays in its control to correct.
      if (error instanceof ApiHttpError && [400, 404, 409, 413, 415].includes(error.status)) {
        try {
          sessionStorage.removeItem(storageKey)
          setPending(null)
        } catch {
          setStorageError('Could not clear the refused request. No new change was sent.')
        }
      }
      return false
    }
  }
  async function change(data: SettingsRequest) {
    if (locked) return false
    const variables = { data, headers: { 'Idempotency-Key': crypto.randomUUID() } }
    if (!pendingSchema.safeParse(variables).success) return false
    try {
      sessionStorage.setItem(storageKey, JSON.stringify(variables))
      setPending(variables)
    } catch {
      setStorageError('Could not retain this change safely. No request was sent.')
      return false
    }
    return send(variables)
  }
  const saver =
    (name: string): SaveSetting =>
    (value) =>
      change(value === null ? { kind: 'reset', name } : { kind: 'set', name, value })
  const said = (name: string) => (outcome?.for === name ? outcome : undefined)
  function begin(kind: 'schedule' | 'cancel') {
    setMinutes('30')
    setNotice(current?.settings.find((s) => s.name === 'maintenance-message')?.value ?? '')
    setOutcome(undefined)
    setMaintenance(kind)
  }
  function submit(event: FormEvent) {
    event.preventDefault()
    if (busy) return
    void change(
      maintenance === 'cancel'
        ? { kind: 'cancel_maintenance' }
        : { kind: 'schedule_maintenance', minutes: Number(minutes), message: notice },
    ).then((saved) => saved && setMaintenance(null))
  }

  const news = current?.settings.find((s) => s.input.kind === 'news')
  const filtering = Boolean(query.trim() || changedOnly)
  // Not a setting, but it belongs with the cards: found by its name, never "changed".
  const unlocking = admin && !changedOnly && 'unlock all cards'.includes(query.trim().toLowerCase())
  const groups = sections
    .map((section, index) => ({
      ...section,
      unlocking: unlocking && section.name === 'Cards',
      rows:
        current?.settings.filter((s) => {
          const found = sections.findIndex((item) => s.name in item.settings)
          return (
            !elsewhere(s.name) &&
            (found < 0 ? sections.length - 1 : found) === index &&
            (!changedOnly || s.overridden) &&
            `${wordsFor(s.name).label} ${wordsFor(s.name).help ?? ''} ${s.name} ${s.help}`
              .toLowerCase()
              .includes(query.trim().toLowerCase())
          )
        }) ?? [],
    }))
    .filter((section) => section.rows.length > 0 || section.unlocking)

  const refresh = (
    <Refresh
      label="Refresh settings"
      checkedAt={current?.checked_at}
      busy={list.isFetching || busy}
      onClick={() => void list.refetch()}
    />
  )
  const problems = (
    <>
      {!admin && <ReadOnlyNote>Only administrators can change server settings.</ReadOnlyNote>}
      {storageError && (
        <p role="alert" className="connected-error">
          {storageError}
        </p>
      )}
      {pending && !busy && (
        <div role="alert" className="inline-notice notice-warning">
          <span>
            {outcome?.failure && `${outcome.failure} `}
            The change to{' '}
            <strong>
              {owner(pending.data) === 'news'
                ? 'the announcements'
                : wordsFor(owner(pending.data)).label}
            </strong>{' '}
            was not confirmed.
          </span>
          <Button onClick={() => void send(pending).then((saved) => saved && setMaintenance(null))}>
            Retry same change
          </Button>
        </div>
      )}
      {list.isPending && (
        <p className="connected-state">
          <LoaderCircle size={16} className="spin" /> Loading settings…
        </p>
      )}
      {list.error && (
        <p role="alert" className="connected-error">
          {errorText(list.error)} Use Refresh settings to try again.
        </p>
      )}
    </>
  )
  return (
    <>
      {view !== 'registry' && (
        <>
          <Panel
            className="connected-panel"
            icon={Wrench}
            title="Maintenance"
            description={
              !current
                ? undefined
                : current.maintenance_at
                  ? `${current.maintenance_active ? 'Since' : 'Starts'} ${shortTime(current.maintenance_at)}. Only staff can stay signed in during maintenance.`
                  : 'Players can sign in and play.'
            }
            action={
              <div className="action-group">
                {current && (
                  <Badge
                    tone={
                      current.maintenance_active
                        ? 'red'
                        : current.maintenance_at
                          ? 'amber'
                          : 'green'
                    }
                  >
                    {current.maintenance_active
                      ? 'Active'
                      : current.maintenance_at
                        ? 'Scheduled'
                        : 'Off'}
                  </Badge>
                )}
                {current?.maintenance_at && (
                  <Button disabled={locked} onClick={() => begin('cancel')}>
                    Cancel maintenance
                  </Button>
                )}
                <Button disabled={locked || !current} onClick={() => begin('schedule')}>
                  {current?.maintenance_at ? 'Reschedule' : 'Schedule maintenance'}
                </Button>
                {refresh}
              </div>
            }
          >
            {problems}
            {said('maintenance')?.message && (
              <p role="status" className="inline-notice notice-success">
                {current?.maintenance_at ? 'Maintenance saved.' : 'Maintenance is off.'}
              </p>
            )}
          </Panel>
          {news && (
            <Panel
              className="connected-panel"
              icon={Megaphone}
              title="Announcements"
              description="The news in the launcher and in the game’s Information list. Players online see a change at once."
            >
              <div className="news-desk">
                <AnnouncementsEditor
                  setting={news}
                  locked={locked}
                  saving={sending === 'news'}
                  message={said('news')?.message && 'Announcements saved.'}
                  failure={pending ? undefined : said('news')?.failure}
                  draft={newsDraft}
                  setDraft={setNewsDraft}
                  onSave={saver('news')}
                />
                <PlayersView
                  entries={newsDraft ?? readNews(news.value) ?? []}
                  now={Date.parse(current?.checked_at ?? '')}
                  maintenance={
                    current?.maintenance_at && !current.maintenance_active
                      ? {
                          startsAt: current.maintenance_at,
                          message:
                            current.settings.find((s) => s.name === 'maintenance-message')?.value ??
                            '',
                        }
                      : undefined
                  }
                />
              </div>
            </Panel>
          )}
          {view === 'news' && current && (
            <NewsHistory
              reuse={
                !locked && news
                  ? {
                      blocked:
                        newsDraft !== null &&
                        JSON.stringify(newsDraft) !== JSON.stringify(readNews(news.value)),
                      use: (entries) => {
                        setNewsDraft(entries)
                        document
                          .querySelector('[data-testid="setting-news"]')
                          ?.scrollIntoView({ block: 'center', behavior: 'smooth' })
                      },
                    }
                  : undefined
              }
            />
          )}
        </>
      )}
      {view !== 'news' && (
        <Panel
          className="connected-panel settings-registry"
          icon={SlidersHorizontal}
          title="Server settings"
          description="Saved without a restart. Each setting says when it applies."
          action={view === 'registry' ? refresh : undefined}
        >
          {view === 'registry' && problems}
          {current && (
            <div className="connected-settings-list">
              <div className="settings-filters">
                <SearchField
                  value={query}
                  onChange={setQuery}
                  placeholder="Find a setting…"
                  label="Find a setting"
                />
                <label className="settings-custom-filter">
                  <input
                    type="checkbox"
                    checked={changedOnly}
                    onChange={(event) => setChangedOnly(event.target.checked)}
                  />
                  Changed only
                </label>
              </div>
              <Accordion
                key={JSON.stringify([query.trim(), changedOnly])}
                type="multiple"
                value={filtering ? undefined : openGroups}
                defaultValue={groups.map((section) => section.name)}
                onValueChange={(value) => {
                  if (!filtering) setOpenGroups(value)
                }}
              >
                {groups.map((section) => (
                  <AccordionItem
                    key={section.name}
                    value={section.name}
                    className="settings-group"
                    aria-label={section.name}
                  >
                    <AccordionTrigger className="settings-group-trigger">
                      <section.icon size={18} strokeWidth={1.8} aria-hidden="true" />
                      <span className="settings-group-text">
                        <span className="settings-group-title">{section.name}</span>
                        <span className="settings-group-description">{section.description}</span>
                      </span>
                    </AccordionTrigger>
                    <AccordionContent className="settings-group-content">
                      {section.rows.map((s) => (
                        <SettingEditor
                          key={s.name}
                          setting={s}
                          words={wordsFor(s.name)}
                          locked={locked}
                          saving={sending === s.name}
                          message={said(s.name)?.message && 'Saved'}
                          failure={said(s.name)?.failure}
                          onSave={saver(s.name)}
                        />
                      ))}
                      {section.unlocking && <UnlockCards />}
                    </AccordionContent>
                  </AccordionItem>
                ))}
              </Accordion>
              {groups.length === 0 && (
                <div className="connected-empty">
                  <p>No matching settings.</p>
                  <Button
                    onClick={() => {
                      setQuery('')
                      setChangedOnly(false)
                    }}
                  >
                    Clear filters
                  </Button>
                </div>
              )}
              <p className="settings-elsewhere">
                Announcements and maintenance are on <Link to="/news">News & maintenance</Link>, the
                NPCs’ language model on <Link to="/npcs">its own page</Link>.
              </p>
            </div>
          )}
        </Panel>
      )}
      <Modal
        open={maintenance !== null}
        onOpenChange={(value) => {
          if (!value && !busy) setMaintenance(null)
        }}
        title={maintenance === 'cancel' ? 'Cancel maintenance' : 'Schedule maintenance'}
        description={
          maintenance === 'cancel'
            ? 'Players can sign in again. Anyone already seeing the game’s maintenance icon keeps it until their next login.'
            : 'When it starts, player duels end and everyone except staff is signed out.'
        }
      >
        <form id="connected-maintenance" onSubmit={submit} className="modal-body">
          {maintenance === 'schedule' && (
            <>
              <Field id="maintenance-minutes" label="Starts in (minutes)" hint="0 starts it now.">
                <Input
                  id="maintenance-minutes"
                  type="number"
                  min={0}
                  max={
                    current
                      ? Math.floor((4294967295 - Date.parse(current.checked_at) / 1000) / 60)
                      : undefined
                  }
                  step={1}
                  value={minutes}
                  required
                  disabled={busy || Boolean(pending)}
                  onChange={(e) => setMinutes(e.target.value)}
                />
              </Field>
              <Field id="maintenance-message" label="Message to players">
                <Input
                  id="maintenance-message"
                  value={notice}
                  maxLength={200}
                  disabled={busy || Boolean(pending)}
                  onChange={(e) => setNotice(e.target.value)}
                />
              </Field>
              {Number(minutes) > 0 ? (
                <div className="notice-preview">
                  <p>Until then, the game shows this countdown and notice:</p>
                  <MaintenanceNotice minutes={Number(minutes)} message={notice} />
                </div>
              ) : (
                <p className="field-hint">
                  Starting now skips the countdown. Players who try to sign in see your message.
                </p>
              )}
            </>
          )}
          {said('maintenance')?.failure && (
            <p role="alert" className="connected-error">
              {said('maintenance')?.failure}
            </p>
          )}
        </form>
        <div className="modal-actions">
          <Button disabled={busy} onClick={() => setMaintenance(null)}>
            {pending ? 'Close' : 'Cancel'}
          </Button>
          {pending ? (
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => void send(pending).then((saved) => saved && setMaintenance(null))}
            >
              {busy ? 'Saving…' : 'Retry same change'}
            </Button>
          ) : (
            <Button
              variant={maintenance === 'schedule' && minutes === '0' ? 'danger' : 'primary'}
              type="submit"
              form="connected-maintenance"
              disabled={locked}
            >
              {maintenance === 'cancel'
                ? 'End maintenance'
                : minutes === '0'
                  ? 'Start now'
                  : 'Schedule'}
            </Button>
          )}
        </div>
      </Modal>
    </>
  )
}

import { useState } from 'react'
import { ChevronDown, History, LoaderCircle, Megaphone, RotateCcw, Wrench } from 'lucide-react'
import { useInfiniteQuery } from '@tanstack/react-query'
import { getGetNewsHistoryQueryKey, getNewsHistory } from './api/generated/http/client'
import type { NewsEntry, NewsHistoryEntry } from './api/generated/http/models'
import { Button, Panel, Refresh, When } from './components/ui'
import { describeNews, unsupported, useNewsPreview } from './news'
import { LauncherNews } from './NewsPreview'
import { shortTime } from './time'

/** Loads an old post into the editor; `blocked` while something unsaved is there. */
interface Reuse {
  blocked: boolean
  use: (entries: NewsEntry[]) => void
}

function Past({ entries, reuse }: { entries: NewsEntry[]; reuse?: Reuse }) {
  const preview = useNewsPreview(entries)
  return (
    <div className="news-past">
      {preview.isPending && (
        <p role="status" className="connected-state">
          <LoaderCircle size={16} className="spin" /> Loading…
        </p>
      )}
      {preview.error && (
        <p role="alert" className="connected-error">
          This post could not be shown: {preview.error.message}
        </p>
      )}
      {preview.data && <LauncherNews entries={preview.data.entries} />}
      {reuse && (
        <Button
          disabled={reuse.blocked}
          title={reuse.blocked ? 'Save or discard what you are writing first' : undefined}
          onClick={() => reuse.use(entries)}
        >
          <RotateCcw size={15} /> Edit and post again
        </Button>
      )}
    </div>
  )
}

function Row({
  row,
  older,
  current,
  reuse,
}: {
  row: NewsHistoryEntry
  older?: NewsEntry[]
  current: boolean
  reuse?: Reuse
}) {
  const [open, setOpen] = useState(false)
  const { change } = row
  const news = change.kind === 'news'
  const Icon = news ? Megaphone : Wrench
  const words = (() => {
    switch (change.kind) {
      case 'news':
        return describeNews(change.entries, older)
      case 'maintenance_planned':
        return `Maintenance planned for ${shortTime(change.starts_at)}${change.message ? `: “${change.message}”` : ''}`
      case 'maintenance_off':
        return 'Maintenance ended or called off'
      case 'maintenance_message':
        return `Maintenance message changed: “${change.message}”`
    }
  })()
  const line = (
    <>
      <span className="news-row-icon">
        <Icon size={15} aria-hidden="true" />
      </span>
      <span className="news-row-text">
        <span>{words}</span>
        <small>
          <When at={row.at} /> · {row.actor}
          {current && ' · Showing now'}
        </small>
      </span>
    </>
  )
  return (
    <li>
      {change.kind === 'news' ? (
        <>
          <button
            type="button"
            className="news-row"
            aria-expanded={open}
            onClick={() => setOpen(!open)}
          >
            {line}
            <ChevronDown size={16} aria-hidden="true" className="news-row-chevron" />
          </button>
          {open && <Past entries={change.entries} reuse={current ? undefined : reuse} />}
        </>
      ) : (
        <div className="news-row">{line}</div>
      )}
    </li>
  )
}

/** Past announcements and maintenance, newest first, in a list that scrolls in place. */
export function NewsHistory({ reuse }: { reuse?: Reuse }) {
  const history = useInfiniteQuery({
    queryKey: getGetNewsHistoryQueryKey(),
    queryFn: ({ pageParam }) =>
      getNewsHistory({ limit: 20, ...(pageParam ? { before: pageParam } : {}) }),
    initialPageParam: '',
    getNextPageParam: (page) => page.next_before ?? undefined,
  })
  if (unsupported(history.error)) return null
  const rows = history.data?.pages.flatMap((page) => page.entries) ?? []
  const posts = rows.flatMap((row) => (row.change.kind === 'news' ? [row] : []))
  const newsBefore = (row: NewsHistoryEntry) => {
    const older = posts[posts.indexOf(row) + 1]?.change
    return older?.kind === 'news' ? older.entries : undefined
  }
  return (
    <Panel
      className="connected-panel"
      icon={History}
      title="History"
      description="Past announcements and maintenance. Open a post to see it as players did."
      action={
        <Refresh
          label="Refresh news history"
          checkedAt={history.data?.pages[0]?.checked_at}
          busy={history.isFetching}
          onClick={() => void history.refetch()}
        />
      }
    >
      {history.isPending && (
        <p role="status" className="connected-state">
          <LoaderCircle size={16} className="spin" /> Loading history…
        </p>
      )}
      {history.error && (
        <p role="alert" className="connected-error">
          The history could not be read: {history.error.message}
        </p>
      )}
      {history.data && !rows.length && (
        <p className="connected-state">Nothing posted yet. Your first change will appear here.</p>
      )}
      {rows.length > 0 && (
        <div className="news-history" role="region" aria-label="News history" tabIndex={0}>
          <ol>
            {rows.map((row) => (
              <Row
                key={row.id}
                row={row}
                older={newsBefore(row)}
                current={row === posts[0]}
                reuse={reuse}
              />
            ))}
          </ol>
          {history.hasNextPage && (
            <Button
              variant="ghost"
              disabled={history.isFetchingNextPage}
              onClick={() => void history.fetchNextPage()}
            >
              {history.isFetchingNextPage ? 'Loading…' : 'Show older'}
            </Button>
          )}
        </div>
      )}
    </Panel>
  )
}

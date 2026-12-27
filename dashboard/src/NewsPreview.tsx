import { useState } from 'react'
import type { ReactNode } from 'react'
import { Bell, Gamepad2, MonitorDown, Wrench } from 'lucide-react'
import type { NewsEntry, NewsMark, NewsPiece, NewsPreview } from './api/generated/http/models'
import { unsupported, useNewsPreview } from './news'

const tags: Partial<Record<NewsMark, keyof React.JSX.IntrinsicElements>> = {
  paragraph: 'p',
  heading: 'h4',
  list: 'ul',
  numbered_list: 'ol',
  item: 'li',
  quote: 'blockquote',
  bold: 'strong',
  italic: 'em',
  struck: 's',
  row: 'tr',
  cell: 'td',
}

function Progress({ piece }: { piece: Extract<NewsPiece, { kind: 'progress' }> }) {
  const [raised, goal] = piece.amounts.split(' of ')
  const funded = piece.percent >= 100
  const percent = Math.round(piece.percent)
  return (
    <div className={`news-progress ${funded ? 'funded' : ''}`}>
      <div>
        <strong>{piece.label}</strong>
        <span>
          <strong>{raised}</strong> of {goal}
        </span>
      </div>
      <div>
        <div className="news-bar">
          <span style={{ width: `${Math.min(100, piece.percent)}%` }} />
          <b>{funded ? (percent > 100 ? `FUNDED · ${percent}%` : 'FUNDED') : `${percent}%`}</b>
        </div>
        {piece.link && (
          <a href={piece.link} target="_blank" rel="noopener noreferrer">
            {piece.button}
          </a>
        )}
      </div>
    </div>
  )
}

/** Draws the server's reading of an entry's Markdown: marks nest until they close. */
export function NewsBody({ pieces }: { pieces: NewsPiece[] }) {
  let at = 0
  function inside(): ReactNode[] {
    const nodes: ReactNode[] = []
    while (at < pieces.length) {
      const key = at
      const piece = pieces[at++]
      switch (piece.kind) {
        case 'close':
          return nodes
        case 'open': {
          const children = inside()
          if (piece.mark === 'table')
            nodes.push(
              <table key={key}>
                <tbody>{children}</tbody>
              </table>,
            )
          else if (piece.mark === 'head_row')
            nodes.push(
              <tr key={key} className="news-head-row">
                {children}
              </tr>,
            )
          else {
            const Tag = tags[piece.mark] ?? 'span'
            nodes.push(<Tag key={key}>{children}</Tag>)
          }
          break
        }
        case 'link':
          nodes.push(
            <a key={key} href={piece.url} target="_blank" rel="noopener noreferrer">
              {inside()}
            </a>,
          )
          break
        case 'text':
          nodes.push(piece.text)
          break
        case 'code':
          nodes.push(<code key={key}>{piece.text}</code>)
          break
        case 'block':
          nodes.push(<pre key={key}>{piece.text}</pre>)
          break
        case 'progress':
          nodes.push(<Progress key={key} piece={piece} />)
          break
        case 'break':
          nodes.push(<br key={key} />)
          break
        case 'rule':
          nodes.push(<hr key={key} />)
          break
      }
    }
    return nodes
  }
  return <>{inside()}</>
}

/** The launcher's Information panel, in its own colours whatever the dashboard's theme. */
export function LauncherNews({ entries }: { entries: NewsPreview['entries'] }) {
  return (
    <div className="launcher-news">
      <div className="launcher-news-title">Information</div>
      <div className="launcher-news-list" role="region" aria-label="Launcher preview" tabIndex={0}>
        {entries.map((entry, index) => (
          <article key={index}>
            <h3>{entry.title || 'Untitled'}</h3>
            <NewsBody pieces={entry.body} />
          </article>
        ))}
      </div>
    </div>
  )
}

export interface PlannedMaintenance {
  startsAt: string
  message: string
}

/** The date the game writes over each entry: when it last asked for the list. */
function gameTime(at: number) {
  const date = new Date(at)
  const two = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())} ${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}`
}

/** The game's bell panel: words alone, a planned maintenance first. */
function GameNews({
  entries,
  maintenance,
  now,
}: {
  entries: NewsPreview['entries']
  maintenance?: PlannedMaintenance
  now: number
}) {
  const shown = [
    ...(maintenance ? [{ title: 'Maintenance', body: maintenance.message || 'Maintenance' }] : []),
    ...entries.map((entry) => ({ title: entry.game_title || 'Untitled', body: entry.game_body })),
  ]
  return (
    <div className="game-news">
      <div className="game-news-title">
        <Bell size={14} aria-hidden="true" />
      </div>
      <div className="game-news-list" role="region" aria-label="Game preview" tabIndex={0}>
        {shown.map((entry, index) => (
          <article key={index}>
            <time>{gameTime(now)}</time>
            <h3>{entry.title}</h3>
            <p>{entry.body}</p>
          </article>
        ))}
      </div>
    </div>
  )
}

/** The game's wrench with the time left, and the notice it opens. */
export function MaintenanceNotice({ minutes, message }: { minutes: number; message: string }) {
  const two = (n: number) => String(n).padStart(2, '0')
  return (
    <div className="game-notice" role="group" aria-label="What players see">
      <span className="game-wrench">
        <Wrench size={20} aria-hidden="true" />
        {two(Math.min(99, Math.floor(minutes / 60)))} {two(minutes % 60)}
      </span>
      <div>
        <strong>Maintenance</strong>
        <span>{message.trim() || 'Maintenance'}</span>
      </div>
    </div>
  )
}

/** What players would see of the announcements being written, in the launcher or in the game. */
export function PlayersView({
  entries,
  maintenance,
  now,
}: {
  entries: NewsEntry[]
  maintenance?: PlannedMaintenance
  now: number
}) {
  const [place, setPlace] = useState<'launcher' | 'game'>('launcher')
  const preview = useNewsPreview(entries)
  if (unsupported(preview.error)) return null
  return (
    <section className="players-view" aria-label="What players see">
      <header>
        <h3>What players see</h3>
        <div className="segments" role="group" aria-label="Preview in">
          <button
            type="button"
            aria-pressed={place === 'launcher'}
            onClick={() => setPlace('launcher')}
          >
            <MonitorDown size={14} aria-hidden="true" /> Launcher
          </button>
          <button type="button" aria-pressed={place === 'game'} onClick={() => setPlace('game')}>
            <Gamepad2 size={14} aria-hidden="true" /> Game
          </button>
        </div>
      </header>
      {preview.error && (
        <p role="alert" className="connected-error">
          The preview could not be made: {preview.error.message}
        </p>
      )}
      {preview.data &&
        (place === 'launcher' ? (
          <LauncherNews entries={preview.data.entries} />
        ) : (
          <GameNews entries={preview.data.entries} maintenance={maintenance} now={now} />
        ))}
    </section>
  )
}

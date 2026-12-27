import { SelectControl, SelectOption } from './components/form-controls'
import { useState } from 'react'
import { Link } from 'react-router-dom'
import { Copy, LoaderCircle, Terminal, TriangleAlert } from 'lucide-react'
import { Button, Field, Panel, Refresh } from './components/ui'
import { useGetServerLogs } from './api/generated/http/client'
import { ApiHttpError } from './api/transport'
export function ConnectedLogs({ summary = false }: { summary?: boolean }) {
  const [problems, setProblems] = useState(summary)
  const [limit, setLimit] = useState(summary ? 10 : 200)
  const [automatic, setAutomatic] = useState(false)
  const [copyState, setCopyState] = useState('')
  const logs = useGetServerLogs(
    { limit, problems },
    { query: { refetchInterval: automatic ? 5000 : false } },
  )
  async function copy() {
    try {
      await navigator.clipboard.writeText(
        logs.data?.lines.map((line) => line.text).join('\n') ?? '',
      )
      setCopyState('Visible log lines copied.')
    } catch {
      setCopyState('Could not copy logs. Select the text below and copy it manually.')
    }
  }
  const refresh = (
    <Refresh
      label="Refresh server logs"
      checkedAt={logs.data?.checked_at}
      busy={logs.isFetching}
      onClick={() => void logs.refetch()}
    />
  )
  return (
    <section aria-label={summary ? 'Recent problems' : 'Server logs'}>
      <Panel
        className="connected-panel"
        icon={summary ? TriangleAlert : undefined}
        title={summary ? 'Recent problems' : undefined}
        description={summary ? 'The newest warnings and errors in the server’s log.' : undefined}
        action={
          summary && (
            <div className="action-group">
              <Link className="button button-secondary" to="/logs">
                <Terminal size={15} /> All logs
              </Link>
              {refresh}
            </div>
          )
        }
      >
        {!summary && (
          <div className="table-toolbar">
            <label className="toolbar-check">
              <input
                type="checkbox"
                checked={problems}
                onChange={(event) => setProblems(event.target.checked)}
              />{' '}
              Warnings and errors only
            </label>
            <label className="toolbar-check">
              <input
                type="checkbox"
                checked={automatic}
                onChange={(event) => setAutomatic(event.target.checked)}
              />{' '}
              Refresh every 5 seconds
            </label>
            <Field id="logs-limit" label="Lines">
              <SelectControl
                id="logs-limit"
                value={limit}
                onValueChange={(value) => setLimit(Number(value))}
              >
                {[50, 100, 200, 500].map((n) => (
                  <SelectOption key={n} value={n}>
                    {n}
                  </SelectOption>
                ))}
              </SelectControl>
            </Field>
            <div className="action-group">
              <Button disabled={!logs.data?.lines.length} onClick={() => void copy()}>
                <Copy size={15} /> Copy
              </Button>
              {refresh}
            </div>
          </div>
        )}
        {logs.isPending && (
          <p role="status" className="connected-state">
            <LoaderCircle size={16} className="spin" /> Loading server logs…
          </p>
        )}
        {logs.error && (
          <p role="alert" className="connected-error">
            {logs.error instanceof ApiHttpError
              ? logs.error.message
              : 'The server logs could not be refreshed. Try again when the server is reachable.'}{' '}
            {logs.data ? 'Showing the last successfully loaded lines.' : ''}
          </p>
        )}
        {copyState && (
          <p role="status" className="inline-notice">
            {copyState}
          </p>
        )}
        {logs.data && (
          <>
            {logs.data.lines.length ? (
              <pre
                className="connected-log-output"
                role="log"
                aria-live="off"
                tabIndex={0}
                aria-label="Recent server log lines"
              >
                {logs.data.lines.map((line, index) => (
                  <span key={index} className={`log-${line.level}`}>
                    {line.text}
                    {'\n'}
                  </span>
                ))}
              </pre>
            ) : (
              !logs.error && (
                <p className="connected-state">
                  {problems
                    ? 'No warnings or errors since the server started.'
                    : 'No log lines captured by this process yet.'}
                </p>
              )
            )}
          </>
        )}
      </Panel>
    </section>
  )
}

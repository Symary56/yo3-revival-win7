import { useState } from 'react'
import type { FormEvent } from 'react'
import { Download, LoaderCircle, ArrowLeft, FileWarning } from 'lucide-react'
import { Badge, Button, Panel, Refresh, When, SearchField } from './components/ui'
import { useGetProblemReport, useListProblemReports } from './api/generated/http/client'
import type { ProblemReportRow } from './api/generated/http/models'
import { ApiHttpError } from './api/transport'
import { downloadText } from './download'

const errorText = (error: unknown) =>
  error instanceof ApiHttpError
    ? error.message
    : 'Could not reach the server. Check the connection and retry.'
const when = (at: number) => new Date(at * 1000).toLocaleString()

function Report({ id }: { id: string }) {
  const report = useGetProblemReport(id)
  if (report.isPending)
    return (
      <p role="status" className="connected-state">
        <LoaderCircle size={17} className="animate-spin" />
        Loading the report…
      </p>
    )
  if (report.error)
    return (
      <p role="alert" className="connected-error">
        The report could not be loaded. {errorText(report.error)}
      </p>
    )
  const r = report.data
  return (
    <>
      <p className="muted">
        {r.account} · {r.kind} · launcher {r.launcher} · {when(r.at)}
      </p>
      <p>{r.summary}</p>
      <div className="action-group">
        <Button onClick={() => downloadText(`${r.id}.txt`, r.text)}>
          <Download size={15} />
          Download
        </Button>
      </div>
      <pre
        className="connected-log-output"
        tabIndex={0}
        aria-label="The server's lines, then the launcher's log"
      >
        {[...r.server_log, '', '== The launcher’s log ==', r.logs].join('\n')}
      </pre>
    </>
  )
}

export function ConnectedProblemReports() {
  const [who, setWho] = useState('')
  const [filter, setFilter] = useState('')
  const [open, setOpen] = useState<ProblemReportRow | null>(null)
  const reports = useListProblemReports(filter ? { who: filter } : {})

  function apply(event: FormEvent) {
    event.preventDefault()
    setFilter(who.trim())
  }

  if (open)
    return (
      <section aria-label={`Problem report ${open.id}`} className="connected-reports">
        <button type="button" className="account-back" onClick={() => setOpen(null)}>
          <ArrowLeft size={16} />
          Back to problem reports
        </button>
        <Panel
          icon={FileWarning}
          title={`Problem report ${open.id}`}
          description="Passwords and keys are scrubbed before the launcher sends a log."
        >
          <div className="report-body">
            <Report id={open.id} />
          </div>
        </Panel>
      </section>
    )
  return (
    <section aria-label="Problem reports" className="connected-reports">
      <Panel>
        <form className="table-toolbar" onSubmit={apply}>
          <SearchField
            label="Account"
            placeholder="User ID or player name…"
            value={who}
            onChange={(value) => {
              setWho(value)
              if (!value) setFilter('')
            }}
          />
          <Button type="submit">Search</Button>
          <Refresh
            label="Refresh problem reports"
            checkedAt={reports.data?.checked_at}
            busy={reports.isFetching}
            onClick={() => void reports.refetch()}
          />
        </form>
        {reports.isPending && (
          <p role="status" className="connected-state">
            <LoaderCircle size={17} className="animate-spin" />
            Loading problem reports…
          </p>
        )}
        {reports.error && (
          <p role="alert" className="connected-error">
            The problem reports could not be loaded. {errorText(reports.error)}
          </p>
        )}
        {reports.data && (
          <>
            <div
              className="table-scroll"
              role="region"
              aria-label="Problem reports table"
              tabIndex={0}
            >
              <table className="responsive-table">
                <thead>
                  <tr>
                    <th scope="col">Time</th>
                    <th scope="col">Account</th>
                    <th scope="col">Kind</th>
                    <th scope="col">Summary</th>
                    <th scope="col">ID</th>
                  </tr>
                </thead>
                <tbody>
                  {reports.data.reports.map((r) => (
                    <tr key={r.id} className="linked-row">
                      <td data-label="Time">
                        <When at={r.at * 1000} />
                      </td>
                      <td data-label="Account">{r.account}</td>
                      <td data-label="Kind">
                        <Badge tone="neutral">{r.kind}</Badge>
                      </td>
                      <td data-label="Summary">{r.summary}</td>
                      <td className="row-heading numeric" data-label="ID">
                        <button
                          type="button"
                          className="row-link"
                          aria-label={`Open report ${r.id}`}
                          onClick={() => setOpen(r)}
                        >
                          <code>{r.id}</code>
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              {reports.data.reports.length === 0 && (
                <p className="connected-state">No problem reports.</p>
              )}
            </div>
          </>
        )}
      </Panel>
    </section>
  )
}

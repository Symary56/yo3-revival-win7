import { useEffect, useRef } from 'react'
import { LoaderCircle } from 'lucide-react'
import { useSignInOwner } from './api/generated/http/client'
import { ApiHttpError } from './api/transport'
import { useAcceptSession } from './mfa-session'

/** Signs the owner in with the pass their launcher opened the dashboard with. */
export function OwnerEntry({ pass, onDone }: { pass: string; onDone: (error?: string) => void }) {
  const accept = useAcceptSession()
  const { mutate } = useSignInOwner()
  const sent = useRef(false)
  useEffect(() => {
    // A pass is good once: it is sent once, though strict mode runs effects twice.
    if (sent.current) return
    sent.current = true
    mutate(
      { data: { pass }, headers: { 'Idempotency-Key': crypto.randomUUID() } },
      {
        onSuccess: (session) => {
          accept(session, true)
          onDone()
        },
        onError: (error) =>
          onDone(
            error instanceof ApiHttpError
              ? error.message
              : 'Could not reach your server. Check that YO3 Revival is open, then try again.',
          ),
      },
    )
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  return (
    <p role="status" className="panel auth-card connected-state">
      <LoaderCircle size={18} className="spin" />
      Opening your server…
    </p>
  )
}

/** Your own server has no password: it is opened from the launcher. */
export function OwnerClosed({ message }: { message: string }) {
  return (
    <section className="panel auth-card" aria-labelledby="owner-heading">
      <div className="auth-heading">
        <h1 id="owner-heading">Open it from YO3 Revival</h1>
        <p role="alert">{message}</p>
      </div>
    </section>
  )
}

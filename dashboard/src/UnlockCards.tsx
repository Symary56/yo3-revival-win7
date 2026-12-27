import { useRef, useState } from 'react'
import { LoaderCircle, LockOpen } from 'lucide-react'
import { useQueryClient } from '@tanstack/react-query'
import { Button, Modal } from './components/ui'
import {
  getGetCardUnlockQueryKey,
  useGetCardUnlock,
  useUnlockAllCards,
} from './api/generated/http/client'
import { ApiHttpError } from './api/transport'

const errorText = (error: unknown) =>
  error instanceof ApiHttpError
    ? error.message
    : 'Could not reach the server. Retry: nobody gets the cards twice.'
const count = (n: number, one: string, many = `${one}s`) =>
  `${n.toLocaleString()} ${n === 1 ? one : many}`

/** Every card for every player: a row among the card settings, because it is where a host decides what is played. */
export function UnlockCards() {
  const client = useQueryClient()
  const state = useGetCardUnlock()
  const unlock = useUnlockAllCards()
  const [asking, setAsking] = useState(false)
  // Kept until the server answers: a retry confirms the same unlock.
  const attempt = useRef<string | null>(null)
  const now = state.data
  // A server from before this row existed.
  if (state.error instanceof ApiHttpError && [404, 405].includes(state.error.status)) return null

  function confirm() {
    attempt.current ??= crypto.randomUUID()
    unlock.mutate(
      { data: {}, headers: { 'Idempotency-Key': attempt.current } },
      {
        onSuccess: () => {
          attempt.current = null
          setAsking(false)
          void client.invalidateQueries({ queryKey: getGetCardUnlockQueryKey() })
        },
      },
    )
  }
  const line = !now
    ? ''
    : now.players === 0
      ? 'After the first player signs in.'
      : now.new === 0
        ? `All ${count(now.cards, 'card')} are unlocked.`
        : now.unlocked
          ? `${count(now.new, 'card')} added since the last unlock.`
          : `${count(now.cards, 'card')} to unlock.`
  return (
    <div className="setting-row" data-testid="unlock-cards">
      <div>
        <strong>Unlock all cards</strong>
        <p>
          Gives every player three copies of each card, in every artwork. New players start with
          them too.
        </p>
      </div>
      <div className="setting-control">
        <Button
          disabled={!now || now.players === 0 || now.new === 0 || unlock.isPending}
          onClick={() => {
            unlock.reset()
            setAsking(true)
          }}
        >
          <LockOpen size={15} /> Unlock…
        </Button>
        {state.error ? (
          <p role="alert" className="field-error">
            {errorText(state.error)}
          </p>
        ) : unlock.data && !asking ? (
          <p role="status" className="setting-saved">
            {unlock.data.message}
          </p>
        ) : (
          line && <p className="setting-default">{line}</p>
        )}
      </div>
      <Modal
        open={asking}
        onOpenChange={(open) => {
          if (!open && !unlock.isPending) setAsking(false)
        }}
        title="Unlock all cards?"
        description={
          now
            ? `${count(now.players, 'player')} will own at least three of each of ${count(now.new, 'card')}, and get a letter about it.`
            : ''
        }
      >
        <div className="modal-body">
          <p>
            It can’t be undone: the cards stay in their trunks. Players online see them at their
            next visit to the map.
          </p>
          {unlock.error && (
            <p role="alert" className="connected-error">
              {errorText(unlock.error)}
            </p>
          )}
        </div>
        <div className="modal-actions">
          <Button disabled={unlock.isPending} onClick={() => setAsking(false)}>
            Cancel
          </Button>
          <Button variant="primary" disabled={unlock.isPending} onClick={confirm}>
            {unlock.isPending && <LoaderCircle size={16} className="animate-spin" />}
            {unlock.isPending ? 'Unlocking…' : 'Unlock'}
          </Button>
        </div>
      </Modal>
    </div>
  )
}

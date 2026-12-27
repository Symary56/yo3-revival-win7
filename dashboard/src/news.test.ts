import { expect, test } from 'vitest'
import { describeNews } from './news'

const e = (title: string, body = '') => ({ title, body })

test('a post is told by what it changed', () => {
  const old = [e('Welcome', 'Hi'), e('Season 15', 'Now')]
  expect(describeNews([e('Season 16', 'Now'), e('Welcome', 'Hello')], old)).toBe(
    'Added Season 16 · Edited Welcome · Removed Season 15',
  )
  expect(describeNews([...old].reverse(), old)).toBe('Changed the order')
  expect(describeNews(old)).toBe('Welcome, Season 15')
  expect(describeNews([e('Welcome', 'Hi')], [e('Welcome', 'Hi')])).toBe('Welcome')
})

import { useEffect, useState } from 'react'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { z } from 'zod'
import { previewNews } from './api/generated/http/client'
import type { NewsEntry } from './api/generated/http/models'
import { ApiHttpError } from './api/transport'

/** What a post changed against the one before it, in a few words. Without an older one, its titles. */
export function describeNews(entries: NewsEntry[], older?: NewsEntry[]) {
  const names = (list: NewsEntry[]) => list.map((entry) => entry.title).join(', ')
  if (!older) return names(entries)
  const same = (a: NewsEntry, b: NewsEntry) => a.title === b.title && a.body === b.body
  // Entries kept word for word don't count; a title in both lists was edited.
  const fresh = entries.filter((entry) => !older.some((old) => same(entry, old)))
  const gone = older.filter((old) => !entries.some((entry) => same(entry, old)))
  const edited = fresh.filter((entry) => gone.some((old) => old.title === entry.title))
  const added = fresh.filter((entry) => !edited.includes(entry))
  const removed = gone.filter((old) => !edited.some((entry) => entry.title === old.title))
  const parts = [
    added.length && `Added ${names(added)}`,
    edited.length && `Edited ${names(edited)}`,
    removed.length && `Removed ${names(removed)}`,
  ].filter(Boolean)
  return parts.join(' · ') || (entries.length > 1 ? 'Changed the order' : names(entries))
}

const newsSchema = z.array(z.object({ title: z.string(), body: z.string() })).max(10)
export function readNews(value: string) {
  try {
    const news = newsSchema.safeParse(JSON.parse(value))
    return news.success ? news.data : null
  } catch {
    return null
  }
}

/** A server older than this page has no preview or history: the page goes without them. */
export const unsupported = (error: unknown) =>
  error instanceof ApiHttpError && [404, 405].includes(error.status)

/** The server's reading of `entries`, asked again a moment after they stop changing. */
export function useNewsPreview(entries: NewsEntry[]) {
  const [asked, setAsked] = useState(entries)
  const text = JSON.stringify(entries)
  useEffect(() => {
    const timer = setTimeout(() => setAsked(JSON.parse(text) as NewsEntry[]), 250)
    return () => clearTimeout(timer)
  }, [text])
  return useQuery({
    queryKey: ['news-preview', asked],
    queryFn: () => previewNews({ entries: asked }, { 'Idempotency-Key': crypto.randomUUID() }),
    placeholderData: keepPreviousData,
    staleTime: Infinity,
    retry: false,
  })
}

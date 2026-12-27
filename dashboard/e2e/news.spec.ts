import { expect, test } from '@playwright/test'
import type { Page } from '@playwright/test'
import { NewsHistory, NewsPreview } from '../src/api/generated/validation/schemas'

async function open(page: Page, user = 'TestAdmin') {
  await page.goto('/news')
  await page.getByLabel('User ID', { exact: true }).fill(user)
  await page.getByLabel('Password', { exact: true }).fill('DashboardDemo123!')
  await page.getByRole('button', { name: 'Sign in', exact: true }).click()
  await expect(page.getByTestId('setting-news')).toBeVisible({ timeout: 20_000 })
}
async function post(page: Page, title: string, body: string) {
  const editor = page.getByTestId('setting-news')
  await editor.getByLabel('Title 1', { exact: true }).fill(title)
  await editor.getByLabel('Body 1', { exact: true }).fill(body)
  await editor.getByRole('button', { name: 'Save announcements' }).click()
  await expect(editor.getByRole('status')).toHaveText('Announcements saved.')
}

test.describe.serial('News as players see it', () => {
  test('a draft shows as the launcher and the game would draw it, before it is saved', async ({
    page,
  }) => {
    await open(page)
    const editor = page.getByTestId('setting-news')
    const answered = page.waitForResponse(
      (r) => r.url().endsWith('/news/preview') && (r.request().postData() ?? '').includes('raised'),
    )
    await editor.getByLabel('Title 1', { exact: true }).fill('Draft **title**')
    await editor
      .getByLabel('Body 1', { exact: true })
      .fill(
        '- [Guide](https://example.org/guide)\n- [Bad](javascript:alert)\n\n<b>raw</b>\n\n```progress\nlabel: Costs\nraised: 9\ngoal: 15\nunit: $\n```',
      )
    NewsPreview.parse(await (await answered).json())
    const launcher = page.getByRole('region', { name: 'Launcher preview' })
    await expect(launcher.getByRole('heading', { name: 'Draft **title**' })).toBeVisible()
    await expect(launcher.getByRole('link')).toHaveCount(1)
    await expect(launcher.getByRole('link', { name: 'Guide' })).toHaveAttribute(
      'href',
      'https://example.org/guide',
    )
    await expect(launcher.locator('b', { hasText: 'raw' })).toHaveCount(0)
    await expect(launcher).toContainText('60%')
    await page.getByRole('button', { name: 'Game', exact: true }).click()
    const game = page.getByRole('region', { name: 'Game preview' })
    await expect(game).toContainText('Draft title')
    await expect(game).toContainText('Guide (https://example.org/guide)')
    await expect(game).toContainText('Costs: $9 of $15')
    await editor.getByRole('button', { name: 'Discard changes' }).click()
    await expect(game).not.toContainText('Draft title')
  })

  test('past posts and maintenance stay in a scrolling history and can be used again', async ({
    page,
  }) => {
    await open(page)
    await post(page, 'Summer event', 'Double BP all week.')
    await post(page, 'Season 16', 'The new banlist.')
    const history = page.getByRole('region', { name: 'News history' })
    await expect(history.getByRole('listitem').first()).toContainText(
      'Added Season 16 · Removed Summer event',
    )
    await expect(history.getByRole('listitem').first()).toContainText('Showing now')

    await page.getByRole('button', { name: 'Schedule maintenance' }).click()
    const dialog = page.getByRole('dialog')
    await dialog.getByLabel('Starts in (minutes)').fill('90')
    await dialog.getByLabel('Message to players').fill('Back at 10:00')
    await expect(dialog.getByRole('group', { name: 'What players see' })).toContainText('01 30')
    await expect(dialog.getByRole('group', { name: 'What players see' })).toContainText(
      'Back at 10:00',
    )
    await dialog.getByRole('button', { name: 'Schedule', exact: true }).click()
    await expect(history.getByRole('listitem').first()).toContainText('“Back at 10:00”')
    await page.getByRole('button', { name: 'Game', exact: true }).click()
    const game = page.getByRole('region', { name: 'Game preview' })
    await expect(game.getByRole('article').first()).toContainText('Back at 10:00')
    await page.getByRole('button', { name: 'Cancel maintenance' }).click()
    await dialog.getByRole('button', { name: 'End maintenance' }).click()
    await expect(history.getByRole('listitem').first()).toContainText('ended or called off')

    // An old post opens as players saw it, and never replaces something unsaved.
    const summer = history.getByRole('listitem').filter({ hasText: 'Summer event' }).last()
    await summer.getByRole('button').first().click()
    await expect(summer).toContainText('Double BP all week.')
    const again = summer.getByRole('button', { name: 'Edit and post again' })
    const title = page.getByTestId('setting-news').getByLabel('Title 1', { exact: true })
    await title.fill('Unsaved')
    await expect(again).toBeDisabled()
    await page.getByRole('button', { name: 'Discard changes' }).click()
    await again.click()
    await expect(title).toHaveValue('Summer event')
    await page.getByRole('button', { name: 'Restore the default' }).waitFor({ state: 'hidden' })
    await page.getByRole('button', { name: 'Discard changes' }).click()
    await page.getByRole('button', { name: 'Restore the default' }).click()
    await expect(title).not.toHaveValue('Season 16')
  })

  test('older entries load on demand', async ({ page }) => {
    const entry = (id: number) => ({
      id: String(id),
      at: '2026-11-17T12:00:00Z',
      actor: 'TestAdmin',
      change: { kind: 'news', entries: [{ title: `Post ${id}`, body: '' }] },
    })
    await page.route('**/panel/api/v1/news/history?*', (route) => {
      const older = new URL(route.request().url()).searchParams.get('before') === '3'
      const body = {
        entries: older ? [entry(2), entry(1)] : [entry(4), entry(3)],
        next_before: older ? null : '3',
        checked_at: '2026-11-17T12:00:00Z',
      }
      return route.fulfill({ json: NewsHistory.parse(body) })
    })
    await open(page)
    const history = page.getByRole('region', { name: 'News history' })
    await expect(history.getByRole('listitem')).toHaveCount(2)
    await history.getByRole('button', { name: 'Show older' }).click()
    await expect(history.getByRole('listitem')).toHaveCount(4)
    await expect(history.getByRole('button', { name: 'Show older' })).toHaveCount(0)
  })

  test('a server without the preview or history still edits its news', async ({ page }) => {
    await page.route('**/panel/api/v1/news/**', (route) =>
      route.fulfill({ status: 404, json: { code: 'not_found', message: 'No such route.' } }),
    )
    await open(page)
    await expect(page.getByRole('heading', { name: 'What players see' })).toHaveCount(0)
    await expect(page.getByRole('heading', { name: 'History', exact: true })).toHaveCount(0)
    await expect(page.getByRole('alert')).toHaveCount(0)
  })

  test('the page fits a small phone with a preview and an open post', async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 720 })
    await open(page)
    const history = page.getByRole('region', { name: 'News history' })
    await history.getByRole('button', { expanded: false }).first().click()
    await expect(history.getByText('Information')).toBeVisible()
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    ).toBe(true)
  })
})

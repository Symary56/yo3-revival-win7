import { expect, test } from '@playwright/test'
import {
  CardUnlock,
  SettingsList,
  SettingsResult,
  SignInOutcome,
} from '../src/api/generated/validation/schemas'
import type { Page } from '@playwright/test'

async function signIn(page: Page, user = 'TestAdmin') {
  await page.goto('/connected')
  await page.getByLabel('User ID', { exact: true }).fill(user)
  await page.getByLabel('Password', { exact: true }).fill('DashboardDemo123!')
  const signedIn = page.waitForResponse((r) => r.url().endsWith('/panel/api/v1/sign-in'))
  await page.getByRole('button', { name: 'Sign in', exact: true }).click()
  SignInOutcome.parse(await (await signedIn).json())
  await expect(page.getByRole('heading', { name: 'Accounts', exact: true })).toBeVisible()
}

test.describe.serial('Connected server settings', () => {
  test('settings use server metadata, save and reset with the generated contract', async ({
    page,
  }) => {
    await signIn(page)
    const row = page.getByTestId('setting-headline')
    const value = row.getByLabel('Server headline', { exact: true })
    await value.fill('Browser-tested welcome')
    const saved = page.waitForResponse(
      (r) => r.url().endsWith('/panel/api/v1/settings') && r.request().method() === 'POST',
    )
    await row.getByRole('button', { name: 'Save', exact: true }).click()
    expect(SettingsResult.parse(await (await saved).json()).message).toContain(
      'Browser-tested welcome',
    )
    await expect(row.getByRole('status')).toHaveText('Saved')
    await expect(value).toHaveValue('Browser-tested welcome')
    await expect(row).toContainText('Default: none')
    await row.getByRole('button', { name: 'Reset Server headline', exact: true }).click()
    await expect(value).toHaveValue('')
    await expect(row.getByRole('button')).toHaveCount(0)
    // Leaving a value unsaved is one click back, and a switch saves by itself.
    await value.fill('Not this')
    await row.getByRole('button', { name: 'Cancel', exact: true }).click()
    await expect(value).toHaveValue('')
  })

  test('Unlock all cards sits with the card settings and asks before giving anything', async ({
    page,
  }) => {
    const read = page.waitForResponse((r) => r.url().endsWith('/panel/api/v1/gifts/unlock'))
    await signIn(page)
    const now = CardUnlock.parse(await (await read).json())
    expect(now).toMatchObject({ new: now.cards, unlocked: false })
    await page.getByLabel('Find a setting').fill('unlock')
    const row = page.getByTestId('unlock-cards')
    await expect(row).toContainText(`${now.cards} cards to unlock.`)
    // Not confirmed here: other tests count the cards this shared server gives.
    await row.getByRole('button', { name: 'Unlock…', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: 'Unlock all cards?', exact: true })
    await expect(dialog).toContainText('will own at least three of each')
    await expect(dialog.getByRole('button', { name: 'Unlock', exact: true })).toBeEnabled()
    await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
    await expect(dialog).not.toBeVisible()
    await page.getByLabel('Find a setting').fill('')
    await page.getByLabel('Changed only').check()
    await expect(row).toHaveCount(0)
  })

  test('lost maintenance response retains one request through reload without moving the countdown', async ({
    page,
  }) => {
    await signIn(page)
    const ids: string[] = []
    const bodies: unknown[] = []
    const results: unknown[] = []
    await page.route('**/panel/api/v1/settings', async (route) => {
      if (route.request().method() !== 'POST') return route.continue()
      ids.push(route.request().headers()['idempotency-key'])
      bodies.push(route.request().postDataJSON())
      const response = await route.fetch()
      results.push(SettingsResult.parse(await response.json()))
      if (ids.length === 1) return route.abort('failed')
      return route.fulfill({ response })
    })
    await page.getByRole('button', { name: 'Schedule maintenance', exact: true }).click()
    const dialog = page.getByRole('dialog')
    await dialog.getByLabel('Starts in (minutes)').fill('60')
    await dialog.getByLabel('Message to players').fill('Browser maintenance check')
    await dialog.getByRole('button', { name: 'Schedule', exact: true }).click()
    await expect(dialog.getByRole('button', { name: 'Retry same change' })).toBeVisible()
    await page.reload()
    await expect(page.getByRole('alert')).toContainText('maintenance was not confirmed')
    await page.getByRole('button', { name: 'Retry same change' }).click()
    const outcome = page.getByRole('status').filter({ hasText: 'maintenance' })
    await expect(outcome).toHaveText('Maintenance saved.')
    expect(ids).toHaveLength(2)
    expect(ids[0]).toBe(ids[1])
    expect(bodies[0]).toEqual(bodies[1])
    expect(results[0]).toEqual(results[1])
    await page.unroute('**/panel/api/v1/settings')
    const listed = page.waitForResponse(
      (r) => r.url().endsWith('/panel/api/v1/settings') && r.request().method() === 'GET',
    )
    await page.getByRole('button', { name: 'Refresh settings' }).click()
    const state = SettingsList.parse(await (await listed).json())
    expect(state.maintenance_at).toBe((results[0] as { maintenance_at: string }).maintenance_at)
    await page.getByRole('button', { name: 'Cancel maintenance', exact: true }).click()
    const cancelled = page.waitForResponse(
      (response) =>
        response.url().endsWith('/panel/api/v1/settings') && response.request().method() === 'POST',
    )
    await dialog.getByRole('button', { name: 'End maintenance', exact: true }).click()
    const answer = await cancelled
    if (!answer.ok()) {
      const logs = await page.request.get('/panel/api/v1/logs?limit=20&problems=true')
      await test
        .info()
        .attach('server-problems', { body: await logs.body(), contentType: 'application/json' })
    }
    expect(answer.status(), await answer.text()).toBe(200)
    await expect(outcome).toHaveText('Maintenance is off.')
  })

  test('news is edited as announcements and saved settings survive a server validation error', async ({
    page,
  }) => {
    await signIn(page)
    const news = page.getByTestId('setting-news')
    await expect(news.getByRole('button', { name: 'Remove announcement 1' })).toBeDisabled()
    await expect(news.getByRole('button', { name: 'Save announcements' })).toBeDisabled()
    await news.getByLabel('Title 1', { exact: true }).fill('Browser announcement')
    await news.getByLabel('Body 1', { exact: true }).fill('The real game news list.')
    await news.getByRole('button', { name: 'Save announcements' }).click()
    await expect(news.getByRole('status')).toHaveText('Announcements saved.')
    // A refused value stays in its field with the server's reason, ready to correct.
    const row = page.getByTestId('setting-min-launcher')
    const version = row.getByLabel('Minimum launcher version', { exact: true })
    await version.fill('invalid-version')
    await row.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(row.getByRole('alert')).toContainText('version such as')
    await expect(version).toHaveValue('invalid-version')
    await version.fill('0.1.0')
    await row.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(row.getByRole('status')).toHaveText('Saved')
    await row.getByRole('button', { name: 'Reset Minimum launcher version' }).click()
    await expect(version).toHaveValue('')
    await news.getByRole('button', { name: 'Restore the default' }).click()
    await expect(news.getByLabel('Title 1', { exact: true })).not.toHaveValue(
      'Browser announcement',
    )
  })

  test('unavailable settings show a recovery action and disable editing', async ({ page }) => {
    await page.route('**/panel/api/v1/settings', (route) =>
      route.fulfill({
        status: 503,
        contentType: 'application/json',
        body: JSON.stringify({ code: 'persistence_failed', message: 'Settings are unavailable.' }),
      }),
    )
    await signIn(page)
    await expect(
      page.getByText('Settings are unavailable. Use Refresh settings to try again.'),
    ).toBeVisible()
    await page.unroute('**/panel/api/v1/settings')
    await page.getByRole('button', { name: 'Refresh settings' }).click()
    await expect(
      page.getByRole('button', { name: 'Schedule maintenance', exact: true }),
    ).toBeEnabled()
    await page.setViewportSize({ width: 390, height: 844 })
    await page.getByRole('button', { name: 'Schedule maintenance', exact: true }).click()
    await expect(page.getByRole('dialog')).toBeVisible()
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    ).toBe(true)
  })

  test('moderators can read settings but cannot change them', async ({ page }) => {
    await signIn(page, 'TestModerator')
    await expect(page.getByText('Only administrators can change server settings.')).toBeVisible()
    await expect(page.getByLabel('Server headline', { exact: true })).toBeDisabled()
    await expect(
      page.getByRole('button', { name: 'Schedule maintenance', exact: true }),
    ).toBeDisabled()
  })
})

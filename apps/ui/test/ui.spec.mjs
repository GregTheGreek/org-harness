// Browser checks of the chat UI against the mock desk (mock.mjs). No Rust, no Worker build.
// Screenshots land in output/ui-test/screens. Run: scripts/check-ui.
import { test as base, expect } from '@playwright/test'
import { serve, control } from './mock.mjs'

process.env.REPLY_MS ||= '600'
const shots = new URL('../../../output/ui-test/screens/', import.meta.url).pathname
const test = base.extend({
  // One mock desk per worker; each test starts from fresh fixtures.
  desk: [async ({}, use) => { const server = await serve(0); await use(`http://127.0.0.1:${server.address().port}`); server.close() }, { scope: 'worker' }],
  open: async ({ page, desk }, use) => {
    control.reset()
    await use(async (path, member = 'owner') => { await page.goto(`${desk}${path}#token=${member}`); await expect(page.locator('#me')).not.toBeEmpty() })
    // A request the real desk would refuse fails the test, even if the page coped with the 400.
    expect(control.refusals(), 'requests the desk would refuse').toEqual([])
  },
})
const shot = (page, name) => page.screenshot({ path: `${shots}${name}.png` })
const thread = page => page.locator('#thread')

test('owner reads a private chat and gets a reply', async ({ page, open }) => {
  await open('/?chat=01900000-0000-7000-8000-000000000001')
  await expect(page.locator('#title')).toHaveText('Draft a reply to the vendor about the March invoice')
  await expect(thread(page).locator('.reply strong').first()).toHaveText('Subject:')
  await page.locator('#message').fill('Add a thank-you line')
  await page.keyboard.press('Enter')
  await expect(thread(page)).toContainText('Working…')
  await expect(thread(page)).toContainText('Done. Here is a short answer to “Add a thank-you line”.')
  await shot(page, 'private-chat')
})

test('a new chat is created and answered', async ({ page, open }) => {
  await open('/')
  await page.locator('#message').fill('Plan my week')
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(/\?chat=/)
  await expect(page.locator('#title')).toHaveText('Plan my week')
  await expect(thread(page)).toContainText('Done. Here is a short answer')
  await page.click('#view-all')
  await expect(page.locator('#chats')).toContainText('Plan my week')
})

test('a numbered question offers choices and a pick replies', async ({ page, open }) => {
  await open('/?chat=01900000-0000-7000-8000-000000000002')
  const card = page.locator('#choices')
  await expect(card).toContainText('Which date should we announce?')
  await expect(card.locator('.rec')).toHaveText('Recommended')
  await shot(page, 'choices')
  await card.getByRole('button', { name: /April 14/ }).click()
  await expect(thread(page).locator('.picked')).toContainText('April 14')
  await expect(card).toBeHidden()
})

for (const [kind, question, after, prompt] of [
  ['human', 'Which city should I use?', 'o4-1', 'Athens'],
  ['browser', 'Sign in to the portal in your browser, then let me know.', 'o5-1', 'Signed in'],
]) test(`a ${kind} handoff shows the question and accepts a normal reply`, async ({ page, open }) => {
  await open('/')
  await page.locator('#chats').getByText(question, { exact: true }).click()
  await expect(thread(page).locator('.reply')).toHaveText(question)
  await shot(page, `waiting-${kind}`)
  await page.locator('#message').fill(prompt)
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'conversation_send')
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  expect((await sent).postDataJSON()).toMatchObject({ after, prompt, acknowledge: null })
})

test('a failed reply shows in the chat list and in the chat', async ({ page, open }) => {
  await open('/')
  await expect(page.locator('#chats')).toContainText('Reply failed')
  await page.getByRole('button', { name: /Summarize the Q1 board deck/ }).click()
  await expect(thread(page)).toContainText('This reply failed before it finished.')
  await page.getByText('Show what it wrote before stopping').click()
  await expect(thread(page)).toContainText('The deck covers three themes')
  await expect(page.locator('#notice')).toContainText('The last reply stopped early')
  await shot(page, 'failed-reply')
})

test('in a space, people talk and @agent answers', async ({ page, open }) => {
  await open('/?space=launch-7f3a21')
  await expect(page.locator('#title')).toHaveText('Launch')
  await expect(thread(page)).toContainText('Three things are open')
  await expect(thread(page)).toContainText('Still answering an earlier message here')
  // The mention list offers the agent and the other members.
  await page.locator('#message').fill('@')
  await expect(page.locator('#mentions .mention .name')).toHaveText(['Agent', 'Maya', 'Sam'])
  await page.keyboard.press('Enter')
  await expect(page.locator('#message')).toHaveValue('@agent ')
  await page.locator('#message').pressSequentially('which option is riskiest?')
  await page.keyboard.press('Enter')
  // The reply is read again while it starts, so it shows without a reload.
  await expect(thread(page)).toContainText('Starting…')
  await expect(thread(page)).toContainText('Which one should I do next?')
  await shot(page, 'space')
})

test('a tap or click on a mention row inserts it @touch', async ({ page, open, isMobile }) => {
  await open('/?space=launch-7f3a21')
  const box = page.locator('#message'), rows = page.locator('#mentions .mention')
  const pick = isMobile ? row => row.tap() : row => row.click()
  // iOS Safari makes the click from mouse events after the touch, moves focus on that mousedown and drops the
  // click when the page changes during the tap. Desktop WebKit does neither, so act it out here.
  if (isMobile) await page.evaluate(() => {
    addEventListener('click', e => { if (e.isTrusted) e.stopImmediatePropagation() }, true)
    addEventListener('mousedown', e => { if (!e.defaultPrevented) document.activeElement.blur() })
  })
  await box.click()
  await box.pressSequentially('@')
  await pick(rows.filter({ hasText: 'Agent' }))
  await expect(box).toHaveValue('@agent ')
  await expect(box).toBeFocused()
  await box.pressSequentially('and @')
  await pick(rows.filter({ hasText: 'Sam' }))
  await expect(box).toHaveValue('@agent and @sam ')
  await expect(page.locator('#mentions')).toBeHidden()
})

test('sharing a space lists who can be added and adds them', async ({ page, open }) => {
  await open('/?space=launch-7f3a21')
  await page.click('#share')
  const dialog = page.locator('#dialog')
  await expect(dialog.locator('h2')).toHaveText('Share Launch')
  await expect(dialog.locator('.people').first().locator('.name')).toHaveText(['Maya', 'Owner', 'Sam'])
  await expect(dialog.locator('.people').nth(1).locator('.name')).toHaveText(['Newcomer'])
  await shot(page, 'space-share')
  await dialog.locator('.people').nth(1).getByRole('button', { name: 'Add' }).click()
  await expect(dialog.locator('.people').first().locator('.name')).toHaveText(['Maya', 'Newcomer', 'Owner', 'Sam'])
  await expect(dialog).toContainText('Everyone on the team is already in this space.')
  await dialog.getByPlaceholder('odyslam').fill('stranger')
  await dialog.getByRole('button', { name: 'Add to space' }).click()
  await expect(dialog.locator('.dialog-form [role=alert]')).toContainText('stranger is not an active member of this organization.')
})

test('a member reads a space they only view, and archived spaces are read-only', async ({ page, open }) => {
  await open('/?space=board-2c9e04', 'maya')
  await expect(page.locator('#notice')).toHaveText('You can read this space, but not write in it.')
  await expect(page.locator('#send')).toBeDisabled()
  await expect(page.locator('#view-team')).toBeHidden()
  await shot(page, 'member-viewer')
  await open('/?space=hiring-91bd30')
  await expect(page.locator('#notice')).toHaveText(/^This space is archived\./)
})

test('archiving moves a chat under Archived and back, without asking', async ({ page, open }) => {
  await open('/?chat=01900000-0000-7000-8000-000000000001')
  const sidebar = page.locator('#chats'), menu = page.locator('#chat-menu')
  await expect(sidebar).not.toContainText('Plan the team offsite')
  await page.click('#more')
  await expect(menu.getByRole('menuitem')).toHaveText(['Archive', 'Delete'])
  await shot(page, 'chat-menu')
  await menu.getByRole('menuitem', { name: 'Archive' }).click()
  await expect(page.locator('#dialog')).not.toBeVisible()
  await expect(page.locator('#notice')).toContainText('This chat is archived.')
  await expect(page.locator('#send')).toBeDisabled()
  await expect(sidebar).not.toContainText('Draft a reply to the vendor')
  await page.goto(page.url().replace(/\?chat=[^#]*/, '?view=chats'))
  const archived = page.locator('.list-head + .thread-cards')
  await expect(page.locator('.list-head')).toHaveText('Archived')
  await expect(archived.locator('.name')).toHaveText(['Draft a reply to the vendor about the March invoice', 'Plan the team offsite'])
  await shot(page, 'archived-chats')
  await archived.getByText('Plan the team offsite').click()
  await page.locator('#notice').getByRole('button', { name: 'Unarchive' }).click()
  await expect(page.locator('#notice')).not.toContainText('archived')
  await expect(sidebar).toContainText('Plan the team offsite')
})

test('deleting a chat asks first and then removes it', async ({ page, open }) => {
  await open('/?chat=01900000-0000-7000-8000-000000000002')
  const dialog = page.locator('#dialog')
  await page.click('#more')
  await page.getByRole('menuitem', { name: 'Delete' }).click()
  await expect(dialog.locator('h2')).toHaveText('Delete chat?')
  await expect(dialog.locator('p')).toHaveText('“Which launch date should we pick?” will be deleted for good.')
  await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused()
  await shot(page, 'delete-chat')
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(page.locator('#chats')).toContainText('Which launch date should we pick?')
  await page.click('#more')
  await page.getByRole('menuitem', { name: 'Delete' }).click()
  await dialog.getByRole('button', { name: 'Delete' }).click()
  await expect(page).toHaveURL(/\?view=chats/)
  await expect(page.locator('#chats')).not.toContainText('Which launch date should we pick?')
  await expect(thread(page)).not.toContainText('Which launch date should we pick?')
})

test('a space owner archives and deletes a space; other members get no menu', async ({ page, open }) => {
  await open('/?space=launch-7f3a21', 'maya')
  await expect(page.locator('#title')).toHaveText('Launch')
  await expect(page.locator('#more')).toBeHidden()
  await open('/?space=board-2c9e04')
  await page.click('#more')
  await page.getByRole('menuitem', { name: 'Archive' }).click()
  await expect(page.locator('#notice')).toContainText('This space is archived.')
  await expect(page.locator('#chats')).not.toContainText('Board prep')
  await page.goto(page.url().replace(/\?space=[^#]*/, '?view=spaces'))
  await expect(page.locator('.list-head + .thread-cards .name')).toHaveText(['Board prep', 'Hiring 2025'])
  await page.getByText('Hiring 2025').click()
  await page.click('#more')
  await expect(page.getByRole('menuitem')).toHaveText(['Unarchive', 'Delete'])
  await page.getByRole('menuitem', { name: 'Delete' }).click()
  const dialog = page.locator('#dialog')
  await expect(dialog.locator('p')).toHaveText('“Hiring 2025” will be deleted for everyone.')
  await shot(page, 'delete-space')
  await dialog.getByRole('button', { name: 'Delete' }).click()
  await expect(page).toHaveURL(/\?view=spaces/)
  await expect(page.locator('.thread-cards .name')).toHaveText(['Launch', 'Board prep'])
})

test('a link to a chat that is not yours says it is unavailable', async ({ page, open }) => {
  await open('/?chat=01900000-0000-7000-8000-000000000001', 'maya')
  await expect(thread(page)).toContainText('This chat is not available')
  await expect(page.locator('.foot')).toBeHidden()
})

test('workflows list without switches and show a failing run', async ({ page, open }) => {
  await open('/')
  await page.click('#view-workflows')
  await expect(page.locator('#workflows .wf-count')).toHaveText('1 of 4 running')
  await expect(page.locator('[data-workflow=source-learning] .wf-status')).toHaveText('On')
  await expect(page.locator('[data-workflow=source-attention] .wf-status')).toHaveText('Failing')
  // Learning and follow-ups run by default; nothing on the page turns them on or off.
  await expect(page.getByRole('switch')).toHaveCount(0)
  await page.locator('[data-workflow=source-attention] .wf-disclose').click()
  await expect(page.locator('[data-workflow=source-attention] .wf-run')).toContainText('The source was too large to read')
  await shot(page, 'workflows')
})

test('workflows show a refused load and recover on refresh', async ({ page, open }) => {
  await open('/')
  control.fail({ op: 'workflows', status: 409, error: 'The desk refused this operation.' })
  await page.click('#view-workflows')
  await expect(page.locator('#workflows [role=alert]')).toHaveText('The desk refused this operation.')
  await page.locator('#workflows .wf-refresh').click()
  await expect(page.locator('#workflows [role=alert]')).toHaveCount(0)
  await expect(page.locator('#workflows .wf-card')).toHaveCount(5)
})

test('memories show suggestions and saved notes, and save a new one', async ({ page, open }) => {
  await open('/')
  await page.click('#view-memories')
  const body = page.locator('#memories .wf-body')
  await expect(body.locator('[data-suggestion=c-handbook-1]')).toContainText('Review procedure')
  await expect(body.locator('.mem-saved h3')).toHaveText(['Reply tone', 'Release checklist', 'Travel policy'])
  await shot(page, 'memories')
  await page.click('.mem-write')
  const form = page.locator('.mem-new')
  const audience = form.locator('select').first()
  await expect(audience).toHaveValue('organization')
  await expect(form).toContainText('Every member of the organization can read it.')
  await expect(form.locator('option[value=preference]')).toHaveCount(0)
  await shot(page, 'organization-memory')
  await audience.selectOption('personal')
  await form.locator('select').nth(1).selectOption('preference')
  await form.getByPlaceholder('Short name').fill('Meeting length')
  await form.getByPlaceholder('One line the agent can recall').fill('Keep meetings to 25 minutes')
  await form.getByRole('button', { name: 'Save memory' }).click()
  await expect(body.locator('.mem-saved h3').first()).toHaveText('Meeting length')
  await body.locator('[data-suggestion=c-handbook-1]').getByRole('button', { name: 'Save' }).click()
  await expect(body.locator('[data-suggestion=c-handbook-1]')).toHaveCount(0)
  // The space suggestion, the procedure offer, the connection sample and the chat review proposal remain.
  await expect(page.locator('#memories .wf-count')).toHaveText('4 to review, 5 saved')
})

test('a suggestion saves to the organization in one click, with editing optional', async ({ page, open }) => {
  await open('/')
  await page.click('#view-memories')
  const body = page.locator('#memories .wf-body'), card = body.locator('[data-suggestion=c-embargo]')
  await expect(card.locator('input, textarea')).toHaveCount(0)
  await card.getByRole('button', { name: 'Edit' }).click()
  await card.getByLabel('Title').fill('Embargo time')
  await card.getByRole('button', { name: 'Done' }).click()
  await card.locator('select').selectOption('organization')
  await card.getByRole('button', { name: 'Save' }).click()
  await expect(card).toHaveCount(0)
  const saved = body.locator('.mem-saved').first()
  await expect(saved.locator('h3')).toHaveText('Embargo time')
  await expect(saved.locator('.mem-audience')).toHaveText('Organization')
})

test('the default chat review and connection sample save into memory', async ({ page, open }) => {
  await open('/')
  await page.click('#view-memories')
  const body = page.locator('#memories .wf-body'), chat = body.locator('[data-suggestion="1-1"]'), sample = body.locator('[data-suggestion=connection]')
  await expect(chat).toContainText('Short vendor replies')
  await expect(chat).toContainText('Your chat: “Make it shorter”')
  await expect(sample).toContainText('Release issues need a rollback note')
  await expect(sample).toContainText('Your connected work: I_one, I_two')
  await chat.scrollIntoViewIfNeeded()
  await shot(page, 'memories-review')
  await chat.getByRole('button', { name: 'Save' }).click()
  await expect(chat).toHaveCount(0)
  await sample.getByRole('button', { name: 'Save' }).click()
  await expect(sample).toHaveCount(0)
  await expect(body.locator('.mem-saved h3')).toContainText(['Release issues need a rollback note', 'Short vendor replies'])
})

test('the owner adopts a starter procedure and clears a follow-up', async ({ page, open }) => {
  await open('/')
  await page.click('#view-memories')
  const body = page.locator('#memories .wf-body'), offer = body.locator('[data-upgrade=prepare-followup]'), item = body.locator('[data-followup=att-budget]')
  await expect(offer).toContainText('Prepare a follow-up')
  await expect(item).toContainText('Send the board the revised budget')
  await expect(item).toContainText('Team handbook, line 4')
  await item.scrollIntoViewIfNeeded()
  await shot(page, 'memories-followups')
  await offer.getByRole('button', { name: 'Read' }).click()
  await expect(offer).toContainText('independent readback')
  await offer.getByRole('button', { name: 'Save' }).click()
  await expect(offer).toHaveCount(0)
  await expect(body.locator('.mem-saved h3').first()).toHaveText('Prepare a follow-up')
  await item.getByRole('button', { name: 'Done' }).click()
  await expect(item).toHaveCount(0)
  await expect(body).not.toContainText('Follow-ups from your documents')
  // A member sees neither the owner's procedure offer nor the owner's follow-ups.
  await open('/', 'maya')
  await page.click('#view-memories')
  await expect(body.locator('[data-upgrade], [data-followup]')).toHaveCount(0)
})

test('a member without organization write access starts a personal note', async ({ page, open }) => {
  await open('/', 'maya')
  await page.click('#view-memories')
  await page.click('.mem-write')
  const form = page.locator('.mem-new')
  await expect(form.locator('select').first()).toHaveValue('personal')
  await expect(form.locator('option[value=organization]')).toHaveCount(0)
})

test('a space suggestion saves to the space\'s notes for every contributor', async ({ page, open }) => {
  await open('/', 'maya')
  await page.click('#view-memories')
  const body = page.locator('#memories .wf-body'), card = body.locator('[data-suggestion=c-embargo]')
  await expect(card).toContainText('Press embargo time')
  await expect(card).toContainText('Launch: “press embargoes lift at 9am Pacific.”')
  await expect(card.locator('select')).toHaveCount(0) // Maya cannot write organization memory
  await shot(page, 'memories-space')
  await card.getByRole('button', { name: 'Save' }).click()
  await expect(card).toHaveCount(0)
  const saved = body.locator('.mem-saved').first()
  await expect(saved.locator('h3')).toHaveText('Press embargo time')
  await expect(saved.locator('.mem-audience')).toHaveText('Launch')
  await shot(page, 'memories-space-saved')
  // Another contributor sees the saved note too.
  await open('/')
  await page.click('#view-memories')
  await expect(body.locator('.mem-saved h3').first()).toHaveText('Press embargo time')
})


test('activity lists tasks by state', async ({ page, open }) => {
  await open('/')
  await page.click('#view-activity')
  await page.click('#view-activity') // a second click keeps Activity open
  const view = page.locator('#activity')
  await expect(view).toBeVisible()
  await expect(view.locator('.act-pill')).toHaveText(['Needs your answer', 'Ready for review', 'Not started', 'Done'])
  await shot(page, 'activity')
})

test('the owner sees teammates; sign-in status per person', async ({ page, open }) => {
  await open('/')
  await page.click('#me')
  await page.locator('#dialog').getByLabel('Name').fill('Olivia Park')
  await page.locator('#dialog').getByRole('button', { name: 'Save' }).click()
  await expect(page.locator('#dialog')).toBeHidden()
  await page.click('#view-team')
  const people = page.locator('#dialog .person')
  await expect(people).toHaveCount(4)
  await expect(people.nth(0).locator('.name')).toHaveText('Olivia Park (you)')
  await expect(people.nth(0)).toContainText('owner@example.test')
  await expect(people.nth(0)).toContainText('Active today')
  await expect(people.nth(1)).toContainText('Active today')
  await expect(people.nth(3)).toContainText('Not seen yet')
  await shot(page, 'teammates')
})

test('a member renames themselves and everyone sees the new name', async ({ page, open }) => {
  await open('/?space=launch-7f3a21', 'maya')
  await page.click('#me')
  const dialog = page.locator('#dialog')
  await expect(dialog.locator('h2')).toHaveText('Settings')
  await expect(dialog.getByLabel('Email')).toHaveValue('maya@example.test')
  await dialog.getByLabel('Name').fill('  Ada   Chen ')
  await shot(page, 'settings')
  await dialog.getByRole('button', { name: 'Save' }).click()
  await expect(dialog).toBeHidden()
  await page.reload()
  await expect(page.locator('#me')).toHaveAttribute('title', 'Ada Chen')
  await page.click('#me')
  await expect(dialog.getByLabel('Name')).toHaveValue('Ada Chen')
  // The owner sees the name on her messages, in mentions of her, in the mention list and among teammates.
  await page.goto('about:blank')
  await open('/?space=launch-7f3a21')
  await expect(thread(page).locator('.msg-name', { hasText: 'Ada Chen' })).toHaveCount(2)
  await expect(thread(page)).toContainText('Morning @Ada Chen, can you own the press list?')
  await page.locator('#message').pressSequentially('@ad')
  await expect(page.locator('#mentions .mention .name')).toHaveText(['Ada Chen'])
  await page.keyboard.press('Enter')
  await expect(page.locator('#message')).toHaveValue('@maya ')
  await page.click('#view-team')
  await expect(page.locator('#dialog .person .name').nth(1)).toHaveText('Ada Chen')
})

test('each member chooses which side their own messages sit on', async ({ page, open }) => {
  const own = thread(page).locator('.msg.own'), dialog = page.locator('#dialog')
  const side = name => dialog.getByRole('group', { name: 'Your messages' }).getByRole('button', { name })
  // Left is the default: your own messages sit with everyone else's.
  await open('/?chat=01900000-0000-7000-8000-000000000001')
  await expect(thread(page).locator('.msg-name', { hasText: 'Owner' }).first()).toBeVisible()
  await expect(own).toHaveCount(0)
  await page.click('#me')
  await expect(side('Left')).toHaveAttribute('aria-pressed', 'true')
  await side('Right').click()
  await expect(side('Right')).toHaveAttribute('aria-pressed', 'true')
  await shot(page, 'settings-side')
  await expect(own.first()).toBeVisible()
  // Remembered after a reload and in Spaces; another member in this browser keeps the default.
  await page.goto('about:blank')
  await open('/?space=launch-7f3a21')
  await expect(own.first()).toBeVisible()
  await shot(page, 'own-right')
  await page.goto('about:blank')
  await open('/?space=launch-7f3a21', 'maya')
  await expect(thread(page).locator('.msg-name', { hasText: 'Maya' }).first()).toBeVisible()
  await expect(own).toHaveCount(0)
  await page.goto('about:blank')
  await open('/?space=launch-7f3a21')
  await page.click('#me')
  await side('Left').click()
  await expect(own).toHaveCount(0)
  await shot(page, 'own-left')
})

test('a newcomer sees empty states', async ({ page, open }) => {
  await open('/', 'newcomer')
  await page.click('#view-all')
  await expect(page.locator('#chats')).toContainText('No spaces yet')
  await expect(page.locator('#chats')).toContainText('No chats yet')
  await expect(thread(page)).toContainText('What can I help with?')
  await shot(page, 'empty')
  await page.click('#view-memories')
  await expect(page.locator('#memories')).toContainText('Nothing to review.')
  await expect(page.locator('#memories .mem-saved h3')).toHaveText(['Travel policy'])
  await page.click('#view-activity')
  await expect(page.locator('#activity .act-pill')).toHaveCount(0)
})

test('an expired token and a refused load show their errors', async ({ page, desk, open: _ }) => {
  control.fail({ op: 'sessions', status: 409, error: 'The desk refused this operation.' })
  await page.goto(`${desk}/#token=owner`)
  await expect(page.locator('#notice')).toContainText('The desk refused this operation.')
  await page.getByRole('button', { name: 'Reload' }).click()
  await expect(page.locator('#notice')).toBeEmpty()
  await page.goto('about:blank')
  await page.goto(`${desk}/#token=expired`)
  await expect(page.locator('#notice')).toContainText('Access expired. Open a fresh private desk URL.')
  await shot(page, 'expired')
})

test.describe('on a phone', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true })
  const width = page => page.evaluate(() => document.documentElement.scrollWidth)

  test('one drawer holds the lists and views, and nothing is wider than the screen', async ({ page, open }) => {
    await open('/?space=launch-7f3a21')
    await expect(page.locator('#sidebar')).toBeHidden()
    await expect(page.locator('#title')).toHaveText('Launch')
    expect(await width(page)).toBe(390)
    await shot(page, 'phone-space')
    await page.click('#show-side')
    await expect(page.locator('#sidebar #view-workflows')).toBeVisible()
    await shot(page, 'phone-drawer')
    await page.click('#view-workflows')
    await expect(page.locator('#sidebar')).toBeHidden()
    await expect(page.locator('#workflows .wf-card')).toHaveCount(5)
    expect(await width(page)).toBe(390)
    await page.locator('#workflows .menu').click()
    await page.click('#view-all')
    await page.getByRole('button', { name: /Board prep/ }).click()
    await expect(page.locator('#workflows')).toBeHidden()
    await expect(page.locator('#sidebar')).toBeHidden()
    await expect(page.locator('#title')).toHaveText('Board prep')
  })

  test('swipes open and close the drawer, following the finger', async ({ page, open }) => {
    // Real touch input through the DevTools protocol, so the browser scrolls and cancels as it would on a phone.
    const cdp = await page.context().newCDPSession(page), side = page.locator('#sidebar')
    const touch = (type, x, y) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x, y }] })
    const swipe = async ([x0, y0], [x1, y1], { ms = 160, steps = 8, end = true } = {}) => {
      await touch('touchStart', x0, y0)
      for (let i = 1; i <= steps; i++) { await touch('touchMove', x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps); await page.waitForTimeout(ms / steps) }
      if (end) await touch('touchEnd')
    }
    const right = async () => (await side.boundingBox()).x + (await side.boundingBox()).width
    await open('/?space=launch-7f3a21')
    await expect(side).toBeHidden()
    // Mid-swipe the drawer has moved as far as the finger.
    await swipe([10, 400], [150, 400], { ms: 400, end: false })
    expect(Math.abs(await right() - 140)).toBeLessThan(4)
    await page.waitForTimeout(150); await touch('touchEnd')
    await expect(side).toBeHidden() // paused and short of halfway: it settles closed
    await swipe([10, 400], [120, 400], { ms: 0, steps: 3 }) // a short flick is fast enough to open
    await expect(side).toBeVisible()
    await expect(side).not.toHaveClass(/settling/)
    expect(await right()).toBeGreaterThan(300)
    await swipe([370, 400], [180, 400], { ms: 600 }) // a slow drag left from the dimmed strip past halfway closes
    await expect(side).toBeHidden()
    await swipe([120, 400], [380, 400]) // away from the edge a swipe leaves the chat alone
    await swipe([10, 300], [30, 600]) // so does scrolling down from the edge
    await expect(side).toBeHidden()
    // Sideways scrolling inside a message stays with the message: even from the edge, no move is claimed.
    await page.locator('#thread').evaluate(t => {
      t.insertAdjacentHTML('afterbegin', '<pre id="wide" style="position:fixed;z-index:1;left:0;right:0;top:300px;margin:0;overflow-x:auto">' + 'x'.repeat(400) + '</pre>')
      addEventListener('touchmove', e => { if (e.defaultPrevented) window.claimed = true })
    })
    await swipe([10, 308], [200, 308])
    await expect(side).toBeHidden()
    expect(await page.evaluate(() => window.claimed)).toBeUndefined()
  })
})

test('a new version offers an update that reloads into it', async ({ page, open }) => {
  await page.clock.install()
  await open('/?chat=01900000-0000-7000-8000-000000000001')
  await page.waitForLoadState('networkidle')
  const update = page.locator('#update'), clear = async () => {
    const [a, b] = [await update.boundingBox(), await page.locator('.foot .card').boundingBox()]
    return a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y
  }
  // Nothing shows while the page is current.
  const current = page.waitForResponse(response => response.url().endsWith('/app.js') && response.request().resourceType() === 'fetch')
  await page.clock.fastForward('05:01')
  await (await current).finished()
  await page.waitForLoadState('networkidle')
  await expect(update).toBeHidden()
  control.deploy()
  await page.clock.fastForward('05:01')
  await expect(update).toBeVisible()
  await expect(update).toHaveText(/^New version\s*Update$/)
  expect(await clear(), 'clear of the composer').toBe(true)
  await shot(page, 'update')
  await page.click('#hide-side')
  expect(await clear(), 'clear of the composer without the sidebar').toBe(true)
  await shot(page, 'update-no-sidebar')
  await page.setViewportSize({ width: 390, height: 844 })
  await shot(page, 'phone-update')
  expect(await clear(), 'clear of the composer on a phone').toBe(true)
  expect((await update.boundingBox()).x).toBeLessThan(20)
  await Promise.all([page.waitForEvent('load'), update.getByRole('button', { name: 'Update' }).click()])
  await expect(page.locator('#me')).not.toBeEmpty()
  await page.waitForLoadState('networkidle')
  await expect(update).toBeHidden()
})

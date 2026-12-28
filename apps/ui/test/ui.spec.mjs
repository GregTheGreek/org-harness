// Browser checks of the chat UI against the mock server (mock.mjs). No Rust, no Worker build.
// Screenshots land in output/ui-test/screens. Run: scripts/check-ui.
import { test as base, expect } from '@playwright/test'
import { serve, control, COMMIT, OPENAI_KEY } from './mock.mjs'

process.env.REPLY_MS ||= '600'
const shots = new URL('../../../output/ui-test/screens/', import.meta.url).pathname
const test = base.extend({
  // One mock server per worker; each test starts from fresh fixtures.
  serverUrl: [async ({}, use) => { const server = await serve(0); await use(`http://127.0.0.1:${server.address().port}`); server.close() }, { scope: 'worker' }],
  open: async ({ page, serverUrl }, use) => {
    control.reset()
    await use(async (path, member = 'owner', before) => { before?.(); await page.goto(`${serverUrl}${path}#token=${member}`); await expect(page.locator('#me')).not.toBeEmpty() })
    // A request the real local API would refuse fails the test, even if the page coped with the 400.
    expect(control.refusals(), 'requests the server would refuse').toEqual([])
  },
})
const shot = (page, name) => page.screenshot({ path: `${shots}${name}.png` })
const thread = page => page.locator('#thread')
const reviewChat = '01900000-0000-7000-8000-000000000001'
const newDraft = () => ({ id: 'launch', origin: reviewChat, revision: 1, state: { status: 'pending_review' },
  message: { account: 'briefings', destination: { kind: 'new_message', recipient: 'team@example.test' }, body: 'Ready for <launch> on Friday?' } })
const clickDecision = (page, name) => page.locator('#dialog').getByRole('button', { name, exact: true }).click()
const reviewSettings = async page => {
  await page.click('#me')
  await clickDecision(page, 'Drafts and schedules')
}

test('account retention binds the selected configuration and leaves other accounts alone', async ({ page, open }) => {
  await open('/', 'maya', () => control.edit(s => { s.grants = { maya: [{ account: 'one', configuration: 'r1' }, { account: 'two', configuration: 'r2' }] } }))
  await page.click('#me')
  await clickDecision(page, 'Account access')
  await expect(page.locator('#dialog')).toContainText('retains a private thread')
  const grant = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().control?.op === 'sample')
  await clickDecision(page, 'Allow and retain · two')
  expect((await grant).postDataJSON().control).toEqual({ op: 'sample', account: 'two', configuration: 'r2', command: { op: 'retain' } })
  await clickDecision(page, 'Done')
  await page.click('#me')
  await clickDecision(page, 'Account access')
  await expect(page.getByRole('button', { name: /Allow and retain/ })).toHaveText(['Allow and retain · one'])
})

test('private draft approval is for the exact wording and a revision needs a fresh review', async ({ page, open }) => {
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(s => { s.drafts = { owner: [newDraft()] } }))
  const review = thread(page).getByRole('button', { name: /Review draft/ })
  const dialog = page.locator('#dialog')
  await review.click()
  await expect(dialog).toContainText('team@example.test')
  await expect(dialog).toContainText('Ready for <launch> on Friday?')
  await expect(dialog).toContainText('Nothing will be sent')
  await shot(page, 'private-draft-review')
  await clickDecision(page, 'Approve wording')
  await expect(dialog).toContainText('Nothing was sent')
  await clickDecision(page, 'Done')
  await expect(review).toHaveCount(0)
  await reviewSettings(page)
  await dialog.getByText(/Wording approved/).click()
  await clickDecision(page, 'Edit')
  await dialog.getByLabel('Message').fill('Launch is on Tuesday.')
  await dialog.getByLabel('To', { exact: true }).fill('editors@example.test')
  await clickDecision(page, 'Save revision')
  await clickDecision(page, 'Done')
  await review.click()
  await expect(dialog).toContainText('editors@example.test')
  await expect(dialog).toContainText('Launch is on Tuesday.')
  await expect(dialog.getByRole('button', { name: 'Approve wording' })).toBeVisible()
  await clickDecision(page, 'Dismiss draft')
  await clickDecision(page, 'Done')
  await expect(review).toHaveCount(0)
})

test('Space contributors authorize the displayed revision without dispatch @touch', async ({ page, open }, info) => {
  await open('/?space=launch-7f3a21', 'maya', () => control.edit(s => {
    s.spaceDrafts = { 'launch-7f3a21': [newDraft()] }
    s.writerExpiry = Date.now() + 60000
  }))
  const review = thread(page).getByRole('button', { name: /Review draft/ })
  await review.click()
  const dialog = page.locator('#dialog')
  await expect(dialog).toContainText('Valid until')
  await expect(dialog).toContainText('briefings')
  await expect(dialog).toContainText('team@example.test')
  await shot(page, 'space-draft-' + info.project.name)
  await clickDecision(page, 'Authorize message')
  await expect(dialog).toContainText('No message was dispatched')
  await clickDecision(page, 'Done')
  await expect(review).toHaveCount(0)
  await page.reload()
  const authorized = thread(page).getByRole('button', { name: /Authorized message/ })
  await authorized.click()
  await expect(dialog).toContainText('team@example.test')
  await clickDecision(page, 'Withdraw authorization')
  await expect(dialog).toContainText('Authorization withdrawn.')
  await clickDecision(page, 'Done')
  await expect(authorized).toHaveCount(0)
})

test('a writer claim during withdrawal shows delivery status without promising cancellation', async ({ page, open }) => {
  const space = 'launch-7f3a21'
  await open('/?space=' + space, 'maya', () => control.edit(s => {
    s.spaceDrafts = { [space]: [{ ...newDraft(), revision: 2, state: { status: 'approved', review: { actor: 'maya', expires_at_ms: Date.now() + 60000 } } }] }
  }))
  await thread(page).getByRole('button', { name: /Authorized message/ }).click()
  const dialog = page.locator('#dialog')
  await expect(dialog).toContainText('Withdraw authorization')
  control.edit(s => {
    const row = s.spaceDrafts[space][0]
    row.revision++
    row.state = { status: 'executing' }
  })
  await clickDecision(page, 'Withdraw authorization')
  await expect(dialog).toContainText('Delivery is in progress.')
  await expect(dialog).not.toContainText('Authorization withdrawn')
  await expect(dialog.getByRole('button', { name: 'Withdraw authorization' })).toHaveCount(0)
  await page.reload()
  await expect(thread(page)).toContainText('Delivery is in progress.')
  await expect(thread(page).getByRole('button', { name: /Authorized message/ })).toHaveCount(0)
})

test('viewers never request Space drafts and private decisions stay out of Spaces', async ({ page, open }) => {
  const calls = []
  page.on('request', r => { if (r.method() === 'POST' && r.postDataJSON().op === 'space_writer') calls.push(r.url()) })
  await open('/?space=launch-7f3a21', 'sam', () => control.edit(s => {
    s.spaceDrafts = { 'launch-7f3a21': [newDraft()] }
    s.plans = { sam: { report: { status: 'preview' } } }
  }))
  await expect(thread(page)).toContainText('still open for launch')
  await expect(page.locator('#review-links')).toBeEmpty()
  expect(calls).toEqual([])
})

test('a Thread downloads the displayed file revision after reload', async ({ page, open }) => {
  const bytes = Buffer.from('month,cost\nJune,45')
  const info = { session: reviewChat, id: 'costs', kind: 'csv', title: 'Project costs', bytes: bytes.length, revision: 1, account: 'reports', body_digest: 'fixture' }
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(s => {
    s.files = { owner: [{ info, filename: 'artifact-costs-r1.csv', base64: bytes.toString('base64') }] }
  }))
  const get = thread(page).getByRole('button', { name: 'Download Project costs, revision 1' })
  await expect(get).toBeVisible()
  await page.reload()
  const [file] = await Promise.all([page.waitForEvent('download'), get.click()])
  expect(file.suggestedFilename()).toBe('artifact-costs-r1.csv')
  const data = []
  for await (const chunk of await file.createReadStream()) data.push(chunk)
  expect(Buffer.concat(data)).toEqual(bytes)
})

test('a new member can approve a recurring report and manage it from Settings', async ({ page, open }) => {
  const confirmed = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'member_clock' && r.postDataJSON().command.op === 'confirm')
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(s => {
    s.plans = { owner: { brief: { origin: reviewChat, revision: 1, status: 'preview', runs: 0, review: {
      assignment: { procedure: 'brief', expected: 'v1', instruction: 'Compare the approved reporting periods.', accounts: ['inbox'], memory: [],
        schedule: { revision: 1, zone: 'UTC', cron: '0 9 * * 1', gap: 'skip', fold: 'earlier' },
        budget: { runs: 3, timeout_ms: 30000, request_bytes: 120000, max_tokens: 1024, pages: 1, page_items: 5 } },
      execution: { provider: 'claude', model: 'claude-sonnet-4-5' }, proof: 'exact-dates',
      local: ['2027-01-04 09:00', '2027-01-11 09:00', '2027-01-18 09:00']
    } } } }
  }))
  expect((await confirmed).postDataJSON().command).toEqual({ op: 'confirm', revision: 0, zone: await page.evaluate(() => Intl.DateTimeFormat().resolvedOptions().timeZone) })
  const dialog = page.locator('#dialog')
  await thread(page).getByRole('button', { name: /Review schedule/ }).click()
  for (const value of ['2027-01-04 09:00', '2027-01-18 09:00', 'UTC', '1024 output tokens', '30 seconds', 'inbox']) await expect(dialog).toContainText(value)
  await shot(page, 'schedule-preview')
  await clickDecision(page, 'Approve schedule')
  await clickDecision(page, 'Done')
  await expect(thread(page).getByRole('button', { name: /Review schedule/ })).toHaveCount(0)
  await reviewSettings(page)
  await dialog.getByText('scheduled', { exact: true }).click()
  await clickDecision(page, 'Pause schedule')
  await clickDecision(page, 'Done')
  await page.click('#me')
  await clickDecision(page, 'Time zone')
  await dialog.getByLabel('Time zone').fill('Europe/Athens')
  await clickDecision(page, 'Save time zone')
  await clickDecision(page, 'Done')
  await page.reload()
  await reviewSettings(page)
  await dialog.getByText('paused', { exact: true }).click()
  await clickDecision(page, 'Refresh preview')
  await expect(dialog).toContainText('Europe/Athens')
  await clickDecision(page, 'Decline')
  await clickDecision(page, 'Done')
  await expect(thread(page).getByRole('button', { name: /Review schedule/ })).toHaveCount(0)
})

test('owner reads a private thread and gets a reply', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  await expect(page.locator('#title')).toHaveText('Draft a reply to the vendor about the March invoice')
  await expect(thread(page).locator('.reply strong').first()).toHaveText('Subject:')
  await page.locator('#message').fill('Add a thank-you line')
  await page.keyboard.press('Enter')
  await expect(thread(page)).toContainText('Thinking…')
  await expect(thread(page).locator('.steps li')).toHaveText(['memory_search'])
  await expect(thread(page)).toContainText('Done. Here is a short answer to “Add a thank-you line”.')
  await shot(page, 'private-chat')
})

test('a reply that names a thread links to it', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000002')
  const card = thread(page).locator('.thread-card', { hasText: 'Wait for the board review' })
  await expect(card).toBeVisible()
  await card.click()
  await expect(page).toHaveURL(/thread=01900000-0000-7000-8000-0000000000c1$/)
  await expect(page.locator('#title')).toHaveText('Wait for the board review')
  await shot(page, 'thread-link')
})

test('a new chat is created and answered', async ({ page, open }) => {
  await open('/')
  await page.locator('#message').fill('Plan my week')
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(/\?thread=/)
  await expect(page.locator('#title')).toHaveText('Plan my week')
  await expect(thread(page)).toContainText('Done. Here is a short answer')
  await page.click('#view-all')
  await expect(page.locator('#chats')).toContainText('Plan my week')
})

test('a numbered question offers choices and a pick replies', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000002')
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

test('suggested replies send as a message and go once someone replies', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000007')
  const suggestions = thread(page).locator('.suggestions button')
  await expect(suggestions).toHaveText(['Push', 'Keep it local'])
  await expect(page.locator('#choices')).toBeHidden()
  await thread(page).locator('.msg').last().screenshot({ path: `${shots}suggestions.png` })
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'conversation_send')
  await suggestions.first().click()
  expect((await sent).postDataJSON()).toMatchObject({ prompt: 'Push', after: 'o7-1' })
  await expect(suggestions).toHaveCount(0)
  await expect(thread(page)).toContainText('Done. Here is a short answer to “Push”.')
  await expect(suggestions).toHaveCount(0)

  // In a space's parent thread a suggestion asks the agent with @Agent; a viewer gets no buttons.
  await open('/?space=board-2c9e04', 'maya')
  await expect(thread(page)).toContainText('The one-pager is ready')
  await expect(suggestions).toHaveCount(0)
  await page.goto('about:blank')
  await open('/?space=board-2c9e04')
  const spaceSent = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'space_send')
  await suggestions.getByText('Share it with the board').click()
  expect((await spaceSent).postDataJSON()).toMatchObject({ text: '@Agent Share it with the board', after: 2 })
  await expect(suggestions).toHaveCount(0)
})

test('a Space refuses a stale suggested reply even if the newer request has not rendered', async ({ page, open }) => {
  await open('/?space=board-2c9e04')
  const pick = thread(page).getByText('Share it with the board')
  await expect(pick).toBeVisible()
  await page.route('**/api', async route => {
    if (route.request().postDataJSON().op === 'space_send') control.edit(state => {
      state.spaces.find(s => s.id === 'board-2c9e04').messages.push({
        sender: 'owner', request: 'later', text: '@agent use a different report', mention: true, at_ms: Date.now(),
      })
    })
    await route.continue()
  })
  await pick.click()
  await expect(page.locator('#notice')).toContainText('answer the newer question')
  await page.locator('#notice').getByText('Dismiss').click()
  await expect(thread(page)).toContainText('use a different report')
  await expect(thread(page)).not.toContainText('Share it with the board')
})

test('private text and an image still being prepared stay with their chat across navigation @touch', async ({ page, open }) => {
  await page.addInitScript(() => {
    const original = window.createImageBitmap.bind(window)
    window.createImageBitmap = async file => {
      await new Promise(resolve => { window.finishImage = resolve })
      return original(file)
    }
  })
  await open('/?thread=' + reviewChat)
  const box = page.locator('#message')
  await box.fill('Private invoice details')
  await page.locator('#picker').setInputFiles({ name: 'invoice.png', mimeType: 'image/png', buffer: await page.screenshot() })
  await expect(page.locator('#notice')).toContainText('Preparing images')
  await expect(page.locator('#send')).toBeDisabled()
  if (test.info().project.name === 'iphone') await page.click('#show-side')
  await page.locator('#chats').getByText('Board prep', { exact: true }).first().click()
  await expect(box).toHaveValue('')
  await page.evaluate(() => window.finishImage())
  await box.fill('Public agenda')
  await page.goBack()
  await expect(box).toHaveValue('Private invoice details')
  await expect(page.locator('#attached .thumb')).toHaveCount(1)
  await page.goForward()
  await expect(box).toHaveValue('Public agenda')
  await expect(page.locator('#attached .thumb')).toHaveCount(0)
  const posted = page.waitForRequest(r => r.url().endsWith('/api') && r.postDataJSON().op === 'space_send')
  await page.click('#send')
  const body = (await posted).postDataJSON()
  expect(body.text).toBe('Public agenda')
  expect(body.images).toBeUndefined()
})

test('editing an unconfirmed send cannot restore private text into a Space', async ({ page, open }) => {
  await open('/?thread=' + reviewChat)
  control.fail({ op: 'conversation_send' })
  const box = page.locator('#message')
  await box.fill('Only in this chat')
  await box.press('Enter')
  await expect(page.locator('#notice')).toContainText('refused')
  let resume
  const wait = new Promise(resolve => { resume = resolve })
  await page.route('**/api', async route => {
    if (route.request().postDataJSON().op === 'conversation') await wait
    await route.continue()
  })
  await page.locator('#notice').getByText('Edit').click()
  await page.locator('#chats').getByText('Board prep', { exact: true }).first().click()
  await box.fill('Board message')
  const read = page.waitForResponse(r => r.url().endsWith('/api') && r.request().postDataJSON().op === 'conversation')
  resume()
  await read
  await page.goBack()
  await expect(box).toHaveValue('Only in this chat')
  await page.goForward()
  await expect(box).toHaveValue('Board message')
})

const reviewSource = s => s.chats.owner.find(c => c.session === reviewChat)
function settledSource(s) {
  const chat = reviewSource(s)
  chat.role = 'analyst'
  chat.revision = 8
  chat.turns[0].corrections[0].status = 'model_input'
  chat.turns[0].corrections.push({ request: 'held', status: 'retained', prompt: 'Held back by the host' })
}
function oversizedSource(s) {
  const chat = reviewSource(s)
  chat.revision = 12
  chat.turns.at(-1).state = { status: 'interrupted', reason: 'request_too_large', partial: 'Unconfirmed partial' }
  chat.excerpts = [{ request: 'o1-2', at_ms: chat.turns.at(-1).at_ms, text: 'Make it shorter...', omitted_chars: 25 }]
  chat.attachments = [{ id: 'terms', revision: 4, digest: 'e'.repeat(64) }]
  s.files = { owner: [{ info: { session: reviewChat, id: 'report', title: 'Invoice', revision: 3 } },
    { info: { session: 'another', id: 'other', title: 'Other file', revision: 1 } }] }
}
const captureContinuations = page => {
  const calls = []
  page.on('request', req => {
    const op = req.url().endsWith('/api') && req.postDataJSON()
    if (['session_new', 'session_create', 'conversation_branch', 'conversation_recovery', 'conversation_receipt', 'conversation_send'].includes(op.op)) calls.push(op)
  })
  return calls
}
const branchHere = page => thread(page).getByRole('button', { name: 'Branch from here' })

test('reviewed branch preserves the selected answer, accepted input and original draft across navigation @touch', async ({ page, open, isMobile }) => {
  const calls = captureContinuations(page)
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(settledSource))
  const message = page.locator('#message'), dialog = page.locator('#dialog')
  await message.fill('Unsent planning notes')
  await expect(branchHere(page)).toHaveCount(2)
  await branchHere(page).first().click()
  await expect(dialog).toContainText('Use our usual sign-off')
  await expect(dialog).toContainText('Confirms the date')
  await expect(dialog).not.toContainText('Held back by the host')
  await expect(dialog).not.toContainText('Make it shorter')
  const destination = calls[1].command.destination
  const command = { destination, request: 'o1-1', revision: 8 }
  expect(calls).toEqual([{ op: 'session_new', role: 'analyst', previous: reviewChat }, { op: 'conversation_branch', session: reviewChat, command }])
  await shot(page, isMobile ? 'branch-review-phone' : 'branch-review')
  await clickDecision(page, 'Create branch')
  await expect(thread(page)).toContainText('Branched from an earlier answer')
  await expect(thread(page)).not.toContainText('Make it shorter')
  await expect(message).toHaveValue('')
  expect(calls.slice(2)).toEqual([{ op: 'conversation_branch', session: reviewChat, command: { ...command, digest: expect.any(String) } }])
  expect(new URL(page.url()).searchParams.get('thread')).toBe(destination)
  await thread(page).getByText('View original reply').click()
  await expect(thread(page).locator('[data-reply="o1-1"]')).toBeFocused()
  await expect(message).toHaveValue('Unsent planning notes')
  await page.goBack()
  await expect(thread(page)).toContainText('Branched from an earlier answer')
  await page.reload()
  await expect(thread(page)).toContainText('View original reply')
  await message.fill('Compare the options')
  await page.click('#send')
  await expect.poll(() => calls.at(-1).op).toBe('conversation_send')
  expect(calls.at(-1)).toMatchObject({ session: destination, prompt: 'Compare the options', after: null, acknowledge: null })
})

test('a lost branch confirmation opens the verified child without another write', async ({ page, open }) => {
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(s => {
    settledSource(s)
    reviewSource(s).model = 'claude-haiku-5-5'
  }))
  let writes = 0
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (body.op !== 'conversation_branch' || !body.command.digest) return route.continue()
    writes++
    await route.fetch()
    await route.abort()
  })
  await branchHere(page).first().click()
  await expect(page.locator('#dialog')).toContainText('The original used claude-haiku-5-5')
  await clickDecision(page, 'Create branch')
  await clickDecision(page, 'Check creation')
  await expect(thread(page)).toContainText('View original reply')
  await expect(thread(page)).toContainText('The original used claude-haiku-5-5')
  expect(writes).toBe(1)
})

test('an unverified branch read stays on the source until the same destination is confirmed', async ({ page, open }) => {
  const calls = captureContinuations(page)
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(settledSource))
  await branchHere(page).first().click()
  await expect(page.locator('.carry-history')).toBeVisible()
  const destination = calls.at(-1).command.destination
  let missing = true
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (!missing || body.op !== 'conversation' || body.session !== destination) return route.continue()
    const response = await route.fetch(), json = await response.json()
    delete json.conversation.binding.branch
    await route.fulfill({ response, json })
  })
  await clickDecision(page, 'Create branch')
  await expect(page.locator('#dialog')).toContainText('did not match your review')
  expect(new URL(page.url()).searchParams.get('thread')).toBe(reviewChat)
  missing = false
  await clickDecision(page, 'Check creation')
  await expect(thread(page)).toContainText('View original reply')
  expect(new URL(page.url()).searchParams.get('thread')).toBe(destination)
  expect(calls.filter(c => c.command?.digest)).toHaveLength(1)
})

test('a changed branch source needs a fresh review and never opens a blank child', async ({ page, open }) => {
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(settledSource))
  await branchHere(page).first().click()
  await expect(page.locator('.carry-history')).toContainText('March')
  control.edit(s => {
    reviewSource(s).revision++
    reviewSource(s).turns.at(-1).state.answer = 'Additional work completed in another tab'
  })
  await clickDecision(page, 'Create branch')
  await expect(page.locator('#dialog')).toContainText('Original Thread changed')
  await clickDecision(page, 'Reload source')
  await expect(thread(page)).toContainText('Additional work completed')
  expect(new URL(page.url()).searchParams.get('thread')).toBe(reviewChat)
  control.edit(s => expect(s.chats.owner.some(c => c.branch)).toBe(false))
})

test('branch actions require settled text through that reply and an idle supported Thread', async ({ page, open }) => {
  await open('/?thread=' + reviewChat)
  const check = async (change, count) => {
    control.edit(s => { settledSource(s); change(reviewSource(s)) })
    await page.reload()
    await expect(thread(page)).toContainText('Make it shorter')
    await expect(branchHere(page)).toHaveCount(count)
  }
  await expect(thread(page)).toContainText('Use our usual sign-off')
  await expect(branchHere(page)).toHaveCount(0)
  await check(c => { c.turns[1].images = ['photo'] }, 1)
  await check(c => { c.turns[0].request = 'org-action-1' }, 0)
  await check(c => { c.turns[0].request = 'o1-1'; c.backend = 'pi' }, 0)
  await check(c => { c.backend = 'claude'; c.turns[1].state = { status: 'running', stage: 'thinking', partial: '' } }, 0)
})

test('clean continuation reviews exact references, waits for a new instruction and reopens the same Thread @touch', async ({ page, open, isMobile }) => {
  const calls = captureContinuations(page)
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(oversizedSource))
  await thread(page).getByText('Review clean continuation').click()
  const dialog = page.locator('#dialog')
  await expect(dialog).toContainText('Pinned documents omitted · 1')
  await expect(dialog).toContainText('Characters omitted · 25')
  await expect(dialog).toContainText('Earlier messages omitted · 1')
  await expect(dialog).not.toContainText('Unconfirmed partial')
  await expect(dialog).not.toContainText('Other file')
  await dialog.getByLabel(/terms · Revision 4/).check()
  await expect(dialog.getByText('Create clean Thread')).toHaveCount(0)
  await dialog.getByLabel(/Invoice · Revision 3/).check()
  await clickDecision(page, 'Review selection')
  await expect(dialog).toContainText('Make it shorter...')
  await expect(dialog).not.toContainText('Pinned documents omitted')
  await shot(page, isMobile ? 'clean-review-phone' : 'clean-review')
  await clickDecision(page, 'Create clean Thread')
  await expect(thread(page)).toContainText('The first message will include')
  const destination = calls[2].command.destination
  const command = { destination, request: 'o1-2', revision: 12 }
  const preview = { op: 'conversation_recovery', session: reviewChat }
  const selected = { ...command, attachments: ['terms'], artifacts: [{ id: 'report', revision: 3 }] }
  expect(calls).toEqual([
    { op: 'conversation_receipt', session: reviewChat, request: 'o1-2' }, { op: 'session_new', role: 'executive', previous: reviewChat },
    { ...preview, command: { ...command, attachments: [], artifacts: [] } }, { ...preview, command: selected },
    { ...preview, command: { ...selected, digest: expect.any(String) } },
  ])
  await page.reload()
  await thread(page).getByText('View original reply').click()
  await thread(page).getByText('Open clean continuation').click()
  await expect(thread(page)).toContainText('The first message will include')
  expect(calls).toHaveLength(5)
  await page.fill('#message', 'Check the invoice')
  await page.click('#send')
  await expect.poll(() => calls.at(-1).op).toBe('conversation_send')
  expect(calls.at(-1)).toMatchObject({ session: destination, prompt: 'Check the invoice', after: null, acknowledge: null })
})

test('a stale oversized receipt cannot create a clean continuation', async ({ page, open }) => {
  const calls = captureContinuations(page)
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(oversizedSource))
  control.edit(s => reviewSource(s).revision++)
  await thread(page).getByText('Review clean continuation').click()
  await expect(page.locator('#dialog')).toContainText('The interruption changed')
  expect(calls).toHaveLength(1)
})

const runningReply = (state, request = 'o1-2') => {
  const turn = state.chats.owner.find(c => c.session === reviewChat).turns.at(-1)
  turn.request = request
  turn.state = { status: 'running', process: 'mock', stage: 'thinking', partial: '' }
}

test('queue a follow-up, keep a saved draft out of the transcript and steer from it after reload @touch', async ({ page, open, isMobile }) => {
  const writes = []
  page.on('request', req => {
    const op = req.url().endsWith('/api') && req.postDataJSON()
    if (op.op === 'conversation_queue' && op.command.op !== 'list' || op.op === 'conversation_promote_now') writes.push(op)
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(runningReply))
  const box = page.locator('#message'), queue = page.locator('#queued')
  const prompt = 'Use the March close', follow = 'List the exceptions by region'
  await box.fill(prompt)
  await page.click('#save-draft')
  await expect(queue).toContainText('Saved draft')
  await box.fill(follow)
  await page.click('#send-next')
  await expect(queue).toContainText('Sends next')
  await expect(thread(page)).not.toContainText(prompt)
  await expect(thread(page)).not.toContainText(follow)
  await page.reload()
  await box.fill('Keep these notes for later')
  await expect(queue.locator('.queued-text')).toHaveText([prompt, follow])
  await shot(page, isMobile ? 'queued-phone' : 'queued')
  const row = text => queue.locator('.queued-item').filter({ hasText: text })
  await row(follow).getByText('Remove').click()
  await expect(queue).not.toContainText(follow)
  await row(prompt).getByText('Use as correction').click()
  await expect(queue).toBeEmpty()
  await expect(thread(page).locator('.correction').filter({ hasText: prompt })).toContainText('Included in model input')
  await expect(box).toHaveValue('Keep these notes for later')
  const { request } = writes[0].command, next = writes[1].command.request
  expect(next).not.toBe(request)
  expect(writes).toEqual([
    { op: 'conversation_queue', session: reviewChat, command: { op: 'enqueue', request, after: 'o1-2', revision: 0, prompt } },
    { op: 'conversation_queue', session: reviewChat, command: { op: 'send_next', request: next, after: 'o1-2', revision: 1, prompt: follow } },
    { op: 'conversation_queue', session: reviewChat, command: { op: 'delete', request: next, revision: 2 } },
    { op: 'conversation_promote_now', session: reviewChat, request, after: 'o1-2', revision: 3 },
  ])
})

test('stopping holds the queue until review and resuming preserves the order and images @touch', async ({ page, open, isMobile }) => {
  const writes = []
  page.on('request', req => {
    const op = req.url().endsWith('/api') && req.postDataJSON()
    if (op.op === 'conversation_queue' && op.command.op !== 'list') writes.push(op)
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(runningReply))
  const queue = page.locator('#queued'), box = page.locator('#message')
  await expect(page.locator('#attach')).toBeEnabled()
  await page.locator('#picker').setInputFiles({ name: 'invoice.png', mimeType: 'image/png', buffer: await page.screenshot() })
  await page.click('#send-next')
  await expect(queue).toContainText('1 image')
  await expect(queue.getByText('Use as correction')).toHaveCount(0)
  await box.fill('Compare the invoice to last month')
  await page.click('#send-next')
  await expect(queue.getByText('Remove')).toHaveCount(2)
  await page.getByRole('button', { name: 'Stop', exact: true }).click()
  await expect(queue.getByText(/On hold/)).toHaveCount(2)
  await page.reload()
  await expect(queue.getByText(/On hold/)).toHaveCount(2)
  await expect(queue.getByText('Resume queue')).toHaveCount(0)
  await page.locator('#notice').getByText('Continue', { exact: true }).click()
  await expect(queue.getByText('Send now')).toHaveCount(0)
  await shot(page, isMobile ? 'queue-held-phone' : 'queue-held')
  await queue.getByText('Resume queue').click()
  await expect(thread(page).locator('.msg-image')).toHaveCount(1)
  await expect(thread(page)).toContainText('Compare the invoice to last month')
  await expect(queue).toBeEmpty()
  expect(writes.map(w => w.command.op)).toEqual(['send_next', 'send_next', 'promote'])
  expect(writes[0].images).toHaveLength(1)
  expect(writes[2].command).toEqual({ op: 'promote', request: writes[0].command.request, revision: 2, after: 'o1-2', acknowledge: 'o1-2' })
})

test('a follow-up typed before the first send is acknowledged still belongs to that reply', async ({ page, open }) => {
  let release
  const held = new Promise(resolve => { release = resolve })
  await open('/?thread=' + reviewChat)
  await page.route('**/api', async route => {
    const { op, request, prompt } = route.request().postDataJSON()
    if (op !== 'conversation_send') return route.continue()
    await held
    control.edit(s => s.chats.owner.find(c => c.session === reviewChat).turns.push({
      request, prompt, at_ms: Date.now(), state: { status: 'running', stage: 'thinking', steps: [] },
    }))
    return route.fulfill({ json: { request, accepted: true, replayed: false } })
  })
  const box = page.locator('#message')
  await box.fill('Check the totals')
  await box.press('Enter')
  await expect(thread(page).locator('.sending')).toContainText('Check the totals')
  await box.fill('List exceptions next')
  release()
  await page.click('#send-next')
  await expect(page.locator('#queued .queued-text')).toHaveText('List exceptions next')
  await expect(page.locator('#notice')).toBeEmpty()
})

test('a correction in progress does not follow the queue into a different reply', async ({ page, open }) => {
  const writes = []
  page.on('request', req => {
    const op = req.url().endsWith('/api') && req.postDataJSON()
    if (['conversation_send', 'conversation_stop', 'conversation_steer'].includes(op.op)) writes.push(op)
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(runningReply))
  const box = page.locator('#message'), notice = page.locator('#notice')
  await box.fill('Compare the two quotes')
  await page.click('#send-next')
  await expect(page.locator('#queued')).toContainText('Sends next')
  await box.fill('Keep the original greeting')
  control.edit(s => {
    const chat = s.chats.owner.find(c => c.session === reviewChat)
    chat.turns.at(-1).state = { status: 'completed', answer: 'Shortened.' }
    const { request, prompt } = chat.queue.items.shift()
    chat.queue.revision++
    chat.turns.push({ request, prompt, at_ms: Date.now(), state: { status: 'running', stage: 'thinking', steps: [] } })
  })
  await expect(thread(page)).toContainText('Compare the two quotes')
  await box.press('Enter')
  await expect(box).toHaveValue('Keep the original greeting')
  expect(writes).toEqual([])
  await expect(page.locator('#follow-actions')).toBeHidden()
  await notice.getByText('Use with current reply').click()
  await expect(page.locator('#correct-reply')).toBeEnabled()
  control.edit(s => { s.chats.owner.find(c => c.session === reviewChat).turns.at(-1).state = { status: 'completed', answer: 'Compared.' } })
  await expect(thread(page)).toContainText('Compared.')
  await box.press('Enter')
  await expect(box).toHaveValue('Keep the original greeting')
  await notice.getByText('Keep as new message').click()
  expect(writes).toEqual([])
  await box.press('Enter')
  await expect(thread(page)).toContainText('Keep the original greeting')
  await expect.poll(() => writes.map(w => w.op)).toEqual(['conversation_send'])
})

test('a lost queue response is checked against the original Thread without resubmission', async ({ page, open }) => {
  const writes = []
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (body.op !== 'conversation_queue' || body.command.op === 'list') return route.continue()
    writes.push(body)
    await route.fetch()
    return route.abort()
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(runningReply))
  const box = page.locator('#message'), queue = page.locator('#queued')
  await box.fill('Follow up after the reply')
  await page.click('#send-next')
  await expect(page.locator('#notice')).toContainText('Queue update unconfirmed')
  await page.click('#new-chat')
  await expect(queue).toBeEmpty()
  await expect(page.locator('#notice')).toBeEmpty()
  await page.goBack()
  await page.locator('#notice').getByText('Check delivery').click()
  await expect(page.locator('#notice')).toBeEmpty()
  await expect(queue.locator('.queued-text')).toHaveText(['Follow up after the reply'])
  await expect(box).toHaveValue('')
  expect(writes).toHaveLength(1)
})

test('a follow-up admitted between the transcript and queue reads never comes back as an editable draft', async ({ page, open }) => {
  let committed = false
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (body.op === 'conversation_queue' && body.command.op === 'send_next') {
      await route.fetch()
      committed = true
      return route.abort()
    }
    if (committed && body.op === 'conversation_queue' && body.command.op === 'list') {
      committed = false
      control.edit(s => {
        const chat = s.chats.owner.find(c => c.session === reviewChat)
        chat.turns.at(-1).state = { status: 'completed', answer: 'Shortened.' }
        const { request, prompt } = chat.queue.items.shift()
        chat.queue.revision++
        chat.turns.push({ request, prompt, at_ms: Date.now(), state: { status: 'completed', answer: 'Checked.' } })
      })
    }
    return route.continue()
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(runningReply))
  await page.locator('#message').fill('Check for duplicates')
  await page.click('#send-next')
  await page.locator('#notice').getByText('Edit').click()
  await expect(page.locator('#notice')).toBeEmpty()
  await expect(page.locator('#message')).toHaveValue('')
  await expect(thread(page).getByText('Check for duplicates')).toHaveCount(1)
})

test('an archived queue stays visible and reopening never submits its held item', async ({ page, open }) => {
  const writes = []
  page.on('request', r => {
    const body = r.url().endsWith('/api') && r.postDataJSON()
    if (body.op === 'conversation_queue' && body.command.op !== 'list' || body.op === 'conversation_send') writes.push(body)
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(s => {
    const chat = s.chats.owner.find(c => c.session === reviewChat)
    chat.archived = true
    chat.queue = { revision: 4, items: [{ request: 'held', after: chat.turns.at(-1).request, prompt: 'Send the figures', send_next: true }] }
  }))
  const queue = page.locator('#queued')
  await expect(queue).toContainText('On hold')
  await expect(queue.locator('button')).toHaveCount(0)
  await page.locator('#notice').getByText('Unarchive').click()
  await expect(queue.getByText('Send now')).toBeVisible()
  await expect(thread(page)).not.toContainText('Send the figures')
  expect(writes).toEqual([])
})

test('a conflicting queue revision preserves both the saved item and the newer composer text', async ({ page, open }) => {
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(runningReply))
  const box = page.locator('#message')
  await page.route('**/api', async route => {
    if (route.request().postDataJSON().command?.op === 'enqueue') control.edit(s => {
      s.chats.owner.find(c => c.session === reviewChat).queue = { revision: 1, items: [{ request: 'other', after: 'o1-2', prompt: 'Saved in another tab' }] }
    })
    return route.continue()
  })
  await box.fill('My unsaved instruction')
  await page.click('#save-draft')
  await expect(page.locator('#notice')).toContainText('Queue changed')
  await box.fill('A newer idea')
  await page.locator('#notice').getByText('Edit').click()
  await expect(box).toHaveValue('My unsaved instruction\nA newer idea')
  await expect(page.locator('#queued .queued-text')).toHaveText(['Saved in another tab'])
  await expect(thread(page)).not.toContainText('My unsaved instruction')
})

test('correct a running reply on the same turn and read the receipt after reload @touch', async ({ page, open, isMobile }) => {
  const writes = []
  page.on('request', r => {
    if (!r.url().endsWith('/api')) return
    const body = r.postDataJSON()
    if (['conversation_stop', 'conversation_send', 'conversation_steer'].includes(body.op)) writes.push(body)
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(runningReply))
  const box = page.locator('#message'), correct = page.getByRole('button', { name: 'Correct reply' })
  await expect(box).toHaveAttribute('placeholder', 'Correct or queue a reply…')
  const prompt = 'Use the revised deadline for the March invoice'
  await box.fill(prompt)
  await expect(correct).toBeEnabled()
  expect(await box.evaluate(el => el.scrollHeight <= el.clientHeight)).toBe(true)
  await expect(page.getByRole('button', { name: 'Stop', exact: true })).toBeEnabled()
  await shot(page, isMobile ? 'correct-reply-phone' : 'correct-reply')
  if (isMobile) await correct.click()
  else await box.press('Enter')
  const note = thread(page).locator('.correction').filter({ hasText: prompt })
  await expect(note).toHaveCount(1)
  expect(writes).toEqual([{ op: 'conversation_steer', session: reviewChat, request: expect.any(String), after: 'o1-2', prompt }])
  await expect(box).toHaveValue('')
  await expect(note).toContainText('Included in model input')
  await page.reload()
  await expect(note).toContainText('Included in model input')
  await expect(thread(page)).toContainText('Model delivery unconfirmed')
  await page.getByRole('button', { name: 'Stop', exact: true }).click()
  await expect(thread(page)).toContainText('You stopped this reply.')
  expect(writes.map(w => w.op)).toEqual(['conversation_steer', 'conversation_stop'])
})

test('checking a lost correction response only reads the original conversation', async ({ page, open }) => {
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(runningReply))
  let posts = 0
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (!['conversation_stop', 'conversation_send', 'conversation_steer'].includes(body.op)) return route.continue()
    posts++
    return route.abort()
  })
  await page.locator('#message').fill('Use the signed copy')
  await page.click('#correct-reply')
  await page.locator('#notice').getByText('Check delivery').click()
  await expect(page.locator('#notice')).toContainText('No matching correction receipt')
  await expect(thread(page)).toContainText('Use the signed copy')
  expect(posts).toBe(1)
  await page.locator('#notice').getByText('Dismiss').click()
  await expect(page.locator('#notice')).toBeEmpty()
  expect(posts).toBe(1)
})

test('Enter cannot cancel a generated reply or offer a second unresolved correction', async ({ page, open }) => {
  const writes = []
  page.on('request', r => { if (r.url().endsWith('/api') && /conversation_(stop|steer|send)/.test(r.postDataJSON().op)) writes.push(r.postDataJSON()) })
  for (const generated of [true, false]) {
    await open('/?thread=' + reviewChat, 'owner', () => control.edit(state => {
      runningReply(state, generated ? 'org-task-done' : 'ordinary')
      const last = state.chats.owner.find(c => c.session === reviewChat).turns.at(-1)
      if (!generated) last.corrections = [{ request: 'change', prompt: 'Use June', token: 'unused', status: 'uncertain' }]
    }))
    await expect(page.getByRole('button', { name: 'Stop', exact: true })).toBeEnabled()
    await page.locator('#message').fill('Keep this draft')
    await page.locator('#message').press('Enter')
    await expect(page.locator('#correct-reply')).toBeHidden()
    if (generated) await expect(page.locator('#follow-actions')).toBeHidden()
    await expect(page.locator('#message')).toHaveValue('Keep this draft')
    if (!generated) await expect(thread(page)).toContainText('Delivery unknown')
    expect(writes).toEqual([])
  }
})

const waitingQuestion = (request, question) => ({
  id: 'q-' + request, ticket: { request, call_id: 'call-' + request, tool: 'request_member_input', prompt: { question, choices: [] } },
  state: { status: 'pending' }
})
function waitingThreads(s) {
  const [first, second, newer] = s.chats.owner, now = Date.now()
  first.turns[0].request = 'hb-87-01900000-0000-7000-8000-000000000123'
  newer.turns[0].request = 'hb-87-01900000-0000-7000-8000-000000000124'
  newer.turns[0].at_ms = now - 1000
  for (const [chat, request, at_ms] of [[first, 'region', now - 2000], [second, 'city', now]]) {
    chat.turns.push({ request, at_ms, prompt: 'Check the ' + request, state: { status: 'running', stage: 'thinking', steps: [] } })
    s.questions.push({ session: chat.session, ...waitingQuestion(request, 'Which ' + request + '?') })
  }
}

test('Heartbeat and Need you reopen the waiting discussion even with a newer running Thread', async ({ page, open }) => {
  await open('/?view=heartbeat', 'owner', () => control.edit(waitingThreads))
  await expect(page.locator('#view-heartbeat')).toContainText('Needs your answer')
  await expect(page.locator('#hb-history .hb-session').filter({ hasText: 'Needs your answer' })).toHaveAttribute('href', '/?thread=' + reviewChat)
  await page.locator('#chats .need-chip').click()
  await expect(page.locator('#chats .row .row-link').filter({ hasText: 'Needs your answer' })).toHaveCount(2)
  await shot(page, 'heartbeat-waiting')
  await page.locator('#hb-continue a').click()
  await expect(page).toHaveURL(new RegExp(reviewChat + '$'))
  await page.reload()
  await expect(thread(page)).toContainText('Which region?')
  await expect(thread(page)).not.toContainText('Which city?')
  await expect(page.locator('#message')).toHaveAttribute('placeholder', 'Type your answer')
  await page.locator('#message').fill('Western Europe')
  await expect(page.locator('#correct-reply')).toBeHidden()
  await expect(page.locator('#follow-actions')).toBeHidden()
})

test('unreadable private history and missing question data never turn an answer into a new instruction', async ({ page, open }) => {
  let failed = 'conversation'
  const writes = []
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (['conversation_send', 'conversation_steer', 'conversation_stop'].includes(body.op)) writes.push(body.op)
    if (body.session === reviewChat && body.op === failed) return route.abort()
    await route.continue()
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(waitingThreads))
  const input = page.locator('#message')
  await expect(thread(page)).toContainText('could not be loaded')
  await input.fill('Keep this separate')
  await input.press('Enter')
  failed = 'conversation_question'
  await page.locator('#notice').getByText('Reload', { exact: true }).click()
  await expect(page.locator('#notice')).toContainText('Could not check for a question')
  await expect(page.locator('#correct-reply')).toBeHidden()
  await input.press('Enter')
  failed = ''
  await expect(thread(page)).toContainText('Which region?')
  await expect(input).toHaveValue('')
  expect(writes).toEqual([])
})

test('a dropped question acknowledgement is checked without another answer or correction @touch', async ({ page, open }) => {
  const commands = []
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (['conversation_send', 'conversation_steer', 'conversation_stop'].includes(body.op)) commands.push(body.op)
    if (body.op === 'conversation_question' && body.command.op !== 'pending') {
      commands.push([body.session, body.command])
      if (body.command.op === 'answer') { await route.fetch(); return route.abort() }
    }
    await route.continue()
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(waitingThreads))
  const input = page.locator('#message')
  await expect(input).toHaveAttribute('placeholder', 'Type your answer')
  await input.fill('Southern Europe')
  await input.press('Enter')
  const check = page.locator('#notice').getByText('Check delivery')
  await expect(check).toBeVisible()
  await check.click()
  await expect(check).toHaveCount(0)
  await expect(input).toHaveValue('')
  await expect(thread(page)).toContainText('Using Southern Europe.')
  expect(commands).toEqual([[reviewChat, { op: 'answer', id: 'q-region', answer: 'Southern Europe' }], [reviewChat, { op: 'read', id: 'q-region' }]])
})

test('an undelivered question answer stays with the original ticket until I choose to send', async ({ page, open }) => {
  let attempts = 0
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (body.op === 'conversation_question' && body.command.op === 'answer' && ++attempts === 1) return route.abort()
    await route.continue()
  })
  await open('/?thread=' + reviewChat, 'owner', () => control.edit(waitingThreads))
  const input = page.locator('#message')
  await expect(input).toHaveAttribute('placeholder', 'Type your answer')
  await input.fill('Southern Europe')
  await input.press('Enter')
  await expect(page.locator('#notice')).toContainText('Check delivery')
  await page.locator('#chats .row-link').filter({ hasText: 'Which launch date' }).first().click()
  await expect(input).toHaveValue('')
  await expect(page.locator('#notice')).toBeEmpty()
  await page.click('#view-heartbeat')
  await page.locator('#hb-continue a').click()
  await page.locator('#notice').getByText('Check delivery').click()
  await expect(input).toBeEditable()
  await expect(input).toHaveValue('Southern Europe')
  expect(attempts).toBe(1)
  await input.fill('Central Europe')
  await input.press('Enter')
  await expect(thread(page)).toContainText('Using Central Europe.')
  expect(attempts).toBe(2)
})

test('a lost Space answer checks the Space without reposting the answer', async ({ page, open }) => {
  const commands = []
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (['space_send', 'space_question', 'conversation_question'].includes(body.op)) commands.push(body.op)
    if (body.op === 'space_question') { await route.fetch(); return route.abort() }
    await route.continue()
  })
  await open('/?space=launch-7f3a21', 'owner', () => control.edit(s => {
    s.spaces[0].messages.push({ request: 'region', sender: 'owner', text: '@agent check region', mention: true, at_ms: Date.now(),
      reply: { status: 'running', stage: 'thinking', steps: [], question: waitingQuestion('region', 'Which region?') } })
  }))
  const input = page.locator('#message')
  await expect(input).toHaveAttribute('placeholder', 'Type your answer')
  await input.fill('Northern Europe')
  await input.press('Enter')
  await page.locator('#notice').getByText('Check delivery').click()
  await expect(page.locator('#notice')).toContainText('Space no longer shows this question')
  await page.locator('#notice').getByText('Dismiss').click()
  await expect(thread(page)).toContainText('Using Northern Europe.')
  await expect(input).toHaveValue('')
  expect(commands).toEqual(['space_question'])
})

test("the agent's question mid-reply takes a choice button or a typed answer", async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  const choices = thread(page).locator('.suggestions button.secondary'), question = 'conversation_question'
  await page.locator('#message').fill('Ask me which city to book')
  await page.keyboard.press('Enter')
  await expect(choices).toHaveText(['Athens', 'Berlin'])
  await expect(thread(page).locator('.msg').last()).toContainText('Which city should I use?')
  // A closed question takes only its choices; Stop still stops the reply.
  await expect(page.getByRole('button', { name: 'Stop' })).toBeEnabled()
  await thread(page).locator('.msg').last().screenshot({ path: `${shots}question-choices.png` })
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === question && r.postDataJSON().command.op === 'answer')
  await choices.getByText('Berlin').click()
  expect((await sent).postDataJSON().command).toMatchObject({ answer: 'Berlin' })
  await expect(choices).toHaveCount(0)
  await expect(thread(page)).toContainText('Using Berlin.')

  // An open question opens the box, and Send answers it instead of starting a new message.
  await page.locator('#message').fill('Ask me a city')
  await page.keyboard.press('Enter')
  await expect(page.locator('#message')).toHaveAttribute('placeholder', 'Type your answer')
  await expect(choices).toHaveCount(0)
  await page.locator('#message').fill('Lisbon')
  const typed = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === question && r.postDataJSON().command.op === 'answer')
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  expect((await typed).postDataJSON().command).toMatchObject({ answer: 'Lisbon' })
  await expect(thread(page)).toContainText('Using Lisbon.')

  // Skip cancels the question, and the reply goes on without it.
  await page.locator('#message').fill('Ask me which city to book')
  await page.keyboard.press('Enter')
  const skipped = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === question && r.postDataJSON().command.op === 'cancel')
  await thread(page).getByRole('button', { name: 'Skip' }).click()
  expect((await skipped).postDataJSON().command).toMatchObject({ op: 'cancel' })
  await expect(thread(page)).toContainText('Skipped the question.')
})

test("in a space only the member who asked answers the agent's question", async ({ page, open }) => {
  const choices = thread(page).locator('.suggestions button.secondary'), asked = page.locator('#thread .msg').filter({ hasText: 'Which city should I use?' })
  const answer = () => page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'space_question')
  await open('/?space=launch-7f3a21')
  await page.locator('#message').fill('@agent ask me which city to book')
  await page.keyboard.press('Enter')
  await expect(choices).toHaveText(['Athens', 'Berlin'])
  await asked.screenshot({ path: `${shots}space-question.png` })

  // Another contributor sees the question without its buttons, and the box still posts to everyone.
  await page.goto('about:blank')
  await open('/?space=launch-7f3a21', 'maya')
  await expect(asked).toHaveCount(1)
  await expect(choices).toHaveCount(0)
  await expect(thread(page).getByRole('button', { name: 'Skip' })).toHaveCount(0)
  await expect(page.locator('#message')).not.toHaveAttribute('placeholder', 'Type your answer')
  await asked.screenshot({ path: `${shots}space-question-others.png` })

  await page.goto('about:blank')
  await open('/?space=launch-7f3a21')
  const picked = answer()
  await choices.getByText('Athens').click()
  expect((await picked).postDataJSON()).toMatchObject({ space: 'launch-7f3a21', command: { op: 'answer', answer: 'Athens' } })
  await expect(thread(page)).toContainText('Using Athens.')

  // An open question takes the asker's typed answer instead of posting it.
  await page.locator('#message').fill('@agent ask me a city')
  await page.keyboard.press('Enter')
  await expect(page.locator('#message')).toHaveAttribute('placeholder', 'Type your answer')
  await page.locator('#message').fill('Lisbon')
  const typed = answer()
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  expect((await typed).postDataJSON().command).toMatchObject({ answer: 'Lisbon' })
  await expect(thread(page)).toContainText('Using Lisbon.')
  await expect(thread(page).locator('.msg-text', { hasText: /^Lisbon$/ })).toHaveCount(0)

  // The asker can skip it instead.
  await page.locator('#message').fill('@agent ask me a city')
  await page.keyboard.press('Enter')
  await expect(page.locator('#message')).toHaveAttribute('placeholder', 'Type your answer')
  await asked.screenshot({ path: `${shots}space-question-skip.png` })
  const skipped = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'space_question' && r.postDataJSON().command.op === 'cancel')
  await thread(page).getByRole('button', { name: 'Skip' }).click()
  await skipped
  await expect(thread(page)).toContainText('Skipped the question.')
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
  // A mention made while the agent was busy shows no error; the agent answers it when it is free.
  await expect(thread(page)).toContainText('@agent draft the support macros')
  await expect(thread(page)).not.toContainText('Still answering')
  // A queued mention has no read receipt until the agent takes it up.
  await expect(thread(page).locator('.msg', { hasText: '@agent draft the support macros' }).locator('.seen')).toHaveCount(0)
  await expect(thread(page).locator('.msg', { hasText: 'Morning @maya' }).locator('.seen')).toHaveCount(0)
  // The copy button shows on hover at the same edge; the robot moves beside it instead of under it.
  const marked = thread(page).locator('.msg', { hasText: '@agent what is still open for launch?' })
  await expect(marked.locator('.seen')).toHaveCount(1)
  await marked.hover()
  await expect(marked.locator('.copy')).toBeVisible()
  await expect(async () => {
    const [copy, seen] = [await marked.locator('.copy').boundingBox(), await marked.locator('.seen').boundingBox()]
    // Side by side, so they cannot meet on a one-line row either.
    expect(seen.x + seen.width <= copy.x, `robot ${JSON.stringify(seen)} under copy ${JSON.stringify(copy)}`).toBe(true)
  }).toPass()
  await marked.screenshot({ path: `${shots}space-seen-hover.png` })
  // The mention list offers the agent and the other members.
  await page.locator('#message').fill('@')
  await expect(page.locator('#mentions .mention .name')).toHaveText(['Agent', 'Maya', 'Sam'])
  await page.keyboard.press('Enter')
  await expect(page.locator('#message')).toHaveValue('@agent ')
  // The box colours a mention as it is typed, but not an @ that names no one.
  await page.locator('#message').pressSequentially('and @sam, not a@b or @nobody, ')
  await expect(page.locator('#ink .at')).toHaveText(['@agent', '@sam'])
  await shot(page, 'space-typing-mentions')
  await page.locator('#message').fill('@agent ')
  await page.locator('#message').pressSequentially('which option is riskiest?')
  await page.keyboard.press('Enter')
  // The reply is read again while it starts, so it shows without a reload.
  await expect(thread(page)).toContainText('Starting…')
  await expect(thread(page)).toContainText('Which one should I do next?')
  await shot(page, 'space')
})

test('a sent message shows at once and the app stays usable while it sends', async ({ page, open }) => {
  await open('/?space=launch-7f3a21')
  // Hold the post open, the way a slow server would.
  let release
  const held = new Promise(resolve => { release = resolve })
  await page.route('**/api', async route => {
    if (route.request().postDataJSON().op === 'space_send') await held
    await route.continue()
  })
  await page.locator('#message').fill('Shipping the notes now')
  await page.keyboard.press('Enter')
  const sent = thread(page).locator('.msg.sending')
  await expect(sent).toContainText('Shipping the notes now')
  await expect(page.locator('#message')).toHaveValue('')
  await page.locator('#message').fill('and a second one')
  await page.keyboard.press('Enter')
  await expect(sent).toHaveCount(2)
  await shot(page, 'space-sending')
  // Other chats open while the posts wait, and the messages are still there on return.
  await page.locator('#chats').getByText('Summarize the Q1 board deck').click()
  await expect(page.locator('#title')).toHaveText('Summarize the Q1 board deck')
  await page.goBack()
  await expect(sent).toHaveCount(2)
  release()
  await expect(sent).toHaveCount(0)
  // Both arrived, in the order they were written.
  const texts = await thread(page).locator('.msg-body').allTextContents()
  const first = texts.findIndex(t => t.includes('Shipping the notes now')), second = texts.findIndex(t => t.includes('and a second one'))
  expect(first).toBeGreaterThanOrEqual(0)
  expect(second).toBeGreaterThan(first)
})

test('a private message the server refused stays in the chat with Retry', async ({ page, open, serverUrl }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  await fetch(`${serverUrl}/__mock/fail`, { method: 'POST', body: JSON.stringify({ op: 'conversation_send', error: 'The server is busy.' }) })
  await page.locator('#message').fill('Add a thank-you line')
  await page.keyboard.press('Enter')
  await expect(thread(page)).toContainText('Not confirmed')
  await expect(page.locator('#notice')).toContainText('The server is busy.')
  await page.locator('#notice').getByRole('button', { name: 'Retry' }).click()
  await expect(thread(page)).toContainText('Done. Here is a short answer to “Add a thank-you line”.')
  await expect(thread(page)).not.toContainText('Not confirmed')
})

test('without @agent, the agent answers a question for it and stays out of people talking', async ({ page, open }) => {
  await open('/?space=launch-7f3a21')
  const agentRows = thread(page).locator('.msg-name', { hasText: 'Agent' })
  await expect(agentRows).not.toHaveCount(0) // count once the space's messages have loaded
  const before = await agentRows.count()
  await page.locator('#message').fill('Thanks @maya, that works')
  await page.keyboard.press('Enter')
  await page.locator('#message').fill('Has anyone checked the pricing page yet?')
  await page.keyboard.press('Enter')
  // The reply looks like any other, and the robot marks both messages as read, including the one it stayed quiet about.
  await expect(thread(page)).toContainText('Done. Here is a short answer to “Has anyone checked the pricing page yet?”')
  await expect(agentRows).toHaveCount(before + 1)
  await expect(thread(page).locator('.seen-by-agent', { hasText: 'Thanks @maya, that works' }).locator('.seen')).toHaveCount(1)
  await expect(thread(page).locator('.seen-by-agent', { hasText: 'Has anyone checked the pricing page yet?' }).locator('.seen')).toHaveCount(1)
  await expect(thread(page)).not.toContainText('Starting…')
  await shot(page, 'space-proactive')
})

// Puts image files on the chat the way a paste into the box or a drop on the page does.
const handOver = (page, type, selector, files) => page.evaluate(({ type, selector, files }) => {
  const transfer = new DataTransfer()
  for (const { name, base64 } of files) transfer.items.add(new File([Uint8Array.from(atob(base64), c => c.charCodeAt(0))], name, { type: 'image/png' }))
  const target = document.querySelector(selector)
  if (type === 'paste') target.dispatchEvent(new ClipboardEvent('paste', { clipboardData: transfer, bubbles: true, cancelable: true }))
  else for (const step of ['dragenter', 'dragover', 'drop']) target.dispatchEvent(new DragEvent(step, { dataTransfer: transfer, bubbles: true, cancelable: true }))
}, { type, selector, files })

test('images attach from the picker, a paste or a drop, and show in the sent message', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  // A full-page screenshot is a real, large PNG: the client shrinks it under the host's 256 KB limit.
  const screen = await page.screenshot({ fullPage: true })
  await page.locator('#picker').setInputFiles({ name: 'screen.png', mimeType: 'image/png', buffer: screen })
  const thumbs = page.locator('#attached .thumb')
  await expect(thumbs).toHaveCount(1)
  const small = (await page.locator('#ink').screenshot()).toString('base64')
  await handOver(page, 'paste', '#message', [{ name: 'pasted.png', base64: small }])
  await handOver(page, 'drop', '#thread', [{ name: 'a.png', base64: small }, { name: 'b.png', base64: small }])
  await expect(thumbs).toHaveCount(4)
  // A fifth is refused with a reason, and nothing else changes.
  await handOver(page, 'paste', '#message', [{ name: 'fifth.png', base64: small }])
  await expect(page.locator('#notice')).toContainText('Attach up to 4 images.')
  await thumbs.nth(3).hover()
  await thumbs.nth(3).getByRole('button', { name: 'Remove image' }).click()
  await thumbs.nth(2).getByRole('button', { name: 'Remove image' }).click()
  await expect(thumbs).toHaveCount(2)
  await expect(page.locator('#notice')).toBeEmpty()
  await page.locator('#message').fill('What does this screen show?')
  await shot(page, 'images-composer')
  await page.keyboard.press('Enter')
  await expect(thumbs).toHaveCount(0)
  const sent = thread(page).locator('.msg').filter({ hasText: 'What does this screen show?' }).locator('.msg-image img')
  await expect(sent).toHaveCount(2)
  await expect(thread(page)).toContainText('I can see all 2 images you attached.')
  await expect(sent.first()).toHaveAttribute('src', /^\/images\/chat\/01900000-0000-7000-8000-000000000001\/[0-9a-f]{64}$/)
  expect(await sent.evaluateAll(images => images.every(i => i.complete && i.naturalWidth > 0))).toBe(true)
  await shot(page, 'images-sent')
  await sent.first().click()
  await expect(page.locator('#dialog img')).toBeVisible()
  await shot(page, 'images-viewer')
  await page.keyboard.press('Escape')
  await expect(page.locator('#dialog')).not.toBeVisible()
})

test('a message can be only an image', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  await expect(page.locator('#send')).toBeDisabled()
  await page.locator('#picker').setInputFiles({ name: 'screen.png', mimeType: 'image/png', buffer: await page.screenshot() })
  await expect(page.locator('#send')).toBeEnabled()
  await page.locator('#message').press('Enter')
  const sent = thread(page).locator('.msg').filter({ has: page.locator('.msg-image') })
  await expect(sent.locator('.msg-image img')).toHaveCount(1)
  await expect(sent.locator('.msg-text')).toHaveCount(0)
  await expect(thread(page)).toContainText('I can see the image you attached.')
  await expect(page.locator('#chats .row.on .detail')).toContainText('I can see the image')
  await shot(page, 'images-only')
})

test('an image goes with an @agent mention in a space @touch', async ({ page, open }) => {
  await open('/?space=launch-7f3a21', 'maya')
  const screen = await page.screenshot()
  await page.locator('#picker').setInputFiles({ name: 'screen.png', mimeType: 'image/png', buffer: screen })
  await expect(page.locator('#attached .thumb')).toHaveCount(1)
  await page.locator('#message').fill('@agent what is wrong in this screenshot?')
  await shot(page, `images-space-composer-${test.info().project.name}`)
  await page.locator('#send').click()
  await expect(thread(page)).toContainText('I can see the image you attached.')
  await expect(thread(page).locator('.msg-image img')).toHaveAttribute('src', /^\/images\/space\/launch-7f3a21\/[0-9a-f]{64}$/)
  await shot(page, `images-space-${test.info().project.name}`)
})

test('the owner picks a model for each role', async ({ page, open }) => {
  await open('/')
  await page.click('#model')
  const dialog = page.locator('#dialog')
  await expect(dialog.locator('.role')).toHaveText(['Chat', 'Decision', 'Hand'].map(label => new RegExp(`^${label}`)))
  await expect(dialog.getByLabel('Decision')).toHaveValue('claude-haiku-5-5')
  await dialog.getByLabel('Chat').selectOption('claude-opus-5-5')
  await expect(dialog.getByLabel('Chat')).toBeEnabled()
  await expect(page.locator('#model')).toContainText('claude-opus-5-5')
  await shot(page, 'model-roles')
  await page.reload()
  await page.click('#model')
  await expect(dialog.getByLabel('Chat')).toHaveValue('claude-opus-5-5')
  await expect(dialog.getByLabel('Hand')).toHaveValue('claude-sonnet-4-5')
})

test('the owner connects OpenAI with an API key and picks a GPT model', async ({ page, open }) => {
  await open('/', 'owner', () => control.edit(state => { state.hostedPlan = true }))
  await page.click('#model')
  const dialog = page.locator('#dialog'), openai = dialog.locator('.plan-provider')
  await expect(openai.locator('.plan-state')).toContainText('OpenAI')
  await expect(openai.locator('.plan-state')).toContainText('Not connected')
  await expect(dialog.getByLabel('Chat').locator('option')).not.toContainText(['gpt-6.2-astra'])
  await shot(page, 'openai-connect')
  const key = openai.getByLabel('OpenAI API key')
  await expect(key).toHaveAttribute('type', 'password')
  await key.fill('sk-wrong-key-0123456789abcdef')
  await openai.getByRole('button', { name: 'Connect' }).click()
  await expect(openai.locator('.status.error')).toHaveText('OpenAI did not accept this key.')
  await expect(key).toHaveValue('')
  await shot(page, 'openai-refused')
  await key.fill(OPENAI_KEY)
  await openai.getByRole('button', { name: 'Connect' }).click()
  await expect(openai.locator('.plan-state')).toContainText('Connected')
  await expect(openai.getByLabel('OpenAI API key')).toHaveCount(0)
  await expect(dialog).not.toContainText(OPENAI_KEY)
  await dialog.getByLabel('Chat').selectOption('gpt-6.2-astra')
  await expect(page.locator('#model')).toContainText('gpt-6.2-astra')
  await shot(page, 'openai-connected')
  await openai.getByRole('button', { name: 'Disconnect' }).click()
  await shot(page, 'openai-disconnect')
  await openai.getByRole('button', { name: 'Disconnect' }).click()
  await expect(openai.locator('.plan-state')).toContainText('Not connected')
  await expect(dialog.getByLabel('Chat')).toHaveValue('gpt-6.2-astra')
  await expect(dialog.getByLabel('Chat').locator('option:checked')).toBeDisabled()
  await page.keyboard.press('Escape')
  await page.locator('#message').fill('Keep this draft private')
  await expect(page.locator('#send')).toBeDisabled()
})

test('ChatGPT device sign-in enables GPT chat with Claude signed out', async ({ page, open }) => {
  await open('/', 'owner', () => control.edit(state => { state.hostedPlan = false; state.relay = true }))
  await page.click('#model')
  const dialog = page.locator('#dialog'), openai = dialog.locator('.plan-provider')
  await openai.getByRole('button', { name: 'Connect ChatGPT' }).click()
  await expect(openai.getByRole('link')).toHaveAttribute('href', 'https://auth.openai.com/codex/device')
  await expect(openai.locator('code')).toHaveText('TEST-ONLY')
  await shot(page, 'openai-device')
  control.edit(state => { state.openai = true })
  await dialog.getByLabel('Chat').selectOption('gpt-6.3-astra')
  await expect(dialog.getByLabel('Decision').locator('option[value^="gpt-"]')).toHaveCount(0)
  await expect(dialog.getByLabel('Hand').locator('option[value^="gpt-"]')).toHaveCount(0)
  await expect(page.locator('#model')).toContainText('gpt-6.3-astra')
  await page.reload()
  await expect(page.locator('#model')).toContainText('gpt-6.3-astra')
  await page.locator('#message').fill('Name the connected model')
  await page.keyboard.press('Enter')
  await expect(thread(page)).toContainText('Done. Here is a short answer')
  await expect(page.locator('#model')).toContainText('gpt-6.3-astra')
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
  await expect(dialog.getByPlaceholder('odyslam')).toBeFocused()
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

test('hovering a private thread shows an archive button at its top right', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  const row = page.locator('#chats .row').filter({ hasText: 'Draft a reply to the vendor' })
  const archive = row.locator('.row-archive')
  await expect(archive).toHaveCSS('opacity', '0')
  await row.hover()
  await expect(archive).toHaveCSS('opacity', '1')
  const box = await row.boundingBox(), at = await archive.boundingBox()
  expect(at.x + at.width).toBeGreaterThan(box.x + box.width - 12)
  expect(at.y).toBeLessThan(box.y + 12)
  await shot(page, 'row-archive')
  await archive.click()
  await expect(page.locator('#chats')).not.toContainText('Draft a reply to the vendor')
  await expect(page.locator('#notice')).toContainText('This thread is archived.')
  await expect(page.locator('#chats .row').filter({ has: page.locator('.name', { hasText: /^Launch$/ }) }).locator('.row-archive')).toHaveCount(0)
})

test('archiving moves a chat under Archived and back, without asking', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  const sidebar = page.locator('#chats'), menu = page.locator('#chat-menu')
  await expect(sidebar).not.toContainText('Plan the team offsite')
  await page.click('#more')
  await expect(menu.getByRole('menuitem')).toHaveText(['Archive', 'Delete'])
  await shot(page, 'chat-menu')
  await menu.getByRole('menuitem', { name: 'Archive' }).click()
  await expect(page.locator('#dialog')).not.toBeVisible()
  await expect(page.locator('#notice')).toContainText('This thread is archived.')
  await expect(page.locator('#send')).toBeDisabled()
  await expect(sidebar).not.toContainText('Draft a reply to the vendor')
  await page.goto(page.url().replace(/\?thread=[^#]*/, '?view=threads'))
  const archived = page.locator('.list-head + .thread-cards')
  await expect(page.locator('.archived-toggle')).toHaveAttribute('aria-expanded', 'false')
  await expect(archived).toBeHidden()
  await page.locator('.archived-toggle').click()
  await expect(page.locator('.list-head')).toContainText('Archived')
  await expect(archived.locator('.name')).toHaveText(['Draft a reply to the vendor about the March invoice', 'Plan the team offsite'])
  await shot(page, 'archived-chats')
  await archived.getByText('Plan the team offsite').click()
  await page.locator('#notice').getByRole('button', { name: 'Unarchive' }).click()
  await expect(page.locator('#notice')).not.toContainText('archived')
  await expect(sidebar).toContainText('Plan the team offsite')
})

test('the Archived list opens and closes from its heading and keeps the choice in this browser', async ({ page, open }) => {
  await open('/?view=threads')
  const toggle = page.locator('.archived-toggle'), list = page.locator('.list-head + .thread-cards')
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
  await expect(toggle).toContainText('Archived')
  await expect(list).toBeHidden()
  await shot(page, 'archived-collapsed')
  await toggle.click()
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')
  await expect(list).toBeVisible()
  await expect(list.locator('.name')).toContainText(['Plan the team offsite'])
  await shot(page, 'archived-expanded')
  await page.reload()
  await expect(page.locator('.archived-toggle')).toHaveAttribute('aria-expanded', 'true')
  await expect(list).toBeVisible()
  await page.locator('.archived-toggle').focus()
  await page.keyboard.press('Enter')
  await expect(page.locator('.archived-toggle')).toHaveAttribute('aria-expanded', 'false')
  await expect(list).toBeHidden()
  await page.reload()
  await expect(page.locator('.archived-toggle')).toHaveAttribute('aria-expanded', 'false')
  await expect(list).toBeHidden()
})

test('deleting a chat asks first and then removes it', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000002')
  const dialog = page.locator('#dialog')
  await page.click('#more')
  await page.getByRole('menuitem', { name: 'Delete' }).click()
  await expect(dialog.locator('h2')).toHaveText('Delete thread?')
  await expect(dialog.locator('p')).toHaveText('“Which launch date should we pick?” will be deleted for good.')
  await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused()
  await shot(page, 'delete-chat')
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(page.locator('#chats')).toContainText('Which launch date should we pick?')
  await page.click('#more')
  await page.getByRole('menuitem', { name: 'Delete' }).click()
  await dialog.getByRole('button', { name: 'Delete' }).click()
  await expect(page).toHaveURL(/\?view=threads/)
  await expect(page.locator('#chats')).not.toContainText('Which launch date should we pick?')
  await expect(thread(page)).not.toContainText('Which launch date should we pick?')
})

test('a space owner archives and deletes a space; other members get only its settings', async ({ page, open }) => {
  await open('/?space=launch-7f3a21', 'maya')
  await expect(page.locator('#title')).toHaveText('Launch')
  await page.click('#more')
  await expect(page.getByRole('menuitem')).toHaveText(['Space settings'])
  await page.getByRole('menuitem', { name: 'Space settings' }).click()
  await expect(page.locator('#dialog h2')).toHaveText('Launch')
  await page.keyboard.press('Escape')
  await open('/?space=board-2c9e04')
  await page.click('#more')
  await expect(page.getByRole('menuitem')).toHaveText(['Space settings', 'Archive', 'Delete'])
  await shot(page, 'space-menu')
  await page.getByRole('menuitem', { name: 'Archive' }).click()
  await expect(page.locator('#notice')).toContainText('This space is archived.')
  await expect(page.locator('#chats')).not.toContainText('Board prep')
  await page.goto(page.url().replace(/\?space=[^#]*/, '?view=spaces'))
  await page.locator('.archived-toggle').click()
  await expect(page.locator('.list-head + .thread-cards .name')).toHaveText(['Board prep', 'Hiring 2025'])
  await page.getByText('Hiring 2025').click()
  await page.click('#more')
  await expect(page.getByRole('menuitem')).toHaveText(['Space settings', 'Unarchive', 'Delete'])
  await page.getByRole('menuitem', { name: 'Delete' }).click()
  const dialog = page.locator('#dialog')
  await expect(dialog.locator('p')).toHaveText('“Hiring 2025” will be deleted for everyone.')
  await shot(page, 'delete-space')
  await dialog.getByRole('button', { name: 'Delete' }).click()
  await expect(page).toHaveURL(/\?view=spaces/)
  await expect(page.locator('.thread-cards .name')).toHaveText(['Launch', 'Board prep'])
})

test('a link to a chat that is not yours says it is unavailable', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001', 'maya')
  await expect(thread(page)).toContainText('This thread is not available')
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
  control.fail({ op: 'workflows', status: 409, error: 'The server refused this operation.' })
  await page.click('#view-workflows')
  await expect(page.locator('#workflows [role=alert]')).toHaveText('The server refused this operation.')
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

test('an explicitly configured chat review and connection sample save into memory', async ({ page, open }) => {
  await open('/')
  await page.click('#view-memories')
  const body = page.locator('#memories .wf-body'), chat = body.locator('[data-suggestion="1-1"]'), sample = body.locator('[data-suggestion=connection]')
  await expect(chat).toContainText('Short vendor replies')
  await expect(chat).toContainText('Your thread: “Make it shorter”')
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

test('sharing a suggestion uses the reviewed fields for that audience without attaching private evidence @touch', async ({ page, open }, info) => {
  await open('/', 'owner', () => control.edit(s => {
    s.sources.handbook.title = 'Private planning'
    s.candidates['c-handbook-1'].excerpt = 'Private price 130'
  }))
  await page.click('#view-memories')
  const card = page.locator('[data-suggestion=c-handbook-1]')
  await card.getByLabel('Visible to').selectOption('organization')
  await expect(card.getByLabel('Details')).toHaveValue('')
  await expect(card.getByLabel('Evidence')).toHaveValue('Reviewed an imported suggestion.')
  await card.getByLabel('Summary').fill('Check pricing.')
  await card.getByLabel('Details').fill('Check prices before launch.')
  await card.getByLabel('Evidence').fill('Launch checklist')
  await card.getByLabel('What could be wrong').fill('Revisit next quarter.')
  await card.getByLabel('Visible to').selectOption('personal')
  await expect(card).toContainText('Private price 130')
  await card.getByLabel('Visible to').selectOption('organization')
  await expect(card.getByLabel('Details')).toHaveValue('Check prices before launch.')
  await card.scrollIntoViewIfNeeded()
  await shot(page, 'shared-review-' + info.project.name)
  const change = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'change')
  await card.getByText('Save', { exact: true }).click()
  expect((await change).postDataJSON().command).toEqual({
    id: 'c-handbook-1', op: 'accept_shared_learning', audience: 'organization', title: 'Review procedure',
    summary: 'Check pricing.', document: 'Check prices before launch.', evidence: 'Launch checklist', uncertainty: 'Revisit next quarter.'
  })
  await expect(card).toHaveCount(0)
})

test('memory edits and Forget never move to another revision on refresh @touch', async ({ page, open }, info) => {
  await open('/')
  await page.click('#view-memories')
  const tone = page.locator('[data-memory="personal:tone"]'), policy = page.locator('[data-memory="organization:travel"]')
  await tone.getByText('Edit', { exact: true }).click()
  await tone.getByLabel('Details').fill('My change')
  await policy.getByText('Forget', { exact: true }).click()
  await expect(policy.getByText('Keep')).toBeVisible()
  control.edit(s => {
    Object.assign(s.memories['personal:owner'][0], { revision: 2, document: 'Use three short paragraphs.' })
    Object.assign(s.memories['organization:'].find(n => n.id === 'travel'), { revision: 2, title: 'Revised travel policy' })
  })
  await page.click('#memories .wf-refresh')
  await expect(policy).toContainText('Revised travel policy')
  await expect(policy.getByText('Keep')).toHaveCount(0)
  await expect(tone.getByText('Save changes')).toHaveCount(0)
  await expect(tone.getByLabel('Details')).toHaveValue('My change')
  await tone.getByText('Review current memory').click()
  await expect(tone).toContainText('Use three short paragraphs.')
  await tone.scrollIntoViewIfNeeded()
  await shot(page, 'memory-compare-' + info.project.name)
  const write = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'memory_write')
  await tone.getByText('Replace revision 2').click()
  expect((await write).postDataJSON()).toMatchObject({ id: 'tone', audience: 'personal', expected: 2, document: 'My change' })
  await expect(tone.getByText('Show details')).toBeVisible()
})

test('reading a newer memory cannot mix its details with the old index', async ({ page, open }) => {
  await open('/')
  await page.click('#view-memories')
  const card = page.locator('[data-memory="personal:tone"]')
  await expect(card).toContainText('Reply tone')
  control.edit(s => Object.assign(s.memories['personal:owner'][0], { revision: 2, document: 'New details' }))
  await card.getByText('Show details').click()
  await expect(card.getByRole('alert')).toContainText('Refresh Memories')
  await expect(card).not.toContainText('New details')
  await card.getByText('Edit', { exact: true }).click()
  await expect(card.locator('textarea')).toHaveCount(0)
})

test('Thread corrections compare the actual target again after a conflicting save', async ({ page, open }) => {
  await open('/', 'owner', () => control.edit(s => {
    s.reviews[reviewChat].pending[0].draft.correction = {
      target: { id: 'tone', revision: 1, space: { visibility: 'personal' }, kind: 'preference' }, conflict: 'Shorten replies.'
    }
  }))
  await page.click('#view-memories')
  const card = page.locator('[data-suggestion="1-1"]')
  const targets = []
  page.on('request', r => {
    const body = r.method() === 'POST' && r.postDataJSON()
    if (body.op === 'memory_review' && body.command.op === 'edit') targets.push(body.command.copy.target)
  })
  await card.getByText('Review current memory').click()
  await expect(card).toContainText('No exclamation marks')
  control.edit(s => Object.assign(s.memories['personal:owner'][0], { revision: 2, document: 'Give the reason first.' }))
  await card.getByText('Replace revision 1').click()
  await expect(card).toContainText('Your proposal is still private')
  await expect(card.getByText('Replace revision 2')).toHaveCount(0)
  await card.getByText('Review current memory').click()
  await expect(card).toContainText('Give the reason first.')
  expect(targets).toEqual([{ id: 'tone', revision: 1 }])
  await card.getByText('Replace revision 2').click()
  await expect(card).toHaveCount(0)
  await expect(page.locator('[data-memory="personal:tone"]')).toContainText('Short vendor replies')
  expect(targets.at(-1)).toEqual({ id: 'tone', revision: 2 })
})

test('a changed starter offer and connection sample replace the previous copy', async ({ page, open }) => {
  await open('/')
  await page.click('#view-memories')
  const offer = page.locator('[data-upgrade=prepare-followup]'), sample = page.locator('[data-suggestion=connection]')
  await offer.getByText('Read', { exact: true }).click()
  await expect(offer).toContainText('independent readback')
  await sample.getByText('Edit', { exact: true }).click()
  await sample.getByLabel('Title').fill('My previous sample')
  control.edit(s => {
    const current = s.guidance['prepare-followup']
    current.approval.digest = 'b'.repeat(64)
    Object.assign(current.proposed, { title: 'Revised procedure', document: 'Check new evidence.' })
    s.learning.revision++
    s.learning.review.proposal.observation.title = 'Different sample'
  })
  await page.click('#memories .wf-refresh')
  await expect(sample).toContainText('Different sample')
  await expect(offer).toContainText('Revised procedure')
  await offer.getByText('Read', { exact: true }).click()
  await expect(offer).toContainText('Check new evidence.')
  const approve = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'guidance_approve')
  await offer.getByText('Save', { exact: true }).click()
  expect((await approve).postDataJSON().approval.digest).toBe('b'.repeat(64))
  await expect(offer).toHaveCount(0)
})

test('expired access clears open and hidden review pages, drafts and work', async ({ page, open }) => {
  await open('/?thread=' + reviewChat)
  await page.click('#view-activity')
  await expect(page.locator('#activity')).toContainText('Wait for the board review')
  await page.click('#view-workflows')
  await expect(page.locator('#workflows .wf-card')).toHaveCount(5)
  await page.click('#view-memories')
  await expect(page.locator('#memories')).toContainText('Reply tone')
  await page.click('.mem-write')
  await page.locator('.mem-new').getByLabel('Title').fill('Private draft')
  control.fail({ op: 'memory_search', status: 401 })
  await page.click('#memories .wf-refresh')
  await expect(page.locator('#notice')).toContainText('Access expired')
  await expect(page.locator('#memories, #activity, #workflows, #overview').locator('.wf-card, .act-row, input, textarea')).toHaveCount(0)
  await expect(page.locator('#memories')).toBeHidden()
  await expect(page.locator('body')).not.toContainText('Wait for the board review')
  await page.click('#view-memories')
  await expect(page.locator('#memories')).toBeHidden()
  expect(await page.evaluate(() => sessionStorage.getItem('remorse-page'))).toBeNull()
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

test('a space suggestion saves to the space\'s notes for contributors and viewers', async ({ page, open }) => {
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
  await open('/', 'sam')
  await page.click('#view-memories')
  await saved.getByRole('button', { name: 'Show details' }).click()
  await expect(saved.locator('.mem-document')).toContainText('Press embargoes lift at 9am Pacific.')
  await expect(saved.getByRole('button', { name: /Edit|Forget/ })).toHaveCount(0)
  await expect(card).toHaveCount(0)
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
  await expect(view.locator('.act-pill')).toHaveText(['Not started', 'Waiting for an answer', 'Result ready', 'Not started', 'Done', 'Waiting for an answer', 'Result ready', 'Done', 'Cancelled'])
  await expect(view.locator('.act-stat .n')).toHaveText(['2', '0', '9'])
  await expect(view.locator('.act-bar')).toHaveCount(14)
  await shot(page, 'activity')
  await view.locator('.act-chip', { hasText: 'Launch' }).click()
  await expect(view.locator('.act-stat .n')).toHaveText(['1', '0', '4'])
  await view.getByText('Draft the support macros').click()
  await expect(view.locator('.act-stats')).toHaveCount(0)
  await expect(view.locator('.act-title')).toHaveText('Draft the support macros')
})

test('action, reply and event waits need no member answer', async ({ page, open }) => {
  await open('/', 'owner', () => control.edit(s => {
    const jobs = s.spaceTasks['launch-7f3a21'].filter(t => !t.archived)
    jobs[0].state = { status: 'waiting_for_event', event: 'release', source: 'tracker' }
    jobs[1].state = { status: 'waiting_for_action', wait: { action: 'draft', action_revision: 2, payload_digest: 'd'.repeat(64) } }
    jobs[2].state = { status: 'waiting_for_reply', summary: 'Awaiting confirmation', wait: { action: 'draft', expires_at_ms: Date.now() + 60000 } }
  }))
  await page.click('#view-activity')
  const view = page.locator('#activity')
  await view.locator('.act-chip', { hasText: 'Launch' }).click()
  await expect(view.locator('.act-stat .n').first()).toHaveText('0')
  for (const label of ['Waiting for an event', 'Waiting for action verification', 'Waiting for a reply'])
    await expect(view.getByText(label, { exact: true })).toBeVisible()
})

test('a task archives from Activity, leaves the counts and unarchives from Archived', async ({ page, open }) => {
  await open('/')
  await page.click('#view-activity')
  const view = page.locator('#activity'), privately = view.locator('.act-place').first()
  await expect(privately.locator('.act-place-head .count')).toHaveText('5')
  await expect(privately.locator('.act-archived-toggle')).toHaveAttribute('aria-expanded', 'false')
  await privately.locator('.act-archived-toggle').click()
  await expect(privately.locator('.act-group', { hasText: 'Archived' }).locator('.name')).toHaveText(['Compare offsite hotels'])
  await view.getByText('Collect vendor contacts').click()
  await view.locator('.act-detail').getByRole('button', { name: 'Archive “Collect vendor contacts”' }).click()
  await expect(view.locator('.act-detail .act-line .hint')).toHaveText(/^Archived/)
  await shot(page, 'activity-task-archived')
  await expect(privately.locator('.act-place-head .count')).toHaveText('4')
  await expect(privately.locator('.act-group', { hasText: 'Archived' }).locator('.name')).toHaveText(['Collect vendor contacts', 'Compare offsite hotels'])
  await view.locator('.act-detail').getByRole('button', { name: 'Close details' }).click()
  await expect(view.locator('.act-stat .n')).toHaveText(['2', '0', '8'])
  await shot(page, 'activity-archived')
  await privately.getByText('Compare offsite hotels').click()
  await view.locator('.act-detail').getByRole('button', { name: 'Unarchive “Compare offsite hotels”' }).click()
  await expect(privately.locator('.act-place-head .count')).toHaveText('5')
  await expect(privately.locator('.act-group', { hasText: 'Archived' }).locator('.name')).toHaveText(['Collect vendor contacts'])
})

test('the Archived group on Activity opens from its heading and stays open after reload', async ({ page, open }) => {
  await open('/')
  await page.click('#view-activity')
  const privately = page.locator('#activity .act-place').first(), toggle = privately.locator('.act-archived-toggle'), names = privately.locator('.act-archived .name')
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
  await expect(names).toHaveCount(0)
  await toggle.click()
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')
  await expect(names).toHaveText(['Compare offsite hotels'])
  await shot(page, 'activity-archived-open')
  await page.reload()
  await page.click('#view-activity')
  await expect(privately.locator('.act-archived-toggle')).toHaveAttribute('aria-expanded', 'true')
  await expect(names).toHaveText(['Compare offsite hotels'])
  await privately.locator('.act-archived-toggle').click()
  await expect(names).toHaveCount(0)
})

test('a space task archives from the panel row and unarchives from its Archived group', async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open('/?space=launch-7f3a21')
  const panel = page.locator('#details'), venue = panel.locator('.details-row', { hasText: 'Book the launch venue' })
  await venue.hover()
  await shot(page, 'details-archive')
  await venue.getByRole('button', { name: 'Archive “Book the launch venue”' }).click()
  await expect(panel.locator('.details-group-head')).toHaveText([/^Waiting\s*1$/, /^Done\s*1$/, /^Cancelled\s*1$/, /^Archived\s*1$/])
  await panel.locator('.details-group-head', { hasText: 'Archived' }).click()
  await panel.getByRole('button', { name: 'Unarchive “Book the launch venue”' }).click()
  await expect(panel.locator('.details-group-head')).toHaveText([/^Waiting\s*1$/, /^Done\s*2$/, /^Cancelled\s*1$/])
})

test('a chat shows new background work without opening Activity or pressing Start', async ({ page, open }) => {
  const session = '01900000-0000-7000-8000-000000000001'
  await page.setViewportSize({ width: 1440, height: 900 })
  await open('/?thread=' + session, 'owner', () => control.edit(state => { state.tasks.owner.find(t => t.id === 'faq').origin = session }))
  const panel = page.locator('#details')
  await expect(panel.locator('.act-start')).toHaveCount(1)
  await page.locator('#message').fill('Prepare the launch notes and review the budget')
  await page.keyboard.press('Enter')
  await expect(thread(page)).toContainText('Thinking…')
  control.edit(state => {
    const saved = state.tasks.owner.find(t => t.id === 'faq')
    for (const title of ['Launch notes', 'Budget review']) {
      state.tasks.owner.push({ ...saved, id: title, session: title, origin: session, details: { ...saved.details, title },
        state: { status: 'running', cause: { kind: 'start', started_by: 'owner' } } })
    }
  })
  const running = panel.locator('.details-group', { hasText: 'Running' })
  await expect(running.getByText('Launch notes')).toBeVisible()
  await expect(running.getByText('Budget review')).toBeVisible()
  await expect(running.locator('.detail')).toHaveText(['Queued', 'Queued'])
  control.edit(state => {
    for (const task of state.tasks.owner.filter(t => t.origin === session && t.state.status === 'running'))
      task.attempt = { revision: task.revision, state: { status: 'reserved', started_at_ms: Date.now() } }
  })
  await expect(running.locator('.detail')).toHaveText(['Running', 'Running'], { timeout: 6000 })
  await expect(running.locator('.act-start')).toHaveCount(0)
  await expect(panel.getByRole('button', { name: 'Start “Write the launch FAQ”' })).toHaveCount(1)
  await shot(page, 'chat-started-threads')
})

test('the owner starts a recorded task from the panel row and from Activity', async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open('/?thread=01900000-0000-7000-8000-000000000001', 'owner', () => control.edit(state => { state.tasks.owner.find(t => t.id === 'faq').origin = '01900000-0000-7000-8000-000000000001' }))
  const panel = page.locator('#details'), faq = panel.locator('.details-row', { hasText: 'Write the launch FAQ' })
  await expect(panel.locator('.act-start')).toHaveCount(1)
  await faq.hover()
  await shot(page, 'details-start')
  await faq.getByRole('button', { name: 'Start “Write the launch FAQ”' }).click()
  await expect(panel.locator('.details-group', { hasText: 'Running' }).locator('.name')).toHaveText(['Write the launch FAQ'])
  await expect(panel.locator('.act-start')).toHaveCount(0)
})

test('Activity starts a recorded task from its details', async ({ page, open }) => {
  await open('/')
  await page.click('#view-activity')
  const view = page.locator('#activity')
  await view.getByText('Write the launch FAQ').click()
  await shot(page, 'activity-start')
  await view.locator('.act-detail').getByRole('button', { name: 'Start “Write the launch FAQ”' }).click()
  await expect(view.locator('.act-detail .act-pill')).toHaveText('Queued')
  await expect(view.locator('.act-detail .act-start')).toHaveCount(0)
})

const recordedVenue = () => control.edit(state => { state.spaceTasks['launch-7f3a21'].find(t => t.id === 'venue').state = { status: 'recorded' } })

test('a space contributor starts a space task from the panel', async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open('/?space=launch-7f3a21', 'maya', recordedVenue)
  const panel = page.locator('#details'), venue = panel.locator('.details-row', { hasText: 'Book the launch venue' })
  await venue.hover()
  await shot(page, 'details-space-start')
  await venue.getByRole('button', { name: 'Start “Book the launch venue”' }).click()
  await expect(panel.locator('.details-group', { hasText: 'Running' }).locator('.name')).toHaveText(['Book the launch venue'])
})

test('a space viewer gets no archive or Start control', async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open('/?space=launch-7f3a21', 'sam', recordedVenue)
  await expect(page.locator('#details .details-item', { hasText: 'Not started' })).toBeVisible()
  await expect(page.locator('#details .act-archive')).toHaveCount(0)
  await expect(page.locator('#details .act-start')).toHaveCount(0)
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
  // Mentions are coloured, and the one naming the reader stands out.
  await expect(thread(page).locator('.at:not(.me)').first()).toHaveText('@Ada Chen')
  await expect(thread(page).locator('.at.me')).toHaveText(['@owner'])
  await page.locator('#message').pressSequentially('@ad')
  await expect(page.locator('#mentions .mention .name')).toHaveText(['Ada Chen'])
  await page.keyboard.press('Enter')
  await expect(page.locator('#message')).toHaveValue('@maya ')
  await page.click('#view-team')
  await expect(page.locator('#dialog .person .name').nth(1)).toHaveText('Ada Chen')
})

test('a member connects and disconnects their own GitHub account in Settings', async ({ page, open }) => {
  const dialog = page.locator('#dialog'), row = dialog.locator('.github-setting')
  await open('/', 'maya')
  await page.click('#me')
  await expect(row).toContainText('@mayachen')
  await shot(page, 'settings-github-connected')
  await row.getByRole('button', { name: 'Disconnect' }).click()
  await expect(row.getByRole('button', { name: 'Connect' })).toBeVisible()
  await expect(row).not.toContainText('@mayachen')
  await shot(page, 'settings-github')
  await page.reload()
  await page.click('#me')
  await expect(row.getByRole('button', { name: 'Connect' })).toBeVisible()
})

test('each member chooses which side their own messages sit on', async ({ page, open }) => {
  const own = thread(page).locator('.msg.own'), dialog = page.locator('#dialog')
  const side = name => dialog.getByRole('group', { name: 'Your messages' }).getByRole('button', { name })
  // Left is the default: your own messages sit with everyone else's.
  await open('/?thread=01900000-0000-7000-8000-000000000001')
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
  await expect(page.locator('#chats')).toContainText('No threads yet')
  await expect(thread(page)).toContainText('What can I help with?')
  await shot(page, 'empty')
  await page.click('#view-memories')
  await expect(page.locator('#memories .wf-count')).toHaveText('2 saved')
  await expect(page.locator('#memories')).not.toContainText('Suggested')
  await expect(page.locator('#memories .mem-saved h3')).toHaveText(['Release checklist', 'Travel policy'])
  await page.click('#view-activity')
  await expect(page.locator('#activity .act-pill')).toHaveCount(0)
})

test('an expired token and a refused load show their errors', async ({ page, serverUrl, open: _ }) => {
  control.fail({ op: 'sessions', status: 409, error: 'The server refused this operation.' })
  await page.goto(`${serverUrl}/#token=owner`)
  await expect(page.locator('#notice')).toContainText('The server refused this operation.')
  await page.getByRole('button', { name: 'Reload' }).click()
  await expect(page.locator('#notice')).toBeEmpty()
  await page.goto('about:blank')
  await page.goto(`${serverUrl}/#token=expired`)
  await expect(page.locator('#notice')).toContainText('Access expired. Open a fresh private sign-in link.')
  await shot(page, 'expired')
})

test('messages and replies render Markdown, and a plain message stays plain @touch', async ({ page, open, context }) => {
  await open('/?space=launch-7f3a21')
  const plain = thread(page).locator('.msg', { hasText: 'Morning @maya' }).locator('.msg-text')
  await expect(plain.locator('> *')).toHaveCount(1)
  await expect(plain.locator('p strong, p em, p code')).toHaveCount(0)
  await page.locator('#message').fill('@agent put the rollout in a **table**, keep it `short` <b>now</b>')
  await page.locator('#send').click()
  const said = thread(page).locator('.msg-text').last()
  await expect(said.locator('strong')).toHaveText('table')
  await expect(said.locator('code')).toHaveText('short')
  await expect(said.locator('.at')).toHaveText('@agent')
  await expect(said).toContainText('<b>now</b>')
  await expect(said.locator('b')).toHaveCount(0)
  const reply = thread(page).locator('.reply').last()
  await expect(reply.locator('h2')).toHaveText('Rollout status')
  await expect(reply.locator('> p em')).toHaveText('pending')
  // A table inside a quote, as agents often write a summary.
  const table = reply.locator('blockquote .table table')
  await expect(table.locator('th')).toHaveText(['Region', 'Status', 'Notes'])
  await expect(table.locator('tbody tr')).toHaveCount(3)
  await expect(table.locator('del')).toHaveText('Blocked')
  await expect(table.locator('a')).toHaveAttribute('href', 'https://example.com/runbook')
  await expect(reply.locator('ol > li')).toHaveCount(2)
  await expect(reply.locator('ol > li ul > li')).toHaveText('retry every 5 minutes')
  await expect(reply.locator('pre code')).toHaveText('scripts/check-ui')
  // The page never grows sideways; a table wider than the message scrolls inside it.
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(page.viewportSize().width)
  const phone = test.info().project.name === 'iphone'
  if (!phone) {
    await context.grantPermissions(['clipboard-read', 'clipboard-write'])
    await reply.locator('.code').hover()
    await reply.getByRole('button', { name: 'Copy code' }).click()
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('scripts/check-ui')
  }
  await reply.locator('..').screenshot({ path: `${shots}rich-reply-${test.info().project.name}.png` })
  await shot(page, `rich-chat-${test.info().project.name}`)
})

test('the format buttons write Markdown that toggles off and renders when sent @touch', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  const box = page.locator('#message'), format = name => page.locator('#format').getByRole('button', { name, exact: true })
  const select = (from, to) => box.evaluate((e, [a, b]) => e.setSelectionRange(a, b), [from, to])
  const caret = () => box.evaluate(e => [e.selectionStart, e.selectionEnd])
  await box.fill('ship the plan')
  await select(9, 13)
  await format('Bold').click()
  await expect(box).toHaveValue('ship the **plan**')
  expect(await caret()).toEqual([11, 15])
  await format('Bold').click()
  await expect(box).toHaveValue('ship the plan')
  await format('Italic').click()
  await expect(box).toHaveValue('ship the _plan_')
  await select(0, 4)
  await format('Code').click()
  await expect(box).toHaveValue('`ship` the _plan_')
  await box.fill('one\ntwo')
  await select(0, 7)
  await format('Bulleted list').click()
  await expect(box).toHaveValue('- one\n- two')
  await format('Numbered list').click()
  await expect(box).toHaveValue('1. one\n2. two')
  await format('Numbered list').click()
  await expect(box).toHaveValue('one\ntwo')
  await format('Code').click()
  await expect(box).toHaveValue('```\none\ntwo\n```')
  await box.fill('see docs')
  await select(4, 8)
  await format('Link').click()
  await expect(box).toHaveValue('see [docs](url)')
  await page.keyboard.type('https://example.com')
  await expect(box).toHaveValue('see [docs](https://example.com)')
  await select(0, 0)
  await page.keyboard.type('**Note:** ')
  await shot(page, `format-composer-${test.info().project.name}`)
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(page.viewportSize().width)
  await page.locator('#send').click()
  const sent = thread(page).locator('.msg-text').last()
  await expect(sent.locator('strong')).toHaveText('Note:')
  await expect(sent.locator('a')).toHaveAttribute('href', 'https://example.com')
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
    // Real touch input through the DevTools protocol, so the browser scrolls and cancels as it would on a phone. Each
    // touch carries its own time, so a slow machine cannot turn a flick into a drag.
    const cdp = await page.context().newCDPSession(page), side = page.locator('#sidebar')
    let clock = 0
    const send = (type, x, y) => cdp.send('Input.dispatchTouchEvent', { type, timestamp: clock / 1000, touchPoints: type === 'touchEnd' ? [] : [{ x, y }] })
    // hold is how long the finger rests before lifting; null leaves it down.
    const swipe = async ([x0, y0], [x1, y1], { ms = 160, steps = 8, hold = 0 } = {}) => {
      clock = Math.max(clock + 1000, Date.now()); await send('touchStart', x0, y0)
      for (let i = 1; i <= steps; i++) { clock += ms / steps; await send('touchMove', x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps) }
      if (hold !== null) { clock += hold; await send('touchEnd') }
    }
    const right = async () => { const box = await side.boundingBox(); return box.x + box.width }
    const settled = async visible => { await expect(side).not.toHaveClass(/settling|dragging/); await (visible ? expect(side).toBeVisible() : expect(side).toBeHidden()) }
    await open('/?space=launch-7f3a21')
    await expect(side).toBeHidden()
    // Mid-swipe the drawer has moved as far as the finger.
    await swipe([40, 400], [180, 400], { ms: 400, hold: null })
    expect(Math.abs(await right() - 140)).toBeLessThan(4)
    clock += 150; await send('touchEnd')
    await settled(false) // paused and short of halfway: it settles closed
    await swipe([40, 400], [150, 400], { ms: 30, steps: 3 }) // a short flick is fast enough to open
    await settled(true)
    expect(await right()).toBeGreaterThan(300)
    await swipe([370, 400], [340, 400], { ms: 600, steps: 3 }) // a short slow drag left leaves it open
    await settled(true)
    await swipe([370, 400], [180, 400], { ms: 600 }) // a slow drag left from the dimmed strip past halfway closes
    await settled(false)
    await swipe([120, 400], [380, 400], { ms: 600 }) // from the middle of the page a swipe opens it too
    await settled(true)
    await page.touchscreen.tap(370, 300) // a tap on the dimmed strip closes it
    await settled(false)
    await swipe([10, 400], [300, 400]) // the outermost pixels are Safari's back swipe
    await swipe([60, 300], [80, 600]) // scrolling down is not a swipe
    await settled(false)
    // Text fields and sideways scrolling inside a message keep their touches: no move is claimed.
    await page.locator('#thread').evaluate(t => {
      t.insertAdjacentHTML('afterbegin', '<pre id="wide" style="position:fixed;z-index:1;left:0;right:0;top:300px;margin:0;overflow-x:auto">' + 'x'.repeat(400) + '</pre>')
      addEventListener('touchmove', e => { if (e.defaultPrevented) window.claimed = true })
    })
    await swipe([60, 308], [250, 308])
    const field = await page.locator('.foot textarea').boundingBox()
    await swipe([field.x + 40, field.y + field.height / 2], [field.x + 250, field.y + field.height / 2])
    await settled(false)
    expect(await page.evaluate(() => window.claimed)).toBeUndefined()
  })
})

test('the corner shows the built commit and links to it', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  const commit = page.locator('#commit'), [a, b] = [await commit.boundingBox(), await page.locator('.foot .card').boundingBox()]
  await expect(commit).toHaveText(COMMIT.slice(0, 7))
  await expect(commit).toHaveAttribute('href', `https://github.com/odyslam/remorse/commit/${COMMIT}`)
  expect(a.x >= b.x + b.width || a.y >= b.y + b.height, 'clear of the composer').toBe(true)
  await shot(page, 'commit')
})

test('a new version offers an update that reloads into it', async ({ page, open }) => {
  await page.clock.install()
  await open('/?thread=01900000-0000-7000-8000-000000000001')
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
  await expect(page.locator('#sidebar')).toBeHidden()
  expect(await clear(), 'clear of the composer without the sidebar').toBe(true)
  await shot(page, 'update-no-sidebar')
  await page.setViewportSize({ width: 390, height: 844 })
  await shot(page, 'phone-update')
  expect(await clear(), 'clear of the composer on a phone').toBe(true)
  // On a phone it sits under the header, so it never covers the message box.
  const head = await page.locator('main.chat .chat-head').boundingBox(), box = await update.boundingBox()
  expect(box.y).toBeGreaterThanOrEqual(head.y + head.height)
  expect(box.y + box.height).toBeLessThan((await page.locator('.foot .card').boundingBox()).y)
  await Promise.all([page.waitForEvent('load'), update.getByRole('button', { name: 'Update' }).click()])
  await expect(page.locator('#me')).not.toBeEmpty()
  await page.waitForLoadState('networkidle')
  await expect(update).toBeHidden()
})

test('sidebar sections open and close and Ctrl+B hides the sidebar, as in Amp', async ({ page, open }) => {
  await open('/')
  const spaces = page.locator('.section', { has: page.getByRole('button', { name: 'Spaces', exact: true }) })
  const toggle = spaces.getByRole('button', { name: 'Spaces', exact: true })
  const launch = page.locator('#chats .name').getByText('Launch', { exact: true })
  await expect(launch).toBeVisible()
  await toggle.click()
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
  await expect(launch).toBeHidden()
  await expect(spaces.locator('.count')).toHaveText(/^[1-9]\d*$/)
  await expect(page.locator('#chats')).toContainText('Private threads')
  await page.reload()
  await expect(page.locator('#me')).not.toBeEmpty()
  await expect(launch).toBeHidden()
  await shot(page, 'section-closed')
  await toggle.click()
  await expect(launch).toBeVisible()
  await expect(spaces.locator('.count')).toHaveCount(0)
  await page.keyboard.press('Control+b')
  await expect(page.locator('#sidebar')).toBeHidden()
  await expect(page.locator('#show-side')).toHaveAttribute('aria-expanded', 'false')
  await page.keyboard.press('Control+b')
  await expect(page.locator('#sidebar')).toBeVisible()
  await page.keyboard.press('Control+Shift+K')
  await expect(page.locator('#search')).toBeFocused()
})

test('the panel beside a space chat lists its work by state and opens a task as its thread', async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open('/?space=launch-7f3a21')
  const panel = page.locator('#details')
  await expect(panel.locator('.details-head h2')).toHaveText('Launch')
  await expect(panel.locator('.details-group-head')).toHaveText([/^Waiting\s*1$/, /^Done\s*2$/, /^Cancelled\s*1$/])
  await expect(panel.locator('.details-item .name')).toHaveText(['Check the press list with Maya', 'Draft the support macros', 'Book the launch venue'])
  await shot(page, 'details')
  await panel.locator('.details-group-head', { hasText: 'Done' }).click()
  await expect(panel.locator('.details-item .name')).toHaveCount(1)
  const group = title => panel.locator('.details-group').filter({ hasText: title })
  await panel.locator('.details-group-head', { hasText: 'Done' }).click()
  await expect(group('Done').locator('.details-item .name')).toHaveText(['Draft the support macros', 'Book the launch venue'])
  await panel.locator('.details-group-head', { hasText: 'Cancelled' }).click()
  await expect(group('Cancelled').locator('.details-item .name')).toHaveText(['Draft the press kit outline'])
  await expect(group('Cancelled').locator('.detail')).toHaveText(['Cancelled'])
  await expect(group('Done').locator('.details-item .name')).toHaveText(['Draft the support macros', 'Book the launch venue'])
  await panel.getByRole('button', { name: 'Hide details' }).click()
  await expect(panel).toBeHidden()
  await expect(page.locator('#activity')).toBeHidden()
  await expect(page.locator('main.chat')).toBeVisible()
  await page.click('#details-toggle')
  await expect(panel.getByRole('button', { name: /Activity/ })).toHaveCount(0)
  await expect(page.locator('#activity-here')).toBeHidden()
  await page.click('#details-toggle')
  await expect(panel).toBeHidden()
  await page.reload()
  await expect(page.locator('#me')).not.toBeEmpty()
  await expect(page.locator('#details-toggle')).toHaveAttribute('aria-expanded', 'false')
  await page.click('#details-toggle')
  await panel.getByText('Draft the support macros').click()
  await expect(page.locator('#title')).toHaveText('Draft the support macros')
  await expect(panel).toBeVisible()
  await expect(panel.locator(".details-head h2")).toHaveText("Launch")
})

test('a space overview lists threads by state, and a thread opens as a chat with its tools folded', async ({ page, open }) => {
  await open('/?space=launch-7f3a21')
  await page.click('#title')
  const overview = page.locator('#overview')
  await expect(overview.locator('h1')).toHaveText('Launch')
  await expect(overview.locator('.ov-goal')).toHaveText('Ship the April launch without surprises')
  await expect(overview.locator('.ov-legend li')).toHaveText(['1 shipped', '0 archived', '2 open'])
  await expect(overview.locator('.ov-group-head')).toHaveText([/^Idle\s*4$/])
  await expect(overview.locator('.ov-row', { hasText: 'Draft the press kit outline' }).locator('.detail')).toHaveText('Folded into the press list')
  await shot(page, 'space-overview')
  await overview.getByRole('button', { name: /Draft the support macros/ }).click()
  await expect(page).toHaveURL(/\?thread=01900000-0000-7000-8000-0000000000b1$/)
  await expect(page.locator('#title')).toHaveText('Draft the support macros')
  await expect(page.locator('#crumb')).toHaveText('Launch')
  // The person's words read as chat messages; each settled turn folds the tools it called, in order with repeats counted.
  await expect(thread(page).locator('.msg').first()).toContainText('Draft support macros for launch week')
  await expect(thread(page).locator('.tv-steps summary')).toHaveText(['Ran 7 tools', 'Ran 2 tools'])
  await thread(page).locator('.tv-steps summary').first().click()
  await expect(thread(page).locator('.tv-steps').first().locator('li')).toHaveText(['read_file ×2', 'bash ×3', 'write_file', 'github_push'])
  await shot(page, 'thread')
  const sent = page.waitForRequest(r => r.url().endsWith('/api') && r.postDataJSON()?.op === 'space_task_change')
  await page.locator('#message').fill('Add a gift card macro')
  await page.keyboard.press('Enter')
  expect((await sent).postDataJSON()).toMatchObject({ space: 'launch-7f3a21', id: 'support-macros', revision: 3, change: { command: 'followup', message: 'Add a gift card macro' } })
  await expect(thread(page).locator('.msg').filter({ hasText: 'Add a gift card macro' })).toHaveCount(1)
  await expect(page.locator('#message')).toHaveValue('')
  // Back returns the way it came: the overview, then the space's chat.
  await page.goBack()
  await expect(overview).toBeVisible()
  await expect(overview.locator('.ov-group-head')).toHaveText([/^Running\s*1$/, /^Idle\s*3$/])
  await page.goBack()
  await expect(page.locator('main.chat')).toBeVisible()
  await expect(page.locator('#title')).toHaveText('Launch')
  await expect(overview).toBeHidden()
})

test('a Thread link and its answer stay in the right Space when a private task has the same ID', async ({ page, open }) => {
  const session = '01900000-0000-7000-8000-0000000000b2'
  await open('/?thread=' + session, 'owner', () => control.edit(s => {
    s.tasks.owner[0].id = 'press-list'
  }))
  await expect(page.locator('#title')).toHaveText('Check the press list with Maya')
  await page.reload()
  await expect(page.locator('#title')).toHaveText('Check the press list with Maya')
  const sent = page.waitForRequest(r => r.url().endsWith('/api') && r.postDataJSON()?.op === 'space_task_change')
  await page.locator('#message').fill('Use the embargo')
  await page.locator('#answer-thread').click()
  expect((await sent).postDataJSON()).toMatchObject({ space: 'launch-7f3a21', id: 'press-list', change: { command: 'answer', request: 'q2' } })
  await control.edit(s => { s.spaceTasks['launch-7f3a21'] = [] })
  await page.evaluate(() => window.activity.load(true))
  await expect(page.getByText(/^This thread is not available/)).toBeVisible()
  await expect(page.locator('#message')).toBeHidden()
})

for (const place of ['private', 'space']) test(`a ${place} thread stops showing tools on settlement and follows the new run`, async ({ page, open }) => {
  const taskOf = s => place === 'space' ? s.spaceTasks['launch-7f3a21'][0] : s.tasks.owner[1]
  const session = '01900000-0000-7000-8000-0000000000' + (place === 'space' ? 'b1' : 'a2')
  await open('/?thread=' + session, 'owner', () => control.edit(s => {
    const task = taskOf(s)
    if (place === 'private') task.origin = '01900000-0000-7000-8000-000000000001'
    task.state = { status: 'running', cause: { kind: 'start' } }
    task.attempt = { revision: 3, state: { status: 'reserved', started_at_ms: Date.now() } }
    s.taskTurns[task.session] = [{ request: 'first', revision: 3, at_ms: Date.now(), prompt: task.details.title,
      state: { status: 'running', stage: 'tool', steps: ['read_file', 'bash'] } }]
  }))
  const nav = page.locator('#chats .task-row.on .detail').first()
  await expect(thread(page)).toContainText('Running 2 tools')
  await page.getByRole('button', { name: place === 'space' ? 'Show threads for Launch' : /Show threads for Draft a reply/ }).press('Enter')
  await expect(nav).toHaveText('Running')
  // The receipt arrives first. The next poll still has the old live transcript.
  control.edit(s => { taskOf(s).attempt.state = { status: 'failed', finished_at_ms: Date.now(), reason: 'Interrupted' } })
  await page.evaluate(() => window.activity.load(true))
  await expect(nav).toContainText('Run failed')
  await expect(thread(page)).toContainText('Ran 2 tools')
  await expect(thread(page).locator('.spin')).toHaveCount(0)
  control.edit(s => {
    const turn = s.taskTurns[taskOf(s).session][0]
    turn.steps = turn.state.steps
    turn.state = { status: 'interrupted', reason: 'host_restarted', partial: '' }
  })
  await expect(thread(page)).toContainText('restarted before this reply finished')
  await shot(page, `${place}-interrupted`)
  await page.locator('#message').fill('rerun')
  await page.keyboard.press('Enter')
  await expect(thread(page)).toContainText('Thinking…')
  await expect(nav).toHaveText('Running')
  await shot(page, `${place}-rerun`)
  control.edit(s => { taskOf(s).attempt = { revision: 4, state: { status: 'finished', finished_at_ms: Date.now() } } })
  await page.evaluate(() => window.activity.load(true))
  await expect(nav).toHaveText('Run ended')
  await expect(thread(page).locator('.spin')).toHaveCount(0)
  // A later follow-up fails during setup. Its receipt must not disappear behind the previous reply.
  control.edit(s => {
    const task = taskOf(s)
    s.taskTurns[task.session].at(-1).state = { status: 'completed', answer: 'I checked the draft.' }
    task.revision++
    task.attempt = { revision: task.revision, state: { status: 'failed', finished_at_ms: Date.now(), reason: 'Setup failed' } }
  })
  await page.reload()
  await expect(thread(page)).toContainText('I checked the draft.')
  await expect(thread(page)).toContainText('Run failed. Check what ran before trying again.')
  await expect(nav).toContainText('Run failed')
  await expect(thread(page).locator('.spin')).toHaveCount(0)
  await shot(page, `${place}-setup-failed`)
})

test('a thread that asked takes the answer, and its menu archives it', async ({ page, open }) => {
  await open('/?space=launch-7f3a21')
  await page.locator('#details').getByText('Check the press list with Maya').click()
  const box = page.locator('#message')
  await expect(box).toHaveAttribute('placeholder', 'Add context or type an answer')
  await box.fill('Include test coverage')
  const steering = page.waitForRequest(r => r.url().endsWith('/api') && r.postDataJSON()?.op === 'space_task_change')
  await page.keyboard.press('Enter')
  expect((await steering).postDataJSON().change).toEqual({ command: 'followup', message: 'Include test coverage' })
  await expect(page.locator('#answer-thread')).toBeVisible()
  await expect(thread(page).locator('.reply')).toHaveText('Should trade press get the embargoed copy?')
  const sent = page.waitForRequest(r => r.url().endsWith('/api') && r.postDataJSON()?.op === 'space_task_change')
  await box.fill('Yes, under embargo')
  await page.getByRole('button', { name: 'Answer', exact: true }).click()
  expect((await sent).postDataJSON().change).toEqual({ command: 'answer', request: 'q2', answer: 'Yes, under embargo' })
  await expect(box).toHaveAttribute('placeholder', 'Message this thread')
  await page.click('#more')
  await expect(page.locator('#chat-menu [role=menuitem]')).toHaveText(['Overview', 'Archive', 'Cancel thread'])
  await page.locator('#chat-menu').getByRole('menuitem', { name: 'Archive' }).click()
  await expect(page.locator('#notice')).toContainText('This thread is archived.')
})

test('a Thread retry cannot repeat an accepted follow-up at a new revision', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-0000000000b1')
  await expect(page.locator('#title')).toHaveText('Draft the support macros')
  const writes = []
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (body.op !== 'space_task_change') return route.continue()
    writes.push(body)
    await route.fetch()
    await route.abort()
  })
  await page.locator('#message').fill('Only one follow-up')
  await page.click('#send')
  await expect(page.locator('#notice')).toContainText('unreachable')
  await page.evaluate(() => window.activity.load(true))
  await page.locator('#notice').getByText('Retry').click()
  await expect(page.locator('#notice')).toContainText('Thread changed')
  expect(writes).toHaveLength(1)
  await page.locator('#notice').getByText('Dismiss').click()
  await expect(thread(page).getByText('Only one follow-up', { exact: true })).toHaveCount(1)
})

test('a thread takes images, with or without words, and shows them without the stand-in text', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-0000000000b1')
  await expect(page.locator('#title')).toHaveText('Draft the support macros')
  const screen = await page.screenshot()
  await page.locator('#picker').setInputFiles({ name: 'screen.png', mimeType: 'image/png', buffer: screen })
  const sent = page.waitForRequest(r => r.url().endsWith('/api') && r.postDataJSON()?.op === 'space_task_change')
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  const body = (await sent).postDataJSON()
  expect(body.change).toEqual({ command: 'followup', message: '' })
  expect(body.images).toHaveLength(1)
  expect(body.images[0]).toMatch(/^data:image\/png;base64,/)
  const mine = thread(page).locator('.msg').filter({ has: page.locator('.msg-image') })
  await expect(mine.locator('.msg-image img')).toHaveAttribute('src', /^\/images\/thread\/01900000-0000-7000-8000-0000000000b1\/[0-9a-f]{64}$/)
  expect(await mine.locator('.msg-image img').evaluate(i => i.complete && i.naturalWidth > 0)).toBe(true)
  await expect(thread(page)).not.toContainText('Sent an image.')
  await shot(page, 'thread-image')
})

test("a thread's numbered question offers its options as choices, and a pick answers it", async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-0000000000b2', 'owner', () => control.edit(state => {
    state.spaceTasks['launch-7f3a21'].find(t => t.id === 'press-list').state.question = 'Your call:\n\n1. **Embargo** – trade press gets it under embargo\n2. **Hold** – trade press waits for launch day'
  }))
  await expect(page.locator('#title')).toHaveText('Check the press list with Maya')
  const card = page.locator('#choices')
  await expect(card.getByRole('button')).toContainText(['Embargo', 'Hold'])
  await shot(page, 'thread-choices')
  const sent = page.waitForRequest(r => r.url().endsWith('/api') && r.postDataJSON()?.op === 'space_task_change')
  await card.getByRole('button', { name: /Hold/ }).click()
  expect((await sent).postDataJSON().change).toEqual({ command: 'answer', request: 'q2', answer: 'Hold' })
})

test('the sidebar nests a space\'s threads and filters what needs you', async ({ page, open }) => {
  await open('/?space=launch-7f3a21')
  const side = page.locator('#chats')
  await expect(side.locator('.need-chip')).toHaveText('2 Need you')
  await expect(side.locator('.task-row .name')).toHaveText(['Confirm the press date', 'Draft the pricing brief', 'Write the launch FAQ', 'Collect vendor contacts'])
  await side.getByRole('button', { name: 'Tracked tasks' }).click()
  await side.getByRole('button', { name: 'Show threads for Launch' }).click()
  await expect(side.locator('.task-row .name')).toHaveText(['Check the press list with Maya', 'Draft the support macros', 'Book the launch venue', 'Draft the press kit outline'])
  await side.locator('.need-chip').click()
  await expect(side.locator('.task-row .name')).toHaveText(['Confirm the press date', 'Check the press list with Maya'])
  await shot(page, 'need-you')
  await side.locator('.task-row', { hasText: 'Confirm the press date' }).click()
  await expect(page.locator('#title')).toHaveText('Confirm the press date')
})

test('New space opens with the name field focused and creates from the keyboard', async ({ page, open }) => {
  await open('/')
  await page.getByRole('button', { name: 'New space' }).click()
  const name = page.locator('#dialog').getByPlaceholder('Bridge round')
  await expect(name).toBeFocused()
  await page.keyboard.type('Offsite')
  await page.keyboard.press('Tab')
  await page.keyboard.type('Plan the spring offsite')
  await page.keyboard.press('Enter')
  await expect(page.locator('#dialog')).toBeHidden()
  await expect(page.locator('#title')).toHaveText('Offsite')
})

test('the composer: + sits left of the pill, the mic gives way to Send on text, the format bar shows only while typing', async ({ page, open }) => {
  await open('/?thread=01900000-0000-7000-8000-000000000001')
  const plus = await page.locator('#attach').boundingBox(), field = await page.locator('.field').boundingBox()
  expect(plus.x + plus.width <= field.x, 'the + sits left of the pill').toBe(true)
  await expect(page.locator('#format')).toBeHidden()
  await expect(page.locator('#send')).toBeDisabled()
  await page.locator('#message').fill('Hello there')
  await expect(page.locator('#format')).toBeVisible()
  await expect(page.locator('#mic')).toBeHidden()
  await expect(page.locator('#send')).toBeEnabled()
  await shot(page, 'composer-pill')
  await page.locator('#message').fill('')
  await expect(page.locator('#format')).toBeHidden()
})

test('heartbeat shows the owner a sourced briefing and persistent review controls @touch', async ({ page, open, isMobile }) => {
  const controls = []
  page.on('request', r => {
    if (r.method() === 'POST' && r.postDataJSON().op === 'attention') controls.push(r.postDataJSON().control)
  })
  await open('/')
  const pet = page.locator('#view-heartbeat')
  await expect(pet).toHaveAttribute('data-state', 'unread')
  await shot(page, isMobile ? 'heartbeat-entry-phone' : 'heartbeat-entry')
  await pet.click()
  await expect(page).toHaveURL(/view=heartbeat/)
  await expect(page.locator('#heartbeat')).toContainText('The venue needs a decision')
  await expect(pet).toHaveAttribute('data-state', 'idle')
  if (isMobile) await expect(page.locator('#sidebar')).toBeHidden()
  await shot(page, isMobile ? 'heartbeat-phone' : 'heartbeat')
  await page.getByRole('button', { name: 'Mute', exact: true }).click()
  await expect(page.locator('#hb-status')).toContainText('Muted')
  await page.reload()
  await page.locator('#heartbeat summary').filter({ hasText: 'Muted' }).click()
  await page.getByRole('button', { name: 'Restore' }).click()
  await expect(page.locator('#hb-status')).toContainText('Eligible')
  await page.locator('#heartbeat').getByRole('button', { name: 'Dismiss', exact: true }).click()
  await expect(page.locator('#hb-status')).toContainText('Dismissed')
  await expect(page.locator('#hb-review')).toContainText('evening walkthrough')
  await expect(page.locator('#hb-review')).not.toContainText('Dismiss')
  expect(controls.filter(c => c.op !== 'read')).toEqual([
    { op: 'mute', id: '1'.repeat(64), revision: 87 },
    { op: 'restore', id: '1'.repeat(64), revision: 88 },
    { op: 'dismiss_finding', id: '3'.repeat(64), revision: 89 },
  ])
})

test('heartbeat discussions use private threads, keep their check and return after reload @touch', async ({ page, open, isMobile }) => {
  const sent = []
  page.on('request', r => {
    if (r.method() === 'POST' && ['conversation_send', 'space_send', 'session_create'].includes(r.postDataJSON().op)) sent.push(r.postDataJSON())
  })
  await open('/?view=heartbeat')
  const prompt = page.locator('#hb-message')
  await page.getByRole('button', { name: 'Improve the rule' }).click()
  await expect(prompt).toHaveValue(/Propose a more precise rule/)
  await page.locator('#hb-context').click()
  await expect(page.locator('#dialog')).toContainText('venue needs a decision')
  await page.locator('#dialog').getByText('Close').click()
  expect(sent).toEqual([])
  await prompt.fill('Only flag bookings with a deadline this week.')
  await page.locator('#hb-send').click()
  await expect(page.locator('#title')).toContainText('Private discussion')
  await expect(thread(page).locator('.reply')).toContainText('Only flag bookings')
  expect(sent.map(request => request.op)).toEqual(['session_create', 'conversation_send'])
  expect(sent[1].prompt).toContain('Heartbeat check 87')
  expect(sent[1].prompt).toContain('evening walkthrough')
  expect(sent[1].prompt).toContain('28 records across 2 pages')
  expect(sent[1].prompt).toContain('attention · decision')
  expect(sent[1].prompt).not.toContain('Launch / Venue hold')
  const url = page.url()
  await shot(page, isMobile ? 'heartbeat-discussion-phone' : 'heartbeat-discussion')
  await page.reload()
  await page.locator('#crumb').click()
  await expect(page.locator('#hb-continue')).toContainText('Continue private discussion')
  await page.locator('#hb-continue a').click()
  await expect(page).toHaveURL(url)
  await page.locator('#message').fill('How would you handle an exception?')
  await page.locator('#send').click()
  await expect(thread(page)).toContainText('Done. Here is a short answer to “How would')
  expect(sent[2].session).toBe(sent[1].session)
  expect(sent[2].after).toBe(sent[1].request)
})

test('heartbeat history pages older results for members without making any owner read @touch', async ({ page, open, isMobile }) => {
  const calls = []
  page.on('request', r => { if (r.method() === 'POST') calls.push(r.postDataJSON()) })
  await open('/?view=heartbeat', 'maya')
  await expect(page.locator('#hb-review')).toContainText('1 waiting follow-up')
  await expect(page.locator('#heartbeat')).not.toContainText('venue needs a decision')
  await expect(page.locator('#hb-review .hb-action')).toHaveCount(0)
  await expect(page.locator('#hb-review')).not.toContainText(/Set up checks|Pause checks|Schedule and sources/)
  await page.locator('#hb-message').fill('Keep this draft')
  if (isMobile) await page.locator('#hb-history-toggle').click()
  await page.getByRole('button', { name: 'Older checks' }).click()
  await shot(page, isMobile ? 'heartbeat-history-phone' : 'heartbeat-history')
  await page.locator('#hb-history [data-check="17"]').click()
  await expect(page.locator('#hb-review')).toContainText('Check 17')
  await expect(page.locator('#hb-message')).toHaveValue('')
  await expect(page.locator('#hb-prompts')).not.toContainText('Explain this check')
  await page.getByRole('button', { name: 'Explain the outcome' }).click()
  await expect(page.locator('#hb-message')).toHaveValue(/outcome of Heartbeat check 17/)
  await page.locator('#hb-context').click()
  await expect(page.locator('#dialog')).toContainText('Heartbeat check 17')
  await expect(page.locator('#dialog')).toContainText('Only the recorded outcome and counts')
  await expect(page.locator('#dialog')).not.toContainText('venue')
  await page.locator('#dialog').getByText('Close').click()
  await page.getByRole('button', { name: 'Latest check' }).click()
  await expect(page.locator('#hb-message')).toHaveValue('Keep this draft')
  expect(calls.some(c => c.op === 'attention')).toBe(false)
  expect(calls.some(c => c.op === 'host_health')).toBe(false)
  expect(calls.some(c => c.op === 'organization_work' && c.before === 47)).toBe(true)
})

test('heartbeat refuses stale changes, distinguishes a running deadline and clears after sign-out', async ({ page, open }) => {
  await open('/?view=heartbeat')
  await expect(page.locator('#hb-review')).toContainText('venue needs a decision')
  await expect(page.locator('#hb-refresh')).toBeEnabled()
  control.edit(s => { s.heartbeat.revision++ })
  await page.getByRole('button', { name: 'Mute', exact: true }).click()
  await expect(page.locator('#hb-status')).toContainText('Change unconfirmed')
  await expect(page.locator('#hb-review .hb-action').first()).toBeDisabled()
  control.edit(s => { s.heartbeat.status = 'running'; s.heartbeat.current = { stage: 'reading', number: 9, attempt: 'check-9' } })
  await page.locator('#hb-refresh').click()
  await expect(page.locator('.hb-next')).toContainText('Deadline')
  await expect(page.locator('#view-heartbeat')).toHaveAttribute('data-state', 'running')
  await expect(page.getByRole('button', { name: 'Mute', exact: true })).toBeDisabled()
  await page.locator('#hb-message').fill('A private correction')
  control.fail({ op: 'attention', status: 401 })
  await page.locator('#hb-refresh').click()
  await expect(page.locator('#heartbeat')).not.toContainText('venue needs a decision')
  await expect(page.locator('#hb-message')).toHaveValue('')
  await expect(page.locator('#view-heartbeat')).toHaveCount(0)
})

test('heartbeat can send just one finding and show the same evidence in its thread @touch', async ({ page, open, isMobile }) => {
  await open('/?view=heartbeat')
  const discuss = page.locator('#hb-review .watching').getByRole('button', { name: 'Discuss' })
  await discuss.click()
  await expect(page.locator('#hb-quote')).toContainText('shipping forecast')
  await page.getByRole('button', { name: 'Clear selected item' }).click()
  await expect(page.locator('#hb-quote')).toBeHidden()
  await discuss.click()
  await page.locator('#hb-message').fill('Why did this stay on watch?')
  await page.locator('#hb-context').click()
  const preview = page.locator('#dialog .hb-preview')
  await expect(preview).toContainText('shipping forecast')
  await expect(preview).toContainText('revisit')
  await expect(preview).not.toContainText(/venue|evening walkthrough|Operations \/ Forecast|attention · decision|28 records/)
  const text = await preview.innerText()
  await page.locator('#dialog').getByText('Close').click()
  await shot(page, isMobile ? 'heartbeat-item-phone' : 'heartbeat-item')
  await page.locator('#hb-send').click()
  const attached = thread(page).locator('.hb-attachment')
  await attached.locator('summary').click()
  await expect(attached.locator('.hb-preview')).toHaveText(text)
})

test('heartbeat only offers to discuss the rule revision the check actually applied', async ({ page, open }) => {
  control.edit(s => { s.heartbeat.last.priority = { audience: 'organization', id: 'release-rule', revision: 1 } })
  await open('/?view=heartbeat')
  const rule = page.getByRole('button', { name: 'View applied rule' })
  await rule.click()
  await expect(page.locator('#dialog')).toContainText('Check open incidents')
  await expect(page.locator('#dialog')).toContainText('May change after the April launch')
  await page.getByRole('button', { name: 'Discuss a revision' }).click()
  await expect(page.locator('#hb-message')).toHaveValue(/Check open incidents/)
  await expect(page.locator('#hb-message')).toHaveValue(/release-rule · revision 1/)
  control.edit(s => { Object.assign(s.memories['organization:'][0], { revision: 2, document: 'Superseding rule' }) })
  await rule.click()
  await expect(page.locator('#dialog')).toContainText('earlier revision')
  await expect(page.locator('#dialog')).not.toContainText('Superseding rule')
  await expect(page.getByRole('button', { name: 'Discuss a revision' })).toHaveCount(0)
})

test('heartbeat keeps a draft on its check when a new one arrives, and the pet opens the latest', async ({ page, open }) => {
  await open('/?view=heartbeat')
  await expect(page.locator('#hb-review')).toContainText('venue needs a decision')
  await page.locator('#hb-message').fill('Review that decision')
  control.edit(s => {
    const at_ms = Date.now()
    s.checks.unshift({ revision: 92, at_ms, outcome: 'quiet', drafts: 0, waiting: 0 })
    Object.assign(s.heartbeat, { revision: 92, last: { outcome: 'quiet', at_ms }, inbox: {}, findings: {} })
  })
  await page.locator('#hb-refresh').click()
  await expect(page.locator('.hb-next')).toHaveText('Past check')
  await expect(page.locator('#hb-message')).toHaveValue('Review that decision')
  await expect(page.locator('#hb-context')).toContainText('Check 87')
  const pet = page.locator('#view-heartbeat')
  await expect(pet).toHaveAttribute('data-state', 'unread')
  await pet.click()
  await expect(page.locator('#hb-review')).toContainText('Nothing new')
  await expect(page.locator('#hb-message')).toHaveValue('')
  await expect(pet).toHaveAttribute('data-state', 'idle')
  await page.locator('#hb-history [data-check="87"]').click()
  await expect(page.locator('#hb-message')).toHaveValue('Review that decision')
  await expect(page.locator('#hb-review')).not.toContainText('venue needs a decision')
  await expect(page.locator('#hb-send')).toBeDisabled()
  await page.getByRole('button', { name: 'Use outcome only' }).click()
  await expect(page.locator('#hb-send')).toBeEnabled()
})

test('heartbeat preserves the choice to send only the outcome if a selected briefing disappears and returns', async ({ page, open }) => {
  const calls = hbCalls(page)
  await open('/?view=heartbeat')
  await page.locator('#hb-review .watching').getByRole('button', { name: 'Discuss' }).click()
  await page.getByRole('button', { name: 'Explain this check' }).click()
  const input = page.locator('#hb-message'), question = await input.inputValue()
  let briefing
  control.edit(s => {
    briefing = s.heartbeat.last.briefing
    s.heartbeat.last.briefing = { ...briefing, lines: briefing.lines.filter(l => l.section !== 'watching') }
  })
  await page.click('#hb-refresh')
  await expect(page.locator('#hb-quote')).toContainText('no longer available')
  await expect(input).toHaveValue(question)
  await expect(page.locator('#hb-send')).toBeDisabled()
  await input.press('Enter')
  await page.getByRole('button', { name: 'Use outcome only' }).click()
  expect(calls).toEqual([])
  control.edit(s => { s.heartbeat.last.briefing = briefing })
  await page.click('#hb-refresh')
  await expect(page.locator('#hb-review .watching')).toContainText('shipping forecast')
  await expect(page.locator('#hb-quote')).toContainText('Outcome and counts only')
  await page.click('#hb-context')
  const preview = await page.locator('#dialog .hb-preview').innerText()
  expect(preview).toContain('Heartbeat check 87')
  expect(preview).toContain('Only the recorded outcome and counts')
  expect(preview).not.toMatch(/shipping forecast|venue|evening walkthrough|revisit|28 records/)
  await clickDecision(page, 'Close')
  await page.click('#hb-send')
  await expect(thread(page).locator('.hb-attachment')).toHaveCount(1)
  expect(calls.map(r => r.prompt)).toEqual([question + '\n\n' + preview])
})

test('heartbeat still shows shared history when the owner read fails and recovers without retrying a change', async ({ page, open }) => {
  control.fail({ op: 'attention', status: 409 })
  await open('/?view=heartbeat')
  await expect(page.locator('#hb-status')).toContainText('Owner details unavailable')
  await expect(page.locator('#hb-review')).toContainText('Check 87')
  await expect(page.locator('#hb-review')).not.toContainText('venue needs a decision')
  await page.locator('#hb-refresh').click()
  await expect(page.locator('#hb-review')).toContainText('venue needs a decision')
  control.edit(s => {
    s.checks = []
    Object.assign(s.heartbeat, { revision: 0, status: 'paused', last: null, grant: null, inbox: {}, findings: {} })
  })
  await page.locator('#hb-refresh').click()
  await expect(page.locator('#hb-review')).toContainText('No checks recorded yet')
  await expect(page.getByRole('button', { name: 'Explain this check' })).toHaveCount(0)
  await expect(page.locator('#hb-context')).toHaveText('Heartbeat status · Preview context')
  await expect(page.locator('#view-heartbeat')).toHaveAttribute('data-state', 'paused')
})

test('heartbeat keeps the last proposed work distinct from the current check and links to the tracked thread', async ({ page, open }) => {
  control.edit(s => {
    const task = s.tasks.owner.find(t => t.id === 'faq')
    const heading = { id: task.id, revision: task.revision, session: task.session, title: task.details.title, status: task.state.status, attempt: null }
    s.heartbeat.handoff = { at_ms: s.checks[5].at_ms, outcome: 'proposed', task: task.id }
    s.heartbeat.execution = { task: heading, tasks: [heading], actions: [{ id: 'faq-draft', task: task.id, revision: 1, status: 'pending_review' }] }
  })
  await open('/?view=heartbeat')
  await page.locator('#hb-review summary').filter({ hasText: 'Last proposed work' }).click()
  await expect(page.locator('#hb-review')).toContainText('pending review')
  await page.locator('#hb-context').click()
  await expect(page.locator('#dialog')).not.toContainText('faq-draft')
  await page.locator('#dialog').getByText('Close').click()
  await page.locator('#hb-review').getByRole('link', { name: 'Write the launch FAQ' }).click()
  await expect(page).toHaveURL(/\?thread=01900000-0000-7000-8000-0000000000a4/)
  await expect(page.locator('#title')).toContainText('Write the launch FAQ')
})

const suggestTask = s => {
  const task = s.tasks.owner.find(t => t.id === 'faq')
  task.details = { title: 'Review the shipping forecast', rationale: 'Recheck the planning window at revision 7.', description: 'Compare this projection to last month.' }
  s.heartbeat.suggestions = { forecast: { id: task.id, revision: task.revision, labels: ['Operations'], route: 'test',
    checks: [{ at_ms: s.heartbeat.alarm_ms, instruction: 'If the date changes, revise the task.', agent_message: 'Consult planning first.' }] } }
}
const hbCalls = page => {
  const calls = []
  page.on('request', r => {
    if (r.method() !== 'POST' || !r.url().endsWith('/api')) return
    const body = r.postDataJSON()
    if (body.op === 'attention' && body.control.op !== 'read' || ['tasks', 'conversation_send', 'copy_preview', 'dismiss_action', 'endorse'].includes(body.op)) calls.push(body)
  })
  return calls
}

test('heartbeat keeps an older suggestion at its exact revision without starting it @touch', async ({ page, open, isMobile }) => {
  const calls = hbCalls(page)
  await open('/?view=heartbeat', 'owner', () => control.edit(suggestTask))
  const box = page.locator('#hb-review'), dialog = page.locator('#dialog')
  await expect(box).toContainText('Review the shipping forecast')
  await expect(page.locator('#view-heartbeat')).toContainText('1 suggested task')
  await expect(page.locator('#chats')).not.toContainText('Review the shipping forecast')
  await box.getByText('Review task', { exact: true }).click()
  await expect(dialog).toContainText('Recheck the planning window at revision 7.')
  await expect(dialog).toContainText('Compare this projection to last month.')
  await expect(dialog).toContainText('Operations')
  await expect(dialog).toContainText('If the date changes, revise the task.')
  await expect(dialog).toContainText('Consult planning first.')
  await shot(page, isMobile ? 'heartbeat-task-phone' : 'heartbeat-task')
  await clickDecision(page, 'Close')
  expect(calls).toEqual([])
  await box.getByText('Review task', { exact: true }).click()
  await clickDecision(page, 'Keep task')
  await expect(page.locator('#hb-status')).toContainText('Task kept.')
  await expect(box.getByText('Review task', { exact: true })).toHaveCount(0)
  await page.locator('#hb-status a').click()
  await expect(thread(page)).toContainText('Recheck the planning window')
  await expect(thread(page)).toContainText('Compare this projection')
  await expect(thread(page)).not.toContainText('What can I help with?')
  await expect(page.locator('#notice')).toContainText('Not started.')
  await shot(page, isMobile ? 'kept-task-phone' : 'kept-task')
  await page.reload()
  await expect(thread(page)).toContainText('Compare this projection')
  if (!isMobile) {
    const sidebar = page.locator('#chats')
    await expect(sidebar).toContainText('Tracked tasks')
    await expect(sidebar.getByText('Review the shipping forecast')).toHaveCount(1)
    await page.click('#search-toggle')
    await page.fill('#search', 'shipping forecast')
    await expect(sidebar.getByText('Review the shipping forecast')).toHaveCount(1)
  }
  expect(calls).toEqual([{ op: 'attention', control: { op: 'adopt', id: 'faq', task_revision: 3, revision: 87 } }])
})

for (const latest of [false, true]) test(`heartbeat discusses only the reviewed task from ${latest ? 'this check' : 'an earlier check'}`, async ({ page, open }) => {
  const calls = hbCalls(page)
  await open('/?view=heartbeat', 'owner', () => control.edit(s => {
    suggestTask(s)
    if (latest) s.heartbeat.last.review.push({ source: 'forecast', kind: 'task', task: 'faq', task_revision: 3 })
  }))
  await page.locator('.hb-suggestion').getByText('Review task').click()
  await clickDecision(page, 'Discuss privately')
  const dialog = page.locator('#dialog')
  const question = await dialog.getByLabel('Review request').inputValue()
  await dialog.getByText('Preview context').click()
  const text = await dialog.locator('.hb-preview').innerText()
  expect(text).toContain('Review the shipping forecast')
  expect(text).toContain('Recheck the planning window')
  expect(text).toContain('Compare this projection')
  expect(text).toContain('If the date changes')
  expect(text).toContain('Consult planning first')
  expect(text.includes('Check 87')).toBe(latest)
  expect(text).not.toMatch(/venue|evening walkthrough|28 records/)
  expect(calls).toEqual([])
  await clickDecision(page, 'Start private review')
  await expect(thread(page).locator('.hb-attachment')).toHaveCount(1)
  expect(calls.map(r => r.prompt)).toEqual([question + '\n\n' + text])
  expect(calls[0].request).toMatch(latest ? /^hb-87-/ : /^hb-0-/)
  await page.click('#crumb')
  await expect(page.locator('.hb-suggestion')).toContainText('Review the shipping forecast')
})

test('heartbeat never keeps a changed task or a different Space task with the same ID', async ({ page, open }) => {
  const calls = hbCalls(page)
  await open('/?view=heartbeat', 'owner', () => control.edit(s => {
    suggestTask(s)
    const other = s.spaceTasks['launch-7f3a21'][0]
    other.id = 'faq'
    s.tasks.owner.find(t => t.id === 'faq').revision++
  }))
  await page.locator('.hb-suggestion').getByText('Review task').click()
  await expect(page.locator('#dialog')).toContainText('suggestion changed')
  await expect(page.locator('#dialog')).not.toContainText('support macros')
  await expect(page.getByRole('button', { name: 'Keep task' })).toHaveCount(0)
  expect(calls).toEqual([])
})

test('heartbeat rechecks both revisions if the suggestion changes during review', async ({ page, open }) => {
  await open('/?view=heartbeat', 'owner', () => control.edit(suggestTask))
  await page.locator('.hb-suggestion').getByText('Review task').click()
  await expect(page.locator('#dialog')).toContainText('Recheck the planning window')
  control.edit(s => s.heartbeat.revision++)
  await clickDecision(page, 'Keep task')
  await expect(page.locator('#hb-status')).toContainText('Change unconfirmed')
  await expect(page.locator('.hb-suggestion button')).toBeDisabled()
  await page.click('#hb-refresh')
  await expect(page.locator('.hb-suggestion button')).toBeEnabled()
  control.edit(s => {
    expect(s.heartbeat.suggestions.forecast.revision).toBe(3)
    s.heartbeat.status = 'running'
    s.heartbeat.current = { stage: 'reading' }
  })
  await page.click('#hb-refresh')
  await expect(page.locator('.hb-suggestion button')).toBeDisabled()
})

test('heartbeat refreshes a lost adoption receipt without a second change', async ({ page, open }) => {
  const calls = hbCalls(page)
  await open('/?view=heartbeat', 'owner', () => control.edit(suggestTask))
  await page.route('**/api', async route => {
    const body = route.request().postDataJSON()
    if (body.op !== 'attention' || body.control.op !== 'adopt') return route.continue()
    await route.fetch()
    await route.abort()
  })
  await page.locator('.hb-suggestion').getByText('Review task').click()
  await clickDecision(page, 'Keep task')
  await expect(page.locator('#hb-status')).toContainText('Change unconfirmed')
  await page.click('#hb-refresh')
  await expect(page.locator('.hb-suggestion')).toHaveCount(0)
  await expect(page.locator('#chats')).toContainText('Review the shipping forecast')
  await page.click('#search-toggle')
  await page.fill('#search', 'shipping forecast')
  const found = page.locator('#chats').getByText('Review the shipping forecast')
  await expect(found).toHaveCount(1)
  await found.click()
  await expect(thread(page)).toContainText('Compare this projection')
  expect(calls).toHaveLength(1)
})

test('heartbeat opens the exact pending draft from the briefing and refreshes its handoff', async ({ page, open }) => {
  const calls = hbCalls(page)
  await open('/?view=heartbeat', 'owner', () => control.edit(s => {
    s.drafts = { owner: [{ ...newDraft(), id: 'other' }, { ...newDraft(), revision: 4 }] }
    const state = s.heartbeat
    Object.assign(state.last.review[0], { kind: 'draft', action: 'launch' })
    state.handoff = { at_ms: state.last.at_ms, action: 'launch', review: [{ action: 'launch', reference: 'Operations / Launch' }] }
    state.execution = { task: null, actions: [{ id: 'launch', revision: 4, status: 'pending_review' }, { id: 'old', revision: 3, status: 'expired' }] }
  }))
  const work = page.locator('#hb-review summary').filter({ hasText: 'Last proposed work' })
  await expect(work).toContainText('1 draft to review')
  await work.click()
  const pending = page.locator('#hb-review .hb-fact', { hasText: 'Operations / Launch' })
  await expect(pending).toContainText('Revision 4')
  await expect(pending).toContainText('Review draft')
  await work.click()
  await page.locator('#hb-review .hot').getByText('Review draft').click()
  await expect(page.locator('#dialog')).toContainText('Ready for <launch>')
  expect(calls).toEqual([{ op: 'copy_preview', id: 'launch', revision: 4 }])
  await clickDecision(page, 'Dismiss draft')
  await expect(page.locator('#dialog')).toContainText('Draft dismissed.')
  await clickDecision(page, 'Done')
  await expect(page.locator('#hb-review').getByText('Review draft')).toHaveCount(0)
  await page.locator('#hb-review summary').filter({ hasText: 'Last proposed work' }).click()
  await expect(page.locator('#hb-review')).toContainText('dismissed')
  await expect(page.locator('#hb-review')).toContainText('expired')
  expect(calls.slice(1)).toEqual([{ op: 'dismiss_action', id: 'launch', revision: 4, reason: 'Dismissed during draft review' }])
})

test('heartbeat refuses a draft preview from another revision', async ({ page, open }) => {
  const calls = hbCalls(page)
  await page.route('**/api', async route => {
    if (route.request().postDataJSON().op !== 'copy_preview') return route.continue()
    await route.fulfill({ json: { preview: { ...newDraft(), revision: 2 } } })
  })
  await open('/?view=heartbeat', 'owner', () => control.edit(s => {
    const state = s.heartbeat
    Object.assign(state.last.review[0], { kind: 'draft', action: 'launch' })
    state.execution = { actions: [{ id: 'launch', revision: 1, status: 'pending_review' }] }
  }))
  await page.locator('#hb-review .hot').getByText('Review draft').click()
  await expect(page.locator('#dialog')).toContainText('does not match')
  await expect(page.locator('#dialog')).not.toContainText('Ready for <launch>')
  await expect(page.getByRole('button', { name: 'Approve wording' })).toHaveCount(0)
  expect(calls).toEqual([{ op: 'copy_preview', id: 'launch', revision: 1 }])
})

test('heartbeat task mode uses only reviewed accounts and excludes selected private Threads and rules @touch', async ({ page, open, isMobile }) => {
  const calls = hbCalls(page)
  await open('/?view=heartbeat', 'owner', () => control.edit(s => { noChecks(s); s.heartbeat.setup.source = { kind: 'reader' } }))
  await page.getByRole('button', { name: 'Set up checks' }).click()
  const dialog = page.locator('#dialog'), start = dialog.getByRole('button', { name: 'Run one check' })
  await dialog.getByLabel(/operations/).check()
  await dialog.getByText('Include private Threads').click()
  await dialog.getByLabel(/March invoice/).check()
  await dialog.getByText('Use a reviewed rule').click()
  await dialog.getByLabel('Interruption rule').selectOption({ label: 'organization · Release checklist · revision 1' })
  await expect(dialog).toContainText('Check open incidents')
  await dialog.getByLabel('Review type').selectOption('tasks')
  await expect(dialog.getByText('Include private Threads')).toBeHidden()
  await expect(dialog.getByText('Use a reviewed rule')).toBeHidden()
  await expect(dialog).toContainText('Everyone in the organization')
  await dialog.getByLabel('Task changes per check').fill('0')
  await expect(start).toBeDisabled()
  await dialog.getByLabel('Task changes per check').fill('2')
  await shot(page, isMobile ? 'task-sweep-phone' : 'task-sweep')
  await start.click()
  await expect(page.locator('.hb-next')).toContainText('Next check')
  expect(calls).toHaveLength(1)
  const { policy } = calls[0].control
  expect(policy.feeds).toEqual({ briefing: true, accounts: [{ account: 'operations' }], mode: { kind: 'tasks', limit: 2 } })
  expect(policy).not.toHaveProperty('recent_sessions')
  expect(policy).not.toHaveProperty('priorities')
  expect(policy).not.toHaveProperty('review_sessions')
  await page.locator('#hb-review summary').filter({ hasText: 'Schedule and sources' }).click()
  await expect(page.locator('#hb-review')).toContainText('Up to 2 changes per check')
})

function noChecks(s) {
  s.checks = []
  s.heartbeat.setup.source = { kind: 'missing' }
  Object.assign(s.heartbeat, { revision: 0, status: 'paused', last: null, grant: null, inbox: {}, findings: {},
    attempts: 0, requests: 0, coverage: null, last_completed_ms: null, alarm_ms: null, follow_ups: { waiting: 0, earliest_ms: null } })
}

test('heartbeat before the first check offers setup and sends exactly the previewed status @touch', async ({ page, open, isMobile }) => {
  control.edit(noChecks)
  const sent = []
  page.on('request', r => { if (r.method() === 'POST' && r.postDataJSON().op === 'conversation_send') sent.push(r.postDataJSON()) })
  await open('/?view=heartbeat')
  await expect(page.locator('#hb-review')).toContainText('No checks recorded yet')
  await expect(page.locator('#hb-prompts')).not.toContainText(/Explain this check|Missed something/)
  await page.getByRole('button', { name: 'How to get started' }).click()
  await expect(page.locator('#hb-message')).toHaveValue(/Heartbeat status/)
  await shot(page, isMobile ? 'heartbeat-setup-phone' : 'heartbeat-setup')
  await page.locator('#hb-context').click()
  const context = await page.locator('#dialog .hb-preview').innerText()
  expect(context).toContain('No recorded Heartbeat result')
  expect(context).toContain('No schedule yet')
  expect(context).toContain('No scheduled source is connected')
  await expect(page.locator('#hb-review')).not.toContainText('Set up checks')
  expect(context).not.toContain('Heartbeat check 0')
  await page.locator('#dialog').getByText('Close').click()
  expect(sent).toHaveLength(0)
  await page.locator('#hb-send').click()
  await expect(thread(page).locator('.hb-attachment')).toBeVisible()
  expect(sent).toHaveLength(1)
  expect(sent[0].prompt.endsWith(context)).toBe(true)
  await page.reload()
  await thread(page).locator('.hb-attachment summary').click()
  await expect(thread(page).locator('.hb-preview')).toHaveText(context)
})

test('heartbeat explain sends the selected check without editing the prefilled message @touch', async ({ page, open }) => {
  await open('/?view=heartbeat')
  await page.getByRole('button', { name: 'Explain this check' }).click()
  const request = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'conversation_send')
  await page.locator('#hb-send').click()
  const { prompt } = (await request).postDataJSON()
  expect(prompt).toMatch(/^What did Heartbeat check 87 flag/)
  expect(prompt).toContain('Heartbeat check 87 at ')
  expect(prompt).toContain('venue needs a decision')
  await expect(thread(page).locator('.hb-attachment')).toBeVisible()
})

test('a branch from a Heartbeat discussion keeps the prefilled question and exact attached check', async ({ page, open }) => {
  await open('/?view=heartbeat')
  await page.getByRole('button', { name: 'Explain this check' }).click()
  const request = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'conversation_send')
  await page.locator('#hb-send').click()
  const { session, prompt } = (await request).postDataJSON()
  await branchHere(page).click()
  await expect(page.locator('#dialog .carry-text').first()).toHaveText(prompt)
  await expect(page.locator('#dialog')).toContainText('venue needs a decision')
  await clickDecision(page, 'Create branch')
  await expect(page.locator('#title')).toHaveText('Branch · Heartbeat check 87')
  control.edit(s => {
    const child = s.chats.owner.find(c => c.branch?.source === session)
    expect(child.inherited[0]).toEqual({ role: 'user', content: prompt })
  })
  await thread(page).getByText('View original reply').click()
  await expect(page.locator('#title')).toHaveText('Check 87 · Private discussion')
  await expect(thread(page).locator('.hb-attachment')).toBeVisible()
})

test('heartbeat in progress explains the deadline and never implies there is a result', async ({ page, open }) => {
  control.edit(s => {
    const grant = s.heartbeat.grant
    noChecks(s)
    Object.assign(s.heartbeat, { grant, revision: 2, status: 'running', alarm_ms: Date.now() + 60000, current: { stage: 'reading', number: 1 } })
  })
  await open('/?view=heartbeat')
  await page.getByRole('button', { name: 'What happens next?' }).click()
  await page.locator('#hb-context').click()
  await expect(page.locator('#dialog')).toContainText('Current deadline')
  await expect(page.locator('#dialog')).toContainText('first review is in progress')
  await expect(page.locator('#dialog')).not.toContainText('Next check')
})

test('heartbeat includes confirmed corrections only and excludes generated wakes', async ({ page, open }) => {
  await open('/?view=heartbeat', 'owner', () => control.edit(state => {
    noChecks(state)
    const last = state.chats.owner.find(c => c.session === reviewChat).turns.at(-1)
    last.corrections = [
      { request: 'ok', token: 'token-1', status: 'model_input', prompt: 'Use the confirmed date' },
      { request: 'saved', token: 'token-2', status: 'retained', prompt: 'Private unsent wording' },
      { request: 'pending', token: 'token-3', status: 'accepted', prompt: 'Pending wording' },
    ]
    state.chats.owner.find(c => c.turns[0].request === 'o2-1').turns[0].request = 'org-task-wake'
  }))
  await page.getByRole('button', { name: 'Review recent Threads' }).click()
  const dialog = page.locator('#dialog')
  await expect(dialog.getByLabel(/Which launch date/)).toHaveCount(0)
  await dialog.getByLabel(/March invoice/).check()
  await dialog.getByText('Preview context').click()
  const context = await dialog.locator('.hb-preview').innerText()
  expect(context).toContain('My correction · Use the confirmed date')
  expect(context).not.toMatch(/unsent wording|Pending wording|token-|sign-off/)
  const send = page.waitForRequest(r => r.url().endsWith('/api') && r.postDataJSON().op === 'conversation_send')
  await dialog.getByRole('button', { name: 'Start private review' }).click()
  expect((await send).postDataJSON().prompt.endsWith(context)).toBe(true)
})

test('heartbeat reviews only the private exchanges I choose with the exact preview @touch', async ({ page, open, isMobile }) => {
  control.edit(noChecks)
  const calls = []
  page.on('request', r => { if (r.method() === 'POST') calls.push(r.postDataJSON()) })
  await open('/?view=heartbeat')
  await page.getByRole('button', { name: 'Review recent Threads' }).click()
  const dialog = page.locator('#dialog'), start = dialog.getByRole('button', { name: 'Start private review' })
  await expect(start).toBeDisabled()
  await expect(dialog.getByRole('checkbox')).toHaveCount(3)
  await expect(dialog).not.toContainText(/offsite|board deck|travel estimate|supplier portal|press list/)
  await dialog.getByLabel(/March invoice/).check()
  await dialog.getByLabel(/Which launch date/).check()
  await dialog.getByLabel(/Which launch date/).uncheck()
  await shot(page, isMobile ? 'heartbeat-choose-phone' : 'heartbeat-choose')
  await dialog.getByText('Preview context').click()
  const context = await dialog.locator('.hb-preview').innerText()
  expect(context).toContain('Make it shorter')
  expect(context).toContain('March 30 once the PO is attached')
  expect(context).not.toMatch(/sign-off|launch date|press list|Heartbeat check/)
  expect(calls.some(c => c.op === 'conversation_send')).toBe(false)
  await start.click()
  await expect(thread(page).locator('.hb-attachment')).toBeVisible()
  const sends = calls.filter(c => c.op === 'conversation_send')
  expect(sends).toHaveLength(1)
  expect(sends[0].prompt.endsWith(context)).toBe(true)
  expect(calls.filter(c => c.op === 'space_send' || (c.op === 'attention' && c.control.op !== 'read'))).toEqual([])
  await expect(thread(page).locator('.reply')).toContainText('Review these Threads')
  await page.reload()
  await page.locator('#crumb').click()
  await expect(page.locator('#hb-continue a')).toBeVisible()
  await page.getByRole('button', { name: 'Review recent Threads' }).click()
  await expect(dialog.getByRole('checkbox')).toHaveCount(3)
  await expect(dialog).not.toContainText('Review these Threads')
})

test('heartbeat offers a way back from a legacy question with no attached result', async ({ page, open }) => {
  control.edit(s => {
    noChecks(s)
    Object.assign(s.chats.owner[1].turns[0], { request: 'hb-0-01900000-0000-7000-8000-000000000123', prompt: 'What did this check flag, and what can we verify?' })
  })
  await open('/?thread=01900000-0000-7000-8000-000000000002')
  await thread(page).getByRole('link', { name: 'No result was attached. Open Heartbeat' }).click()
  await expect(page.locator('#hb-review')).toContainText('No checks recorded')
  await expect(page.locator('#hb-prompts')).not.toContainText('Explain this check')
})

test('heartbeat keeps a setup draft separate when the first check arrives', async ({ page, open }) => {
  control.edit(noChecks)
  await open('/?view=heartbeat')
  await page.getByRole('button', { name: 'Set priorities' }).click()
  control.edit(s => {
    const at_ms = Date.now()
    s.checks.push({ revision: 4, at_ms, outcome: 'quiet', drafts: 0, waiting: 0 })
    Object.assign(s.heartbeat, { revision: 4, last: { outcome: 'quiet', at_ms } })
  })
  await page.locator('#hb-refresh').click()
  await expect(page.locator('#hb-review')).toContainText('A check arrived')
  await expect(page.locator('#hb-message')).toHaveValue(/Draft a rule/)
  await page.getByRole('button', { name: 'Latest check' }).click()
  await expect(page.locator('#hb-context')).toContainText('Check 4')
  await expect(page.locator('#hb-message')).toHaveValue('')
  await page.getByRole('button', { name: 'General draft' }).click()
  await expect(page.locator('#hb-message')).toHaveValue(/Draft a rule/)
  await page.locator('#hb-context').click()
  await expect(page.locator('#dialog')).toContainText('No check result is attached')
})

test('heartbeat requires explicit owner confirmation to pause and run a single check @touch', async ({ page, open, isMobile }) => {
  const calls = []
  page.on('request', r => { if (r.method() === 'POST') calls.push(r.postDataJSON()) })
  const changes = () => calls.filter(c => c.op === 'attention' && c.control.op !== 'read').map(c => c.control)
  await open('/?view=heartbeat')
  const dialog = page.locator('#dialog')
  await page.getByRole('button', { name: 'Pause checks' }).click()
  await dialog.getByText('Close').click()
  expect(changes()).toEqual([])
  await page.getByRole('button', { name: 'Pause checks' }).click()
  await dialog.getByRole('button', { name: 'Confirm pause' }).click()
  await expect(page.locator('.hb-next')).toContainText('Checks paused')
  await page.getByRole('button', { name: 'Set up checks' }).click()
  const start = dialog.getByRole('button', { name: 'Run one check' })
  await expect(start).toBeDisabled()
  await expect(dialog.getByRole('checkbox', { name: /unavailable/ })).toBeDisabled()
  await dialog.getByLabel(/calendar/).check()
  await expect(start).toBeEnabled()
  await shot(page, isMobile ? 'heartbeat-schedule-phone' : 'heartbeat-schedule')
  expect(changes()).toEqual([{ op: 'pause', revision: 87 }])
  await start.click()
  await expect(page.locator('.hb-next')).toContainText('Next check')
  expect(changes()).toEqual([{ op: 'pause', revision: 87 }, { op: 'enable', revision: 88, pin: { revision: 3, digest: 'a'.repeat(64) },
    policy: { interval_ms: 14400000, pages: 4, page_items: 25, attempts: 1, timeout_ms: 60000, request_bytes: 500000,
      feeds: { briefing: true, accounts: [{ account: 'calendar' }] } } }])
  expect(calls.some(c => c.op === 'memory_read' || c.op === 'conversation_send')).toBe(false)
})

test('heartbeat schedules selected sources and private Threads with a reviewed rule @touch', async ({ page, open, isMobile }) => {
  control.edit(s => { noChecks(s); s.heartbeat.setup.source = { kind: 'reader' } })
  await open('/?view=heartbeat')
  await page.getByRole('button', { name: 'Set up checks' }).click()
  const dialog = page.locator('#dialog')
  await dialog.getByLabel(/operations/).check()
  await dialog.getByLabel('Checks', { exact: true }).fill('7')
  await expect(dialog).toContainText('Choose 1 to 6 checks.')
  await expect(dialog.getByRole('button', { name: 'Start series' })).toBeDisabled()
  await dialog.getByLabel('Checks', { exact: true }).fill('3')
  await dialog.getByLabel('Minutes apart').fill('90')
  await dialog.getByText('Include private Threads').click()
  await dialog.getByLabel(/March invoice/).check()
  await dialog.getByText('Use a reviewed rule').click()
  await dialog.getByLabel('Interruption rule').selectOption({ label: 'organization · Release checklist · revision 1' })
  await expect(dialog).toContainText('Check open incidents')
  await expect(dialog).toContainText('May change after the April launch')
  await shot(page, isMobile ? 'heartbeat-series-phone' : 'heartbeat-series')
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().control?.op === 'enable')
  await dialog.getByRole('button', { name: 'Start series' }).click()
  const { policy } = (await sent).postDataJSON().control
  expect(policy).toMatchObject({ attempts: 3, interval_ms: 5400000, review_sessions: true, recent_sessions: ['01900000-0000-7000-8000-000000000001'],
    feeds: { briefing: true, accounts: [{ account: 'operations' }] }, priorities: { organization: { id: 'release-rule', revision: 1 } } })
  await page.locator('#hb-review summary').filter({ hasText: 'Schedule and sources' }).click()
  await expect(page.locator('#hb-review')).toContainText('90 min after completion')
  await expect(page.locator('#hb-review')).toContainText('3 checks')
})

test('heartbeat shows the configured GitHub repository and never adds private Threads to an issue sweep', async ({ page, open }) => {
  control.edit(s => { noChecks(s); s.heartbeat.setup.source = { kind: 'github', account: 'operations', repository: 'example/product' } })
  await open('/?view=heartbeat')
  await page.getByRole('button', { name: 'Set up checks' }).click()
  const dialog = page.locator('#dialog')
  await expect(dialog).toContainText('example/product')
  await expect(dialog).not.toContainText(/calendar|Include private Threads/)
  await dialog.getByLabel(/operations/).check()
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().control?.op === 'enable')
  await dialog.getByRole('button', { name: 'Run one check' }).click()
  const { policy } = (await sent).postDataJSON().control
  expect(policy).not.toHaveProperty('feeds')
  expect(policy).not.toHaveProperty('recent_sessions')
})

test('heartbeat setup refuses a superseded rule and empty interval without submitting', async ({ page, open }) => {
  control.edit(s => { noChecks(s); s.heartbeat.setup.source = { kind: 'reader' } })
  const changes = []
  page.on('request', r => { if (r.method() === 'POST' && r.postDataJSON().control?.op === 'enable') changes.push(r.postDataJSON()) })
  await open('/?view=heartbeat')
  await page.getByRole('button', { name: 'Set up checks' }).click()
  const dialog = page.locator('#dialog'), select = dialog.getByLabel('Interruption rule')
  await dialog.getByLabel(/calendar/).check()
  await dialog.getByLabel('Checks', { exact: true }).fill('2')
  await dialog.getByLabel('Minutes apart').fill('')
  await expect(dialog.getByRole('button', { name: 'Start series' })).toBeDisabled()
  await dialog.getByLabel('Checks', { exact: true }).fill('1')
  await expect(dialog.getByRole('button', { name: 'Run one check' })).toBeEnabled()
  await dialog.getByText('Use a reviewed rule').click()
  await expect(select.locator('option')).toHaveCount(3)
  control.edit(s => { Object.assign(s.memories['organization:'][0], { revision: 2, document: 'Different note' }) })
  await select.selectOption({ index: 1 })
  await expect(dialog).toContainText('The rule changed')
  await expect(dialog).not.toContainText('Different note')
  await expect(dialog.getByRole('button', { name: 'Run one check' })).toBeDisabled()
  expect(changes).toEqual([])
})

test('heartbeat starts a new private Thread when a member has no exchanges to review', async ({ page, open }) => {
  control.edit(noChecks)
  await open('/?view=heartbeat', 'newcomer')
  await expect(page.locator('#hb-review')).toContainText('Only shared results')
  await page.getByRole('button', { name: 'Review recent Threads' }).click()
  await expect(page.locator('#dialog')).toContainText('after a completed text exchange')
  await page.getByRole('button', { name: 'Start a private Thread' }).click()
  await expect(page.locator('#message')).toBeVisible()
  await expect(page.locator('#message')).toHaveValue('')
})

test('heartbeat explains a private reminder without including its conversation until I select it @touch', async ({ page, open }) => {
  control.edit(s => {
    const { at_ms } = s.checks[0], session = s.chats.owner[0].session
    const reminder = { kind: 'conversation', reason: 'commitment', session, revision: 4, at_ms }
    s.heartbeat.inbox = { ['session:' + session]: reminder,
      ['session:' + s.chats.owner[1].session]: { ...reminder, session: s.chats.owner[1].session, reason: 'blocker', at_ms: s.checks[1].at_ms } }
    s.heartbeat.last = { outcome: 'needs_attention', at_ms, review: [], briefing: { lines: [] } }
    s.heartbeat.findings = {}
  })
  await open('/?view=heartbeat')
  await page.locator('#hb-context').click()
  const dialog = page.locator('#dialog')
  await expect(dialog).toContainText('Private Thread reminders raised by this check · commitment')
  await expect(dialog).not.toContainText(/blocker|invoice|March 30|launch date/)
  await dialog.getByText('Close').click()
  await page.locator('#hb-review .hb-item').filter({ hasText: 'Open commitment' }).getByText('Review Thread').click()
  await expect(dialog.locator('.hb-preview')).toBeVisible()
  await expect(dialog).toContainText('Heartbeat check 87 · commitment reminder')
  await expect(dialog).toContainText('March 30 once the PO is attached')
  await expect(dialog).not.toContainText('launch date')
  const send = page.waitForRequest(r => r.method() === 'POST' && r.postDataJSON().op === 'conversation_send')
  await dialog.getByRole('button', { name: 'Start private review' }).click()
  const turn = (await send).postDataJSON()
  expect(turn.request).toMatch(/^hb-87-/)
  expect(turn.prompt).toContain('Make it shorter')
  expect(turn.prompt).not.toContain('launch date')
})

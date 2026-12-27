import type { Env } from './Host.ts'

/**
 * Pushes to GitHub as the member who asked. Each member connects their own GitHub account to the GitHub App in Settings.
 * Their user token stays sealed in the `github/<organization>` directory object and never reaches the development machine:
 * the machine pushes to a temporary branch through `/hand/git/<grant>/<repository>.git`, and this host adds the member's
 * token to that one push. The host then makes each commit again through GitHub's API as the App's bot, so GitHub signs it
 * and shows the bot as author with the member as co-author, and moves master to it with the member's token.
 */

/** `privateKey` is the App's private key, which signs commits as the App's bot. Pushes stay off without it; connecting does not need it. */
export type App = { clientId: string; clientSecret: string; repository: string; privateKey: string | null }
type Tokens = { access: string; access_expires_ms: number | null; refresh: string | null; refresh_expires_ms: number | null }
type Account = Tokens & { login: string; id: number; name: string }
type Sealed = { iv: string; data: string }
type Grant = { principal: string; expires_ms: number; used: boolean; ref: string }

// GitHub's authorize screen and a push both finish well inside these; a longer one starts again.
const stateMs = 10 * 60_000
const grantMs = 2 * 60_000
// A token this close to expiry is refreshed before a push, so it cannot lapse in flight.
const refreshMarginMs = 60_000
// One ref update with capabilities is under 1 KiB; anything near this is not a single branch creation.
const commandBytes = 65_536
const zero = '0'.repeat(40)

/** The GitHub App settings, or null when any is missing: Settings then shows no GitHub row and the agent gets no push tool. */
export function app(env: Env): App | null {
  if (!env.GITHUB_APP || !env.GITHUB_APP_SECRET) return null
  const value = JSON.parse(env.GITHUB_APP) as { client_id?: unknown; repository?: unknown }
  if (typeof value.client_id !== 'string' || !value.client_id || typeof value.repository !== 'string' || !/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(value.repository))
    throw new Error('Invalid GITHUB_APP')
  return { clientId: value.client_id, clientSecret: env.GITHUB_APP_SECRET, repository: value.repository, privateKey: env.GITHUB_APP_PRIVATE_KEY || null }
}

const encoder = new TextEncoder()
const base64url = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes)).replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '')
const random = () => base64url(crypto.getRandomValues(new Uint8Array(32)))
const digest = async (text: string) => base64url(new Uint8Array(await crypto.subtle.digest('SHA-256', encoder.encode(text))))

async function key(env: Env) {
  const material = await crypto.subtle.importKey('raw', encoder.encode(env.PLAN_SECRET), 'HKDF', false, ['deriveKey'])
  return crypto.subtle.deriveKey({ name: 'HKDF', hash: 'SHA-256', salt: new Uint8Array(0), info: encoder.encode('github-user-token') },
    material, { name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt'])
}
async function seal(env: Env, account: Account): Promise<Sealed> {
  const iv = crypto.getRandomValues(new Uint8Array(12))
  const data = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, await key(env), encoder.encode(JSON.stringify(account))))
  return { iv: base64url(iv), data: base64url(data) }
}
async function unseal(env: Env, sealed: Sealed): Promise<Account> {
  const bytes = (text: string) => Uint8Array.from(atob(text.replaceAll('-', '+').replaceAll('_', '/')), char => char.charCodeAt(0))
  const plain = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: bytes(sealed.iv) }, await key(env), bytes(sealed.data))
  return JSON.parse(new TextDecoder().decode(plain)) as Account
}

async function exchange(settings: App, fields: Record<string, string>): Promise<Tokens> {
  const response = await fetch('https://github.com/login/oauth/access_token', { method: 'POST', redirect: 'manual',
    headers: { accept: 'application/json', 'content-type': 'application/x-www-form-urlencoded', 'user-agent': 'org-harness' },
    body: new URLSearchParams({ client_id: settings.clientId, client_secret: settings.clientSecret, ...fields }) })
  const body = await response.json().catch(() => null) as { access_token?: unknown; expires_in?: unknown; refresh_token?: unknown; refresh_token_expires_in?: unknown; error?: unknown } | null
  if (!response.ok || typeof body?.access_token !== 'string') throw new Error(`GitHub refused the token request${typeof body?.error === 'string' ? ` (${body.error.slice(0, 80)})` : ''}.`)
  const at = (seconds: unknown) => typeof seconds === 'number' ? Date.now() + seconds * 1000 : null
  return { access: body.access_token, access_expires_ms: at(body.expires_in), refresh: typeof body.refresh_token === 'string' ? body.refresh_token : null, refresh_expires_ms: at(body.refresh_token_expires_in) }
}

/** The member's GitHub connection, kept by the `github/<organization>` directory object. */
export function store(storage: DurableObjectStorage, env: Env) {
  const settings = () => {
    const found = app(env)
    if (!found) throw new Error('GitHub is not configured on this host.')
    return found
  }
  const accountKey = (principal: string) => `github:account:${principal}`
  const read = async (principal: string) => {
    const sealed = await storage.get<Sealed>(accountKey(principal))
    return sealed ? unseal(env, sealed) : null
  }
  // GitHub rotates the refresh token at each use, so one refresh per member runs at a time.
  const refreshing = new Map<string, Promise<Account | null>>()
  const fresh = (principal: string) => {
    const running = refreshing.get(principal)
    if (running) return running
    const work = (async () => {
      const account = await read(principal)
      if (!account || account.access_expires_ms === null || account.access_expires_ms - Date.now() > refreshMarginMs) return account
      if (!account.refresh || (account.refresh_expires_ms !== null && account.refresh_expires_ms <= Date.now())) return null
      const next: Account = { ...account, ...await exchange(settings(), { grant_type: 'refresh_token', refresh_token: account.refresh }) }
      await storage.put(accountKey(principal), await seal(env, next))
      return next
    })().finally(() => refreshing.delete(principal))
    refreshing.set(principal, work)
    return work
  }
  return {
    /** Starts the authorization at GitHub for this member. The state and PKCE verifier stay here. */
    async begin(principal: string, callback: string) {
      const found = settings(), state = random(), verifier = random()
      await storage.put(`github:state:${state}`, { principal, verifier, callback, expires_ms: Date.now() + stateMs })
      const url = new URL('https://github.com/login/oauth/authorize')
      url.search = new URLSearchParams({ client_id: found.clientId, redirect_uri: callback, state, code_challenge: await digest(verifier), code_challenge_method: 'S256' }).toString()
      return url.toString()
    },
    /** Finishes the authorization for the member who started it, and stores their sealed token. */
    async finish(principal: string, state: string, code: string) {
      const key = `github:state:${state}`
      const started = await storage.get<{ principal: string; verifier: string; callback: string; expires_ms: number }>(key)
      await storage.delete(key)
      if (!started || started.principal !== principal || started.expires_ms < Date.now()) throw new Error('This GitHub sign-in expired or belongs to another member.')
      const tokens = await exchange(settings(), { code, redirect_uri: started.callback, code_verifier: started.verifier })
      const response = await fetch('https://api.github.com/user', { redirect: 'manual',
        headers: { authorization: `Bearer ${tokens.access}`, accept: 'application/vnd.github+json', 'user-agent': 'org-harness', 'x-github-api-version': '2022-11-28' } })
      const user = await response.json().catch(() => null) as { login?: unknown; id?: unknown; name?: unknown } | null
      if (!response.ok || typeof user?.login !== 'string' || typeof user.id !== 'number') throw new Error('GitHub did not return the account.')
      await storage.put(accountKey(principal), await seal(env, { ...tokens, login: user.login, id: user.id, name: typeof user.name === 'string' && user.name.trim() ? user.name.trim() : user.login }))
      return user.login
    },
    async account(principal: string) {
      if (!app(env)) return { available: false, login: null }
      return { available: true, login: (await read(principal))?.login ?? null }
    },
    /** Forgets the member's token and asks GitHub to revoke the authorization. A failed revoke still forgets it here. */
    async disconnect(principal: string) {
      const account = await read(principal)
      await storage.delete(accountKey(principal))
      if (account) {
        const found = settings()
        await fetch(`https://api.github.com/applications/${found.clientId}/grant`, { method: 'DELETE', redirect: 'manual',
          headers: { authorization: `Basic ${btoa(`${found.clientId}:${found.clientSecret}`)}`, accept: 'application/vnd.github+json', 'user-agent': 'org-harness', 'content-type': 'application/json' },
          body: JSON.stringify({ access_token: account.access }) }).catch(() => {})
      }
      return { available: true, login: null }
    },
    /**
     * Issues the one-use push grant for a member's turn, with the temporary branch it may create.
     * Returns null when the member has not connected GitHub or their authorization lapsed.
     */
    async grant(principal: string) {
      const account = await fresh(principal)
      if (!account) return null
      const grant = random(), ref = `remorse-agent/push-${(await digest(grant)).slice(0, 12)}`
      await storage.put(`github:grant:${await digest(grant)}`, { principal, expires_ms: Date.now() + grantMs, used: false, ref } satisfies Grant)
      return { grant, ref, login: account.login }
    },
    /** The member's token and the grant's branch for one request of a push. `consume` marks the grant used, so it authorizes one receive-pack only. */
    async redeem(grant: string, consume: boolean): Promise<{ token: string; ref: string } | null> {
      const key = `github:grant:${await digest(grant)}`
      const found = await storage.get<Grant>(key)
      if (!found || found.used || found.expires_ms < Date.now()) return null
      if (consume) await storage.put(key, { ...found, used: true })
      const token = (await fresh(found.principal))?.access
      return token ? { token, ref: found.ref } : null
    },
    /**
     * Makes the commits on the temporary branch again on top of master as the App's bot, with the member as co-author, moves
     * master to them with the member's token, and deletes the branch. Returns the new master and each new commit.
     */
    async publish(principal: string, ref: string) {
      const found = settings(), account = await fresh(principal)
      if (!account) throw new Error('The GitHub connection lapsed before the push finished. Connect GitHub in Settings again.')
      return publish(found, { ref, userToken: account.access, coauthor: `${account.name} <${account.id}+${account.login}@users.noreply.github.com>` })
    },
    async revoke(grant: string) { await storage.delete(`github:grant:${await digest(grant)}`) },
  }
}

/**
 * The command the machine runs for one push, as the agent user in its checkout: it pushes HEAD to the grant's temporary
 * branch. The output never repeats the URL, which holds the grant.
 */
export function command(url: string, ref: string): string[] {
  const script = `cd "$HOME/work/remorse" || exit 10
url=$1
if [ -n "$(git status --porcelain)" ]; then echo "The checkout ~/work/remorse has uncommitted changes. Commit or discard them, then push again."; exit 11; fi
git fetch -q origin master 2>&1 || exit 12
base=$(git rev-parse FETCH_HEAD)
if ! git merge-base --is-ancestor "$base" HEAD; then echo "HEAD does not contain origin/master. Rebase onto origin/master, run the checks, then push again."; exit 13; fi
if [ "$(git rev-parse HEAD)" = "$base" ]; then echo "Nothing to push: HEAD is origin/master."; exit 14; fi
out=$(git -c credential.helper= -c core.hooksPath=/dev/null push -q "$url" "HEAD:refs/heads/$2" 2>&1)
status=$?
[ -z "$out" ] || printf "%s\\n" "$out" | sed "s#$url#the push URL#g"
[ $status -eq 0 ] || exit 16`
  return ['sudo', '-n', '-u', 'agent', '-H', '--', 'sh', '-c', script, 'push', url, ref]
}

/** Moves the machine's checkout to the published master, only while HEAD is still what it pushed. */
export function settle(pushed: string): string[] {
  const script = `cd "$HOME/work/remorse" || exit 10
git fetch -q origin master 2>&1 || exit 12
[ "$(git rev-parse HEAD)" = "$1" ] || exit 17
git reset -q --hard FETCH_HEAD`
  return ['sudo', '-n', '-u', 'agent', '-H', '--', 'sh', '-c', script, 'settle', pushed]
}

/**
 * Forwards one push from the machine to GitHub with the member's token. Only `info/refs` for receive-pack and one
 * `git-receive-pack` that creates the grant's temporary branch pass; the receive-pack uses the grant up.
 */
export async function route(request: Request, env: Env, path: string, redeem: (grant: string, consume: boolean) => Promise<{ token: string; ref: string } | null>): Promise<Response> {
  const refuse = (status: number, text: string) => new Response(text + '\n', { status, headers: { 'content-type': 'text/plain; charset=utf-8', 'cache-control': 'no-store' } })
  const settings = app(env)
  const match = /^([A-Za-z0-9_-]{43})\/([A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+)\.git\/(info\/refs|git-receive-pack)$/.exec(path)
  if (!settings || !match || match[2] !== settings.repository) return refuse(404, 'Not found')
  const [, grant, repository, service] = match as unknown as [string, string, string, string]
  const url = new URL(request.url)
  const pack = service === 'git-receive-pack'
  if (pack ? request.method !== 'POST' || url.search || request.headers.get('content-type') !== 'application/x-git-receive-pack-request'
    : request.method !== 'GET' || url.search !== '?service=git-receive-pack') return refuse(404, 'Not found')
  const expired = () => refuse(403, 'This push grant expired or was used. Ask the agent to push again.')
  const granted = await redeem(grant, false)
  if (!granted) return expired()
  let body: ReadableStream<Uint8Array> | null = null
  if (pack) {
    if (!request.body) return refuse(400, 'Push body required')
    const read = await commands(request.body).catch(() => null)
    if (!read) return refuse(400, 'Invalid push request')
    const [only] = read.lines
    const update = read.lines.length === 1 && only ? /^([0-9a-f]{40}) ([0-9a-f]{40}) (refs\/heads\/[^\0\n]+)(?:\0[^\n]*)?\n?$/.exec(only) : null
    if (!update || update[1] !== zero || update[2] === zero || update[3] !== `refs/heads/${granted.ref}`) {
      await read.rest.cancel()
      return refuse(403, 'Only the creation of this push\'s own branch may be pushed.')
    }
    body = read.body
  }
  const token = pack ? (await redeem(grant, true))?.token : granted.token
  if (!token) {
    await body?.cancel()
    return expired()
  }
  const upstream = await fetch(`https://github.com/${repository}.git/${service}${url.search}`, { method: request.method, redirect: 'manual', body,
    headers: { authorization: `Basic ${btoa(`x-access-token:${token}`)}`, 'user-agent': 'git/org-harness',
      ...(pack ? { 'content-type': 'application/x-git-receive-pack-request', accept: 'application/x-git-receive-pack-result' } : {}) } })
  return new Response(upstream.body, { status: upstream.status, headers: { 'content-type': upstream.headers.get('content-type') ?? 'application/octet-stream', 'cache-control': 'no-store' } })
}

/** Reads the pkt-line commands that open a receive-pack request, up to the flush packet, and returns the whole body again. */
async function commands(stream: ReadableStream<Uint8Array>) {
  const rest = stream.getReader()
  const lines: string[] = []
  let head = new Uint8Array(0), at = 0
  for (;;) {
    while (head.length - at >= 4) {
      const size = Number.parseInt(new TextDecoder().decode(head.subarray(at, at + 4)), 16)
      if (!Number.isInteger(size) || (size !== 0 && size < 4)) throw new Error('invalid pkt-line')
      if (size === 0) {
        const buffered = head
        const body = new ReadableStream<Uint8Array>({
          start(controller) { controller.enqueue(buffered) },
          async pull(controller) { const next = await rest.read(); if (next.done) controller.close(); else controller.enqueue(next.value) },
          cancel(reason) { return rest.cancel(reason) },
        })
        return { lines, body, rest }
      }
      if (head.length - at < size) break
      lines.push(new TextDecoder().decode(head.subarray(at + 4, at + size)))
      at += size
    }
    if (head.length > commandBytes) throw new Error('push commands too large')
    const next = await rest.read()
    if (next.done) throw new Error('push commands ended early')
    const joined = new Uint8Array(head.length + next.value.length)
    joined.set(head)
    joined.set(next.value, head.length)
    head = joined
  }
}

/** GitHub's REST API with one token. A failure throws with GitHub's message, never the token. */
async function rest(token: string, method: string, path: string, body?: unknown) {
  const response = await fetch(`https://api.github.com${path}`, { method, redirect: 'manual',
    headers: { authorization: `Bearer ${token}`, accept: 'application/vnd.github+json', 'user-agent': 'org-harness', 'x-github-api-version': '2022-11-28',
      ...(body === undefined ? {} : { 'content-type': 'application/json' }) },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }) })
  if (response.status === 204) return null
  const value = await response.json().catch(() => null) as { message?: unknown } | null
  if (!response.ok) throw new Error(`GitHub refused ${method} ${path.replace(/^\/repos\/[^/]+\/[^/]+/, '')} (${response.status}${typeof value?.message === 'string' ? `: ${value.message.slice(0, 160)}` : ''}).`)
  return value as Record<string, any>
}

/** An installation token for the App's bot, limited to contents on the one repository. */
async function installationToken(app: App) {
  const now = Math.floor(Date.now() / 1000)
  const part = (value: unknown) => base64url(encoder.encode(JSON.stringify(value)))
  const unsigned = `${part({ alg: 'RS256', typ: 'JWT' })}.${part({ iat: now - 60, exp: now + 540, iss: app.clientId })}`
  const key = await crypto.subtle.importKey('pkcs8', pkcs8(app.privateKey!), { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-256' }, false, ['sign'])
  const jwt = `${unsigned}.${base64url(new Uint8Array(await crypto.subtle.sign('RSASSA-PKCS1-v1_5', key, encoder.encode(unsigned))))}`
  const { id } = await rest(jwt, 'GET', `/repos/${app.repository}/installation`) as { id: number }
  const name = app.repository.split('/')[1]!
  return (await rest(jwt, 'POST', `/app/installations/${id}/access_tokens`, { repositories: [name], permissions: { contents: 'write' } }) as { token: string }).token
}

/** The App's private key as PKCS #8. GitHub issues PKCS #1 (`BEGIN RSA PRIVATE KEY`), which WebCrypto cannot import. */
function pkcs8(pem: string) {
  const der = Uint8Array.from(atob(pem.replace(/-----[^-]+-----|\s/g, '')), char => char.charCodeAt(0))
  if (!pem.includes('BEGIN RSA PRIVATE KEY')) return der
  const length = (n: number) => n < 128 ? [n] : n < 256 ? [0x81, n] : n < 65536 ? [0x82, n >> 8, n & 255] : [0x83, n >> 16, (n >> 8) & 255, n & 255]
  const octets = [0x04, ...length(der.length)]
  const head = [0x02, 0x01, 0x00, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00]
  const inner = head.length + octets.length + der.length
  return new Uint8Array([0x30, ...length(inner), ...head, ...octets, ...der])
}

/** Adds the co-author trailer to a commit message, after any trailers it already has. */
export function coauthored(message: string, coauthor: string) {
  const text = message.replace(/\s+$/, '')
  const line = `Co-authored-by: ${coauthor}`
  if (text.split('\n').includes(line)) return text + '\n'
  const last = text.split('\n\n').at(-1) ?? ''
  const trailers = text.includes('\n\n') && last.split('\n').every(entry => /^[A-Za-z][A-Za-z0-9-]*: /.test(entry))
  return `${text}${trailers ? '\n' : '\n\n'}${line}\n`
}

async function publish(app: App, options: { ref: string; userToken: string; coauthor: string }) {
  const bot = await installationToken(app)
  const repo = `/repos/${app.repository}`
  try {
    const compared = await rest(bot, 'GET', `${repo}/compare/master...${encodeURIComponent(options.ref)}`) as {
      behind_by: number; total_commits: number; merge_base_commit: { sha: string }; commits: { sha: string; commit: { message: string; tree: { sha: string } } }[] }
    if (compared.behind_by !== 0) throw new Error('master moved since the machine fetched it. Rebase onto origin/master, run the checks, then push again.')
    if (compared.total_commits !== compared.commits.length) throw new Error(`The push holds ${compared.total_commits} commits; at most ${compared.commits.length} go in one push.`)
    let parent = compared.merge_base_commit.sha
    const made: { sha: string; subject: string }[] = []
    for (const { commit } of compared.commits) {
      // No author or committer: GitHub records the App's bot for both and signs the commit.
      const created = await rest(bot, 'POST', `${repo}/git/commits`, { message: coauthored(commit.message, options.coauthor), tree: commit.tree.sha, parents: [parent] }) as { sha: string }
      parent = created.sha
      made.push({ sha: created.sha, subject: commit.message.split('\n')[0]! })
    }
    // The member moves master, so the push is theirs; force false keeps it a fast-forward.
    await rest(options.userToken, 'PATCH', `${repo}/git/refs/heads/master`, { sha: parent, force: false })
    return { head: parent, pushed: compared.commits.at(-1)!.sha, commits: made }
  } finally {
    await rest(bot, 'DELETE', `${repo}/git/refs/heads/${options.ref}`).catch(error => console.error('push branch not deleted:', error instanceof Error ? error.message : 'error'))
  }
}

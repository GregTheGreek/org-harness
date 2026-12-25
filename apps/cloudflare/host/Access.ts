// Verifies the token that Cloudflare Access adds to every request it admits.
// The Worker does not trust the edge alone: it checks signature, issuer, audience and time itself.

export type Identity = { email: string; subject: string; expires: number }

type Jwk = JsonWebKey & { kid?: string }
type Options = {
  /** Issuer, for example `https://team.cloudflareaccess.com`. Loopback `http:` is accepted for local checks only. */
  issuer: string
  /** Application audience tag of the Access application. */
  audience: string
  fetch?: typeof fetch
  now?: () => number
}

const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: false })
const keyLifetimeMs = 10 * 60_000

function bytes(part: string): Uint8Array {
  if (!/^[A-Za-z0-9_-]+$/.test(part)) throw new Error('token encoding')
  const binary = atob(part.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - (part.length % 4)) % 4))
  return Uint8Array.from(binary, char => char.charCodeAt(0))
}

export function create(options: Options) {
  const issuer = new URL(options.issuer)
  const loopback = issuer.protocol === 'http:' && ['127.0.0.1', 'localhost', '[::1]'].includes(issuer.hostname)
  if (issuer.protocol !== 'https:' && !loopback) throw new Error('Access issuer must use HTTPS')
  if (issuer.pathname !== '/' || issuer.search || issuer.hash) throw new Error('Access issuer must be an origin')
  if (!options.audience) throw new Error('Access audience required')
  const send = options.fetch ?? fetch
  const now = options.now ?? Date.now
  let keys: { at: number; byId: Map<string, CryptoKey> } | undefined

  async function load(): Promise<Map<string, CryptoKey>> {
    // A redirect is not followed: it has a 3xx status, so the next line rejects it.
    const response = await send(new URL('/cdn-cgi/access/certs', issuer), { redirect: 'manual' })
    if (!response.ok) throw new Error('Access keys unavailable')
    const body = await response.json() as { keys?: Jwk[] }
    const byId = new Map<string, CryptoKey>()
    for (const jwk of body.keys ?? []) {
      if (!jwk.kid || jwk.kty !== 'RSA') continue
      byId.set(jwk.kid, await crypto.subtle.importKey('jwk', jwk, { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-256' }, false, ['verify']))
    }
    if (byId.size === 0) throw new Error('Access keys unavailable')
    keys = { at: now(), byId }
    return byId
  }

  async function key(id: string): Promise<CryptoKey | undefined> {
    if (keys && now() - keys.at < keyLifetimeMs && keys.byId.has(id)) return keys.byId.get(id)
    // Unknown or old key: Access rotates keys, so read the current set. Unknown key IDs cannot force a read more than one time in 30 s.
    if (keys && now() - keys.at < 30_000) return keys.byId.get(id)
    return (await load()).get(id)
  }

  return {
    /** Returns the identity of a valid token, or `null`. Throws only when the key service cannot be read. */
    async verify(token: string | null): Promise<Identity | null> {
      if (!token || token.length > 8192) return null
      const parts = token.split('.')
      if (parts.length !== 3) return null
      let header: { alg?: unknown; kid?: unknown }, claims: Record<string, unknown>, signature: Uint8Array
      try {
        header = JSON.parse(decoder.decode(bytes(parts[0]!)))
        claims = JSON.parse(decoder.decode(bytes(parts[1]!)))
        signature = bytes(parts[2]!)
      } catch { return null }
      if (header.alg !== 'RS256' || typeof header.kid !== 'string') return null
      const verifier = await key(header.kid)
      if (!verifier) return null
      const signed = new TextEncoder().encode(parts[0] + '.' + parts[1])
      if (!await crypto.subtle.verify('RSASSA-PKCS1-v1_5', verifier, signature, signed)) return null
      const seconds = Math.floor(now() / 1000)
      const audience = Array.isArray(claims.aud) ? claims.aud : [claims.aud]
      if (claims.iss !== issuer.origin || !audience.includes(options.audience)) return null
      if (typeof claims.exp !== 'number' || claims.exp <= seconds) return null
      if (typeof claims.nbf === 'number' && claims.nbf > seconds + 60) return null
      // Service tokens carry no email. This host admits people only.
      if (typeof claims.email !== 'string' || !claims.email || typeof claims.sub !== 'string' || !claims.sub) return null
      return { email: claims.email.toLowerCase(), subject: claims.sub, expires: claims.exp }
    },
  }
}

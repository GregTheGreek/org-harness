import * as Host from './Host.ts'
import type { Env } from './Host.ts'

/** One image a member attached to a message, named by the SHA-256 of its bytes. */
export type Image = { id: string; type: string; bytes: Uint8Array }
/** Where a chat's images live: a private chat's own session, or the space. */
export type Chat = { session: string } | { space: string }

// The formats both providers accept, by their leading bytes. WebP is a RIFF container whose form type is `WEBP`.
const signatures: [string, number[], number][] = [
  ['image/png', [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0],
  ['image/jpeg', [0xff, 0xd8, 0xff], 0],
  ['image/gif', [0x47, 0x49, 0x46, 0x38], 0],
  ['image/webp', [0x57, 0x45, 0x42, 0x50], 8],
]
function sniff(bytes: Uint8Array): string | null {
  for (const [type, magic, at] of signatures)
    if (magic.every((byte, i) => bytes[at + i] === byte) && (type !== 'image/webp' || String.fromCharCode(...bytes.subarray(0, 4)) === 'RIFF')) return type
  return null
}

const dataPattern = /^data:image\/[a-z0-9.+-]+;base64,([A-Za-z0-9+/]*={0,2})$/

/** The images a send carries, as data URLs, within Host.imagePolicy. The type comes from the bytes, not the URL. */
export async function read(value: unknown): Promise<Image[] | { error: string }> {
  if (value === undefined) return []
  const { images, bytes } = Host.imagePolicy
  if (!Array.isArray(value) || value.length > images) return { error: `Attach up to ${images} images.` }
  const read: Image[] = []
  for (const url of value) {
    const data = typeof url === 'string' ? url.match(dataPattern)?.[1] : undefined
    if (data === undefined || data.length % 4) return { error: 'Images must be PNG, JPEG, GIF or WebP.' }
    const decoded = Uint8Array.from(atob(data), c => c.charCodeAt(0))
    const type = sniff(decoded)
    if (!type) return { error: 'Images must be PNG, JPEG, GIF or WebP.' }
    if (decoded.byteLength > bytes) return { error: `Each image must be at most ${Math.floor(bytes / 1024)} KB.` }
    const id = [...new Uint8Array(await crypto.subtle.digest('SHA-256', decoded))].map(b => b.toString(16).padStart(2, '0')).join('')
    read.push({ id, type, bytes: decoded })
  }
  return read
}

/** The image as the model reads it: a base64 data URL. */
export function dataUrl(image: Image): string {
  let binary = ''
  for (let at = 0; at < image.bytes.byteLength; at += 0x8000) binary += String.fromCharCode(...image.bytes.subarray(at, at + 0x8000))
  return `data:${image.type};base64,${btoa(binary)}`
}

/**
 * The object that stores a chat's images. A private chat keeps them in its own session object. A space keeps them in an
 * object named for the space, which no session ID can name, so they outlive its agent sessions.
 */
export function store(env: Env, chat: Chat) {
  return Host.session(env, 'session' in chat ? chat.session : `space:${chat.space}`)
}

/** Adds each message's image IDs, as `images`, to the messages that have any. */
export function label(messages: { request: string; images?: string[] }[], attached: Map<string, string[]>) {
  for (const message of messages) { const images = attached.get(message.request); if (images) message.images = images }
}

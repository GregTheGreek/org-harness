type Result = { text: string } | { status: 400 | 413; error: string }

export async function read(request: Request, limit: number, errors: { tooLarge: string; invalid: string }): Promise<Result> {
  const reader = request.body?.getReader()
  if (!reader) return { status: 400, error: 'Command required' }
  const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: false })
  let bytes = 0
  let text = ''
  try {
    for (;;) {
      const next = await reader.read()
      if (next.done) return { text: text + decoder.decode() }
      bytes += next.value.byteLength
      if (bytes > limit) {
        await reader.cancel().catch(() => {})
        return { status: 413, error: errors.tooLarge }
      }
      text += decoder.decode(next.value, { stream: true })
    }
  } catch {
    return { status: 400, error: errors.invalid }
  } finally {
    reader.releaseLock()
  }
}

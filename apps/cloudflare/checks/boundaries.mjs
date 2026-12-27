import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'

const sdk = await Fs.realpath('../../vendor/nanocode-ts')
Assert.equal(await Fs.realpath('node_modules/nanocode-ts'), sdk)
for (const dir of ['host', 'src', 'checks']) {
  for (const file of await Fs.readdir(dir, { recursive: true })) {
    if (!/\.(ts|mjs)$/.test(file)) continue
    const path = Path.join(dir, file)
    const source = await Fs.readFile(path, 'utf8')
    for (const [, specifier] of source.matchAll(/\b(?:from\s*|import\s*\(?\s*)['"]([^'"]+)['"]/g)) {
      Assert.doesNotMatch(specifier, /(?:\.deps\/|vendor\/|cloudflare-sdk\/|nanocode-ts\/(?:src|dist)\/)/, path)
      if (specifier.startsWith('nanocode-ts/')) import.meta.resolve(specifier)
    }
    if (dir !== 'checks')
      Assert.doesNotMatch(source, /\bAgentRuntime\.instantiate\(|\bruntime\.(submit|drive)\(/, path)
  }
}
console.log('PASS Cloudflare uses the pinned SDK package and delegates native request execution')

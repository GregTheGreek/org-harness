// Esbuild plugin that bundles the chat client: `import files from 'harness:ui'` yields every
// .html, .css and .js file in apps/ui by name, read at build time. The Worker serves them after Access sign-in.
// index.html carries the commit being built, or nothing when the checkout has no git history.
import * as Child from 'node:child_process'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import * as Url from 'node:url'

const dir = Path.resolve(Path.dirname(Url.fileURLToPath(import.meta.url)), '../../ui')

export const plugin = { name: 'harness-ui', setup(build) {
  build.onResolve({ filter: /^harness:ui$/ }, () => ({ path: dir, namespace: 'harness-ui' }))
  build.onLoad({ filter: /.*/, namespace: 'harness-ui' }, async () => {
    const files = {}
    for (const name of (await Fs.readdir(dir)).sort())
      if (/^[a-z0-9-]+\.(html|css|js)$/.test(name)) files[name] = await Fs.readFile(Path.join(dir, name), 'utf8')
    if (!files['index.html']) throw new Error('apps/ui/index.html is missing')
    let commit = ''
    try { commit = Child.execFileSync('git', ['-C', dir, 'rev-parse', 'HEAD'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim() } catch (_) { /* not a git checkout */ }
    if (/^[0-9a-f]{40}$/.test(commit)) files['index.html'] = files['index.html'].replace('<meta name="commit" content="">', `<meta name="commit" content="${commit}">`)
    return { contents: `export default ${JSON.stringify(files)}`, loader: 'js', watchDirs: [dir] }
  })
} }

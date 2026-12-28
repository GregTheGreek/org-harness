// The response half of the mock's contract. `record.mjs` drives the real local server and keeps only the shape of each
// reply: every field path with the JSON types seen there, and `?` when some replies left it out. No values are kept.
// `contract.test.mjs` then requires every mock reply to fit the recorded shape of its op.

// Objects keyed by IDs rather than field names. Their keys are recorded as `*`.
const MAPS = [/\.records\.(candidates|sources|attention|reminders|coverage|source_revisions)$/, /\.sweep\.(source_revisions|coverage)$/, /^team\.members$/, /^snapshot\.people$/, /^space_learning\.candidates$/]
const kind = v => v === null ? 'null' : Array.isArray(v) ? 'array' : typeof v

// Path to {types, count, objects}: how often the path was set, with which types, and how many of those were field objects.
export function collect(into, value, path) {
  const entry = into[path] ||= { types: [], count: 0, objects: 0 }
  entry.count++
  if (!entry.types.includes(kind(value))) entry.types.push(kind(value))
  if (Array.isArray(value)) for (const item of value) collect(into, item, `${path}[]`)
  else if (value && typeof value === 'object') {
    const map = MAPS.some(p => p.test(path))
    if (!map) entry.objects++
    for (const [key, item] of Object.entries(value)) collect(into, item, `${path}.${map ? '*' : key}`)
  }
  return into
}
const parentOf = path => path.endsWith('[]') || !path.includes('.') ? null : path.slice(0, path.lastIndexOf('.'))
const optional = (collected, path) => { const parent = parentOf(path); return !!parent && collected[path].count < collected[parent].objects }

// The committed form: path to types, with `?` on fields that some recorded replies left out.
export function finish(collected) {
  const out = {}
  for (const path of Object.keys(collected).sort()) out[path] = [...collected[path].types].sort().join('|') + (optional(collected, path) ? '?' : '')
  return out
}

// Problems with one reply against a recorded shape: fields the server never sent, other types, and fields the server always sends.
export function misfits(shape, value, root) {
  const got = collect({}, value, root), problems = []
  for (const [path, { types }] of Object.entries(got)) {
    if (!shape[path]) { problems.push(`${path}: not in the recorded reply`); continue }
    const allowed = shape[path].replace('?', '').split('|')
    for (const t of types) if (!allowed.includes(t)) problems.push(`${path}: ${t}, recorded ${shape[path]}`)
  }
  for (const [path, spec] of Object.entries(shape)) {
    const parent = parentOf(path)
    if (spec.endsWith('?') || !parent || !got[parent]?.objects) continue
    if ((got[path]?.count || 0) < got[parent].objects) problems.push(`${path}: missing, the server always sends it`)
  }
  return problems
}

// The Claude plan sign-in page. The desk's Settings view opens it. Server-rendered, no script.
const escape = (text: string) => text.replace(/[&<>"']/g, char => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[char]!)

const style = 'body{font:16px/1.5 system-ui,sans-serif;max-width:46rem;margin:2rem auto;padding:0 1rem;color:#1c1c1c;background:#fafaf7}' +
  'h1{font-size:1.4rem}a{color:#0b4f8a}input,button{font:inherit;padding:.4rem .6rem;max-width:100%}label{display:block;margin-top:.6rem}' +
  '@media(prefers-color-scheme:dark){body{color:#e8e8e3;background:#151515}a{color:#8cc4ff}}'

// Referrer-Policy same-origin: with no-referrer the browser sends "Origin: null" on the form and the Worker refuses it.
const headers = { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store', 'referrer-policy': 'same-origin', 'x-content-type-options': 'nosniff',
  'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'" }

/** Open the Claude page, then paste the code it shows. */
export function page(authorizationUrl: string): Response {
  if (!authorizationUrl.startsWith('https://')) throw new Error('Unexpected sign-in address')
  return new Response(`<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Connect the Claude plan</title><style>${style}</style></head><body><main>` +
    `<h1>Connect the Claude plan</h1><p>1. <a href="${escape(authorizationUrl)}" target="_blank" rel="noopener noreferrer">Open the Claude sign-in page</a> and approve.</p>` +
    `<form method="post" action="/model/complete"><label for="code">2. Paste the code that the page shows</label><input id="code" name="code" autocomplete="off" required size="48"> <button>Connect</button></form>` +
    `<p><a href="/">Back to the desk</a></p></main></body></html>`, { headers })
}

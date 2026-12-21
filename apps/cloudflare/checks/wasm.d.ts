declare module '*.wasm' {
  const module: WebAssembly.Module
  export default module
}

declare module 'workerd' {
  const executable: string | { default: string }
  export default executable
}

declare module '*.html' { const text: string; export default text }
declare module '*.css' { const text: string; export default text }
declare module '*.js.txt' { const text: string; export default text }

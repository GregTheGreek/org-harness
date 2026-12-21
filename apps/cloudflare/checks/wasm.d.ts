declare module '*.wasm' {
  const module: WebAssembly.Module
  export default module
}

declare module 'workerd' {
  const executable: string | { default: string }
  export default executable
}

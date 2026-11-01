declare module 'claude-code' {
  // This mod declares no `$.state`. A ref is a hash of the graph it names,
  // computed by the engine, so there is nothing to keep; see `Graph::ref_of`.
  interface PluginState {}
}

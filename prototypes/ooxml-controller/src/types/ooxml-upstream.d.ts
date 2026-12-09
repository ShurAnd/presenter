// Runtime-only alias: Vite maps this specifier to the installed ooxml-ui/pptx
// entry so the local runtime wrapper can re-export the upstream surface.
declare module 'ooxml-ui/pptx-upstream' {
  export * from 'ooxml-ui/pptx';
}

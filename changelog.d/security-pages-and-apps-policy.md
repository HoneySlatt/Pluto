- Agents' published pages and the Design surface load nothing from outside themselves and reach
  no network: a page that loads a script, a stylesheet or a font from a CDN shows without it.
- MCP apps reach only the origins their `_meta.ui.csp` declares, for the use declared, as the MCP
  Apps specification requires; with none declared, no network at all.

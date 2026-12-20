# Vendored swagger-ui-dist 5.36.0

These files are the build output of [`swagger-ui-dist`
5.36.0](https://www.npmjs.com/package/swagger-ui-dist) (Apache-2.0, copyright
Swagger / SmartBear Software), downloaded from:

`https://registry.npmjs.org/swagger-ui-dist/-/swagger-ui-dist-5.36.0.tgz`

They are embedded verbatim (`include_str!`) into the binary and inlined into
every Swagger-format HTML documentation export, so the exported page needs no
network access.

- `swagger-ui-bundle.js` — the full renderer with its dependencies inlined.
- `swagger-ui.css` — its stylesheet.
- `swagger-ui-bundle.js.LICENSE.txt` — the webpack-extracted license notices
  of the bundle (the minified file keeps its `/*! For license information ... */`
  header, which satisfies attribution in the exported HTML).

## Upgrading

Replace all three files with the new version's build output (same names),
update this README, the version comment next to the `include_str!` calls in
`crates/apicat-core/src/docs.rs`, and re-check the inline-script escaping
there (`<!--`, `</script`, `</style`) against the new bundle.

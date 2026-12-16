# Third-Party Licenses & Attribution

This project is an independent Rust reimplementation inspired by and compatible with
[spicetify/cli](https://github.com/spicetify/cli) (GNU Lesser General Public License v2.1).

The bundled files under `assets/` are taken directly from the official `spicetify/cli`
`v2.46.7` release so that `scpice.exe` works offline out of the box:

- `assets/css-map.json`
- `assets/jsHelper/expFeatures.js`
- `assets/jsHelper/homeConfig.js`
- `assets/jsHelper/sidebarConfig.js`
- `assets/jsHelper/spicetifyWrapper.js`

The patch patterns and preprocessing/apply rules in `src/preprocess.rs` and `src/apply.rs`
are ported from `spicetify/cli` (`src/preprocess/preprocess.go`, `src/apply/apply.go`,
`src/cmd/apply.go`, `src/cmd/backup.go`, `src/cmd/patch.go`, `src/cmd/devtools.go`,
and `src/utils/color.go`).

Source repository & license:
- Repository: https://github.com/spicetify/cli
- License: GNU Lesser General Public License v2.1 (LGPL-2.1)

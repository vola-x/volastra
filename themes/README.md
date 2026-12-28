# Themes

The app themes are derived from Base16 / Base24 colour schemes
(https://github.com/tinted-theming/schemes, MIT). A scheme is sixteen named
colours; `cad-theme` maps them onto semantic UI tokens and CAD-specific
roles (faces, edges, sketch states, dimensions).

Bundled schemes (`themes/base16/*.yaml`, unmodified from tinted-theming,
spec 0.11; their licence, which a release's notices carry, is
`TINTED-THEMING-LICENSE`):

| file                  | name            | variant |
|-----------------------|-----------------|---------|
| tokyo-night-dark.yaml | Tokyo Night Dark| dark    |
| zenburn.yaml          | Zenburn         | dark    |
| everforest.yaml       | Everforest      | dark    |
| monokai.yaml          | Monokai         | dark    |

To add a theme, drop another scheme file here and list it in
`crates/cad-theme/src/builtin.rs`. Light variants work the same way: the
mapping consults `variant`.

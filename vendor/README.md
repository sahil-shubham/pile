# Vendored crates

Copies of published crates with small pile patches, wired in with `[patch.crates-io]` in the workspace
`Cargo.toml`. Each was committed pristine first (straight from crates.io), so `git log -p vendor/<crate>`
shows exactly what pile changed. Every patch is meant to go upstream; when it lands, delete the copy.

| Crate | Version | Upstream commit | Patch | Why |
|---|---|---|---|---|
| `gpui-kit` | 0.7.1 | longbridge/gpui-kit `87d10ae` | Don't force `runtime_shaders` on `gpui_platform` | Ship precompiled Metal shaders (needs Xcode's Metal toolchain at build time) instead of compiling ~1,900 lines of shader source on first launch (~310 ms) |
| `gpui-base` | 0.7.1 | longbridge/gpui-kit `87d10ae` (`crates/base`) | `set_cursor_blink`, `set_cursor_width` on inputs | A caret that doesn't blink (and doesn't repaint twice a second while idle), and a fat/thin caret |
| `gpui-base` | 0.7.1 | same | `set_wrap_headroom` on inputs | Soft wrap measures lines in the base font, so a long **bold** run was clipped at the right edge; headroom gives it room (the real fix is wrapping with highlight runs) |

Upgrading gpui-kit: copy the new versions over these folders in one commit, re-apply the patches in the
next, and check whether upstream already took them.

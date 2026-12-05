# Embedded assets

Everything in this directory is compiled into the binary (rust-embed) and served
under `/assets/`. Only `.css` and `.js` files are served; this README is not.

| File | What | Origin |
|---|---|---|
| `app.css` | valycheck's stylesheet: theme and layout, loaded after Basecoat's | Written for valycheck |
| `theme.js` | Applies the dark or light theme before the page paints, and switches it | Written for valycheck |
| `basecoat.cdn.min.css` | Basecoat CSS 1.3.0 (the default style, vega), unchanged | Vendored, see below |
| `htmx.min.js` | htmx 2.0.11, plus one trailing newline | Vendored, see below |
| `htmx-ext-sse.min.js` | The htmx SSE extension 2.2.4, plus one trailing newline | Vendored, see below |

Every page's head loads, in this order: `theme.js`, which must run before the page
paints; the two stylesheets, `basecoat.cdn.min.css` then `app.css`, since
`app.css` overrides Basecoat; and, on the pages with navigation, the two htmx
files, deferred.

- Version: 2.0.11 (the npm `latest` tag of the 2.x line on 2026-11-28)
- Source: <https://unpkg.com/htmx.org@2.0.11/dist/htmx.min.js>
- Upstream sha256: `d6fdc75f204e6bdefa99b69bf1e6d4ac69b8a364f77929f45c13476b4000f717`
- Embedded sha256: `7f14135fe8ee3ed5f1a85fea21ba4dfba8236d697c4f95ab575d1c9091bb06ca`
- Licence: 0BSD

The file was checked against two independent copies: jsDelivr
(<https://cdn.jsdelivr.net/npm/htmx.org@2.0.11/dist/htmx.min.js>) and
`package/dist/htmx.min.js` inside the npm tarball
<https://registry.npmjs.org/htmx.org/-/htmx.org-2.0.11.tgz>, whose sha512 matched
the registry's `dist.integrity`. All three hash to the upstream sha256 above.

The one change is a final newline, appended because the repository's
end-of-file gate requires one. `head -c -1 htmx.min.js | sha256sum` gives the
upstream sha256 back.

## htmx SSE extension

- Version: 2.2.4 (the npm `latest` tag of `htmx-ext-sse` on 2026-11-29; it
  declares `htmx.org ^2.0.2`, so it fits the vendored htmx 2.0.11)
- Source: <https://unpkg.com/htmx-ext-sse@2.2.4/dist/sse.min.js>
- Upstream sha256: `98a46496de0c3605fbffdce9167ba427bdd9553184f83f149c261891a92c0136`
- Embedded sha256: `cd2a733fbe906a4d4f905cc1d8040d0a06504a6ee005bbcfafea8aac157e48fe`
- Licence: 0BSD

Checked the same way as htmx: jsDelivr
(<https://cdn.jsdelivr.net/npm/htmx-ext-sse@2.2.4/dist/sse.min.js>) and
`package/dist/sse.min.js` inside the npm tarball
<https://registry.npmjs.org/htmx-ext-sse/-/htmx-ext-sse-2.2.4.tgz>, whose sha512
matched the registry's `dist.integrity`, all hash to the upstream sha256 above.
The one change is again a final newline: `head -c -1 htmx-ext-sse.min.js | sha256sum`
gives the upstream sha256 back.

## Basecoat CSS

- Version: 1.3.0 (the npm `latest` tag on 2026-12-05)
- Source: <https://unpkg.com/basecoat-css@1.3.0/dist/basecoat.cdn.min.css>
- Upstream sha256: `f149b0b6a4357b1b7fd8be4cafe1116d7bb92795195e6cd529d79f6a86cb8d9d`
- Embedded sha256: the same
- Licence: MIT, Copyright (c) 2025 Ronan Berder

Checked the same way as htmx: jsDelivr
(<https://cdn.jsdelivr.net/npm/basecoat-css@1.3.0/dist/basecoat.cdn.min.css>) and
`package/dist/basecoat.cdn.min.css` inside the npm tarball
<https://registry.npmjs.org/basecoat-css/-/basecoat-css-1.3.0.tgz>, whose sha512
matched the registry's `dist.integrity`. The file is unchanged: it already ends
with a newline.

It is the prebuilt stylesheet: the component classes and the theme variables,
light in `:root` and dark under `.dark`, as Tailwind compiled them. Nothing in
it is edited; what valycheck adds or overrides goes in the stylesheets written
for it.

Basecoat's styles sit in cascade layers and `app.css`'s outside them, so an
`app.css` rule always wins: it restyles only what Basecoat leaves to the page
(the layout, the colours of a health), not what its components already style
(a button's border, a badge's shape). The stylesheet resets the bare elements
too, so every control needs its Basecoat class: a `button` is a `btn`, an
`input` sits in a `field`.

Basecoat also defines many plain class names of its own, which the pages then
inherit: `chart` is a 16:9 box, `message` and `empty` whole components. A new
valycheck class must not reuse one unless it means the component, so check the
bundle first (grep it for `.name`); `plot` and `wrap` were named that way.

Basecoat's JavaScript is not vendored. It is one bundle that initialises the
components needing script, none of which is used, and switches the theme,
which `theme.js` does in a few lines.

## theme.js

The theme is the `dark` class on `<html>`, as in Basecoat, and the visitor's
choice is `localStorage.themeMode`, where Basecoat's own switcher keeps it.
The script adds the class for a saved `dark`, leaves it off for a saved
`light`, and otherwise asks the system, all before anything is painted. A
click on `.theme-toggle` flips the class and saves the choice; the listener is
on `document`, so it outlives htmx replacing the page's body. The script must
not be deferred, or the page would paint in the wrong theme first.

## Checksums

A unit test in `src/assets.rs` compares each vendored file with its embedded sha256, so a
changed or corrupted file fails the test suite. To upgrade: download the new
release, check it the same way, then update this file and the test's constant.

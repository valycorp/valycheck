# Embedded assets

Everything in this directory is compiled into the binary (rust-embed) and served
under `/assets/`. Only `.css` and `.js` files are served; this README is not.

| File | What | Origin |
|---|---|---|
| `app.css` | The one stylesheet | Written for valycheck |
| `htmx.min.js` | htmx 2.0.11, plus one trailing newline | Vendored, see below |

## htmx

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

A unit test in `src/assets.rs` compares the embedded file with the embedded sha256, so a
changed or corrupted file fails the test suite. To upgrade: download the new
release, check it the same way, then update this file and the test's constant.

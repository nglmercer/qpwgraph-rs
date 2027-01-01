# Vendored provenance

The library and pure-Rust FastEnhancer engine are synchronized from
[RemakeLive/nnnoiseless](https://github.com/RemakeLive/nnnoiseless/tree/d8c02e9b8cb7e8b53f536d028a2315b0f5e2520f)
at revision `d8c02e9b8cb7e8b53f536d028a2315b0f5e2520f` (0.2.0).
The local library feature set retains the resampler
reserve/reset methods. The ONNX Runtime backend and CLI presets are excluded.

Nano, Base and Large ONNX files and model notices in
`crates/pw-graph-effects/resources/fastenhancer` come from
[the apps catalog](https://github.com/RemakeLive/nnnoiseless-apps/tree/30788a91eaf2ff5bdb09afc10973eb3fc10bb835/web/public).
Their SHA-256 values and timings match the pinned crate's FastEnhancer registry.

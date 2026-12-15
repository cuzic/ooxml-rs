# @ooxml-rs/pptx

Build the PowerPoint template package from a repository checkout. Install Node.js with
npm and the repository's Rust toolchain first. The wasm-bindgen CLI version
must match the version pinned for the Wasm crate.

```sh
cd packages/pptx
npm ci
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
./build.sh
```

The build writes the Wasm module and JavaScript bindings to `wasm/` and the
self-contained browser bundle to `dist/`.

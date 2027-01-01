// Where the entry that holds the Wasm module installs `Document.load` (ADR-0038 §4). Not public API.
export const hook = { load: undefined };

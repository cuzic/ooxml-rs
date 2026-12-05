# shared-formula (ADR-0023 oracle 5)

Synthetic two-by-two shared-formula group (master `D1`, ref `D1:E2`, text
`A1+$C1*100+B$4`), constant inputs, stale cached values of 0. Written deterministically by
`spikes/xlsx/shared_formula_oracle.py`; LibreOffice recalculated it and translated every
follower itself. `observed.json` is the artifact's observation (formulas in ODF syntax, values
after recalculation). Used by `crates/ooxml-xlsx/tests/read_range_oracle.rs`.

- Run: <https://github.com/cuzic/ooxml-rs/actions/runs/47557468965>
  (workflow `xlsx-shared-formula-oracle`, status `ok`).
- Commit: `9ae7aad7a15b39c16b900f8ef77f09a5c60fb456` (`refs/heads/main`).
- LibreOffice: `LibreOffice 25.2.7.2 5cbfd1ab6520636bb5f7b99185aa69bd7456825d`; tarball SHA-256
  `3f6a85c57d2d16a222b219b5eb42aacda82fa8ce9590c90e2f9b649c6e3d1581`.
- Locale `C.UTF-8`, time zone `UTC`.
- SHA-256 `input.xlsx`: `97420128f84ad50b0b175e2effbd9fa215aecccd3e7b24882c39db4c2fba8fe7`
  (the spike regenerates these exact bytes).
- SHA-256 of the raw FODS export (not committed): `04a4795672d8ae7e634cc09f6db1cfcbe824986ed8564ada9a24956dc8104255`.
- SHA-256 `observed.json`: `caee7713e4ec0692062ce3d2ea09d7c2df55266e67202ee09ac45bf884d4a7f8`.
- Licence: synthetic data; LibreOffice's MPL-2.0 does not cover its output.

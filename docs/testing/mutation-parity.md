# 名前付き変異のパリティ (#753 part 1)

`tools/mutation-parity.sh` の出力。PR = `OOXML_FULL_ORACLES` 未設定 (件数は既定の 1/4、生成器の網羅・kill テストは skip)、FULL = `OOXML_FULL_ORACLES=1` (既定の件数、skip なし)。PR で殺した変異は FULL でも殺すとみなし、FULL は PR の生き残りにだけ回す。

実行終了時の負荷: ` 14:48:21 up 20 days,  5:10,  5 users,  load average: 11.42, 12.13, 12.08`

| 変異 | PR で殺す | FULL で殺す | PR 秒 | FULL 秒 | 負荷 (1 分) |
| --- | --- | --- | --- | --- | --- |
| `BarrierMutant::AllowUnsalted` | killed | killed | 5 | - | 11.84 |
| `BarrierMutant::DropFirstHidden` | killed | killed | 5 | - | 11.77 |
| `BarrierMutant::LinkTargetLast` | killed | killed | 6 | - | 11.79 |
| `BarrierMutant::NoKey` | killed | killed | 5 | - | 11.57 |
| `BarrierMutant::NoTargets` | killed | killed | 5 | - | 12.07 |
| `BarrierMutant::ReplayCanonical` | killed | killed | 6 | - | 11.99 |
| `BarrierMutant::TableNoTargets` | killed | killed | 6 | - | 11.83 |
| `BarrierMutant::TableProjectionFails` | killed | killed | 11 | - | 12.18 |
| `Hook::ArrayResultsStripCounts` | killed | killed | 6 | - | 11.85 |
| `Hook::ArraySeedCellOnly` | killed | killed | 6 | - | 11.94 |
| `Hook::C7KeepsS0` | killed | killed | 0 | - | 11.94 |
| `Hook::CensusTreeDropsText` | killed | killed | 0 | - | 11.94 |
| `Hook::ChunkHeaderInFirstRows` | killed | killed | 0 | - | 11.94 |
| `Hook::ChunkModRows` | killed | killed | 0 | - | 11.94 |
| `Hook::ChunkRegisterOnlyFromBytes` | killed | killed | 6 | - | 12.56 |
| `Hook::CopyForkConsumesQueue` | killed | killed | 9 | - | 12.32 |
| `Hook::CopyNarrowUnshifted` | killed | killed | 0 | - | 12.32 |
| `Hook::CopyReusesCleanTree` | killed | killed | 0 | - | 12.32 |
| `Hook::CopyReusesEditedTree` | killed | killed | 0 | - | 12.32 |
| `Hook::CopyWalkSkipsTables` | killed | killed | 0 | - | 12.32 |
| `Hook::DropSeenRow` | killed | killed | 0 | - | 12.32 |
| `Hook::FormulaOnly` | killed | killed | 0 | - | 12.32 |
| `Hook::KeepDirty` | killed | killed | 0 | - | 12.32 |
| `Hook::NoDerived` | killed | killed | 0 | - | 12.32 |
| `Hook::NoSstReset` | killed | killed | 0 | - | 12.32 |
| `Hook::OnlyCellXfsMark` | killed | killed | 9 | - | 12.14 |
| `Hook::OutputMemoKeepsIds` | killed | killed | 0 | - | 12.14 |
| `Hook::OutputTakesBaseEntry` | killed | killed | 0 | - | 12.14 |
| `Hook::ParkedIgnoresGeneration` | killed | killed | 34 | - | 14.86 |
| `Hook::ReplayUnderFreshArchiveId` | killed | killed | 36 | - | 18.32 |
| `Hook::RowCensusTextKept` | killed | killed | 0 | - | 18.32 |
| `Hook::RowColumnsKept` | killed | killed | 14 | - | 16.96 |
| `Hook::RowDisturbedOrderKept` | killed | killed | 10 | - | 17.87 |
| `Hook::RowDoubleFMoved` | killed | killed | 38 | - | 20.58 |
| `Hook::RowIndexItemsKept` | killed | killed | 0 | - | 20.58 |
| `Hook::RowKindNotDerived` | killed | killed | 0 | - | 20.58 |
| `Hook::RowShiftSkipsOne` | killed | killed | 0 | - | 20.58 |
| `Hook::RowStripByFid` | killed | killed | 34 | - | 19.00 |
| `Hook::RowStripCacheKept` | killed | killed | 0 | - | 19.00 |
| `Hook::RowStripOnlySheetCarried` | killed | killed | 0 | - | 19.00 |
| `Hook::RowStrippedFlagKept` | killed | killed | 12 | - | 17.78 |
| `Hook::RowVmCellsKept` | survives | survives | 93 | 154 | 11.20 |
| `Hook::RowWhitespaceNotCounted` | killed | killed | 33 | - | 13.31 |
| `Hook::RowWrappedGridMoved` | killed | killed | 13 | - | 12.73 |
| `Hook::ShiftedRowIsChanged` | killed | killed | 36 | - | 14.06 |
| `Hook::SstDeltaAnyDepth` | killed | killed | 0 | - | 14.06 |
| `Hook::SstDeltaIgnoresRemoved` | killed | killed | 0 | - | 14.06 |
| `Hook::SstIndexIgnoresSstRev` | killed | killed | 0 | - | 14.06 |
| `Hook::SstScanReusesEdited` | killed | killed | 5 | - | 14.05 |
| `Hook::StyleDeltaAddedAboveMax` | killed | killed | 35 | - | 14.83 |
| `Hook::StyleDeltaAddedBelowMax` | killed | killed | 11 | - | 14.27 |
| `Hook::StyleDeltaIgnoresGaps` | killed | killed | 0 | - | 14.00 |
| `Hook::StyleDeltaIgnoresOldTag` | killed | killed | 0 | - | 14.00 |
| `Hook::StyleDeltaRemovedAtMax` | killed | killed | 10 | - | 13.72 |
| `Hook::StyleScanReusesEdited` | killed | killed | 0 | - | 13.72 |
| `Hook::StyleUsesIgnoreRowCol` | killed | killed | 13 | - | 13.69 |
| `Hook::StyleUsesIgnoreText` | killed | killed | 12 | - | 13.73 |
| `Hook::TableNamesIgnoreGeneration` | killed | killed | 0 | - | 13.73 |
| `Hook::TextMemoByName` | killed | killed | 0 | - | 13.73 |
| `Hook::TextMemoDropsKept` | killed | killed | 33 | - | 13.07 |
| `Hook::TreeCountRowsOnly` | killed | killed | 0 | - | 13.07 |
| `Hook::TreeScanIgnoresRowS` | killed | killed | 0 | - | 13.07 |
| `Hook::ViewsOnlyByName` | killed | killed | 37 | - | 14.73 |
| `Hook::ViewsOnlyTakesDetached` | killed | killed | 37 | - | 14.90 |
| `Mode::IgnoresHazards` | killed | killed | 0 | - | 14.90 |
| `Mode::IgnoresSplitText` | killed | killed | 0 | - | 14.90 |
| `Mode::MissesEndpoints` | killed | killed | 0 | - | 14.90 |
| `Mode::MissesQuoted` | killed | killed | 0 | - | 14.90 |
| `NarrowMutant::CensusKeepsOldIndex` | killed | killed | 0 | - | 14.90 |
| `NarrowMutant::CensusKeepsSpill` | killed | killed | 42 | - | 17.75 |
| `NarrowMutant::CopyTouchedCensus` | killed | killed | 0 | - | 17.75 |
| `NarrowMutant::NoFirstVisibleLoad` | killed | killed | 14 | - | 16.42 |
| `NarrowMutant::RenameDocsUntouched` | killed | killed | 0 | - | 16.42 |
| `NarrowMutant::StaleIndexKeys` | killed | killed | 0 | - | 16.42 |
| `NormMutant::DropRestoredCache` | killed | killed | 14 | - | 15.32 |
| `NormMutant::IgnoreStrip` | killed | killed | 5 | - | 13.94 |
| `NormMutant::KeepIndex` | killed | killed | 9 | - | 13.50 |
| `NormMutant::NoSettle` | killed | killed | 9 | - | 13.13 |
| `NormMutant::NoStructural` | killed | killed | 15 | - | 12.60 |
| `NormMutant::NoStyleSeeds` | killed | killed | 14 | - | 12.69 |
| `NormMutant::OldCacheKey` | killed | killed | 9 | - | 12.52 |
| `NormMutant::ReadAlwaysInputs` | killed | killed | 14 | - | 13.02 |
| `SaveMutant::C7SkipsCarried` | killed | killed | 8 | - | 12.96 |
| `SaveMutant::ChainKept` | killed | killed | 8 | - | 13.06 |
| `SaveMutant::DeadMarkDropsFx` | killed | killed | 15 | - | 13.09 |
| `SaveMutant::DeclineKeepsShadow` | killed | killed | 9 | - | 13.09 |
| `SaveMutant::DeclineWithoutMetadataOpen` | killed | killed | 9 | - | 12.22 |
| `SaveMutant::DimensionByTracked` | killed | killed | 9 | - | 12.10 |
| `SaveMutant::DimensionIgnoresArrayRange` | killed | killed | 5 | - | 12.01 |
| `SaveMutant::DirtyNonSheetParts` | killed | killed | 5 | - | 11.69 |
| `SaveMutant::DropRecordsAtCompaction` | killed | killed | 8 | - | 11.59 |
| `SaveMutant::EmptyLogKeepsRestoredShadow` | killed | killed | 32 | - | 12.68 |
| `SaveMutant::FoldOriginsAtCompaction` | killed | killed | 9 | - | 11.64 |
| `SaveMutant::FullAsVouched` | killed | killed | 11 | - | 11.72 |
| `SaveMutant::FullRebuildFails` | killed | killed | 0 | - | 11.72 |
| `SaveMutant::NoC7` | killed | killed | 8 | - | 11.70 |
| `SaveMutant::NoHandOffTargets` | killed | killed | 12 | - | 11.82 |
| `SaveMutant::NoR1` | killed | killed | 8 | - | 11.55 |
| `SaveMutant::NoR2` | killed | killed | 5 | - | 11.43 |
| `SaveMutant::NoR3` | killed | killed | 5 | - | 11.39 |
| `SaveMutant::NoR4` | killed | killed | 5 | - | 11.26 |
| `SaveMutant::NoSstFullUpgrade` | killed | killed | 0 | - | 11.26 |
| `SaveMutant::NothingWrittenIgnoresStructural` | killed | killed | 6 | - | 11.24 |
| `SaveMutant::OutputMemoBeforeC7` | killed | killed | 0 | - | 14.35 |
| `SaveMutant::OwnCellSnapshots` | killed | killed | 10 | - | 14.08 |
| `SaveMutant::PublishEarly` | killed | killed | 8 | - | 15.74 |
| `SaveMutant::R1AnyCell` | killed | killed | 10 | - | 15.48 |
| `SaveMutant::R1BeforeValidation` | killed | killed | 5 | - | 14.89 |
| `SaveMutant::R1MissingAsNoop` | killed | killed | 8 | - | 14.29 |
| `SaveMutant::R1SkipGroup` | survives | survives | 91 | 150 | 9.93 |
| `SaveMutant::R3HandoffSeeded` | killed | killed | 10 | - | 11.38 |
| `SaveMutant::R3MissingIsContent` | killed | killed | 14 | - | 11.39 |
| `SaveMutant::R3SeedRaw` | killed | killed | 11 | - | 10.96 |
| `SaveMutant::R3SubtractChanged` | killed | killed | 8 | - | 10.81 |
| `SaveMutant::RebaseFails` | killed | killed | 0 | - | 10.81 |
| `SaveMutant::RebaseIgnoresDisturbed` | killed | killed | 9 | - | 10.68 |
| `SaveMutant::RebaseKeepsCommentState` | killed | killed | 8 | - | 10.81 |
| `SaveMutant::RebaseKeepsDirty` | killed | killed | 5 | - | 10.51 |
| `SaveMutant::RebaseKeepsObjectState` | killed | killed | 10 | - | 13.39 |
| `SaveMutant::RebaseKeepsOldPackage` | killed | killed | 5 | - | 13.20 |
| `SaveMutant::RebaseKeepsRegistries` | killed | killed | 0 | - | 13.20 |
| `SaveMutant::RebaseKeepsRemovedSheetIds` | killed | killed | 8 | - | 12.80 |
| `SaveMutant::RebaseKeepsResultsStripped` | killed | killed | 5 | - | 12.34 |
| `SaveMutant::RebaseKeepsStaleCmSet` | killed | killed | 11 | - | 11.78 |
| `SaveMutant::RebaseKeepsStaleGraph` | killed | killed | 9 | - | 12.04 |
| `SaveMutant::RebaseKeepsTableRegistry` | killed | killed | 16 | - | 11.74 |
| `SaveMutant::RebaseSkipsMetadataRebuild` | killed | killed | 13 | - | 11.65 |
| `SaveMutant::RebaseSkipsPart` | killed | killed | 0 | - | 11.65 |
| `SaveMutant::RebaseStaleCensusEntry` | killed | killed | 0 | - | 11.65 |
| `SaveMutant::RebaseStaleSstCount` | killed | killed | 6 | - | 11.54 |
| `SaveMutant::RecoveryDropsLastOp` | killed | killed | 6 | - | 11.41 |
| `SaveMutant::ReplayDropsRecords` | killed | killed | 8 | - | 11.43 |
| `SaveMutant::RestoreKeepsDirty` | survives | killed | 92 | 68 | 10.03 |
| `SaveMutant::ReversedSheetIds` | killed | killed | 5 | - | 11.48 |
| `SaveMutant::SaveKeepsEndedRecord` | killed | killed | 0 | - | 15.23 |
| `SaveMutant::SkipGrowsDimension` | killed | killed | 11 | - | 14.69 |
| `SaveMutant::SstCountsFail` | killed | killed | 15 | - | 14.63 |
| `SaveMutant::StaleAfterStep2` | killed | killed | 6 | - | 13.82 |
| `SaveMutant::StaleCensusPosition` | killed | killed | 5 | - | 13.60 |
| `SaveMutant::StaleGraphEdge` | killed | killed | 6 | - | 13.31 |
| `SaveMutant::StaleRemovedSheetIds` | killed | killed | 9 | - | 13.22 |
| `SaveMutant::StaleSstLookup` | killed | killed | 0 | - | 13.22 |
| `SaveMutant::StructuralStripsDropped` | killed | killed | 5 | - | 12.96 |
| `SheetMutant::AutofilterNoEpoch` | killed | killed | 11 | - | 12.28 |
| `SheetMutant::ChartProjectionFails` | killed | killed | 5 | - | 12.10 |
| `SheetMutant::ChartReadsFutureStrips` | killed | killed | 15 | - | 12.11 |
| `SheetMutant::ChartReadsStaleCache` | killed | killed | 6 | - | 11.94 |
| `SheetMutant::CopyDropsPendingRecords` | killed | killed | 8 | - | 12.25 |
| `SheetMutant::CopyFreshRedrawn` | killed | killed | 9 | - | 12.15 |
| `SheetMutant::CopyMapsFutureStrips` | killed | killed | 8 | - | 15.14 |
| `SheetMutant::CopyNoEpoch` | killed | killed | 9 | - | 12.53 |
| `SheetMutant::CopyNoInheritance` | killed | killed | 8 | - | 10.52 |
| `SheetMutant::CopyRedrawsGuids` | killed | killed | 9 | - | 9.94 |
| `SheetMutant::CopySkipsResultCells` | killed | killed | 9 | - | 8.23 |
| `SheetMutant::CopyStripsDropped` | killed | killed | 9 | - | 8.41 |
| `SheetMutant::DeleteKeepsChain` | killed | killed | 5 | - | 9.12 |
| `SheetMutant::EchoKeptOnDelete` | killed | killed | 33 | - | 10.64 |
| `SheetMutant::EchoKeptOnTableRename` | killed | killed | 36 | - | 12.37 |
| `SheetMutant::HeaderEchoKept` | killed | killed | 37 | - | 14.64 |
| `SheetMutant::HeaderNotTarget` | killed | killed | 36 | - | 14.56 |
| `SheetMutant::NameCalcDropped` | killed | killed | 9 | - | 14.11 |
| `SheetMutant::NameNoEpoch` | killed | killed | 14 | - | 13.58 |
| `SheetMutant::NameScopeByIndex` | killed | killed | 13 | - | 13.56 |
| `SheetMutant::NoStrips` | killed | killed | 6 | - | 13.35 |
| `SheetMutant::ReuseDeadId` | killed | killed | 28 | - | 12.94 |
| `SheetMutant::TabColorByIndex` | killed | killed | 9 | - | 13.19 |
| `SheetMutant::TabColorNoOpLogged` | killed | killed | 30 | - | 13.68 |
| `SheetMutant::TableNoEpoch` | killed | killed | 29 | - | 12.92 |
| `SheetMutant::TableRenameNoRecord` | killed | killed | 25 | - | 12.40 |
| `SpliceMutant::EchoKeptOnDeath` | killed | killed | 8 | - | 12.29 |
| `SpliceMutant::EchoKeptOnRewrite` | killed | killed | 9 | - | 12.31 |
| `SpliceMutant::PartWayKeepsSteps` | killed | killed | 34 | - | 13.09 |
| `SpliceMutant::PerStepRewrite` | killed | killed | 35 | - | 13.73 |
| `StructuralMutant::CalcDropped` | killed | killed | 9 | - | 13.72 |
| `StructuralMutant::DropCarriedStyleSeeds` | killed | killed | 9 | - | 13.40 |
| `StructuralMutant::NoCounterAdvance` | killed | killed | 9 | - | 13.44 |
| `StructuralMutant::NoRecover` | killed | killed | 8 | - | 13.37 |
| `StructuralMutant::OwnSheetOnly` | killed | killed | 8 | - | 13.10 |
| `StructuralMutant::ReplayDraws` | killed | killed | 10 | - | 12.94 |
| `StructuralMutant::RestoreClearsCarried` | killed | killed | 16 | - | 13.19 |
| `StructuralMutant::StepMapOnText` | killed | killed | 9 | - | 13.74 |
| `TruncMutant::BelowMark` | killed | killed | 10 | - | 13.14 |
| `TruncMutant::FastKeepsEnds` | killed | killed | 8 | - | 12.57 |
| `TruncMutant::FastKeepsKeys` | killed | killed | 9 | - | 12.26 |
| `TruncMutant::FastKeepsTracked` | killed | killed | 9 | - | 12.24 |
| `TruncMutant::FastNoFallback` | killed | killed | 9 | - | 11.48 |
| `TruncMutant::FastNoGenerationBump` | killed | killed | 10 | - | 10.71 |
| `TruncMutant::FastNoGrowthMark` | killed | killed | 10 | - | 12.42 |
| `TruncMutant::FastRestoresOldestFirst` | killed | killed | 10 | - | 12.17 |
| `TruncMutant::FastSkipsOneRestore` | killed | killed | 8 | - | 11.83 |
| `TruncMutant::FastSkipsReapply` | killed | killed | 9 | - | 12.01 |
| `TruncMutant::FastTakesIneligible` | killed | killed | 8 | - | 11.76 |
| `TruncMutant::ForceKeptStyleGrowth` | killed | killed | 9 | - | 11.40 |
| `TruncMutant::KeepsEndsAboveT` | killed | killed | 9 | - | 10.93 |
| `TruncMutant::RollsBackIdCounter` | killed | killed | 14 | - | 11.42 |

FULL が殺す: 193 / 195。PR が殺す: 192 / 195。

## FULL は殺すが PR は取りこぼす変異

- `SaveMutant::RestoreKeepsDirty`

## FULL でも生き残る変異 (死んだ変異、等価変異、この道具では測れないもの)

- `Hook::RowVmCellsKept`: この道具では測れない (盲点): 専用テスト (`row_move.rs` の `killed(...)`) が自分で hook を立てるので、`OOXML_MUTANT` 下では skip する。PR でも専用テストを残す。
- `SaveMutant::R1SkipGroup`: `ledger.rs` が「観測できない (kills == 0)」ことを検査している等価変異。

# ソースを書き換える変異のパリティ (#753 part 2)

`tools/mutation-parity-src.sh` の出力。cargo-mutants 27.1.0 が `crates/ooxml-xlsx/src/journal/` と `sheet_ops/` に挙げる変異 5015 個 (`journal/tests/`、`sheet_ops/*_tests.rs`、`#[cfg(test)]` を除く) を名前で並べ、`random.Random(753)` で並べ替えて先頭 150 個を取った (`docs/testing/mutation-parity-sample.txt`)。
各変異を当てた木で `cargo test -p ooxml-xlsx -p ooxml-xlsx-oracles --all-features --tests` (CI と同じ opt-level 1、line-tables-only) を PR モード (`OOXML_FULL_ORACLES` 未設定) で回し、生き残ったものだけ FULL モード (`OOXML_FULL_ORACLES=1`) で回す (runner v2)。範囲は ooxml-xlsx の lib と `tests/` の統合テスト、ooxml-xlsx-oracles (ADR-0040) の全部 (owner 2026-12-30)。PR の CI がさらに回す doctest と逆依存のクレート (ooxml-bench、ooxml-robustness、ooxml-xlsx-wasm) は含めない。runner v1 は ooxml-xlsx の `--lib` だけを、main 取り込み前の木で回した。v1 で殺した変異は上位集合の v2 でも殺すので v1 の結果を残し、v1 で生き残った・timeout・unviable の変異とベースラインは v2 で測り直した。main の取り込みで行番号がずれた変異 (150 個中 85 個) は、同じファイル・同じ変異・同じ出現順の変異に名前を付け替えた。テストバイナリは `cargo test` がクレートのディレクトリで動かし (コミット済みの proptest-regressions が再生される)、`PROPTEST_RNG_SEED=1` で proptest の乱数を固定する (753 では `poi.rs` の網羅の assert が変異なしで落ちた)。変異なしのベースラインも同じ種で通るので、落ちたテストは変異が落としたもの。CI は種を固定しないので、ここで生き残った変異が CI の別の種で殺されることはある (逆も)。制限時間は v2 で PR 600 秒、FULL 1800 秒 (v1 は 300 秒と 900 秒。`heavy.sh` の順番待ちを含まない)。timeout はテストが止まらないことを CI が検出するので「殺した」側に数える。ビルドが通らない変異は unviable (コンパイラが殺した) として結果から外す。

実行終了時の負荷: ` 11:25:18 up 21 days,  1:47,  4 users,  load average: 11.37, 16.46, 17.53`

ベースライン (変異なし): ビルド 1479 秒、PR 156 秒 (survived)、FULL 235 秒 (survived)。

- 標本 150 個: ビルドできた 131、unviable 19。
- PR: killed 114、timeout 1、survived 16。
- FULL (PR の生き残りだけ): killed 0、timeout 0、survived 16。
- **取りこぼし (FULL が殺し PR が殺さない): 0 件**。両方で生き残った: 16 件。
- 時間 (順番待ちを除く): ビルド 9883 秒、PR 14861 秒、FULL 5704 秒。負荷平均 (1 分、各回の開始と終了) は 6.57 から 62.89。

## 取りこぼし (FULL は殺すが PR は殺さない)

なし

## 統合テスト (`tests/`) だけが殺した変異 (runner v2、PR モード)

lib のテストは落ちず、`tests/` の統合テストが落ちた変異。v1 (`--lib` だけ) では生き残った側に入る。`cargo test` は lib、統合テスト、ooxml-xlsx-oracles の順に回し、最初に落ちたテストバイナリで止まるので、oracles でも殺せたかは見ていない。落ちたテストは最大 3 件まで。

- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:283:35: replace < with <= in Planner<'_, '_>::pivot_source` (`phase7_pivot_grid::resize_or_delete_cache_source_refuses_without_changing_bytes`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1241:20: delete ! in objects` (`phase7_single_xml_cell::removing_a_mapped_cell_or_shifting_it_off_sheet_refuses_atomically,phase7_single_xml_cell::mapped_cell_moves_in_both_axes_without_changing_its_map_and_relationships,phase7_single_xml_cell::shared_or_unregistered_mappings_still_refuse_a_move_atomically`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:270:13: replace || with && in Planner<'_, '_>::pivot_source` (`phase7_pivot_grid::unrelated_and_unresolved_cache_sources_keep_their_boundaries`)
- `crates/ooxml-xlsx/src/sheet_ops/app_xml.rs:53:5: replace property_index -> Option<usize> with Some(0)` (`charts::chart_sheet_extended_properties_order,charts::chart_sheet_ids_and_structural_operations,charts::chart_sheet_matches_rx_and_keeps_unrelated_parts`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:287:13: replace || with && in Planner<'_, '_>::pivot_source` (`phase7_pivot_grid::unrelated_and_unresolved_cache_sources_keep_their_boundaries`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1214:23: replace match guard !own && kind == PartKind::Vml with false in objects` (`phase7_note_grid::an_unparsable_vml_of_another_sheet_does_not_block_a_grid_edit`)
- `crates/ooxml-xlsx/src/sheet_ops/scan.rs:158:74: replace == with != in scan` (`phase7_rows_cols::empty_elements_open_and_close_unknown_extensions_as_written`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:159:33: replace -= with /= in Features::finish` (`phase7_rows_cols::a_column_split_and_a_column_past_xfd_in_one_cols`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:382:13: replace && with || in Planner<'_, '_>::scan` (`move_range_refusals::pivot_cache_source_that_is_cut_in_part_refuses_l50`)
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:378:9: replace Workbook::defined_name_nodes -> Result<Vec<ooxml_core::RawNode>> with Ok(vec![])` (`phase3_smoke::defined_name_batch_is_ordered_and_atomic`)
- `crates/ooxml-xlsx/src/sheet_ops/copy_sheet.rs:540:5: replace check_relationship_ids -> Result<()> with Ok(())` (`copy_sheet::copied_drawing_has_its_own_chart_and_shares_media`)
- `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:262:51: replace && with || in Identities::vml` (`copy_sheet::copy_preserves_people_and_rekeys_threads_and_vml`)
- `crates/ooxml-xlsx/src/sheet_ops/grid.rs:1119:12: delete ! in Workbook::edit_grid` (`phase7_rows_cols::edits_rebuild_addresses_and_rewrite_formulas_on_other_sheets`)
- `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:343:8: delete ! in validate_table_maps` (`copy_sheet::copied_table_avoids_cell_addresses_and_checks_utf16_length,copy_sheet::copy_resolves_mapped_tables_without_editing_workbook_maps`)
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:1091:95: replace == with != in Workbook::listed` (`copy_sheet::copy_preserves_active_sheet_and_updates_app_titles`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:624:59: delete ! in Planner<'_, '_>::value` (`phase7_rows_cols::deleting_a_sparkline_data_range_refuses_atomically`)
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2012:67: replace == with != in Workbook::rewrite_raw_sheet_names` (`phase3_review1::consolidation_sources_refuse_a_rename,phase3_review1::pivot_source_sheet_follows_a_rename,phase3_review1::raw_names_round_trip`)
- `crates/ooxml-xlsx/src/journal/mod.rs:1294:9: replace Journal::range_text -> std::result::Result<String, JournalError> with Ok(String::new())` (`journal_sheet_writes::a_refused_batch_after_uncommitted_ops_matches_a_journal_that_never_saw_it`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1571:5: replace check_marker -> Result<()> with Ok(())` (`phase7_drawing_grid::one_cell_refusals_are_byte_identical,phase7_drawing_grid::wrapped_and_shared_drawing_anchors_keep_existing_refusal`)
- `crates/ooxml-xlsx/src/journal/tables.rs:37:9: replace Journal::accept_table -> std::result::Result<Option<Accepted>, JournalError> with Ok(None)` (`journal_public::p_ops_truncate_back_to_the_entry,journal_public::p_ops_match_the_sequential_workbook,journal_public::p_refusals_are_the_sequential_ones_and_change_nothing`)
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:588:22: replace == with != in crate::Worksheet<'_>::set_print_references_staged` (`journal_public::p_no_ops_are_not_logged`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1524:63: replace == with != in check_object_with_notes` (`phase7_note_grid::existing_note_fixtures_keep_refusing_unsupported_edits`)
- `crates/ooxml-xlsx/src/sheet_ops/app_xml.rs:79:8: delete ! in blocks` (`charts::chart_sheet_extended_properties_order,charts::chart_sheet_ids_and_structural_operations,charts::chart_sheet_matches_rx_and_keeps_unrelated_parts`)
- `crates/ooxml-xlsx/src/sheet_ops/app_xml.rs:158:12: delete ! in update` (`charts::chart_sheet_extended_properties_order,charts::chart_sheet_ids_and_structural_operations,charts::chart_sheet_matches_rx_and_keeps_unrelated_parts`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1563:13: replace && with || in check_unregistered_mappings` (`phase7_single_xml_cell::shared_or_unregistered_mappings_still_refuse_a_move_atomically`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1495:18: replace == with != in check_object_with_notes` (`phase7_drawing_grid::one_cell_refusals_are_byte_identical`)
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:446:27: replace == with != in Planner<'_, '_>::scan` (`move_range::conditional_formatting_and_validation_formulas_are_rewritten_once_at_the_anchor`)
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:1431:28: replace < with > in Workbook::check_three_d_order` (`phase3::move_respects_three_d_order`)
- `crates/ooxml-xlsx/src/journal/public.rs:470:9: replace Journal::set_tab_color_attributes -> Result<()> with Ok(())` (`journal_public::p_ops_truncate_back_to_the_entry,journal_public::p_refusals_are_the_sequential_ones_and_change_nothing,journal_public::p_ops_match_the_sequential_workbook`)
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:713:16: delete ! in Workbook::formulas_where` (`copy_sheet::copy_retains_source_scope_and_invalidates_copy_dependencies`)
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2330:46: replace > with == in Workbook::delete` (`journal_public::open_read_write_save_reopen_uses_every_public_method`)
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2328:55: replace - with + in Workbook::delete` (`phase3::rename_and_delete_locations`)

## 両方で生き残った変異 (テストの穴、または等価変異)

- `crates/ooxml-xlsx/src/journal/commit.rs:70:9: replace CalcInputs::has_structural -> bool with true`
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:404:20: replace == with != in Planner<'_, '_>::scan`
- `crates/ooxml-xlsx/src/sheet_ops/names.rs:45:63: replace + with - in looks_like_r1c1`
- `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:296:9: replace Identities::vml_block -> Option<u32> with None`
- `crates/ooxml-xlsx/src/journal/tab_color.rs:33:23: replace match guard self.shadow.check_poisoned().is_err() with false in Journal::tab_color_noop`
- `crates/ooxml-xlsx/src/sheet_ops/grid.rs:1309:22: replace != with == in Workbook::edit_grid`
- `crates/ooxml-xlsx/src/journal/structural.rs:182:23: replace != with == in Journal::accept_structural`
- `crates/ooxml-xlsx/src/sheet_ops/app_xml.rs:196:30: replace + with * in write`
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1663:17: replace || with && in completeness`
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:754:53: replace < with == in Planner<'_, '_>::value`
- `crates/ooxml-xlsx/src/sheet_ops/scan.rs:106:13: delete match arm [0xFF, 0xFE, rest @..] in scan`
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2610:42: replace || with && in collect_registered_formulas`
- `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:116:31: replace == with != in Identities::prepare`
- `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2043:46: replace && with || in Workbook::rewrite_registered_formulas`
- `crates/ooxml-xlsx/src/sheet_ops/scan.rs:43:5: replace describe -> String with String::new()`
- `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:624:29: replace && with || in Planner<'_, '_>::value`

## 変異ごとの結果

負荷は 1 分の負荷平均で、テスト実行の開始/終了。FULL の `-` は PR で殺したので回していないもの。

| 変異 | PR | FULL | ビルド秒 | PR 秒 | FULL 秒 | 負荷 PR | 負荷 FULL | runner |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `crates/ooxml-xlsx/src/journal/commit.rs:481:9: replace Journal::cell_index -> Option<(usize, CellIndex)> with None` | killed | killed (PR から) | 30 | 152 | - | 16.64/30.35 | - | v2 |
| `crates/ooxml-xlsx/src/journal/commit.rs:577:12: delete ! in Journal::calc_inputs_before` | killed | killed (PR から) | 37 | 195 | - | 20.62/9.91 | - | v2 |
| `crates/ooxml-xlsx/src/journal/commit.rs:609:38: replace |= with &= in Journal::structural_inputs` | killed | killed (PR から) | 36 | 125 | - | 11.15/8.56 | - | v1 |
| `crates/ooxml-xlsx/src/journal/commit.rs:70:9: replace CalcInputs::has_structural -> bool with false` | killed | killed (PR から) | 57 | 118 | - | 6.57/7.58 | - | v1 |
| `crates/ooxml-xlsx/src/journal/commit.rs:70:9: replace CalcInputs::has_structural -> bool with true` | survived | survived | 21 | 154 | 222 | 18.39/11.00 | 11.00/15.50 | v2 |
| `crates/ooxml-xlsx/src/journal/ids.rs:165:84: replace + with - in Run::has` | killed | killed (PR から) | 39 | 137 | - | 8.37/11.06 | - | v1 |
| `crates/ooxml-xlsx/src/journal/ids.rs:295:52: replace < with == in AxisVec<I>::cut` | killed | killed (PR から) | 30 | 131 | - | 9.01/11.27 | - | v1 |
| `crates/ooxml-xlsx/src/journal/ids.rs:303:48: replace - with / in AxisVec<I>::cut` | killed | killed (PR から) | 38 | 115 | - | 9.24/8.72 | - | v1 |
| `crates/ooxml-xlsx/src/journal/ids.rs:303:64: replace - with + in AxisVec<I>::cut` | killed | killed (PR から) | 33 | 11 | - | 13.24/12.70 | - | v2 |
| `crates/ooxml-xlsx/src/journal/mod.rs:1294:9: replace Journal::range_text -> std::result::Result<String, JournalError> with Ok(String::new())` | killed | killed (PR から) | 27 | 13 | - | 16.87/15.33 | - | v2 |
| `crates/ooxml-xlsx/src/journal/mod.rs:1518:13: delete match arm BarrierCall::SetAutofilter in Journal::accept_barrier` | killed | killed (PR から) | 40 | 130 | - | 8.88/7.31 | - | v1 |
| `crates/ooxml-xlsx/src/journal/mod.rs:1564:43: replace != with == in Journal::accept_barrier` | killed | killed (PR から) | 29 | 286 | - | 19.36/53.55 | - | v2 |
| `crates/ooxml-xlsx/src/journal/mod.rs:374:9: replace Staged::is_empty -> bool with true` | killed | killed (PR から) | 30 | 317 | - | 16.75/42.58 | - | v2 |
| `crates/ooxml-xlsx/src/journal/mod.rs:641:18: replace match guard *i >= self.base_counts.cell_xfs && self.shadow.worksheet_by_index(input.sheet).is_ok() with true in Journal::append_inner` | killed | killed (PR から) | 37 | 129 | - | 9.44/8.38 | - | v1 |
| `crates/ooxml-xlsx/src/journal/mod.rs:645:23: replace < with == in Journal::append_inner` | killed | killed (PR から) | 314 | 40 | - | 21.00/22.18 | - | v1 |
| `crates/ooxml-xlsx/src/journal/mod.rs:757:9: replace Journal::accept_inner -> std::result::Result<Accepted, JournalError> with Ok(Default::default())` | unviable | unviable | 3 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/journal/mod.rs:763:16: delete ! in Journal::accept_inner` | killed | killed (PR から) | 231 | 129 | - | 10.52/9.85 | - | v1 |
| `crates/ooxml-xlsx/src/journal/mod.rs:986:21: delete ! in Journal::accept_decided` | killed | killed (PR から) | 60 | 129 | - | 8.67/10.28 | - | v1 |
| `crates/ooxml-xlsx/src/journal/normalized.rs:108:67: replace == with != in Journal::refresh_inputs` | killed | killed (PR から) | 34 | 203 | - | 15.09/21.52 | - | v2 |
| `crates/ooxml-xlsx/src/journal/op.rs:1055:9: delete match arm BarrierCall::UnprotectWorkbook in apply_barrier` | killed | killed (PR から) | 37 | 215 | - | 32.26/14.94 | - | v2 |
| `crates/ooxml-xlsx/src/journal/op.rs:1056:9: delete match arm BarrierCall::SetSheetState(state) in apply_barrier` | killed | killed (PR から) | 36 | 124 | - | 9.58/9.52 | - | v1 |
| `crates/ooxml-xlsx/src/journal/op.rs:1115:9: delete match arm BarrierCall::MergeClearing in apply_barrier` | killed | killed (PR から) | 27 | 116 | - | 8.17/8.17 | - | v1 |
| `crates/ooxml-xlsx/src/journal/op.rs:142:5: replace splice_cells -> Vec<(CellIndex, WriteValue)> with vec![]` | killed | killed (PR から) | 57 | 199 | - | 25.84/26.82 | - | v2 |
| `crates/ooxml-xlsx/src/journal/op.rs:403:18: delete ! in parse_ranges` | killed | killed (PR から) | 29 | 209 | - | 27.41/24.34 | - | v2 |
| `crates/ooxml-xlsx/src/journal/op.rs:730:5: replace write_fields -> &'static[Field] with Vec::leak(Vec::new())` | killed | killed (PR から) | 718 | 133 | - | 10.58/10.80 | - | v1 |
| `crates/ooxml-xlsx/src/journal/op.rs:833:16: delete ! in plan_call` | killed | killed (PR から) | 25 | 70 | - | 13.06/12.38 | - | v2 |
| `crates/ooxml-xlsx/src/journal/op.rs:946:24: replace > with >= in apply_seq` | killed | killed (PR から) | 82 | 129 | - | 33.55/9.88 | - | v1 |
| `crates/ooxml-xlsx/src/journal/op.rs:954:16: delete ! in apply_seq` | killed | killed (PR から) | 55 | 165 | - | 31.53/21.30 | - | v1 |
| `crates/ooxml-xlsx/src/journal/public.rs:103:9: replace Journal::from_bytes -> Result<Journal> with Ok(Default::default())` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/journal/public.rs:153:9: replace Journal::truncate -> Result<()> with Ok(())` | killed | killed (PR から) | 167 | 126 | - | 8.26/8.36 | - | v1 |
| `crates/ooxml-xlsx/src/journal/public.rs:202:9: replace Journal::sheet_names -> Result<Vec<String>> with Ok(vec![String::new()])` | killed | killed (PR から) | 34 | 128 | - | 11.36/7.70 | - | v1 |
| `crates/ooxml-xlsx/src/journal/public.rs:470:9: replace Journal::set_tab_color_attributes -> Result<()> with Ok(())` | killed | killed (PR から) | 39 | 25 | - | 18.64/15.77 | - | v2 |
| `crates/ooxml-xlsx/src/journal/public.rs:691:46: replace match guard self.inner.broken with false in Journal::run` | killed | killed (PR から) | 35 | 128 | - | 8.45/12.25 | - | v1 |
| `crates/ooxml-xlsx/src/journal/replay.rs:219:9: replace Journal::recover -> JournalError with Default::default()` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/journal/replay.rs:322:32: replace - with + in Journal::replay_log` | killed | killed (PR から) | 34 | 129 | - | 11.08/8.89 | - | v1 |
| `crates/ooxml-xlsx/src/journal/sheets.rs:163:9: replace Journal::is_sheet_noop -> bool with true` | killed | killed (PR から) | 35 | 15 | - | 10.61/11.31 | - | v1 |
| `crates/ooxml-xlsx/src/journal/sheets.rs:346:13: replace && with || in Journal::accept_sheet` | unviable | unviable | 3 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/journal/state.rs:431:5: replace item_text -> String with String::new()` | killed | killed (PR から) | 33 | 68 | - | 10.69/12.13 | - | v1 |
| `crates/ooxml-xlsx/src/journal/state.rs:458:5: replace state_of -> Result<CellState> with Ok(Default::default())` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/journal/state.rs:558:9: replace PContent::is_formula -> bool with true` | killed | killed (PR から) | 23 | 175 | - | 14.03/9.20 | - | v2 |
| `crates/ooxml-xlsx/src/journal/state.rs:650:38: replace == with != in shared_text` | killed | killed (PR から) | 39 | 126 | - | 9.71/7.72 | - | v1 |
| `crates/ooxml-xlsx/src/journal/structural.rs:182:23: replace != with == in Journal::accept_structural` | survived | survived | 26 | 195 | 436 | 19.12/13.17 | 13.17/14.78 | v2 |
| `crates/ooxml-xlsx/src/journal/structural.rs:215:25: replace < with == in Journal::id_calc` | killed | killed (PR から) | 38 | 194 | - | 20.26/18.65 | - | v2 |
| `crates/ooxml-xlsx/src/journal/structural.rs:277:26: replace || with && in Journal::close_epoch` | killed | killed (PR から) | 18 | 121 | - | 8.12/8.13 | - | v1 |
| `crates/ooxml-xlsx/src/journal/tab_color.rs:33:23: replace match guard self.shadow.check_poisoned().is_err() with false in Journal::tab_color_noop` | survived | survived | 25 | 198 | 445 | 35.35/18.29 | 18.29/9.73 | v2 |
| `crates/ooxml-xlsx/src/journal/tables.rs:37:9: replace Journal::accept_table -> std::result::Result<Option<Accepted>, JournalError> with Ok(None)` | killed | killed (PR から) | 43 | 78 | - | 20.63/18.25 | - | v2 |
| `crates/ooxml-xlsx/src/journal/tables.rs:37:9: replace Journal::accept_table -> std::result::Result<Option<Accepted>, JournalError> with Ok(Some(Default::default()))` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/journal/truncate.rs:233:46: replace += with *= in Journal::truncate` | killed | killed (PR から) | 26 | 192 | - | 19.06/10.40 | - | v2 |
| `crates/ooxml-xlsx/src/journal/truncate.rs:300:16: delete ! in Journal::fast_plan` | killed | killed (PR から) | 35 | 130 | - | 8.35/8.46 | - | v1 |
| `crates/ooxml-xlsx/src/journal/view.rs:167:13: replace && with || in Journal::push_key` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/journal/view.rs:397:9: replace Journal::resolved_style -> std::result::Result<Option<ResolvedStyle>, JournalError> with Ok(Some(Default::default()))` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/journal/view.rs:428:21: replace > with == in Journal::cell_styles` | killed | killed (PR から) | 155 | 4 | - | 7.91/7.91 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/app_xml.rs:158:12: delete ! in update` | killed | killed (PR から) | 21 | 12 | - | 15.59/15.28 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/app_xml.rs:196:30: replace + with * in write` | survived | survived | 25 | 190 | 329 | 25.25/14.89 | 14.89/22.24 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/app_xml.rs:53:5: replace property_index -> Option<usize> with Some(0)` | killed | killed (PR から) | 56 | 14 | - | 17.08/17.83 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/app_xml.rs:79:8: delete ! in blocks` | killed | killed (PR から) | 34 | 13 | - | 37.94/34.52 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet.rs:363:42: replace > with == in Workbook::copy_sheet_on` | killed | killed (PR から) | 36 | 124 | - | 9.00/8.27 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet.rs:383:5: replace stage_copies -> Result<(BTreeMap<String, String>, String)> with Ok((BTreeMap::new(), String::new()))` | killed | killed (PR から) | 666 | 121 | - | 7.78/8.09 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet.rs:519:5: replace numbered -> String with "xyzzy".into()` | killed | killed (PR から) | 34 | 126 | - | 9.25/8.37 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet.rs:540:5: replace check_relationship_ids -> Result<()> with Ok(())` | killed | killed (PR から) | 37 | 18 | - | 30.21/36.62 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/guards.rs:28:5: replace blocked -> Error with Default::default()` | unviable | unviable | 3 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:116:31: replace == with != in Identities::prepare` | survived | survived | 58 | 191 | 320 | 36.72/14.41 | 14.41/9.73 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:262:51: replace && with || in Identities::vml` | killed | killed (PR から) | 18 | 11 | - | 11.53/10.29 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:274:35: replace < with > in Identities::vml` | killed | killed (PR から) | 12 | 127 | - | 8.94/7.83 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:296:9: replace Identities::vml_block -> Option<u32> with None` | survived | survived | 19 | 185 | 321 | 15.31/9.28 | 9.28/13.41 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:343:8: delete ! in validate_table_maps` | killed | killed (PR から) | 25 | 12 | - | 17.75/16.63 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/identities.rs:84:65: delete ! in Identities::prepare` | timeout | timeout (PR から) | 41 | 600 | - | 22.23/13.44 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/parts.rs:115:5: replace collect -> Result<BTreeMap<String, Kind>> with Ok(BTreeMap::new())` | killed | killed (PR から) | 54 | 12 | - | 17.02/15.83 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/parts.rs:43:9: replace Kind::locations -> PartKind with Default::default()` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/references.rs:155:45: replace && with || in FormulaScan<'a, '_>::visit` | killed | killed (PR から) | 525 | 196 | - | 62.89/26.44 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/references.rs:155:48: delete ! in FormulaScan<'a, '_>::visit` | killed | killed (PR から) | 27 | 128 | - | 8.72/9.72 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/copy_sheet/references.rs:77:9: replace References<'_>::apply -> Result<()> with Ok(())` | killed | killed (PR から) | 54 | 280 | - | 24.81/37.12 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:1023:5: replace formula_paths -> Vec<([usize; 3], FormulaEdit)> with vec![([0; 3], Default::default())]` | killed | killed (PR から) | 65 | 112 | - | 8.26/7.85 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:1068:17: replace && with || in Workbook::edit_grid` | killed | killed (PR から) | 36 | 123 | - | 9.25/7.59 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:1119:12: delete ! in Workbook::edit_grid` | killed | killed (PR から) | 30 | 19 | - | 32.03/26.76 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:1218:95: replace && with || in Workbook::edit_grid` | killed | killed (PR から) | 38 | 207 | - | 20.55/13.99 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:1284:20: delete field styles from struct Keep expression in Workbook::edit_grid` | killed | killed (PR から) | 41 | 130 | - | 9.60/8.42 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:1287:40: replace && with || in Workbook::edit_grid` | killed | killed (PR から) | 28 | 189 | - | 28.98/11.13 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:1309:22: replace != with == in Workbook::edit_grid` | survived | survived | 29 | 184 | 462 | 15.24/9.04 | 9.04/37.06 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:315:5: replace relative -> bool with true` | killed | killed (PR から) | 177 | 126 | - | 9.83/8.61 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:470:41: replace + with - in GridPlan::validate` | killed | killed (PR から) | 34 | 116 | - | 9.17/8.39 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:495:29: replace != with == in GridPlan::validate` | killed | killed (PR から) | 31 | 12 | - | 17.28/16.97 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:502:33: replace match guard to != from with false in GridPlan::validate` | killed | killed (PR から) | 19 | 12 | - | 24.35/21.74 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:662:5: replace remove_indices -> Vec<std::ops::Range<usize>> with vec![Range::from_iter([1])]` | unviable | unviable | 11 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:740:27: replace - with / in translate_from` | killed | killed (PR から) | 460 | 127 | - | 9.35/7.86 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/grid.rs:965:5: replace position_dependent -> bool with false` | killed | killed (PR から) | 37 | 125 | - | 9.76/11.28 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1214:23: replace match guard !own && kind == PartKind::Vml with false in objects` | killed | killed (PR から) | 20 | 16 | - | 14.26/13.00 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1241:20: delete ! in objects` | killed | killed (PR から) | 22 | 15 | - | 29.38/24.98 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1495:18: replace == with != in check_object_with_notes` | killed | killed (PR から) | 30 | 26 | - | 35.62/33.67 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1524:63: replace == with != in check_object_with_notes` | killed | killed (PR から) | 23 | 31 | - | 18.59/15.47 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1563:13: replace && with || in check_unregistered_mappings` | killed | killed (PR から) | 27 | 21 | - | 18.87/18.93 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1571:5: replace check_marker -> Result<()> with Ok(())` | killed | killed (PR から) | 58 | 18 | - | 19.96/17.53 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:159:33: replace -= with /= in Features::finish` | killed | killed (PR から) | 19 | 18 | - | 14.81/12.80 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:1663:17: replace || with && in completeness` | survived | survived | 47 | 226 | 353 | 22.77/17.41 | 17.41/11.95 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:270:13: replace || with && in Planner<'_, '_>::pivot_source` | killed | killed (PR から) | 25 | 12 | - | 24.07/24.23 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:283:35: replace < with <= in Planner<'_, '_>::pivot_source` | killed | killed (PR から) | 418 | 13 | - | 30.79/27.96 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:287:13: replace || with && in Planner<'_, '_>::pivot_source` | killed | killed (PR から) | 19 | 17 | - | 10.43/10.75 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:353:17: replace && with || in Planner<'_, '_>::scan` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:382:13: replace && with || in Planner<'_, '_>::scan` | killed | killed (PR から) | 20 | 14 | - | 13.85/13.56 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:404:20: replace == with != in Planner<'_, '_>::scan` | survived | survived | 28 | 187 | 319 | 25.07/10.83 | 10.83/9.56 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:443:17: replace && with || in Planner<'_, '_>::scan` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:446:27: replace == with != in Planner<'_, '_>::scan` | killed | killed (PR から) | 27 | 14 | - | 32.68/28.53 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:624:29: replace && with || in Planner<'_, '_>::value` | survived | survived | 28 | 192 | 326 | 28.16/11.46 | 11.46/11.68 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:624:59: delete ! in Planner<'_, '_>::value` | killed | killed (PR から) | 26 | 18 | - | 20.46/17.94 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:754:53: replace < with == in Planner<'_, '_>::value` | survived | survived | 55 | 228 | 353 | 20.46/29.45 | 29.45/22.58 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:764:20: replace match guard matches!(band.axis, Axis::Column) && let Some(filter) = site.filter with true in Planner<'_, '_>::value` | unviable | unviable | 12 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/features.rs:984:36: replace >= with < in Planner<'_, '_>::numeric` | killed | killed (PR から) | 18 | 125 | - | 10.81/7.93 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/grid/row_move.rs:97:17: delete field has_cache from struct FCell expression in RowMove::census_slice` | killed | killed (PR から) | 104 | 117 | - | 6.65/7.28 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:1091:95: replace == with != in Workbook::listed` | killed | killed (PR から) | 25 | 12 | - | 22.13/20.58 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:1431:28: replace < with > in Workbook::check_three_d_order` | killed | killed (PR から) | 30 | 17 | - | 23.29/20.06 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:1628:9: replace Workbook::tab_color_call -> Result<(Vec<(&'static str, &'a String)>, String)> with Ok((vec![], "xyzzy".into()))` | killed | killed (PR から) | 45 | 137 | - | 14.40/11.92 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:1628:9: replace Workbook::tab_color_call -> Result<(Vec<(&'static str, &'a String)>, String)> with Ok((vec![], String::new()))` | killed | killed (PR から) | 97 | 129 | - | 11.47/9.38 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:1971:9: replace Workbook::rewrite_raw_sheet_names -> Result<()> with Ok(())` | killed | killed (PR から) | 41 | 128 | - | 9.87/8.34 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2012:67: replace == with != in Workbook::rewrite_raw_sheet_names` | killed | killed (PR から) | 30 | 18 | - | 25.11/22.26 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2043:46: replace && with || in Workbook::rewrite_registered_formulas` | survived | survived | 29 | 243 | 347 | 20.60/17.99 | 17.99/24.56 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2063:47: delete ! in Workbook::rewrite_registered_formulas` | killed | killed (PR から) | 30 | 126 | - | 9.23/7.78 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2328:55: replace - with + in Workbook::delete` | killed | killed (PR から) | 38 | 18 | - | 15.55/15.35 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2330:46: replace > with == in Workbook::delete` | killed | killed (PR から) | 30 | 22 | - | 34.99/27.68 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2441:12: delete ! in Workbook::closed_set` | killed | killed (PR から) | 569 | 130 | - | 9.98/22.31 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2511:12: delete ! in Workbook::check_tables_and_pivots` | killed | killed (PR から) | 32 | 12 | - | 22.58/20.98 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:2610:42: replace || with && in collect_registered_formulas` | survived | survived | 34 | 316 | 334 | 41.41/45.65 | 45.65/12.74 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:290:47: replace - with + in Change::refs_to_lower` | killed | killed (PR から) | 35 | 124 | - | 8.59/6.93 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:293:125: replace && with || in Change::refs_to_lower` | killed | killed (PR から) | 14 | 129 | - | 8.83/8.45 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:349:5: replace malformed -> Error with Default::default()` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:358:5: replace sheet_children -> Result<Vec<usize>> with Ok(vec![1])` | killed | killed (PR から) | 257 | 115 | - | 10.43/8.14 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:363:5: replace sheets_lens -> Result<LensMut<'_, sml::Sheets>> with Ok(LensMut::new(Default::default()))` | unviable | unviable | 3 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:378:9: replace Workbook::defined_name_nodes -> Result<Vec<ooxml_core::RawNode>> with Ok(vec![])` | killed | killed (PR から) | 41 | 19 | - | 23.74/19.21 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:588:22: replace == with != in crate::Worksheet<'_>::set_print_references_staged` | killed | killed (PR から) | 25 | 13 | - | 15.12/14.32 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:713:16: delete ! in Workbook::formulas_where` | killed | killed (PR から) | 38 | 15 | - | 29.38/29.81 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/mod.rs:913:142: delete field deleting from struct Change expression in Workbook::commit_with_views` | killed | killed (PR から) | 162 | 129 | - | 8.85/8.15 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/names.rs:174:36: replace == with != in PrefixEdit<'_>::rewrite_prefix` | killed | killed (PR から) | 28 | 128 | - | 8.32/11.39 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/names.rs:35:43: replace > with < in looks_like_a1` | killed | killed (PR から) | 33 | 127 | - | 9.28/9.16 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/names.rs:45:63: replace + with - in looks_like_r1c1` | survived | survived | 22 | 210 | 458 | 15.45/13.21 | 13.21/15.03 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/names.rs:59:5: delete ! in needs_quotes` | killed | killed (PR から) | 134 | 140 | - | 15.87/15.99 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/names.rs:69:24: replace || with && in quote_span` | killed | killed (PR から) | 24 | 12 | - | 21.66/19.61 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/rename_spelling.rs:112:48: replace || with && in restore` | killed | killed (PR から) | 27 | 123 | - | 9.43/7.98 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/rename_spelling.rs:121:72: replace && with || in restore` | killed | killed (PR から) | 27 | 133 | - | 7.03/6.79 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/rename_spelling.rs:160:47: delete ! in write_back` | killed | killed (PR から) | 24 | 12 | - | 16.57/15.86 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/scan.rs:106:13: delete match arm [0xFF, 0xFE, rest @..] in scan` | survived | survived | 45 | 201 | 329 | 16.97/20.07 | 20.07/9.91 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/scan.rs:158:74: replace == with != in scan` | killed | killed (PR から) | 24 | 18 | - | 18.23/16.01 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/scan.rs:274:48: replace != with == in Needle::part_cannot_mention` | killed | killed (PR から) | 70 | 130 | - | 7.42/6.61 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/scan.rs:314:43: delete ! in contains_folded` | killed | killed (PR から) | 20 | 130 | - | 8.87/8.43 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/scan.rs:339:9: delete ! in has_text_before_a_child` | killed | killed (PR から) | 85 | 13 | - | 25.21/22.94 | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/scan.rs:43:5: replace describe -> String with String::new()` | survived | survived | 30 | 184 | 350 | 27.79/9.77 | 9.77/19.23 | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/scan.rs:86:33: replace && with || in scan` | unviable | unviable | 3 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:111:9: replace Workbook::rename_table_column -> Result<Vec<RewrittenLocation>> with Ok(vec![Default::default()])` | unviable | unviable | 2 | - | - | - | - | v2 |
| `crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:196:12: delete ! in Workbook::rename_table_column` | killed | killed (PR から) | 771 | 133 | - | 10.88/15.87 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:331:13: delete match arm [table] in Workbook::table_for_rename` | killed | killed (PR から) | 62 | 130 | - | 13.55/9.31 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:461:21: replace || with && in mentions` | killed | killed (PR から) | 18 | 129 | - | 11.85/10.48 | - | v1 |
| `crates/ooxml-xlsx/src/sheet_ops/table_rename.rs:759:5: replace value_span -> Option<Range<usize>> with Some(Range::new(0))` | unviable | unviable | 2 | - | - | - | - | v2 |

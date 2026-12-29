# 名前付き変異のパリティ (#753 part 1、#739 手順 7 込み)

`tools/mutation-parity.sh` の出力。PR = `OOXML_FULL_ORACLES` 未設定 (件数は既定の 1/4、生成器の網羅・kill テストは skip)、FULL = `OOXML_FULL_ORACLES=1` (既定の件数、skip なし)。PR で殺した変異は FULL でも殺すとみなし、FULL は PR の生き残りにだけ回す。

実行終了時の負荷: ` 03:25:35 up 18 days, 17:47,  1 user,  load average: 14.25, 17.84, 21.61`

| 変異 | PR で殺す | FULL で殺す | PR 秒 | FULL 秒 | 負荷 (1 分) |
| --- | --- | --- | --- | --- | --- |
| `BarrierMutant::AllowUnsalted` | killed | killed | 0 | - | 9.56 |
| `BarrierMutant::DropFirstHidden` | killed | killed | 0 | - | 9.56 |
| `BarrierMutant::LinkTargetLast` | killed | killed | 0 | - | 9.83 |
| `BarrierMutant::NoKey` | killed | killed | 0 | - | 9.83 |
| `BarrierMutant::NoTargets` | killed | killed | 0 | - | 8.17 |
| `BarrierMutant::ReplayCanonical` | killed | killed | 0 | - | 8.56 |
| `BarrierMutant::TableNoTargets` | killed | killed | 0 | - | 8.56 |
| `BarrierMutant::TableProjectionFails` | killed | killed | 4 | - | 8.84 |
| `Hook::C7KeepsS0` | killed | killed | 0 | - | 10.30 |
| `Hook::CensusTreeDropsText` | killed | killed | 0 | - | 10.30 |
| `Hook::ChunkHeaderInFirstRows` | killed | killed | 0 | - | 10.30 |
| `Hook::ChunkModRows` | killed | killed | 31 | - | 11.74 |
| `Hook::ChunkRegisterOnlyFromBytes` | killed | killed | 0 | - | 11.85 |
| `Hook::CopyForkConsumesQueue` | killed | killed | 3 | - | 11.85 |
| `Hook::CopyNarrowUnshifted` | killed | killed | 30 | - | 13.22 |
| `Hook::CopyReusesCleanTree` | killed | killed | 32 | - | 16.05 |
| `Hook::CopyReusesEditedTree` | killed | killed | 7 | - | 45.96 |
| `Hook::CopyWalkSkipsTables` | killed | killed | 7 | - | 48.28 |
| `Hook::DropSeenRow` | killed | killed | 8 | - | 51.86 |
| `Hook::FormulaOnly` | killed | killed | 0 | - | 51.86 |
| `Hook::KeepDirty` | killed | killed | 5 | - | 60.85 |
| `Hook::NoDerived` | killed | killed | 0 | - | 60.85 |
| `Hook::NoSstReset` | killed | killed | 6 | - | 57.74 |
| `Hook::OnlyCellXfsMark` | killed | killed | 4 | - | 55.20 |
| `Hook::OutputMemoKeepsIds` | killed | killed | 0 | - | 51.98 |
| `Hook::OutputTakesBaseEntry` | killed | killed | 0 | - | 51.98 |
| `Hook::ParkedIgnoresGeneration` | killed | killed | 7 | - | 46.59 |
| `Hook::ReplayUnderFreshArchiveId` | killed | killed | 26 | - | 37.09 |
| `Hook::RowCensusTextKept` | killed | killed | 0 | - | 37.47 |
| `Hook::RowColumnsKept` | killed | killed | 7 | - | 36.24 |
| `Hook::RowDisturbedOrderKept` | killed | killed | 4 | - | 34.54 |
| `Hook::RowDoubleFMoved` | killed | killed | 26 | - | 27.75 |
| `Hook::RowIndexItemsKept` | killed | killed | 0 | - | 10.95 |
| `Hook::RowKindNotDerived` | killed | killed | 7 | - | 11.17 |
| `Hook::RowShiftSkipsOne` | killed | killed | 0 | - | 11.17 |
| `Hook::RowStripByFid` | killed | killed | 26 | - | 13.16 |
| `Hook::RowStripCacheKept` | killed | killed | 0 | - | 14.93 |
| `Hook::RowStripOnlySheetCarried` | killed | killed | 0 | - | 15.58 |
| `Hook::RowStrippedFlagKept` | killed | killed | 3 | - | 15.58 |
| `Hook::RowVmCellsKept` | survives | survives | 64 | 192 | 12.16 |
| `Hook::RowWhitespaceNotCounted` | killed | killed | 25 | - | 9.03 |
| `Hook::RowWrappedGridMoved` | killed | killed | 7 | - | 9.77 |
| `Hook::ShiftedRowIsChanged` | killed | killed | 28 | - | 11.87 |
| `Hook::SstDeltaAnyDepth` | killed | killed | 3 | - | 12.04 |
| `Hook::SstDeltaIgnoresRemoved` | killed | killed | 0 | - | 10.42 |
| `Hook::SstIndexIgnoresSstRev` | killed | killed | 33 | - | 11.97 |
| `Hook::SstScanReusesEdited` | killed | killed | 0 | - | 11.97 |
| `Hook::StyleDeltaAddedAboveMax` | killed | killed | 27 | - | 12.57 |
| `Hook::StyleDeltaAddedBelowMax` | killed | killed | 0 | - | 9.42 |
| `Hook::StyleDeltaIgnoresGaps` | killed | killed | 5 | - | 10.03 |
| `Hook::StyleDeltaIgnoresOldTag` | killed | killed | 0 | - | 10.03 |
| `Hook::StyleDeltaRemovedAtMax` | killed | killed | 0 | - | 10.03 |
| `Hook::StyleScanReusesEdited` | killed | killed | 0 | - | 14.03 |
| `Hook::StyleUsesIgnoreRowCol` | killed | killed | 7 | - | 14.27 |
| `Hook::StyleUsesIgnoreText` | killed | killed | 7 | - | 14.40 |
| `Hook::TableNamesIgnoreGeneration` | killed | killed | 4 | - | 14.28 |
| `Hook::TextMemoByName` | killed | killed | 0 | - | 61.04 |
| `Hook::TextMemoDropsKept` | killed | killed | 54 | - | 71.63 |
| `Hook::TreeCountRowsOnly` | killed | killed | 0 | - | 71.63 |
| `Hook::TreeScanIgnoresRowS` | killed | killed | 0 | - | 71.63 |
| `Hook::ViewsOnlyByName` | killed | killed | 30 | - | 15.92 |
| `Hook::ViewsOnlyTakesDetached` | killed | killed | 28 | - | 16.50 |
| `Mode::IgnoresHazards` | killed | killed | 33 | - | 16.71 |
| `Mode::IgnoresSplitText` | killed | killed | 32 | - | 15.88 |
| `Mode::MissesEndpoints` | killed | killed | 31 | - | 9.52 |
| `Mode::MissesQuoted` | killed | killed | 7 | - | 10.07 |
| `NarrowMutant::CensusKeepsOldIndex` | killed | killed | 0 | - | 10.07 |
| `NarrowMutant::CensusKeepsSpill` | survives | survives | 61 | 133 | 9.86 |
| `NarrowMutant::CopyTouchedCensus` | killed | killed | 0 | - | 10.36 |
| `NarrowMutant::NoFirstVisibleLoad` | killed | killed | 9 | - | 10.62 |
| `NarrowMutant::RenameDocsUntouched` | killed | killed | 3 | - | 10.17 |
| `NarrowMutant::StaleIndexKeys` | killed | killed | 0 | - | 10.17 |
| `NormMutant::DropRestoredCache` | killed | killed | 9 | - | 17.08 |
| `NormMutant::IgnoreStrip` | killed | killed | 0 | - | 17.08 |
| `NormMutant::NoSettle` | killed | killed | 3 | - | 16.83 |
| `NormMutant::NoStructural` | killed | killed | 10 | - | 16.33 |
| `NormMutant::NoStyleSeeds` | killed | killed | 9 | - | 15.73 |
| `NormMutant::OldCacheKey` | killed | killed | 4 | - | 15.83 |
| `SaveMutant::C7SkipsCarried` | killed | killed | 3 | - | 15.45 |
| `SaveMutant::ChainKept` | killed | killed | 3 | - | 15.45 |
| `SaveMutant::DeadMarkDropsFx` | killed | killed | 28 | - | 14.04 |
| `SaveMutant::DeclineKeepsShadow` | killed | killed | 4 | - | 14.03 |
| `SaveMutant::DeclineWithoutMetadataOpen` | killed | killed | 4 | - | 14.03 |
| `SaveMutant::DimensionByTracked` | killed | killed | 5 | - | 21.16 |
| `SaveMutant::DirtyNonSheetParts` | killed | killed | 0 | - | 61.95 |
| `SaveMutant::DropRecordsAtCompaction` | killed | killed | 6 | - | 65.02 |
| `SaveMutant::EmptyLogKeepsRestoredShadow` | killed | killed | 49 | - | 70.62 |
| `SaveMutant::FoldOriginsAtCompaction` | killed | killed | 5 | - | 72.88 |
| `SaveMutant::FullAsVouched` | killed | killed | 5 | - | 41.73 |
| `SaveMutant::FullRebuildFails` | killed | killed | 0 | - | 41.73 |
| `SaveMutant::NoC7` | killed | killed | 3 | - | 39.67 |
| `SaveMutant::NoHandOffTargets` | killed | killed | 7 | - | 38.33 |
| `SaveMutant::NoR1` | killed | killed | 3 | - | 37.18 |
| `SaveMutant::NoR2` | killed | killed | 0 | - | 37.18 |
| `SaveMutant::NoR3` | killed | killed | 0 | - | 37.18 |
| `SaveMutant::NoR4` | killed | killed | 0 | - | 37.18 |
| `SaveMutant::NoSstFullUpgrade` | killed | killed | 0 | - | 25.23 |
| `SaveMutant::NothingWrittenIgnoresStructural` | killed | killed | 0 | - | 25.23 |
| `SaveMutant::OutputMemoBeforeC7` | killed | killed | 0 | - | 25.23 |
| `SaveMutant::OwnCellSnapshots` | killed | killed | 5 | - | 24.33 |
| `SaveMutant::PublishEarly` | killed | killed | 2 | - | 24.33 |
| `SaveMutant::R1AnyCell` | killed | killed | 5 | - | 22.68 |
| `SaveMutant::R1BeforeValidation` | killed | killed | 0 | - | 22.68 |
| `SaveMutant::R1MissingAsNoop` | killed | killed | 4 | - | 22.68 |
| `SaveMutant::R1SkipGroup` | survives | survives | 62 | 123 | 14.00 |
| `SaveMutant::R3HandoffSeeded` | killed | killed | 5 | - | 13.81 |
| `SaveMutant::R3MissingIsContent` | killed | killed | 8 | - | 13.90 |
| `SaveMutant::R3SeedRaw` | killed | killed | 5 | - | 13.91 |
| `SaveMutant::R3SubtractChanged` | killed | killed | 3 | - | 10.56 |
| `SaveMutant::RebaseFails` | killed | killed | 0 | - | 10.56 |
| `SaveMutant::RebaseIgnoresDisturbed` | killed | killed | 4 | - | 11.15 |
| `SaveMutant::RebaseKeepsCommentState` | killed | killed | 3 | - | 11.62 |
| `SaveMutant::RebaseKeepsDirty` | killed | killed | 0 | - | 11.62 |
| `SaveMutant::RebaseKeepsObjectState` | killed | killed | 4 | - | 11.73 |
| `SaveMutant::RebaseKeepsOldPackage` | killed | killed | 0 | - | 11.73 |
| `SaveMutant::RebaseKeepsRegistries` | killed | killed | 0 | - | 11.73 |
| `SaveMutant::RebaseKeepsRemovedSheetIds` | killed | killed | 3 | - | 11.91 |
| `SaveMutant::RebaseKeepsResultsStripped` | killed | killed | 4 | - | 11.84 |
| `SaveMutant::RebaseKeepsStaleCmSet` | killed | killed | 11 | - | 12.24 |
| `SaveMutant::RebaseKeepsStaleGraph` | killed | killed | 3 | - | 12.38 |
| `SaveMutant::RebaseKeepsTableRegistry` | killed | killed | 12 | - | 51.46 |
| `SaveMutant::RebaseSkipsMetadataRebuild` | killed | killed | 11 | - | 47.15 |
| `SaveMutant::RebaseSkipsPart` | killed | killed | 0 | - | 47.15 |
| `SaveMutant::RebaseStaleCensusEntry` | killed | killed | 0 | - | 47.15 |
| `SaveMutant::RebaseStaleSstCount` | killed | killed | 0 | - | 47.15 |
| `SaveMutant::RecoveryDropsLastOp` | killed | killed | 0 | - | 47.15 |
| `SaveMutant::ReplayDropsRecords` | killed | killed | 3 | - | 44.65 |
| `SaveMutant::RestoreKeepsDirty` | survives | survives | 65 | 123 | 24.48 |
| `SaveMutant::ReversedSheetIds` | killed | killed | 0 | - | 14.31 |
| `SaveMutant::SaveKeepsEndedRecord` | killed | killed | 3 | - | 14.31 |
| `SaveMutant::SkipGrowsDimension` | killed | killed | 6 | - | 14.13 |
| `SaveMutant::SstCountsFail` | killed | killed | 9 | - | 13.73 |
| `SaveMutant::StaleAfterStep2` | killed | killed | 3 | - | 13.83 |
| `SaveMutant::StaleCensusPosition` | killed | killed | 0 | - | 13.83 |
| `SaveMutant::StaleGraphEdge` | killed | killed | 0 | - | 13.83 |
| `SaveMutant::StaleRemovedSheetIds` | killed | killed | 3 | - | 14.08 |
| `SaveMutant::StaleSstLookup` | killed | killed | 0 | - | 14.08 |
| `SaveMutant::StructuralStripsDropped` | killed | killed | 0 | - | 14.08 |
| `SheetMutant::AutofilterNoEpoch` | killed | killed | 5 | - | 14.16 |
| `SheetMutant::ChartProjectionFails` | killed | killed | 0 | - | 14.16 |
| `SheetMutant::ChartReadsFutureStrips` | killed | killed | 9 | - | 13.59 |
| `SheetMutant::ChartReadsStaleCache` | killed | killed | 6 | - | 13.27 |
| `SheetMutant::CopyDropsPendingRecords` | killed | killed | 3 | - | 13.27 |
| `SheetMutant::CopyFreshRedrawn` | killed | killed | 4 | - | 13.17 |
| `SheetMutant::CopyMapsFutureStrips` | killed | killed | 3 | - | 13.24 |
| `SheetMutant::CopyNoEpoch` | killed | killed | 3 | - | 13.30 |
| `SheetMutant::CopyNoInheritance` | killed | killed | 3 | - | 13.30 |
| `SheetMutant::CopyRedrawsGuids` | killed | killed | 3 | - | 12.95 |
| `SheetMutant::CopySkipsResultCells` | killed | killed | 3 | - | 12.88 |
| `SheetMutant::CopyStripsDropped` | killed | killed | 3 | - | 12.88 |
| `SheetMutant::DeleteKeepsChain` | killed | killed | 0 | - | 12.81 |
| `SheetMutant::EchoKeptOnDelete` | killed | killed | 27 | - | 15.33 |
| `SheetMutant::EchoKeptOnTableRename` | killed | killed | 29 | - | 14.76 |
| `SheetMutant::HeaderEchoKept` | killed | killed | 31 | - | 16.34 |
| `SheetMutant::HeaderNotTarget` | killed | killed | 31 | - | 19.02 |
| `SheetMutant::NameCalcDropped` | killed | killed | 3 | - | 19.02 |
| `SheetMutant::NameNoEpoch` | killed | killed | 10 | - | 18.96 |
| `SheetMutant::NameScopeByIndex` | killed | killed | 11 | - | 25.06 |
| `SheetMutant::NoStrips` | killed | killed | 0 | - | 25.06 |
| `SheetMutant::ReuseDeadId` | killed | killed | 21 | - | 21.61 |
| `SheetMutant::TabColorByIndex` | killed | killed | 7 | - | 20.92 |
| `SheetMutant::TabColorNoOpLogged` | killed | killed | 22 | - | 19.20 |
| `SheetMutant::TableNoEpoch` | killed | killed | 23 | - | 17.15 |
| `SheetMutant::TableRenameNoRecord` | killed | killed | 30 | - | 18.39 |
| `SpliceMutant::EchoKeptOnDeath` | killed | killed | 2 | - | 18.39 |
| `SpliceMutant::EchoKeptOnRewrite` | killed | killed | 3 | - | 17.96 |
| `SpliceMutant::PartWayKeepsSteps` | killed | killed | 26 | - | 16.73 |
| `SpliceMutant::PerStepRewrite` | killed | killed | 26 | - | 15.84 |
| `StructuralMutant::CalcDropped` | killed | killed | 3 | - | 15.84 |
| `StructuralMutant::DropCarriedStyleSeeds` | killed | killed | 0 | - | 15.84 |
| `StructuralMutant::NoCounterAdvance` | killed | killed | 4 | - | 15.53 |
| `StructuralMutant::NoRecover` | killed | killed | 0 | - | 15.53 |
| `StructuralMutant::OwnSheetOnly` | killed | killed | 3 | - | 15.09 |
| `StructuralMutant::ReplayDraws` | killed | killed | 5 | - | 14.68 |
| `StructuralMutant::RestoreClearsCarried` | killed | killed | 7 | - | 14.64 |
| `StructuralMutant::StepMapOnText` | killed | killed | 3 | - | 14.43 |
| `TruncMutant::BelowMark` | killed | killed | 0 | - | 14.43 |
| `TruncMutant::FastKeepsEnds` | killed | killed | 3 | - | 14.43 |
| `TruncMutant::FastKeepsKeys` | killed | killed | 3 | - | 14.71 |
| `TruncMutant::FastKeepsTracked` | killed | killed | 5 | - | 15.30 |
| `TruncMutant::FastNoFallback` | killed | killed | 4 | - | 15.59 |
| `TruncMutant::FastNoGenerationBump` | killed | killed | 4 | - | 15.63 |
| `TruncMutant::FastNoGrowthMark` | killed | killed | 3 | - | 15.63 |
| `TruncMutant::FastRestoresOldestFirst` | killed | killed | 3 | - | 14.78 |
| `TruncMutant::FastSkipsOneRestore` | killed | killed | 3 | - | 14.55 |
| `TruncMutant::FastSkipsReapply` | killed | killed | 4 | - | 14.27 |
| `TruncMutant::FastTakesIneligible` | killed | killed | 0 | - | 14.27 |
| `TruncMutant::ForceKeptStyleGrowth` | killed | killed | 4 | - | 14.57 |
| `TruncMutant::KeepsEndsAboveT` | killed | killed | 3 | - | 14.57 |
| `TruncMutant::RollsBackIdCounter` | killed | killed | 8 | - | 14.25 |

FULL が殺す: 186 / 190。PR が殺す: 186 / 190。

## FULL は殺すが PR は取りこぼす変異

なし

## FULL でも生き残る変異 (死んだ変異、等価変異、この道具では測れないもの)

- `Hook::RowVmCellsKept`: この道具では測れない (盲点): 専用テスト (`row_move.rs` の `killed(...)`) が自分で hook を立てるので、`OOXML_MUTANT` 下では skip する。PR でも専用テストを残す。
- `NarrowMutant::CensusKeepsSpill`: この道具では測れない (盲点): 専用テスト (`narrow.rs` の `with_mutant`) が自分で立てるので skip する。PR でも専用テストを残す。
- `SaveMutant::R1SkipGroup`: `ledger.rs` が「観測できない (kills == 0)」ことを検査している等価変異。
- `SaveMutant::RestoreKeepsDirty`: どこからも読まれない死んだ変異 (`Hook::KeepDirty` に置き換わった)。

## 実行メモ

- 190 変異 (`Hook` 54、`SaveMutant` 60、`SheetMutant` 26、`TruncMutant` 14、`BarrierMutant` 8、`StructuralMutant` 8、`NarrowMutant` 6、`NormMutant` 6、`SpliceMutant` 4、`prefilter_mode::Mode` 4)。前回の 188 に、#729 が足した `Hook::SstDeltaAnyDepth` と `Hook::TreeScanIgnoresRowS` が加わった。この 2 件は PR 列で殺された (3 秒と 0 秒)。
- PR 列は #739 手順 7 の本番どおり: `OOXML_FULL_ORACLES` 未設定。`OOXML_J0/J1/J2/J2B/J3/J3C_CASES` は既定の 1/4 (64、J2B は 125)。生成器の乱数列に依存する網羅・kill テスト (`skip_in_pr`) は skip。FULL 列は `OOXML_FULL_ORACLES=1`。道具は件数の環境変数を設定せず、テスト側の `full_run()` / `case_count()` に任せる。
- PR が殺す 186、FULL が殺す 186。**PR が取りこぼして FULL が殺す変異は 0 件**。PR で殺した 186 件は FULL を回していない (PR のテストは FULL の部分集合なので、PR で殺せれば FULL でも殺せる)。PR 秒が長い kill (10 秒以上の 34 件) も固定テストか DT 行で死ぬ (生成器のケースを 0 件にして確認済み、PR #815 round 1)。proptest のシードには頼っていない。生き残った 4 件は PR の生き残りとして FULL を回し、FULL でも生き残った。
- 実行時間 (`heavy.sh` の順番待ちを除く): PR 列の合計 1,566 秒、FULL 列 (4 件) 571 秒。終了は 2026-12-29 03:25 UTC。大半は `heavy.sh` の順番待ち。実行中の負荷平均 (1 分) は各行の列にあり、7 から 73 (他のエージェントのビルドと重なった)。
- ベースライン (変異なし、PR モード) は 1,488 件が通った (68 秒)。

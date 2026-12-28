# 名前付き変異のパリティ (#753 part 1)

`tools/mutation-parity.sh` の出力。PR = `OOXML_PR_MODE=1` と `OOXML_J0/J1/J2/J2B/J3/J3C_CASES` を既定値の 1/4、FULL = 既定の件数。`OOXML_PR_MODE` を読むテストはまだ無く、手順 7 の「網羅・生成テストの skip」は模していない (手順 7 が入ったら道具を更新する)。PR で殺した変異は FULL でも殺すとみなし、FULL は PR の生き残りにだけ回す。

実行終了時の負荷: ` 14:19:35 up 18 days,  4:41,  4 users,  load average: 11.31, 15.78, 20.71`

| 変異 | PR で殺す | FULL で殺す | PR 秒 | FULL 秒 | 負荷 (1 分) |
| --- | --- | --- | --- | --- | --- |
| `BarrierMutant::AllowUnsalted` | killed | killed | 0 | - | 13.94 |
| `BarrierMutant::DropFirstHidden` | killed | killed | 0 | - | 13.94 |
| `BarrierMutant::LinkTargetLast` | killed | killed | 0 | - | 13.94 |
| `BarrierMutant::NoKey` | killed | killed | 0 | - | 13.94 |
| `BarrierMutant::NoTargets` | killed | killed | 0 | - | 13.94 |
| `BarrierMutant::ReplayCanonical` | killed | killed | 0 | - | 13.94 |
| `BarrierMutant::TableNoTargets` | killed | killed | 0 | - | 13.94 |
| `BarrierMutant::TableProjectionFails` | killed | killed | 5 | - | 13.87 |
| `Hook::C7KeepsS0` | killed | killed | 0 | - | 13.87 |
| `Hook::CensusTreeDropsText` | killed | killed | 0 | - | 13.87 |
| `Hook::ChunkHeaderInFirstRows` | killed | killed | 1 | - | 13.87 |
| `Hook::ChunkModRows` | killed | killed | 62 | - | 16.56 |
| `Hook::ChunkRegisterOnlyFromBytes` | killed | killed | 1 | - | 16.56 |
| `Hook::CopyForkConsumesQueue` | killed | killed | 4 | - | 16.27 |
| `Hook::CopyNarrowUnshifted` | killed | killed | 61 | - | 16.65 |
| `Hook::CopyReusesCleanTree` | killed | killed | 59 | - | 15.16 |
| `Hook::CopyReusesEditedTree` | killed | killed | 4 | - | 13.38 |
| `Hook::CopyWalkSkipsTables` | killed | killed | 1 | - | 13.35 |
| `Hook::DropSeenRow` | killed | killed | 4 | - | 13.64 |
| `Hook::FormulaOnly` | killed | killed | 0 | - | 13.64 |
| `Hook::KeepDirty` | killed | killed | 4 | - | 13.64 |
| `Hook::NoDerived` | killed | killed | 0 | - | 13.64 |
| `Hook::NoSstReset` | killed | killed | 4 | - | 13.27 |
| `Hook::OnlyCellXfsMark` | killed | killed | 4 | - | 12.85 |
| `Hook::OutputMemoKeepsIds` | killed | killed | 0 | - | 12.85 |
| `Hook::OutputTakesBaseEntry` | killed | killed | 0 | - | 13.26 |
| `Hook::ParkedIgnoresGeneration` | killed | killed | 8 | - | 13.48 |
| `Hook::ReplayUnderFreshArchiveId` | killed | killed | 48 | - | 19.26 |
| `Hook::RowCensusTextKept` | killed | killed | 0 | - | 19.26 |
| `Hook::RowColumnsKept` | killed | killed | 5 | - | 19.00 |
| `Hook::RowDisturbedOrderKept` | killed | killed | 0 | - | 19.00 |
| `Hook::RowDoubleFMoved` | killed | killed | 47 | - | 16.23 |
| `Hook::RowIndexItemsKept` | killed | killed | 0 | - | 14.86 |
| `Hook::RowKindNotDerived` | killed | killed | 13 | - | 16.68 |
| `Hook::RowShiftSkipsOne` | killed | killed | 0 | - | 16.68 |
| `Hook::RowStripByFid` | killed | killed | 50 | - | 17.53 |
| `Hook::RowStripCacheKept` | killed | killed | 0 | - | 17.53 |
| `Hook::RowStripOnlySheetCarried` | killed | killed | 0 | - | 17.53 |
| `Hook::RowStrippedFlagKept` | killed | killed | 0 | - | 17.53 |
| `Hook::RowVmCellsKept` | survives | survives | 88 | 132 | 31.87 |
| `Hook::RowWhitespaceNotCounted` | killed | killed | 50 | - | 18.98 |
| `Hook::RowWrappedGridMoved` | killed | killed | 13 | - | 18.15 |
| `Hook::ShiftedRowIsChanged` | killed | killed | 64 | - | 23.03 |
| `Hook::SstDeltaIgnoresRemoved` | killed | killed | 0 | - | 23.03 |
| `Hook::SstIndexIgnoresSstRev` | killed | killed | 73 | - | 25.60 |
| `Hook::SstScanReusesEdited` | killed | killed | 0 | - | 25.60 |
| `Hook::StyleDeltaAddedAboveMax` | killed | killed | 66 | - | 25.71 |
| `Hook::StyleDeltaAddedBelowMax` | killed | killed | 0 | - | 25.57 |
| `Hook::StyleDeltaIgnoresGaps` | killed | killed | 4 | - | 11.97 |
| `Hook::StyleDeltaIgnoresOldTag` | killed | killed | 0 | - | 11.97 |
| `Hook::StyleDeltaRemovedAtMax` | killed | killed | 0 | - | 11.97 |
| `Hook::StyleScanReusesEdited` | killed | killed | 0 | - | 11.97 |
| `Hook::StyleUsesIgnoreRowCol` | killed | killed | 13 | - | 12.14 |
| `Hook::StyleUsesIgnoreText` | killed | killed | 13 | - | 13.48 |
| `Hook::TableNamesIgnoreGeneration` | killed | killed | 0 | - | 13.48 |
| `Hook::TextMemoByName` | killed | killed | 0 | - | 13.48 |
| `Hook::TextMemoDropsKept` | killed | killed | 46 | - | 11.07 |
| `Hook::TreeCountRowsOnly` | killed | killed | 0 | - | 11.07 |
| `Hook::ViewsOnlyByName` | killed | killed | 61 | - | 18.63 |
| `Hook::ViewsOnlyTakesDetached` | killed | killed | 56 | - | 16.26 |
| `Mode::IgnoresHazards` | killed | killed | 63 | - | 14.37 |
| `Mode::IgnoresSplitText` | killed | killed | 61 | - | 18.16 |
| `Mode::MissesEndpoints` | killed | killed | 63 | - | 18.48 |
| `Mode::MissesQuoted` | killed | killed | 13 | - | 18.32 |
| `NarrowMutant::CensusKeepsOldIndex` | killed | killed | 0 | - | 7.90 |
| `NarrowMutant::CensusKeepsSpill` | survives | survives | 83 | 115 | 11.17 |
| `NarrowMutant::CopyTouchedCensus` | killed | killed | 0 | - | 13.80 |
| `NarrowMutant::NoFirstVisibleLoad` | killed | killed | 16 | - | 14.03 |
| `NarrowMutant::RenameDocsUntouched` | killed | killed | 1 | - | 14.11 |
| `NarrowMutant::StaleIndexKeys` | killed | killed | 0 | - | 14.11 |
| `NormMutant::DropRestoredCache` | killed | killed | 16 | - | 14.73 |
| `NormMutant::IgnoreStrip` | killed | killed | 0 | - | 14.73 |
| `NormMutant::NoSettle` | killed | killed | 5 | - | 51.70 |
| `NormMutant::NoStructural` | killed | killed | 19 | - | 42.52 |
| `NormMutant::NoStyleSeeds` | killed | killed | 18 | - | 36.35 |
| `NormMutant::OldCacheKey` | killed | killed | 5 | - | 34.80 |
| `SaveMutant::C7SkipsCarried` | killed | killed | 5 | - | 34.66 |
| `SaveMutant::ChainKept` | killed | killed | 5 | - | 34.52 |
| `SaveMutant::DeadMarkDropsFx` | killed | killed | 110 | - | 76.32 |
| `SaveMutant::DeclineKeepsShadow` | killed | killed | 11 | - | 79.75 |
| `SaveMutant::DeclineWithoutMetadataOpen` | killed | killed | 5 | - | 21.08 |
| `SaveMutant::DimensionByTracked` | killed | killed | 3 | - | 20.59 |
| `SaveMutant::DirtyNonSheetParts` | killed | killed | 0 | - | 20.59 |
| `SaveMutant::DropRecordsAtCompaction` | killed | killed | 3 | - | 20.59 |
| `SaveMutant::EmptyLogKeepsRestoredShadow` | killed | killed | 47 | - | 19.93 |
| `SaveMutant::FoldOriginsAtCompaction` | killed | killed | 3 | - | 19.29 |
| `SaveMutant::FullAsVouched` | killed | killed | 7 | - | 18.87 |
| `SaveMutant::FullRebuildFails` | killed | killed | 1 | - | 10.23 |
| `SaveMutant::NoC7` | killed | killed | 3 | - | 10.23 |
| `SaveMutant::NoHandOffTargets` | killed | killed | 14 | - | 13.02 |
| `SaveMutant::NoR1` | killed | killed | 3 | - | 13.34 |
| `SaveMutant::NoR2` | killed | killed | 0 | - | 13.34 |
| `SaveMutant::NoR3` | killed | killed | 0 | - | 13.34 |
| `SaveMutant::NoR4` | killed | killed | 0 | - | 13.34 |
| `SaveMutant::NoSstFullUpgrade` | killed | killed | 0 | - | 13.34 |
| `SaveMutant::NothingWrittenIgnoresStructural` | killed | killed | 0 | - | 13.34 |
| `SaveMutant::OutputMemoBeforeC7` | killed | killed | 0 | - | 13.34 |
| `SaveMutant::OwnCellSnapshots` | killed | killed | 6 | - | 13.63 |
| `SaveMutant::PublishEarly` | killed | killed | 3 | - | 13.82 |
| `SaveMutant::R1AnyCell` | killed | killed | 7 | - | 14.24 |
| `SaveMutant::R1BeforeValidation` | killed | killed | 0 | - | 14.24 |
| `SaveMutant::R1MissingAsNoop` | killed | killed | 4 | - | 14.22 |
| `SaveMutant::R1SkipGroup` | survives | survives | 97 | 127 | 21.23 |
| `SaveMutant::R3HandoffSeeded` | killed | killed | 6 | - | 20.26 |
| `SaveMutant::R3MissingIsContent` | killed | killed | 15 | - | 19.42 |
| `SaveMutant::R3SeedRaw` | killed | killed | 8 | - | 11.78 |
| `SaveMutant::R3SubtractChanged` | killed | killed | 0 | - | 11.78 |
| `SaveMutant::RebaseFails` | killed | killed | 0 | - | 11.78 |
| `SaveMutant::RebaseIgnoresDisturbed` | killed | killed | 0 | - | 12.68 |
| `SaveMutant::RebaseKeepsCommentState` | killed | killed | 2 | - | 12.68 |
| `SaveMutant::RebaseKeepsDirty` | killed | killed | 0 | - | 12.68 |
| `SaveMutant::RebaseKeepsObjectState` | killed | killed | 2 | - | 13.59 |
| `SaveMutant::RebaseKeepsOldPackage` | killed | killed | 0 | - | 13.59 |
| `SaveMutant::RebaseKeepsRegistries` | killed | killed | 0 | - | 13.59 |
| `SaveMutant::RebaseKeepsRemovedSheetIds` | killed | killed | 1 | - | 13.59 |
| `SaveMutant::RebaseKeepsResultsStripped` | killed | killed | 0 | - | 13.59 |
| `SaveMutant::RebaseKeepsStaleCmSet` | killed | killed | 5 | - | 14.10 |
| `SaveMutant::RebaseKeepsStaleGraph` | killed | killed | 0 | - | 13.85 |
| `SaveMutant::RebaseKeepsTableRegistry` | killed | killed | 2 | - | 13.85 |
| `SaveMutant::RebaseSkipsMetadataRebuild` | killed | killed | 5 | - | 15.70 |
| `SaveMutant::RebaseSkipsPart` | killed | killed | 0 | - | 15.70 |
| `SaveMutant::RebaseStaleCensusEntry` | killed | killed | 0 | - | 15.70 |
| `SaveMutant::RebaseStaleSstCount` | killed | killed | 0 | - | 16.29 |
| `SaveMutant::RecoveryDropsLastOp` | killed | killed | 0 | - | 21.24 |
| `SaveMutant::ReplayDropsRecords` | killed | killed | 4 | - | 20.82 |
| `SaveMutant::RestoreKeepsDirty` | survives | survives | 86 | 121 | 15.26 |
| `SaveMutant::ReversedSheetIds` | killed | killed | 0 | - | 16.59 |
| `SaveMutant::SaveKeepsEndedRecord` | killed | killed | 4 | - | 16.78 |
| `SaveMutant::SkipGrowsDimension` | killed | killed | 7 | - | 16.75 |
| `SaveMutant::SstCountsFail` | killed | killed | 21 | - | 19.11 |
| `SaveMutant::StaleAfterStep2` | killed | killed | 5 | - | 20.22 |
| `SaveMutant::StaleCensusPosition` | killed | killed | 0 | - | 21.96 |
| `SaveMutant::StaleGraphEdge` | killed | killed | 0 | - | 21.96 |
| `SaveMutant::StaleRemovedSheetIds` | killed | killed | 2 | - | 21.96 |
| `SaveMutant::StaleSstLookup` | killed | killed | 0 | - | 21.96 |
| `SaveMutant::StructuralStripsDropped` | killed | killed | 0 | - | 21.96 |
| `SheetMutant::AutofilterNoEpoch` | killed | killed | 23 | - | 25.64 |
| `SheetMutant::ChartProjectionFails` | killed | killed | 0 | - | 25.64 |
| `SheetMutant::ChartReadsFutureStrips` | killed | killed | 20 | - | 24.59 |
| `SheetMutant::ChartReadsStaleCache` | killed | killed | 10 | - | 23.42 |
| `SheetMutant::CopyDropsPendingRecords` | killed | killed | 4 | - | 22.34 |
| `SheetMutant::CopyFreshRedrawn` | killed | killed | 2 | - | 14.63 |
| `SheetMutant::CopyMapsFutureStrips` | killed | killed | 4 | - | 14.34 |
| `SheetMutant::CopyNoEpoch` | killed | killed | 3 | - | 14.39 |
| `SheetMutant::CopyNoInheritance` | killed | killed | 3 | - | 14.28 |
| `SheetMutant::CopyRedrawsGuids` | killed | killed | 3 | - | 14.10 |
| `SheetMutant::CopySkipsResultCells` | killed | killed | 4 | - | 14.33 |
| `SheetMutant::CopyStripsDropped` | killed | killed | 4 | - | 14.33 |
| `SheetMutant::DeleteKeepsChain` | killed | killed | 0 | - | 14.33 |
| `SheetMutant::EchoKeptOnDelete` | killed | killed | 48 | - | 15.96 |
| `SheetMutant::EchoKeptOnTableRename` | killed | killed | 56 | - | 14.89 |
| `SheetMutant::HeaderEchoKept` | killed | killed | 57 | - | 16.36 |
| `SheetMutant::HeaderNotTarget` | killed | killed | 60 | - | 20.69 |
| `SheetMutant::NameCalcDropped` | killed | killed | 4 | - | 20.31 |
| `SheetMutant::NameNoEpoch` | killed | killed | 15 | - | 21.03 |
| `SheetMutant::NameScopeByIndex` | killed | killed | 10 | - | 20.41 |
| `SheetMutant::NoStrips` | killed | killed | 0 | - | 20.41 |
| `SheetMutant::ReuseDeadId` | killed | killed | 11 | - | 19.12 |
| `SheetMutant::TabColorByIndex` | killed | killed | 4 | - | 18.55 |
| `SheetMutant::TabColorNoOpLogged` | killed | killed | 43 | - | 13.23 |
| `SheetMutant::TableNoEpoch` | killed | killed | 56 | - | 17.64 |
| `SheetMutant::TableRenameNoRecord` | killed | killed | 58 | - | 16.74 |
| `SpliceMutant::EchoKeptOnDeath` | killed | killed | 3 | - | 16.68 |
| `SpliceMutant::EchoKeptOnRewrite` | killed | killed | 3 | - | 16.68 |
| `SpliceMutant::PartWayKeepsSteps` | killed | killed | 7 | - | 16.27 |
| `SpliceMutant::PerStepRewrite` | killed | killed | 48 | - | 16.07 |
| `StructuralMutant::CalcDropped` | killed | killed | 4 | - | 15.75 |
| `StructuralMutant::DropCarriedStyleSeeds` | killed | killed | 0 | - | 15.75 |
| `StructuralMutant::NoCounterAdvance` | killed | killed | 5 | - | 15.61 |
| `StructuralMutant::NoRecover` | killed | killed | 0 | - | 15.61 |
| `StructuralMutant::OwnSheetOnly` | killed | killed | 3 | - | 15.61 |
| `StructuralMutant::ReplayDraws` | killed | killed | 0 | - | 15.40 |
| `StructuralMutant::RestoreClearsCarried` | killed | killed | 30 | - | 14.16 |
| `StructuralMutant::StepMapOnText` | killed | killed | 4 | - | 14.07 |
| `TruncMutant::BelowMark` | killed | killed | 4 | - | 13.66 |
| `TruncMutant::FastKeepsEnds` | killed | killed | 3 | - | 13.66 |
| `TruncMutant::FastKeepsKeys` | killed | killed | 3 | - | 13.53 |
| `TruncMutant::FastKeepsTracked` | killed | killed | 4 | - | 9.83 |
| `TruncMutant::FastNoFallback` | killed | killed | 4 | - | 10.00 |
| `TruncMutant::FastNoGenerationBump` | killed | killed | 5 | - | 10.33 |
| `TruncMutant::FastNoGrowthMark` | killed | killed | 4 | - | 10.78 |
| `TruncMutant::FastRestoresOldestFirst` | killed | killed | 4 | - | 11.04 |
| `TruncMutant::FastSkipsOneRestore` | killed | killed | 4 | - | 11.20 |
| `TruncMutant::FastSkipsReapply` | killed | killed | 4 | - | 11.18 |
| `TruncMutant::FastTakesIneligible` | killed | killed | 4 | - | 11.18 |
| `TruncMutant::ForceKeptStyleGrowth` | killed | killed | 4 | - | 11.16 |
| `TruncMutant::KeepsEndsAboveT` | killed | killed | 3 | - | 11.31 |
| `TruncMutant::RollsBackIdCounter` | killed | killed | 0 | - | 11.31 |

FULL が殺す: 184 / 188。PR が殺す: 184 / 188。

## FULL は殺すが PR は取りこぼす変異

なし

## FULL でも生き残る変異 (死んだ変異、等価変異、この道具では測れないもの)

- `Hook::RowVmCellsKept`: この道具では測れない (盲点): 専用テスト (`row_move.rs` の `killed(...)`) が自分で hook を立てるので、`OOXML_MUTANT` 下では skip する。PR でも専用テストを残す。
- `NarrowMutant::CensusKeepsSpill`: この道具では測れない (盲点): 専用テスト (`narrow.rs` の `with_mutant`) が自分で立てるので skip する。PR でも専用テストを残す。
- `SaveMutant::R1SkipGroup`: `ledger.rs` が「観測できない (kills == 0)」ことを検査している等価変異。
- `SaveMutant::RestoreKeepsDirty`: どこからも読まれない死んだ変異 (`Hook::KeepDirty` に置き換わった)。

## 実行メモ

- 188 変異 (`Hook` 52、`SaveMutant` 60、`SheetMutant` 26、`TruncMutant` 14、`BarrierMutant` 8、`StructuralMutant` 8、`NarrowMutant` 6、`NormMutant` 6、`SpliceMutant` 4、`prefilter_mode::Mode` 4)。PR 列は全件を実際に PR の件数 (J0/J1/J2/J3/J3C = 64、J2B = 125) で回した。
- PR が殺す 184、FULL が殺す 184。PR が取りこぼして FULL が殺す変異は 0 件。PR が殺した変異は FULL を回していないので、「PR で殺せて FULL では殺せない」ことはこの表では見えない (proptest のシードは毎回変わる)。
- ただし、この 0 件は手順 7 の「網羅・生成テストの skip」を模していない値である。手順 7 が `OOXML_PR_MODE` を読むようになったら、道具を直して再測定する。
- 実行時間 (`heavy.sh` の順番待ちを除く): PR 列の合計 約 2,470 秒、FULL 列 (PR の生き残り 4 件) 約 500 秒。開始 07:54 から終了 14:21 UTC (経過 約 6.5 時間) の大半は `heavy.sh` の順番待ち。実行中の負荷平均 (1 分) は各行の列にあり、5 から 80 (他のエージェントのビルドと重なった)。
- 実行は 3 回に分けて再開した (`results.tsv` から再開)。1 回目の 88 行は、`proptest-regressions/.../bisim.txt` に変異で失敗した case が書き込まれた状態で回っている (殺傷の判定には影響しない。生き残り側の誤りにもならない)。以降は実行ごとに自動で戻す。
- main の #729 が足した `Hook::SstDeltaAnyDepth` と `Hook::TreeScanIgnoresRowS` は、上の測定表と 188 の数に入っていない (`named_mutant!` には登録済み。パリティは再測定していない)。

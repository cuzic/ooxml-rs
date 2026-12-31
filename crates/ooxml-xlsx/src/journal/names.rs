//! Defined names and print references in the Journal (ADR-0031 §3, unit N).
//!
//! The shadow's own setter validates and applies the call; the Journal logs
//! the sheets it names by id (a name's scope, a print reference's sheet),
//! keeps the call's `StructuralCalc` by seq, and closes every open snapshot:
//! a name edit can change the value of a formula whose text it does not
//! rewrite (round 9 M1 of ADR-0024), so it is epoch-closing like a sheet op.
//! It rewrites no formula text, so no echo ends. A call the setter takes as
//! a no-op (nothing staged) leaves no trace (§2.5).

use super::ids::{Epoch, SheetId};
use super::op::{Key, NameCall, NameEdit, NameLogged, Op, OpInput, OpKind};
use super::{Accepted, Fast, Journal, JournalError};
#[cfg(any(test, feature = "test-support"))]
use super::sheets::SheetMutant;

impl Journal {
    /// Runs a name call on the shadow. `Ok(None)`: the setter staged nothing
    /// (a no-op, not logged); `Err(Op)`: its refusal, nothing changed.
    pub(super) fn accept_names(&mut self, input: &OpInput, seq: u64) -> std::result::Result<Option<Accepted>, JournalError> {
        let OpKind::Names(call) = &input.kind else {
            unreachable!("accept_names is called for name ops");
        };
        let staged = match call {
            NameCall::Set { edits } => self.shadow.set_defined_names_staged(edits.iter().map(|e| {
                (e.name.as_str(), e.formula.as_str(), e.scope.map(|s| u32::try_from(s).unwrap_or(u32::MAX)), e.comment.as_deref(), e.hidden, e.clear_comment)
            })),
            NameCall::PrintRefs { titles, formulas } => self
                .shadow
                .worksheet_by_index(input.sheet)
                .and_then(|mut ws| ws.set_print_references_staged(*titles, formulas)),
        };
        let staged = match staged {
            Ok(s) => s,
            Err(e) if self.shadow.check_poisoned().is_err() => return Err(JournalError::Internal { seq, source: e }),
            Err(e) => return Err(JournalError::Op(e)),
        };
        if !staged {
            return Ok(None);
        }
        // the record, by id with the vectors as they are (the op moves no sheet)
        let calc = self.shadow.take_structural_calc().map(|c| self.calc_by_id(c));
        // the mutant takes the position for one in the Base's sheet order: the id of the
        // sheet that was at that position when the Journal opened
        #[cfg(any(test, feature = "test-support"))]
        let base_order = (self.sheet_mutant() == Some(SheetMutant::NameScopeByIndex)).then(|| {
            super::sheet_ids(&mut crate::Workbook::from_bytes(self.base.0.to_vec()).expect("the Base opens")).expect("Base ids")
        });
        let id = |i: usize| {
            #[cfg(any(test, feature = "test-support"))]
            if let Some(ids) = &base_order {
                return ids[i];
            }
            self.sheets[i]
        };
        let (logged, own) = match call {
            NameCall::Set { edits } => (
                NameLogged::Set {
                    edits: edits
                        .iter()
                        .map(|e| NameEdit { name: e.name.clone(), formula: e.formula.clone(), scope: e.scope.map(id), comment: e.comment.clone(), hidden: e.hidden, clear_comment: e.clear_comment })
                        .collect(),
                },
                self.sheets[0],
            ),
            NameCall::PrintRefs { titles, formulas } => {
                (NameLogged::PrintRefs { sheet: id(input.sheet), titles: *titles, formulas: formulas.clone() }, self.sheets[input.sheet])
            }
        };
        #[cfg(any(test, feature = "test-support"))]
        let calc = calc.filter(|_| self.sheet_mutant() != Some(SheetMutant::NameCalcDropped));
        if let Some(c) = calc {
            self.calcs.insert(seq, c);
        }
        #[cfg(any(test, feature = "test-support"))]
        let no_epoch = self.sheet_mutant() == Some(SheetMutant::NameNoEpoch);
        #[cfg(not(any(test, feature = "test-support")))]
        let no_epoch = false;
        if !no_epoch {
            self.close_epoch(own);
            self.epoch = Epoch(self.epoch.0 + 1);
        }
        self.keys.entry(Key::Barrier(seq)).or_default().push(seq);
        Ok(Some(Accepted {
            fast: Fast::default(),
            op: Op::Names(logged),
            targets: Vec::new(),
            snapshot_failed: false,
            applied: true,
            style_sensitive: false,
        }))
    }

    /// A logged name op in today's indices (ADR-0031 §3 "Replay").
    pub(super) fn names_input_of(&self, call: &NameLogged) -> std::result::Result<OpInput, JournalError> {
        let index = |s: SheetId| {
            self.sheet_index_of(s)
                .ok_or(JournalError::StaleHandle { id: super::ids::HandleId::Sheet(s) })
        };
        Ok(match call {
            NameLogged::Set { edits } => OpInput {
                sheet: 0,
                kind: OpKind::Names(NameCall::Set {
                    edits: edits
                        .iter()
                        .map(|e| {
                            Ok(NameEdit {
                                name: e.name.clone(),
                                formula: e.formula.clone(),
                                scope: e.scope.map(index).transpose()?,
                                comment: e.comment.clone(),
                                hidden: e.hidden,
                                clear_comment: e.clear_comment,
                            })
                        })
                        .collect::<std::result::Result<_, JournalError>>()?,
                }),
            },
            NameLogged::PrintRefs { sheet, titles, formulas } => OpInput {
                sheet: index(*sheet)?,
                kind: OpKind::Names(NameCall::PrintRefs { titles: *titles, formulas: formulas.clone() }),
            },
        })
    }
}

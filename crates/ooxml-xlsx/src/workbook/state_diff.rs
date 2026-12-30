//! Test-only: a rebased workbook equals a fresh open of its output, field by
//! field (ADR-0024 C6c). A child module of `workbook` so that it can name the
//! private fields; the destructuring has no `..`.

use super::Workbook;

/// What a rebased workbook must equal: a fresh open of the output, field by
/// field (`live` is the shadow after the save, `fresh` the shadow of a Journal
/// opened on the output). The destructuring has no `..`: a new `Workbook` field
/// does not compile until it is named here, and so is compared or justified.
/// `Err` names the first difference.
pub(crate) fn workbook_diff(live: &mut Workbook, fresh: &mut Workbook) -> Result<(), String> {
    // lazily loaded state: whatever the live workbook has loaded, a fresh one
    // loads the same way on demand
    let (ctxs, idxs): (Vec<usize>, Vec<usize>) = (live.contexts.keys().copied().collect(), live.indexes.keys().copied().collect());
    for k in ctxs {
        fresh.load_context(k).map_err(|e| format!("fresh context {k}: {e:?}"))?;
    }
    for k in idxs {
        fresh.ensure_index(k).map_err(|e| format!("fresh index {k}: {e:?}"))?;
    }
    // the registries are memos, activated from the tree by the first write that
    // needs one: a side that has one is compared with the other's activation
    // `table_names` is a memo of the table parts too (a save that changed
    // nothing keeps the shadow, and its loaded memo): both sides load it (a memo of
    // an older generation is read again, ADR-0032 §5, M12)
    if live.table_names.is_some() || fresh.table_names.is_some() {
        fresh.load_table_names().map_err(|e| format!("fresh table names: {e:?}"))?;
        live.load_table_names().map_err(|e| format!("live table names: {e:?}"))?;
    }
    activate_missing(live, fresh)?;
    activate_missing(fresh, live)?;
    // a parked string registry is a memo of the document at its generation (ADR-0032 §5, M10):
    // a current one must be what an activation of the other side reads; a stale one is never taken
    for (a, b) in [(&*live, &*fresh), (&*fresh, &*live)] {
        if let Some((generation, parked)) = &a.parked_strings
            && *generation == a.pkg.generation()
        {
            let mut b = b.fork();
            let activated = crate::registry::strings::SharedStrings::activate(&mut b).map_err(|e| format!("activation: {e:?}"))?;
            if Some(parked.lookup_dump()) != activated.map(|s| s.lookup_dump()) {
                return Err("a current parked string registry differs from an activation".into());
            }
        }
    }
    // the drawing and media allocators and the dedupe table (ADR-0024 C6j), read
    // from each side's package as the next image or chart would read them
    let (la, fa) = (crate::images::allocator_probe(live), crate::images::allocator_probe(fresh));
    if la != fa {
        return Err(format!("drawing and media allocators: {la} != {fa}"));
    }
    let Workbook {
        pkg: lpkg,
        workbook_part: lwp,
        comment_guids: lcg,
        comment_guids_scanned: lcgs,
        vml_block_high: lvbh,
        #[cfg(any(test, feature = "test-support"))]
            comment_random: _,
        // not compared: outside a copy op both sides are `Draw` (asserted below)
        guid_source: lguid,
        sheets: lsheets,
        first_visible: lfv,
        shared_strings: lss,
        shared_string_index: _,
        contexts: lctx,
        indexes: lidx,
        census: lcensus,
        scalar_guard_cache: lsgc,
        env: lenv,
        graph: lgraph,
        calc: lcalc,
        calc_chain: lchain,
        policy: lpolicy,
        validate_strips: lvs,
        structural_calc: lsc,
        freeze_dimension: lfd,
        #[cfg(any(test, feature = "test-support"))]
            string_activations: _,
        // compared with an activation above
        parked_strings: _,
        // a cache of the Base's counts, checked against a whole scan (`VERIFY_SST_SCAN`)
        text_memo: _,
        poisoned: lpois,
        registries: lreg,
        style_registry_revision: _,
        style_sensitive: lstyle,
        required_extension: lext,
        from_template: lft,
        template_sheet_taken: ltst,
        removed_sheet_ids: lrem,
        // which detached sheets are tab-only stagings: a fresh open has no detached part
        views_only: _,
        table_high_water: lthw,
        table_names: ltn,
        objects: lobj,
        #[cfg(feature = "fault-injection")]
            fault: _,
    } = &*live;
    let Workbook {
        pkg: fpkg,
        workbook_part: fwp,
        comment_guids: fcg,
        comment_guids_scanned: fcgs,
        vml_block_high: fvbh,
        #[cfg(any(test, feature = "test-support"))]
            comment_random: _,
        // not compared: outside a copy op both sides are `Draw` (asserted below)
        guid_source: fguid,
        sheets: fsheets,
        first_visible: ffv,
        shared_strings: fss,
        shared_string_index: _,
        contexts: fctx,
        indexes: fidx,
        census: fcensus,
        scalar_guard_cache: fsgc,
        env: fenv,
        graph: fgraph,
        calc: fcalc,
        calc_chain: fchain,
        policy: fpolicy,
        validate_strips: fvs,
        structural_calc: fsc,
        freeze_dimension: ffd,
        #[cfg(any(test, feature = "test-support"))]
            string_activations: _,
        parked_strings: _,
        text_memo: _,
        poisoned: fpois,
        registries: freg,
        style_registry_revision: _,
        style_sensitive: fstyle,
        required_extension: fext,
        from_template: fft,
        template_sheet_taken: ftst,
        removed_sheet_ids: frem,
        // which detached sheets are tab-only stagings: a fresh open has no detached part
        views_only: _,
        table_high_water: fthw,
        table_names: ftn,
        objects: fobj,
        #[cfg(feature = "fault-injection")]
            fault: _,
    } = &*fresh;
    macro_rules! same {
        ($name:literal, $a:expr, $b:expr) => {
            let (a, b) = (format!("{:?}", $a), format!("{:?}", $b));
            if a != b {
                return Err(format!("{}: {a} != {b}", $name));
            }
        };
    }
    // ADR-0031 §6.3 (1), round 2 n1: the source is `Draw` outside an op
    if *lguid != crate::workbook::GuidSource::Draw || *fguid != crate::workbook::GuidSource::Draw {
        return Err(format!("GUID source outside an op: {lguid:?} / {fguid:?}"));
    }
    same!("workbook part", lwp, fwp);
    same!("sheet list", lsheets, fsheets);
    same!("first visible", lfv, ffv);
    same!("defined names and sheet names", lenv, fenv);
    same!("calc state", lcalc, fcalc);
    same!("calcChain", lchain, fchain);
    same!("shared-string cache", lss, fss);
    // the census, ids and all (a fresh open numbers them densely in sheet order)
    same!("census cells", lcensus.cells, fcensus.cells);
    let sorted = |c: &crate::census::Census| {
        let mut pos: Vec<_> = c.by_pos.iter().map(|(&(s, at), &fid)| format!("{s}!{at}->{fid}")).collect();
        pos.sort();
        let mut vm: Vec<_> = c.vm_cells.iter().map(|(s, at)| format!("{s}!{at}")).collect();
        vm.sort();
        let mut imp: Vec<_> = c.implicit_references.iter().copied().collect();
        imp.sort();
        format!("{pos:?} {vm:?} {imp:?} {:?} {}", c.block, c.bx_any)
    };
    same!("census index, vm cells, implicit references, block", sorted(lcensus), sorted(fcensus));
    // the `cm` values the entries were read against (the metadata part's dynamic-array blocks)
    let cms = |c: &crate::census::Census| {
        let mut v: Vec<u32> = c.dynamic_cms.iter().copied().collect();
        v.sort_unstable();
        v
    };
    same!("census dynamic-array cm blocks", cms(lcensus), cms(fcensus));
    // the dependency graph is a memo built on first use (a read may have built
    // either side's): one that exists equals the graph built from its census,
    // and both equal each other
    for (g, env, census) in [(lgraph, lenv, lcensus), (fgraph, fenv, fcensus)] {
        if let Some(g) = g {
            let built = crate::graph::Graph::build(env, census);
            same!("dependency graph", g.dump(census), built.dump(census));
        }
    }
    // contexts and indexes the live workbook has, against the fresh ones
    for (k, c) in lctx {
        same!("context", Some(c), fctx.get(k));
    }
    for k in fctx.keys() {
        if !lctx.contains_key(k) {
            return Err(format!("the fresh open loaded sheet {k}'s context and the live workbook did not"));
        }
    }
    for (k, x) in lidx {
        same!("row index", Some(x.dump()), fidx.get(k).map(|x| x.dump()));
    }
    // registries are inactive as at open (after `base_style_counts`, which both did)
    same!("shared-string registry", lreg.strings.as_ref().map(|s| s.lookup_dump()), freg.strings.as_ref().map(|s| s.lookup_dump()));
    same!("style registry", lreg.styles.as_ref().map(|s| s.dump()), freg.styles.as_ref().map(|s| s.dump()));
    // `style_sensitive` is a memo: when both sides have computed it, it agrees
    if lstyle.is_some() && fstyle.is_some() {
        same!("style_sensitive memo", lstyle, fstyle);
    }
    same!("comment guids", (lcg.iter().collect::<std::collections::BTreeSet<_>>(), lcgs, lvbh), (fcg.iter().collect::<std::collections::BTreeSet<_>>(), fcgs, fvbh));
    same!("scalar guard cache", lsgc, fsgc);
    same!("deleted sheet ids", lrem, frem);
    // sorted: two maps of the same names print in another order
    fn names(t: &Option<(u64, std::collections::HashMap<String, Vec<String>>)>) -> Option<std::collections::BTreeMap<&String, &Vec<String>>> {
        t.as_ref().map(|(_, n)| n.iter().collect())
    }
    same!("table bookkeeping", (lthw, names(ltn)), (fthw, names(ftn)));
    same!("object bookkeeping", lobj, fobj);
    same!("required_extension", lext, fext);
    same!("flags", (lpolicy, lvs, lfd, lft, ltst, lpois, lsc.is_some()), (fpolicy, fvs, ffd, fft, ftst, fpois, fsc.is_some()));
    // the package: the same parts, none re-rendered, serialized to the same bytes
    let names = |p: &ooxml_core::Package| p.part_names().map(str::to_owned).collect::<Vec<_>>();
    same!("part names", names(lpkg), names(fpkg));
    for n in names(lpkg) {
        if lpkg.parsed_part(&n).is_some_and(|d| d.root().subtree_dirty()) {
            return Err(format!("part {n} holds a dirty node"));
        }
        if lpkg.is_detached(&n) {
            return Err(format!("part {n} is detached"));
        }
    }
    let (a, b) = (lpkg.to_bytes().map_err(|e| format!("{e:?}"))?, fpkg.to_bytes().map_err(|e| format!("{e:?}"))?);
    if a != b {
        return Err("the package serializes differently from a fresh open".into());
    }
    Ok(())
}


/// Gives `b` the registries `a` has and it lacks, activated from its own tree.
fn activate_missing(a: &Workbook, b: &mut Workbook) -> Result<(), String> {
    if a.registries.strings.is_some() && b.registries.strings.is_none() {
        b.registries.strings = crate::registry::strings::SharedStrings::activate(b).map_err(|e| format!("activation: {e:?}"))?;
    }
    if a.registries.styles.is_some() && b.registries.styles.is_none() {
        b.registries.styles = Some(crate::registry::styles::Styles::activate(b).map_err(|e| format!("activation: {e:?}"))?);
    }
    Ok(())
}

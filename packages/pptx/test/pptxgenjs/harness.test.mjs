// Unit checks of the ADR-0037 harness's classification and comparison rules.
import assert from 'node:assert/strict';
import test from 'node:test';
import { compare, milestoneOf } from './scoreboard.mjs';

test('features are classified from the contract and its milestones', () => {
  assert.equal(milestoneOf('slide.addText'), 'M1');
  assert.equal(milestoneOf('slide.addText.fontSize'), 'M1');
  assert.equal(milestoneOf('shadow.blur'), 'M1');
  assert.equal(milestoneOf('slide.addTable.x'), 'M1');
  assert.equal(milestoneOf('tableCellOptions.border'), 'M1');
  assert.equal(milestoneOf('slide.addTable.w'), 'M2');
  assert.equal(milestoneOf('tableCellOptions.fill'), 'M2');
  assert.equal(milestoneOf('tableFill.color'), 'M2');
  assert.equal(milestoneOf('tableBorder.type'), 'M2');
  assert.equal(milestoneOf('slide.addTable:rows'), 'M2');
  assert.equal(milestoneOf('pres.defineSlideMaster.object.rect'), 'M2');
  assert.equal(milestoneOf('pres.addSlide.defined.masterName'), 'M2');
  assert.equal(milestoneOf('pres.addSlide.sectionTitle'), 'M1');
  assert.equal(milestoneOf('slide.addText.glow'), null);
  assert.equal(milestoneOf('pres.shapes'), null);
  assert.equal(milestoneOf('slide.addChart'), null);
});

const slide = (shape, extra = {}) => ({ layout: 'Blank', notes: null, ...extra, shapes: [shape] });
const differs = (up, ours) => compare(up, ours, 'slides.1', 'slides.*').map(d => d.generic);

test('known differences apply only where they are listed', () => {
  const shape = { id: 2, name: 'Text 0', rect: { x: 10, y: 10, cx: 10, cy: 10 } };
  const up = slide(shape, { layout: 'DEFAULT', notes: '' });
  assert.deepEqual(differs(up, slide({ ...shape, id: 7, name: 'Text 4' })), []);
  assert.deepEqual(differs(up, slide({ ...shape, rect: { x: 11, y: 9, cx: 10, cy: 10 } })), []);
  assert.deepEqual(differs(up, slide({ ...shape, rect: { x: 12, y: 10, cx: 10, cy: 10 } })), ['slides.*.shapes.*.rect.x']);
  assert.deepEqual(differs(slide({ ...shape, name: 'Mine' }), slide({ ...shape, name: 'Text 0' })), ['slides.*.shapes.*.name']);
  assert.deepEqual(differs({ ...up, layout: 'Other' }, slide(shape)), ['slides.*.layout']);
  assert.deepEqual(differs({ ...up, notes: 'a' }, slide(shape)), ['slides.*.notes']);
  const pic = { kind: 'pic', sha256: 'a', ext: 'png', svg: { sha256: 's' } };
  assert.deepEqual(differs(slide(pic), slide({ ...pic, sha256: 'b', ext: 'svg' })), []);
  assert.deepEqual(differs(slide(pic), slide({ ...pic, svg: { sha256: 't' } })), ['slides.*.shapes.*.svg.sha256']);
  assert.deepEqual(differs(slide({ ...pic, svg: null }), slide({ ...pic, svg: null, sha256: 'b' })), ['slides.*.shapes.*.sha256']);
});

// Bundler fixture for the tarball checks in pptxgenjs-model.test.mjs: resolves
// the ./pptxgenjs entry by package name (self-reference), writes one slide,
// and exports the byte length.
import PptxGenJS from '@ooxml-rs/pptx/pptxgenjs';

const pres = new PptxGenJS();
pres.addSlide().addText('Bundled', { x: 1, y: 1, w: 4, h: 1 });
const bytes = await pres.write({ outputType: 'uint8array' });
if (!(bytes instanceof Uint8Array) || bytes.length === 0) throw new Error('no bytes');
export const length = bytes.length;

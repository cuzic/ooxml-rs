// Spike S1b: shared bundler entry for the TLA matrix. Builds a 1-slide deck
// and publishes the byte length for the Playwright check.
import pptxgen from '@ooxml-rs/pptx/pptxgenjs';

const pres = new pptxgen();
pres.addSlide().addText('TLA check', { x: 1, y: 1, w: 4, h: 1 });
const bytes = await pres.write({ outputType: 'uint8array' });
globalThis.__s1bBytes = bytes.length;
document.body.textContent = String(bytes.length);

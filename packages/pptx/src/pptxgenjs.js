import init, { build, inspect } from '../wasm/ooxml_pptx_wasm.js';
import { createPptxGenJS } from './pptxgenjs/index.mjs';

export { PptxGenJSCompatError } from './pptxgenjs/index.mjs';

await init();
const blankDeckInfo = JSON.parse(inspect(build(null, JSON.stringify({
  version: 1, base: null, created: '2000-01-01T00:00:00Z', presentation: {}, slides: [],
}))));
export default createPptxGenJS({ build, inspect, blankDeckInfo });

// Spike S1b case for item 6: addText with no fontSize or colour, so the text
// inherits the template/master defaults. Runs against both libraries.
export const name = 'plain-text';
export function build(pres) {
	pres.layout = 'LAYOUT_WIDE';
	pres.addSlide().addText('Plain unformatted text', { x: 1, y: 1, w: 8, h: 1 });
}

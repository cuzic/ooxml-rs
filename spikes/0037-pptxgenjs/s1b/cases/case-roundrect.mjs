// Spike S1b case: a roundRect with fill and line. Runs against both libs.
export const name = 'roundrect';
export function build(pres) {
	pres.layout = 'LAYOUT_WIDE';
	pres.addSlide().addShape('roundRect', {
		x: 1, y: 1, w: 4, h: 2, fill: { color: '0088CC' }, line: { color: '333333', width: 2 },
	});
}

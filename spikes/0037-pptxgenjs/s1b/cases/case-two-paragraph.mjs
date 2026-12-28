// Spike S1b case: a run array meant as two paragraphs (per-run align).
// Runs against both libs; the dump shows whether upstream splits too.
export const name = 'two-paragraph';
export function build(pres) {
	pres.layout = 'LAYOUT_WIDE';
	pres.addSlide().addText(
		[
			{ text: 'First paragraph', options: { align: 'left', fontSize: 18 } },
			{ text: 'Second paragraph', options: { align: 'right', fontSize: 18 } },
		],
		{ x: 1, y: 1, w: 8, h: 2 },
	);
}

// Spike S1b case: a text box with formatted runs. Runs against both libs.
export const name = 'text-runs';
export function build(pres) {
	pres.layout = 'LAYOUT_WIDE';
	pres.addSlide().addText(
		[
			{ text: 'Hello ', options: { fontSize: 24, bold: true, color: '0088CC' } },
			{ text: 'world', options: { fontSize: 18, italic: true, color: '333333' } },
		],
		{ x: 1, y: 1, w: 8, h: 1.5 },
	);
}

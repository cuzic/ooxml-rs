const prompts = {
  en: {
    intro: [
      'Populate a PowerPoint deck using the following slide layouts. Each entry in "slides" must have a "layout" key naming one of the layouts below and include all fields for that layout.',
      'Return one JSON object with a "slides" array. Do not include prose or Markdown.',
      'Use \\n for line breaks in strings and true/false for flags.',
    ],
    layout: "Layout",
    types: { text: "string", bool: "boolean", textList: "array of non-empty strings", objectList: "array of objects" },
    singleLine: "single-line; no line breaks",
  },
  ja: {
    intro: [
      '以下のレイアウトで PowerPoint デッキを作成してください。"slides" の各要素にレイアウト名を指定する "layout" キーと、そのレイアウトの全フィールドを入れてください。',
      '"slides" 配列を持つ JSON オブジェクトを 1 つだけ返してください。説明文や Markdown は不要です。',
      '文字列内の改行は \\n、フラグは true/false を使ってください。',
    ],
    layout: "レイアウト",
    types: { text: "文字列", bool: "真偽値", textList: "空でない文字列の配列", objectList: "オブジェクトの配列" },
    singleLine: "単一行（改行不可）",
  },
};

function describeFields(fields, words, indent) {
  return fields.flatMap((field) => {
    const type = words.types[field.type];
    const rule = field.singleLine ? `, ${words.singleLine}` : "";
    const description = field.description ? ` — ${JSON.stringify(field.description)}` : "";
    return [
      `${indent}- ${field.name} (${type}${rule})${description}`,
      ...describeFields(field.properties ?? [], words, indent + "  "),
    ];
  });
}

export function buildPrompt(info, { lang = "en" } = {}) {
  const words = prompts[lang];
  return [
    ...words.intro,
    ...info.layouts.flatMap((layout) => [
      "",
      `${words.layout} ${JSON.stringify(layout.name)}${layout.description ? ` — ${JSON.stringify(layout.description)}` : ""}`,
      ...describeFields(layout.fields, words, "  "),
    ]),
  ].join("\n");
}

# Blank base (ADR-0038 § 3)

`blank.docx` is the output of `docx` 9.21.0 (https://github.com/dolanmiu/docx, MIT licence,
Copyright (c) 2016 Dolan) for `new Document({ sections: [{ children: [] }] })`, normalized by
`../normalize.py` (fixed dates, sequential ids, fixed zip times). `parts.txt` lists its parts.
It contains no DTD or entity declarations. A later JS unit moves it to `crates/ooxml-docx-wasm/blank/`
with this notice.

The MIT licence of the upstream project:

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge, publish, distribute,
sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES
OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

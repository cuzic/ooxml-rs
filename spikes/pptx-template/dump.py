import sys
from pptx import Presentation
p = Presentation(sys.argv[1])
for i, s in enumerate(p.slides):
    print(i, s.slide_layout.name, [ [(pp.level, pp.text) for pp in sh.text_frame.paragraphs] for sh in s.shapes if sh.has_text_frame], repr(s.notes_slide.notes_text_frame.text) if s.has_notes_slide else None)

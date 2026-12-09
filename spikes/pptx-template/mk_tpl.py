import sys
from pptx import Presentation
p = Presentation()
s = p.slides.add_slide(p.slide_layouts[0])
s.shapes.title.text_frame.text = ""
r = s.shapes.title.text_frame.paragraphs[0]
for piece in ["{{", "title", "}}"]:   # split runs, as PowerPoint often does
    run = r.add_run(); run.text = piece
s.placeholders[1].text_frame.text = "{{subtitle}}"
s.notes_slide.notes_text_frame.text = "layout: cover\ntitle: 20字以内の見出し\nsubtitle: 日付と発表者"
s2 = p.slides.add_slide(p.slide_layouts[1])
s2.shapes.title.text_frame.text = "提案：{{見出し}}"
tf = s2.placeholders[1].text_frame
tf.text = "{{#bullets}}"
q = tf.add_paragraph(); q.text = "固定の行"; q.level = 1
s2.notes_slide.notes_text_frame.text = "layout: points\nbullets: 3〜6 個の要点"
p.save(sys.argv[1])

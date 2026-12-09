import sys

from pptx import Presentation
from pptx.util import Inches

deck = Presentation()
slide = deck.slides.add_slide(deck.slide_layouts[0])
slide.shapes.title.text = "Title: "
paragraph = slide.shapes.title.text_frame.paragraphs[0]
for piece in ("{{", "title", "}}"):
    paragraph.add_run().text = piece

body = slide.shapes.add_textbox(Inches(1), Inches(2), Inches(8), Inches(4)).text_frame
body.text = "Agenda"
for text, level in (
    ("{{#points}}", 0),
    ("{{head}}", 0),
    ("{{#details}}", 0),
    ("{{.}}", 1),
    ("{{/details}}", 0),
    ("{{/points}}", 0),
    ("Tags: {{#tags}}{{.}}; {{/tags}}{{^tags}}none{{/tags}}", 0),
    ("Status: {{#vip}}VIP{{/vip}}{{^vip}}Standard{{/vip}}", 0),
    ("{{summary}}", 0),
):
    paragraph = body.add_paragraph()
    paragraph.text = text
    paragraph.level = level

# Inserting a break in the middle of this linked run would split the link.
paragraph = body.add_paragraph()
run = paragraph.add_run()
run.text = "{{title}} (link)"
run.hyperlink.address = "https://example.com/"

slide.notes_slide.notes_text_frame.text = (
    "layout: agenda\ndescription: An agenda and its discussion points"
    "\ntitle: The meeting title\npoints.head: The point heading"
)
deck.save(sys.argv[1])

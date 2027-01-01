# Upstream example (openpyxl 3.1.5 documentation, MIT; see NOTICE): styles, section "Introduction (the default values)".
# https://openpyxl.readthedocs.io/en/3.1.5/styles.html  (source: https://foss.heptapod.net/openpyxl/openpyxl/-/tree/3.1.5/doc/styles.rst)
# Adapted: saves to OUT, fixtures from FIXDIR; print() is wrapped into record() by runner.py.
import os

OUT = os.environ["OUT"]
FIXDIR = os.environ["FIXDIR"]
KNOWN_UNSUPPORTED = "Border.vertical"  # ADR-0039 section 4 (#992: PatternFill colours without a patternType are written now; the Border extras are the next gap)

# Adapted: the default style objects are applied to a cell so that the output carries them.
from openpyxl.styles import PatternFill, Border, Side, Alignment, Protection, Font
font = Font(name='Calibri',
                size=11,
                bold=False,
                italic=False,
                vertAlign=None,
                underline='none',
                strike=False,
                color='FF000000')
fill = PatternFill(fill_type=None,
                start_color='FFFFFFFF',
                end_color='FF000000')
border = Border(left=Side(border_style=None,
                          color='FF000000'),
                right=Side(border_style=None,
                           color='FF000000'),
                top=Side(border_style=None,
                         color='FF000000'),
                bottom=Side(border_style=None,
                            color='FF000000'),
                diagonal=Side(border_style=None,
                              color='FF000000'),
                diagonal_direction=0,
                outline=Side(border_style=None,
                             color='FF000000'),
                vertical=Side(border_style=None,
                              color='FF000000'),
                horizontal=Side(border_style=None,
                               color='FF000000')
               )
alignment=Alignment(horizontal='general',
                    vertical='bottom',
                    text_rotation=0,
                    wrap_text=False,
                    shrink_to_fit=False,
                    indent=0)
number_format = 'General'
protection = Protection(locked=True,
                        hidden=False)
import openpyxl
wb = openpyxl.Workbook()
c = wb.active["A1"]
c.value = 1
c.font, c.fill, c.border, c.alignment, c.number_format, c.protection = font, fill, border, alignment, number_format, protection
wb.save(OUT)

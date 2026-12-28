#!/bin/bash
# Spike S1 item 3 (runs INSIDE the pinned LibreOffice container, /work mounted).
# /work/in/<id>.docx  ->  /work/out/<id>/{a1,a2,b}/page-N.png + page counts
#   a1, a2: two separate soffice runs on the same file (pdf -> pdftoppm -r 96)
#   b     : LibreOffice docx re-save of the file, rendered again
cd /work; mkdir -p out
for f in in/*.docx; do
  id=$(basename "$f" .docx); o=out/$id; [ -d $o ] && continue; mkdir -p $o/a1 $o/a2 $o/b $o/tmp
  for r in a1 a2; do
    cp "$f" $o/tmp/input.docx
    timeout 180 soffice -env:UserInstallation=file:///tmp/lo-$r --headless --nologo --nolockcheck --convert-to pdf --outdir $o/tmp $o/tmp/input.docx >/dev/null 2>&1
    [ -s $o/tmp/input.pdf ] && pdftoppm -r 96 -png $o/tmp/input.pdf $o/$r/page && rm -f $o/tmp/input.pdf
  done
  mkdir -p $o/tmp/src; cp "$f" $o/tmp/src/in.docx
  timeout 180 soffice -env:UserInstallation=file:///tmp/lo-b --headless --nologo --nolockcheck --convert-to docx --outdir $o/tmp $o/tmp/src/in.docx >/dev/null 2>&1
  if [ -s $o/tmp/in.docx ]; then
    cp $o/tmp/in.docx $o/resaved.docx; mkdir -p $o/tmp/r; cp $o/tmp/in.docx $o/tmp/r/input.docx
    timeout 180 soffice -env:UserInstallation=file:///tmp/lo-b --headless --nologo --nolockcheck --convert-to pdf --outdir $o/tmp $o/tmp/r/input.docx >/dev/null 2>&1
    [ -s $o/tmp/input.pdf ] && pdftoppm -r 96 -png $o/tmp/input.pdf $o/b/page
  fi
  rm -rf $o/tmp
  echo "$id a1=$(ls $o/a1 | wc -l) a2=$(ls $o/a2 | wc -l) b=$(ls $o/b | wc -l)"
done

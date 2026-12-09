$ErrorActionPreference = 'Stop'
$log = 'C:\dotrec\out\run.log'
function L($m) { Add-Content -Path $log -Value $m -Encoding UTF8 }
New-Item -ItemType Directory -Force C:\ooxmlshots\tpl | Out-Null
L "start $(Get-Date -Format o)"
try {
  $pp = New-Object -ComObject PowerPoint.Application
  $pres = $pp.Presentations.Add(0)   # no window
  # 1 = ppLayoutTitle, 2 = ppLayoutText
  $s1 = $pres.Slides.Add(1, 1)
  $t = $s1.Shapes.Item(1).TextFrame.TextRange
  # typed in pieces
  $null = $t.InsertAfter('{{'); $null = $t.InsertAfter('title'); $null = $t.InsertAfter('}}')
  $sub = $s1.Shapes.Item(2).TextFrame.TextRange
  $sub.Text = '{{subtitle}}'
  # bold a middle piece then undo the bold
  $c = $sub.Characters(4, 4); $c.Font.Bold = -1; $c.Font.Bold = 0
  $s1.NotesPage.Shapes.Placeholders.Item(2).TextFrame.TextRange.Text = "layout: cover`rtitle: 20字以内の見出し`rsubtitle: 日付と発表者"

  $s2 = $pres.Slides.Add(2, 2)
  $s2.Shapes.Item(1).TextFrame.TextRange.Text = '提案：{{タイトル}}'
  $b = $s2.Shapes.Item(2).TextFrame.TextRange
  $b.Text = "{{#bullets}}`r固定の行"
  $b.Paragraphs(1).IndentLevel = 1
  # language switch inside the marker
  $b.Characters(4, 4).LanguageID = 1041
  $s2.NotesPage.Shapes.Placeholders.Item(2).TextFrame.TextRange.Text = "layout: points`rbullets: 3〜6 個の要点"
  $out = 'C:\ooxmlshots\tpl\probe1.pptx'
  $pres.SaveAs($out)
  $pres.Close()
  $pp.Quit()
  L "saved $out"
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $z = [IO.Compression.ZipFile]::OpenRead($out)
  foreach ($n in 'ppt/slides/slide1.xml','ppt/slides/slide2.xml','ppt/notesSlides/notesSlide1.xml') {
    $e = $z.GetEntry($n); $r = New-Object IO.StreamReader($e.Open())
    $x = $r.ReadToEnd(); $r.Close()
    L "=== $n"
    foreach ($m in [regex]::Matches($x, '<a:p>.*?</a:p>')) { L $m.Value }
  }
  $z.Dispose()
} catch { L "ERROR $($_ | Out-String)" }
L "end"
try {
  $pp = New-Object -ComObject PowerPoint.Application
  foreach ($f in 'o1','o60') {
    $p = "C:\ooxmlshots\tpl\$f.pptx"
    # Open(FileName, ReadOnly, Untitled, WithWindow)
    $pres = $pp.Presentations.Open($p, -1, 0, 0)
    L "opened $f slides=$($pres.Slides.Count)"
    $k = [Math]::Min(4, $pres.Slides.Count)
    for ($i = 1; $i -le $k; $i++) { $pres.Slides.Item($i).Export("C:\ooxmlshots\tpl\$f-$i.png", 'PNG', 960, 540) }
    $pres.SaveAs("C:\ooxmlshots\tpl\$f-resaved.pptx")
    $pres.Close()
    L "resaved $f"
  }
  $pp.Quit()
} catch { L "ERROR2 $($_ | Out-String)" }
L "end2"

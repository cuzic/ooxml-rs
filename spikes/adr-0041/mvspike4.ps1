$ErrorActionPreference = 'Continue'
$xl = New-Object -ComObject Excel.Application
$xl.Visible = $false; $xl.DisplayAlerts = $false; $xl.ScreenUpdating = $false
function New-WB { $wb = $xl.Workbooks.Add(); while ($wb.Worksheets.Count -lt 3) { [void]$wb.Worksheets.Add([Type]::Missing, $wb.Worksheets.Item($wb.Worksheets.Count)) }
  $wb.Worksheets.Item(1).Name='S'; $wb.Worksheets.Item(2).Name='T'; $wb.Worksheets.Item(3).Name='U'; $wb.Worksheets.Item(1).Activate(); return $wb }
function Out($case,$what,$v){ Write-Output ("{0}|{1}|{2}" -f $case,$what,$v) }
function Run($case, $setup, $vals, $src, $dst, $read, $extra) {
  try {
    $wb = New-WB; $s = $wb.Worksheets.Item('S')
    foreach ($c in $vals) { $s.Range($c).Value2 = 1 }
    foreach ($k in $setup.Keys) { $p = $k.Split('!'); $ws = if ($p.Count -eq 2) { $wb.Worksheets.Item($p[0]) } else { $s }; $a = $p[-1]; $ws.Range($a).Formula = $setup[$k] }
    if ($extra) { & $extra $wb $s 'pre' }
    [void]$s.Range($src).Cut($s.Range($dst))
    foreach ($k in $read) { $p = $k.Split('!'); $ws = if ($p.Count -eq 2) { $wb.Worksheets.Item($p[0]) } else { $s }; Out $case $k $ws.Range($p[-1]).Formula }
    if ($extra) { & $extra $wb $s 'post' }
  } catch { Out $case 'ERROR' $_.Exception.Message }
  finally { if ($wb) { $wb.Close($false) } }
}

Run 'c16 mixed A1:B2->C5' @{H1='=$A1';H2='=A$1';H3='=SUM($A$1:B2)';H4='=SUM($A1:$B2)'} @('A1') 'A1:B2' 'C5' @('H1','H2','H3','H4') { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('A1').Select(); [void]$wb.Names.Add('nmMixA','=S!$A1'); [void]$wb.Names.Add('nmMixB','=S!A$1:B$2'); $s.PageSetup.PrintArea='$A$1:$B$2'; $s.PageSetup.PrintTitleRows='$1:$2'; [void]$s.Hyperlinks.Add($s.Range('K1'),'', 'S!A1', '', 'go'); [void]$s.Hyperlinks.Add($s.Range('K2'),'', 'S!A1:B2', '', 'go2') }
  else { $s.Range('A1').Select(); foreach ($n in $wb.Names) { Out 'c16' ("name "+$n.Name) ($n.RefersTo + '  R1C1=' + $n.RefersToR1C1) }; Out 'c16' 'PrintArea' $s.PageSetup.PrintArea; Out 'c16' 'PrintTitleRows' $s.PageSetup.PrintTitleRows; foreach ($h in $s.Hyperlinks) { Out 'c16' ('link '+$h.Range.Address($false,$false)) $h.SubAddress } } }
Run 'c17 printarea partial A1->C5' @{} @('A1') 'A1' 'C5' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.PageSetup.PrintArea='$A$1:$A$1' } else { Out 'c17' 'PrintArea' $s.PageSetup.PrintArea } }
$xl.Quit()

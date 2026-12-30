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
# c8 names
Run 'c8 names A1:B2->C5' @{} @('A1') 'A1:B2' 'C5' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('A1').Select(); [void]$wb.Names.Add('nmA','=S!$A$1:$B$2'); [void]$wb.Names.Add('nmB','=S!$A$1:$A$10'); [void]$wb.Names.Add('nmC','=S!$B$2'); [void]$wb.Names.Add('nmRel','=S!B2'); [void]$wb.Names.Add('nmE','=S!$A$1+S!$Z$1'); [void]$wb.Names.Add('nmD','=S!$C$5') ; $s.Range('H1').Formula='=nmRel'; $s.Range('H2').Formula='=SUM(nmA)' }
  else { $s.Range('A1').Select(); foreach ($n in $wb.Names) { Out 'c8' ("name "+$n.Name) ($n.RefersTo + '  R1C1=' + $n.RefersToR1C1) }; Out 'c8' 'H1' $s.Range('H1').Formula; Out 'c8' 'H2' $s.Range('H2').Formula } }

Run 'c13 shared-like fill: C1:C5 =A1 (filled), A1:A3->F1' @{} @('A1','A2','A3') 'A1:A3' 'F1' @('C1','C2','C3','C4','C5') { param($wb,$s,$ph) if ($ph -eq 'pre') { $s.Range('C1:C5').Formula='=A1' } }
Run 'c14 relname used from H5, A1:B2->C5' @{} @('A1') 'A1:B2' 'C5' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('C1').Select(); [void]$wb.Names.Add('nmLeft','=S!A1'); $s.Range('H5').Formula='=nmLeft'; $s.Range('C2').Formula='=nmLeft' }
  else { $s.Range('C1').Select(); foreach ($n in $wb.Names) { Out 'c14' ("name "+$n.Name) ($n.RefersTo + '  R1C1=' + $n.RefersToR1C1) }; Out 'c14' 'H5' $s.Range('H5').Formula; Out 'c14' 'C2' $s.Range('C2').Formula } }
Run 'c15 whole row/col refs' @{H1='=SUM(1:2)';H2='=SUM(A:B)';H3='=SUM(2:2)'} @('A1') 'A1:XFD2' 'A5' @('H1','H2','H3') $null
$xl.Quit()

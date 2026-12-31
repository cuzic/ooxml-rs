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

Run 'c18 bare ranges A1:B2->C5' @{E1='=A1:B1';E2='=A1:A2';E3='=A1';E4='=INDEX(A1:B1,1,2)';E5='=(A1:B1)';E6='=A1:B1+0';E7='=$A$1:$B$1';E8='=A1:B2'} @('A1','A2','B1','B2') 'A1:B2' 'C5' @('E1','E2','E3','E4','E5','E6','E7','E8') { param($wb,$s,$ph)
 if ($ph -eq 'pre') { $s.Range('G1').Formula2='=A1:B1'; $s.Range('G4').Formula2='=SUM(A1:B1)'; $s.Range('J1').Formula2='=A1:A2' }
 else { foreach ($c in 'E1','E2','E5','E6','E8') { Out 'c18' ($c+' F2') $s.Range($c).Formula2 }; Out 'c18' 'G1 F2' $s.Range('G1').Formula2; Out 'c18' 'G4 F2' $s.Range('G4').Formula2; Out 'c18' 'J1 F2' $s.Range('J1').Formula2 } }
Run 'c19 bare range E4 is in D? control: refs from other col' @{K1='=A1:B1';K2='=SUM(A1:B1)'} @('A1') 'A1:B2' 'C5' @('K1','K2') $null
Run 'c20 bare whole cols' @{H1='=SUM(A:A)';H2='=SUM(2:2)';H3='=A:A'} @('A3') 'A1:A1048576' 'C1' @('H1','H2','H3') $null
Run 'c21 relname reaching moved cell' @{} @('A1') 'A1:B2' 'C5' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('F1').Select(); [void]$wb.Names.Add('nmUp','=S!A1'); $s.Range('F1').Formula='=nmUp'; $s.Range('G2').Formula='=nmUp' }
  else { $s.Range('F1').Select(); foreach ($n in $wb.Names) { Out 'c21' ("name "+$n.Name) ($n.RefersTo + '  R1C1=' + $n.RefersToR1C1) }; Out 'c21' 'F1' $s.Range('F1').Formula; Out 'c21' 'G2' $s.Range('G2').Formula } }
$xl.Quit()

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

Run 'c22 fn args A1:B2->C5' @{E1='=ABS(A1:B1)';E2='=IF(A1:B1>0,1,0)';E3='=A1:B1>0';E4='=VLOOKUP(1,A1:B2,2,0)';E5='=SUMPRODUCT(A1:B1)';E6='=ROWS(A1:B1)';E7='=-A1:B1';E8='=ABS(A1:A2)';E9='=MATCH(1,A1:B1,0)';E10='=SUM(A1:B1,A1:B1)'} @('A1','A2','B1','B2') 'A1:B2' 'C5' @('E1','E2','E3','E4','E5','E6','E7','E8','E9','E10') { param($wb,$s,$ph)
 if ($ph -eq 'post') { foreach ($c in 'E1','E2','E3','E7','E8') { Out 'c22' ($c+' F2') $s.Range($c).Formula2 } } }
$xl.Quit()

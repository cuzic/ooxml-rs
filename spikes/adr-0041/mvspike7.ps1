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

Run 'c23 cross-sheet REF A1:B2->E5' @{'T!A1'='=S!E5';'T!A2'='=SUM(S!E5:F6)';'T!A3'='=S!F6+1'} @('A1') 'A1:B2' 'E5' @('T!A1','T!A2','T!A3') $null
Run 'c24 SUM(A:A) partial A1:A3->C1' @{H1='=SUM(A:A)';H2='=SUM(1:1)';H3='=SUM(A1:A1048576)'} @('A1') 'A1:A3' 'C1' @('H1','H2','H3') $null
$xl.Quit()

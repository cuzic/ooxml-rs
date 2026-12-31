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

Run 'c25 A:A->C:C' @{'T!A1'='=SUM(S!C:C)';'T!A2'='=SUM(S!C:D)';'T!A3'='=SUM(S!B:C)';'T!A4'='=SUM(S!A:C)';'T!A5'='=SUM(S!A:A)';'T!A6'='=SUM(S!A:B)';'T!A7'='=S!C5';'T!A8'='=SUM(S!C1:C3)'} @('A1') 'A:A' 'C:C' @('T!A1','T!A2','T!A3','T!A4','T!A5','T!A6','T!A7','T!A8') $null
Run 'c26 A:B->B:C' @{'T!A1'='=SUM(S!C:C)';'T!A2'='=SUM(S!B:C)';'T!A3'='=SUM(S!A:B)';'T!A4'='=SUM(S!C:D)';'T!A5'='=SUM(S!A:C)';'T!A6'='=SUM(S!B:B)'} @('A1') 'A:B' 'B:B' @('T!A1','T!A2','T!A3','T!A4','T!A5','T!A6') $null
Run 'c27 1:1->3:3' @{'T!A1'='=SUM(S!3:3)';'T!A2'='=SUM(S!3:4)';'T!A3'='=SUM(S!2:3)';'T!A4'='=SUM(S!1:3)'} @('A1') '1:1' '3:3' @('T!A1','T!A2','T!A3','T!A4') $null
Run 'c28 relname reaching A1:B2->C5' @{} @('A1') 'A1:B2' 'C5' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { [void]$wb.Names.Add('nmRC', [Type]::Missing, $true, [Type]::Missing, [Type]::Missing, [Type]::Missing, [Type]::Missing, [Type]::Missing, [Type]::Missing, '=S!RC[-5]'); $s.Range('F1').Formula='=nmRC'; $s.Range('G2').Formula='=nmRC' }
  else { foreach ($n in $wb.Names) { Out 'c28' ("name "+$n.Name) ('R1C1=' + $n.RefersToR1C1) }; Out 'c28' 'F1' $s.Range('F1').Formula; Out 'c28' 'G2' $s.Range('G2').Formula } }
$xl.Quit()

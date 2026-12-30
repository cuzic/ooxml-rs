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
# c1 whole block follows; c1 absolute
Run 'c1 A1:B2->C5' @{E1='=SUM(A1:B2)';E2='=A1';E3='=$A$1';E4='=A1:B1';E5='=B2'} @('A1','A2','B1','B2') 'A1:B2' 'C5' @('E1','E2','E3','E4','E5') $null
# c2 partial overlap
Run 'c2 A1:A5->F1' @{C1='=SUM(A1:A10)';C2='=SUM(A3:A12)';C3='=SUM(A1:A5)';C4='=SUM(A2:A3)'} @('A1','A2','A3','A4','A5') 'A1:A5' 'F1' @('C1','C2','C3','C4') $null
# c3 endpoint moves
Run 'c3a A10->A12' @{C1='=SUM(A1:A10)';C2='=SUM(A5:A10)';C3='=A10';C4='=SUM(A10:A20)'} @('A10') 'A10' 'A12' @('C1','C2','C3','C4') $null
Run 'c3b A10->B10' @{C1='=SUM(A1:A10)';C2='=SUM(A10:B10)'} @('A10') 'A10' 'B10' @('C1','C2') $null
Run 'c3c A1->A15' @{C1='=SUM(A1:A10)'} @('A1') 'A1' 'A15' @('C1') $null
Run 'c3d A9:A10->A11' @{C1='=SUM(A1:A10)';C2='=SUM(A9:A10)'} @('A9','A10') 'A9:A10' 'A11' @('C1','C2') $null
Run 'c3e B1:C1->B3' @{E1='=SUM(A1:C1)';E2='=SUM(B1:D1)'} @('B1','C1') 'B1:C1' 'B3' @('E1','E2') $null
Run 'c3f A1:A10 corner A10:B10->A12' @{D1='=SUM(A1:B10)'} @('A10','B10') 'A10:B10' 'A12' @('D1') $null
Run 'c3g A10->A5 (inside range)' @{C1='=SUM(A1:A10)'} @('A10') 'A10' 'A5' @('C1') $null
# c4 refs to D\S
Run 'c4 A1:B2->E5' @{H1='=E5';H2='=SUM(E5:E6)';H3='=SUM(E5:E20)';H4='=SUM(D4:G7)';H5='=SUM(E5:F6)';H6='=$F$6';H7='=SUM(F6:G6)'} @('A1','A2','B1','B2','E5','F6') 'A1:B2' 'E5' @('H1','H2','H3','H4','H5','H6','H7') $null
# c5 overlapping move down by 1
Run 'c5 A1:A3->A2' @{H1='=A1';H2='=A3';H3='=SUM(A1:A3)';H4='=A4';H5='=SUM(A3:A4)';H6='=SUM(A2:A3)';H7='=SUM(A1:A4)';H8='=SUM(A4:A5)'} @('A1','A2','A3','A4') 'A1:A3' 'A2' @('H1','H2','H3','H4','H5','H6','H7','H8') $null
# c6 moved formulas
Run 'c6 A1:C1->D5' @{B1='=A1';C1='=Z1';A1='=F5+E5+$B$1+B1+A2'} @() 'A1:C1' 'D5' @('D5','E5','F5') $null
Run 'c6b A1:B1->B1 (overlap right)' @{A1='=B1+C1';B1='=A1+C1'} @() 'A1:B1' 'B1' @('B1','C1') $null
# c7 other sheet / 3D
Run 'c7 S!A1:B2->C5' @{'T!A1'='=S!A1';'T!A2'='=SUM(S!A1:B2)';'T!A3'='=SUM(S:U!A1)';'T!A4'='=SUM(S!A1:A9)';'T!A5'='=SUM(S:T!A1:B2)'} @('A1') 'A1:B2' 'C5' @('T!A1','T!A2','T!A3','T!A4','T!A5') $null
# c8 names
Run 'c8 names A1:B2->C5' @{} @('A1') 'A1:B2' 'C5' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('A1').Select(); [void]$wb.Names.Add('N1','=S!$A$1:$B$2'); [void]$wb.Names.Add('N2','=S!$A$1:$A$10'); [void]$wb.Names.Add('N3','=S!$B$2'); [void]$wb.Names.Add('NR','=S!B2'); [void]$wb.Names.Add('NE','=S!$A$1+S!$Z$1'); [void]$wb.Names.Add('ND','=S!$C$5') ; $s.Range('H1').Formula='=NR'; $s.Range('H2').Formula='=SUM(N1)' }
  else { $s.Range('A1').Select(); foreach ($n in $wb.Names) { Out 'c8' ("name "+$n.Name) ($n.RefersTo + '  R1C1=' + $n.RefersToR1C1) }; Out 'c8' 'H1' $s.Range('H1').Formula; Out 'c8' 'H2' $s.Range('H2').Formula } }
# c9 CF relative/absolute
Run 'c9a CF H1:H10 =A1>0, A1:A10->C1' @{} @('A1') 'A1:A10' 'C1' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('H1').Select(); [void]$s.Range('H1:H10').FormatConditions.Add(2,0,'=A1>0'); [void]$s.Range('J1:J10').FormatConditions.Add(2,0,'=$A$1>0'); [void]$s.Range('K1:K10').FormatConditions.Add(2,0,'=SUM($A$1:$A$10)>0') }
  else { $s.Range('H1').Select(); foreach ($fc in $s.Cells.FormatConditions) { Out 'c9a' ('CF '+$fc.AppliesTo.Address($false,$false)) $fc.Formula1 } } }
Run 'c9b CF H1:H10 =A1>0, A1:A5->C1' @{} @('A1') 'A1:A5' 'C1' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('H1').Select(); [void]$s.Range('H1:H10').FormatConditions.Add(2,0,'=A1>0'); [void]$s.Range('J1:J10').FormatConditions.Add(2,0,'=$A$1>0') }
  else { $s.Range('H1').Select(); foreach ($fc in $s.Cells.FormatConditions) { Out 'c9b' ('CF '+$fc.AppliesTo.Address($false,$false)) $fc.Formula1 } } }
Run 'c9c CF H1:H10 =A1>0, A1->C1 (one cell of swept)' @{} @('A1') 'A1' 'C1' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('H1').Select(); [void]$s.Range('H1:H10').FormatConditions.Add(2,0,'=A1>0') }
  else { $s.Range('H1').Select(); foreach ($fc in $s.Cells.FormatConditions) { Out 'c9c' ('CF '+$fc.AppliesTo.Address($false,$false)) $fc.Formula1 } } }
Run 'c9d CF H1 only =A1>0, A1->C1' @{} @('A1') 'A1' 'C1' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('H1').Select(); [void]$s.Range('H1').FormatConditions.Add(2,0,'=A1>0') }
  else { $s.Range('H1').Select(); foreach ($fc in $s.Cells.FormatConditions) { Out 'c9d' ('CF '+$fc.AppliesTo.Address($false,$false)) $fc.Formula1 } } }
# c10 DV
Run 'c10 DV list A1:A5->B1' @{} @('A1') 'A1:A5' 'B1' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $s.Range('J1').Validation.Add(3,1,1,'=$A$1:$A$5'); $s.Range('J2').Validation.Add(3,1,1,'=$A$1:$A$9'); $s.Range('J3').Select(); $s.Range('J3').Validation.Add(1,1,5,'=A3') }
  else { $s.Range('J3').Select(); foreach ($c in 'J1','J2','J3') { try { Out 'c10' $c $s.Range($c).Validation.Formula1 } catch { Out 'c10' $c 'ERR' } } } }
# c11 whole column
Run 'c11 A:A->C:C' @{E1='=SUM(A:A)';E2='=A5';E3='=SUM(A1:A10)'} @('A1') 'A:A' 'C:C' @('E1','E2','E3') $null
Run 'c11b A1:A1048576->C1' @{E1='=SUM(A:A)';E2='=SUM(A:B)'} @('A1') 'A1:A1048576' 'C1' @('E1','E2') $null
# c12 chart series
Run 'c12 chart A1:A3->C5' @{} @('A1','A2','A3') 'A1:A3' 'C5' @() { param($wb,$s,$ph)
  if ($ph -eq 'pre') { $co = $s.ChartObjects().Add(300,10,200,150); $sr = $co.Chart.SeriesCollection().NewSeries(); $sr.Values = '=S!$A$1:$A$3'; $sr2 = $co.Chart.SeriesCollection().NewSeries(); $sr2.Values = '=S!$A$1:$A$9' }
  else { foreach ($sr in $s.ChartObjects(1).Chart.SeriesCollection()) { Out 'c12' 'series' $sr.Formula } } }
$xl.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($xl)

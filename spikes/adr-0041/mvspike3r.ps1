$xl = New-Object -ComObject Excel.Application
$xl.Visible=$false; $xl.DisplayAlerts=$false; $xl.ScreenUpdating=$false; $xl.Calculation = -4135
$wb=$xl.Workbooks.Add(); $s=$wb.Worksheets.Item(1)
$out = New-Object System.Collections.Generic.List[string]
foreach ($line in Get-Content C:\mvspike\cases3.txt) {
  $p=$line.Split(';'); $k=$p[0]; $refs=$p[3].Split(',')
  $s.Cells.Clear()
  $n=$refs.Count; $arr=New-Object 'object[,]' $n,1
  for($i=0;$i -lt $n;$i++){ $arr[$i,0]='=SUM('+$refs[$i]+')' }
  $s.Range("ZZ1").Resize($n,1).Formula=$arr
  try { [void]$s.Range($p[1]).Cut($s.Range($p[2])) } catch { $out.Add("$k|ERR|"+$_.Exception.Message); continue }
  $res=$s.Range("ZZ1").Resize($n,1).Formula
  for($i=0;$i -lt $n;$i++){ $j=$i+1; $v=$res.GetValue($j,1); $out.Add("$k|$i|"+$v) }
}
$wb.Close($false); $xl.Quit()
$out | Set-Content C:\mvspike\out3.txt
"done " + $out.Count

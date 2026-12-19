$ErrorActionPreference = 'Stop'
$result = @()
$p = New-Object System.Net.NetworkInformation.Ping
for ($i=0; $i -lt 25; $i++) {
  try { $r = $p.Send('1.1.1.1', 1500); if ($r.Status -eq 'Success') { $result += $r.RoundtripTime } else { $result += -1 } } catch { $result += -1 }
  Start-Sleep -Milliseconds 150
}
"ICMP ms: " + ($result -join ',')
$tcp = @()
for ($i=0; $i -lt 25; $i++) {
  $sw = [System.Diagnostics.Stopwatch]::StartNew()
  try {
    $c = New-Object System.Net.Sockets.TcpClient
    $task = $c.ConnectAsync('1.1.1.1', 443)
    if ($task.Wait(1500) -and $c.Connected) { $sw.Stop(); $tcp += $sw.Elapsed.TotalMilliseconds } else { $tcp += -1 }
    $c.Close()
  } catch { $tcp += -1 }
  Start-Sleep -Milliseconds 150
}
"TCP443 ms: " + (($tcp | ForEach-Object { if ($_ -ge 0) { [math]::Round($_,1) } else { -1 } }) -join ',')
$ok = $tcp | Where-Object { $_ -ge 0 }
if ($ok.Count -gt 0) {
  $m = ($ok | Measure-Object -Average -Minimum -Maximum)
  "TCP summary: n=$($ok.Count) min=$([math]::Round($m.Minimum,1)) avg=$([math]::Round($m.Average,1)) max=$([math]::Round($m.Maximum,1))"
}

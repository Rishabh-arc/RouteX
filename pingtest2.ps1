param([string]$src = '192.168.1.6')
$out = & ping.exe -S $src -n 25 -w 1500 1.1.1.1
$times = @()
foreach ($line in $out) {
  if ($line -match 'time[=<](\d+)ms') { $times += [int]$Matches[1] }
  elseif ($line -match 'timed out|unreachable|general failure') { $times += -1 }
}
"ICMP($src) ms: " + ($times -join ',')
$ok = $times | Where-Object { $_ -ge 0 }
if ($ok.Count -gt 0) { $m = $ok | Measure-Object -Average -Minimum -Maximum; "ICMP summary: n=$($ok.Count) min=$($m.Minimum) avg=$([math]::Round($m.Average,1)) max=$($m.Maximum)" }
$tcp = @()
$local = [System.Net.IPEndPoint]::new([System.Net.IPAddress]::Parse($src), 0)
for ($i=0; $i -lt 25; $i++) {
  $sw = [System.Diagnostics.Stopwatch]::StartNew()
  try {
    $c = [System.Net.Sockets.TcpClient]::new([System.Net.IPAddress]::Parse($src).AddressFamily)
    $c.Client.Bind($local)
    $task = $c.ConnectAsync('1.1.1.1', 443)
    if ($task.Wait(1500) -and $c.Connected) { $sw.Stop(); $tcp += [math]::Round($sw.Elapsed.TotalMilliseconds,1) } else { $tcp += -1 }
    $c.Close()
  } catch { $tcp += -1 }
  Start-Sleep -Milliseconds 120
}
"TCP($src) ms: " + ($tcp -join ',')
$okt = $tcp | Where-Object { $_ -ge 0 }
if ($okt.Count -gt 0) { $mt = $okt | Measure-Object -Average -Minimum -Maximum; "TCP summary: n=$($okt.Count) min=$($mt.Minimum) avg=$([math]::Round($mt.Average,1)) max=$($mt.Maximum)" }

$ErrorActionPreference = 'Continue'
"=== unpinned new TCP connects (Combine default) $(Get-Date -Format o)"
$vals = @()
1..16 | ForEach-Object {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $c = New-Object Net.Sockets.TcpClient
  try { $c.Connect('1.1.1.1', 443); $sw.Stop(); $vals += $sw.Elapsed.TotalMilliseconds; "{0:N1}" -f $sw.Elapsed.TotalMilliseconds } catch { "ERR" }
  $c.Dispose()
}
"=== ping via default route (TUN)"
ping.exe -n 20 -w 2000 1.1.1.1 | Select-String 'Reply|time|unreachable|timed out' | ForEach-Object { $_.Line }
"=== ping bound to Wi-Fi 192.168.1.6"
ping.exe -n 12 -S 192.168.1.6 1.1.1.1 | Select-String 'Reply|time|unreachable|timed out' | ForEach-Object { $_.Line }

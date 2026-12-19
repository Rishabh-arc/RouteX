$ErrorActionPreference = 'Continue'
$out = 'C:\Users\Xer\Documents\Dev\NetPeak\inspect-netpeak2.txt'
"=== TIME $(Get-Date -Format o)" | Set-Content $out
$log = 'C:\ProgramData\NetPeak\NetPeakEngine.log'
"=== ENGINE LOG matches (last 200)" | Add-Content $out
if (Test-Path $log) {
  Get-Content $log -ErrorAction SilentlyContinue | Select-String -Pattern 'keyed|slow|owner|lookup|fail|error|warn|reject|drop|unknown|dial|timeout|hold|stats|refus' | Select-Object -Last 200 | ForEach-Object { $_.Line } | Add-Content $out
}
"=== CONTROL LOG matches (last 100)" | Add-Content $out
Get-Content 'C:\ProgramData\NetPeak\NetPeak.log' -ErrorAction SilentlyContinue | Select-String -Pattern 'app|move|closed|line|Note|failed|error|pin' | Select-Object -Last 100 | ForEach-Object { $_.Line } | Add-Content $out
"=== REGISTRY MinimizeConnections" | Add-Content $out
Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\NetworkProvider' -ErrorAction SilentlyContinue | Out-String | Add-Content $out
Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\WcmSvc' -ErrorAction SilentlyContinue | Out-String | Add-Content $out
$props = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\NetworkList\DefaultMediaCost' -ErrorAction SilentlyContinue
"DefaultMediaCost:" | Add-Content $out
$props | Out-String | Add-Content $out
"=== SERVICES" | Add-Content $out
Get-Service NetPeak,NetPeakEngine -ErrorAction SilentlyContinue | Format-Table Name,Status,StartType -AutoSize | Out-String | Add-Content $out
Get-Process netswitch-desktop,NetPeak* -ErrorAction SilentlyContinue | Select-Object Id,ProcessName,StartTime,Path | Format-Table -AutoSize | Out-String | Add-Content $out
"=== ENGINE JOURNAL keys" | Add-Content $out
$j = Get-Content 'C:\ProgramData\NetPeak\engine-journal.json' -Raw -ErrorAction SilentlyContinue
if ($j) { $j.Substring(0, [Math]::Min(1500, $j.Length)) | Add-Content $out }

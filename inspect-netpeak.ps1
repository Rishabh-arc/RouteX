$ErrorActionPreference = 'Continue'
$out = 'C:\Users\Xer\Documents\Dev\NetPeak\inspect-netpeak.txt'
"=== TIME $(Get-Date -Format o)" | Set-Content $out
"=== NETIPINTERFACE" | Add-Content $out
Get-NetIPInterface | Sort-Object AddressFamily,InterfaceIndex | Format-Table AddressFamily,InterfaceAlias,InterfaceIndex,InterfaceMetric,AutomaticMetric,Dhcp,ConnectionState -AutoSize | Out-String -Width 220 | Add-Content $out
"=== NETROUTE" | Add-Content $out
Get-NetRoute -DestinationPrefix '0.0.0.0/0','::/0' | Format-Table AddressFamily,InterfaceAlias,NextHop,RouteMetric,InterfaceMetric -AutoSize | Out-String -Width 220 | Add-Content $out
"=== PROCDATA" | Add-Content $out
Get-ChildItem 'C:\ProgramData\NetPeak' -Force -ErrorAction SilentlyContinue | Select-Object Name,Length,LastWriteTime | Format-Table -AutoSize | Out-String -Width 220 | Add-Content $out
foreach ($f in 'settings.json','control-journal.json','windows-undo.json') {
  $p = Join-Path 'C:\ProgramData\NetPeak' $f
  if (Test-Path $p) {
    "=== FILE $f" | Add-Content $out
    Get-Content $p -Raw -ErrorAction SilentlyContinue | Add-Content $out
  }
}
foreach ($f in Get-ChildItem 'C:\ProgramData\NetPeak' -Filter '*.log' -Force -ErrorAction SilentlyContinue) {
  "=== LOG $($f.Name) tail 120" | Add-Content $out
  Get-Content $f.FullName -Tail 120 -ErrorAction SilentlyContinue | Add-Content $out
}

$out = 'C:\Users\Xer\Documents\Dev\NetPeak\read-logs.txt'
"=== TIME $(Get-Date -Format o)" | Set-Content $out
Get-ChildItem 'C:\ProgramData\NetPeak' -Force -ErrorAction SilentlyContinue | Select-Object Name,Length,LastWriteTime | Format-Table -AutoSize | Out-String -Width 220 | Add-Content $out
foreach ($f in Get-ChildItem 'C:\ProgramData\NetPeak' -Filter '*.log' -Force -ErrorAction SilentlyContinue) {
  "=== LOG $($f.Name) tail 400" | Add-Content $out
  Get-Content $f.FullName -Tail 400 -ErrorAction SilentlyContinue | Add-Content $out
}
$p = 'C:\ProgramData\NetPeak\settings.json'
if (Test-Path $p) { "=== SETTINGS" | Add-Content $out; Get-Content $p -Raw | Add-Content $out }

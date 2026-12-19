$ErrorActionPreference = 'Stop'
$src = 'C:\ProgramData\NetPeak'
$dst = 'C:\Users\Xer\Documents\Dev\NetPeak\netpeak-logs'
New-Item -ItemType Directory -Force -Path $dst | Out-Null
Get-ChildItem $src -Force | Select-Object Name, Length, LastWriteTime | Format-Table -AutoSize | Out-String -Width 200 | Write-Output
foreach ($f in Get-ChildItem $src -Filter '*.log' -Force) {
  try {
    $tail = Get-Content $f.FullName -Tail 80 -ErrorAction Stop
    Set-Content -Path (Join-Path $dst $f.Name) -Value $tail -Encoding UTF8
    Write-Output ("copied " + $f.Name + " tail 80")
  } catch {
    Write-Output ("failed " + $f.Name + ": " + $_.Exception.Message)
  }
}

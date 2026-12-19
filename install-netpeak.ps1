$exe = 'C:\Users\Xer\Documents\Dev\NetPeak\netpeak\dist\NetPeak-Setup-0.99.7-x64.exe'
$log = 'C:\Users\Xer\Documents\Dev\NetPeak\install-netpeak-0997.log'
Get-Process netswitch-desktop -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500
$p = Start-Process -FilePath $exe -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', "/LOG=$log" -Wait -PassThru
exit $p.ExitCode

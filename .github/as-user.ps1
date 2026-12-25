# Starts a command without administrator rights, the way people start postinstall.
param([string]$command)
Set-Content run.cmd "cd /d $PWD`r`nwhoami /groups | findstr Label`r`n$command" -Encoding ascii
$action = New-ScheduledTaskAction -Execute cmd.exe -Argument "/c $PWD\run.cmd > $PWD\run.txt 2>&1"
$principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Limited
$null = Register-ScheduledTask as-user -Action $action -Principal $principal -Force
Start-ScheduledTask as-user

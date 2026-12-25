# Starts a command without administrator rights, the way people start postinstall.
param([string]$command)
Set-Content run.cmd "cd /d $PWD`r`n$command" -Encoding ascii
runas.exe /trustlevel:0x20000 "cmd.exe /c $PWD\run.cmd"

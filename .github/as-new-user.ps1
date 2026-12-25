# Runs a command as a brand-new administrator account, unelevated and with an empty profile, the way
# people run postinstall after installing Windows. Output goes to run.txt.
param([string]$command)
$password = ConvertTo-SecureString "Aa1!$([guid]::NewGuid())" -AsPlainText -Force
$null = New-LocalUser tester -Password $password
Add-LocalGroupMember Administrators tester
$null = icacls $PWD /grant "tester:(OI)(CI)F" /T
Set-Content run.cmd $command -Encoding ascii
$login = New-Object Management.Automation.PSCredential tester, $password
Start-Process cmd.exe "/c run.cmd > run.txt 2>&1" -Credential $login -LoadUserProfile -WorkingDirectory $PWD

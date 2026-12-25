# Runs the real program, presses Apply, and checks what changed. The new account also gets an app,
# and with it WinGet.
param([ValidateSet("current", "new")]$account)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type -Namespace Win32 -Name Mouse -MemberDefinition '
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, int data, UIntPtr extra);'

function Save-Screen($name) {
    $area = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object Drawing.Bitmap $area.Width, $area.Height
    [Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
    $image.Save("$PWD\$name.png")
}
function Get-Controls {
    $process = Get-Process postinstall -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1
    if ($process) {
        $window = [Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
        $window.FindAll("Descendants", [Windows.Automation.Condition]::TrueCondition)
    }
}
function Wait-Control($pattern, $seconds = 30) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $found = Get-Controls | Where-Object { $_.Current.Name -match $pattern -and $_.Current.IsEnabled } | Select-Object -First 1
        if ($found) { return $found }
        Start-Sleep -Milliseconds 500
    }
    Save-Screen "missing"
    Get-Controls | ForEach-Object { Write-Host "ui: $($_.Current.Name)" }
    throw "No control matches $pattern"
}
function Click($pattern) {
    $area = (Wait-Control $pattern).Current.BoundingRectangle
    $null = [Win32.Mouse]::SetCursorPos($area.X + 12, $area.Y + $area.Height / 2)
    Start-Sleep -Milliseconds 300
    foreach ($flag in 2, 4) { [Win32.Mouse]::mouse_event($flag, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 50 }
}
# Only visible rows can be found.
function Scroll-Down {
    $null = [Win32.Mouse]::SetCursorPos(500, 400)
    Start-Sleep -Milliseconds 300
    foreach ($i in 1..40) { [Win32.Mouse]::mouse_event(0x800, 0, 0, -120, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30 }
    Start-Sleep 1
}
function Assert-Setting($key, $name, $expected) {
    $value = (Get-ItemProperty $key).$name
    "$name = $value"
    if ($value -ne $expected) { throw "$name should be $expected" }
}

# The image starts with some of these already set.
$power = "HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power"
Set-ItemProperty $power HiberbootEnabled 1

if ($account -eq "new") {
    & "$PSScriptRoot\as-new-user.ps1" "postinstall.exe"
    $hive = "Registry::HKEY_USERS\$((Get-LocalUser tester).SID)"
} else {
    Start-Process .\postinstall.exe
    $hive = "HKCU:"
}
$null = Wait-Control "^Apply \d+$"
Save-Screen "1-settings"
if ($account -eq "new") {
    Click "^Apps$"
    $null = Wait-Control "^Zen Browser$"
    Save-Screen "2-apps"
    Scroll-Down
    Click "^WizTree$"
}
Start-Sleep 1
Click "^Apply \d+$"
Start-Sleep 5
Save-Screen "3-working"
if ($account -eq "new") {
    # Closing now would skip the app, so the program has to ask.
    [Windows.Forms.SendKeys]::SendWait("%{F4}")
    Start-Sleep 2
    Save-Screen "3-close"
    [Windows.Forms.SendKeys]::SendWait("{ESC}n")
    Start-Sleep 1
    if (-not (Get-Process postinstall -ErrorAction SilentlyContinue)) { throw "It closed without asking" }
}
$null = Wait-Control "^Restart Explorer$" 240
Scroll-Down
Save-Screen "4-done"
Get-Controls | ForEach-Object { "ui: $($_.Current.Name)" }

Assert-Setting $power "HiberbootEnabled" 0
Assert-Setting "$hive\Software\Policies\Microsoft\Windows\Explorer" "DisableSearchBoxSuggestions" 1
Assert-Setting "$hive\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced" "HideFileExt" 0
if ($account -eq "new") {
    if (-not (Test-Path "C:\Program Files\WizTree\WizTree64.exe")) { throw "WizTree is not installed" }
    "WizTree is installed"
} else {
    # Explorer belongs to the current account, so only that one may restart it.
    Click "^Restart Explorer$"
    Start-Sleep 8
    Save-Screen "5-explorer"
    if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { throw "Explorer did not come back" }
}

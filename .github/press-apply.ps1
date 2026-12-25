# Runs the real program, presses Apply, and checks what changed.
param([ValidateSet("current", "new")]$account)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes

function Save-Screen($name) {
    $area = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object Drawing.Bitmap $area.Width, $area.Height
    [Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
    $image.Save("$PWD\$name.png")
}
function Find-Control($pattern) {
    foreach ($i in 1..60) {
        $process = Get-Process postinstall -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($process -and $process.MainWindowHandle -ne 0) {
            $window = [Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
            $all = $window.FindAll("Descendants", [Windows.Automation.Condition]::TrueCondition)
            $found = $all | Where-Object { $_.Current.Name -match $pattern -and $_.Current.IsEnabled } | Select-Object -First 1
            if ($found) { return $found }
        }
        Start-Sleep 1
    }
    Save-Screen "missing"
    throw "No control matches $pattern"
}
function Press($pattern) {
    $control = Find-Control $pattern
    $control.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
}

# The image starts with some of these already set.
Set-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power" HiberbootEnabled 1
if ($account -eq "new") {
    & "$PSScriptRoot\as-new-user.ps1" "postinstall.exe"
    $hive = "Registry::HKEY_USERS\$((Get-LocalUser tester).SID)"
} else {
    Start-Process .\postinstall.exe
    $hive = "HKCU:"
}
$null = Find-Control "^Apply \d+$"
Save-Screen "1-before"
Press "^Apply \d+$"
$null = Find-Control "^Undo "
$null = Find-Control "^Apply$|^Apply \d+$|^Restart Explorer$"
Start-Sleep 2
Save-Screen "2-applied"
# The administrator settings are at the end of the list. Only visible rows can be read.
Add-Type -Namespace Win32 -Name Mouse -MemberDefinition '
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, int data, UIntPtr extra);'
$null = [Win32.Mouse]::SetCursorPos(500, 400)
foreach ($i in 1..40) { [Win32.Mouse]::mouse_event(0x800, 0, 0, -120, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30 }
Start-Sleep 1
Save-Screen "2-scrolled"
$window = [Windows.Automation.AutomationElement]::FromHandle((Get-Process postinstall)[0].MainWindowHandle)
$window.FindAll("Descendants", [Windows.Automation.Condition]::TrueCondition) | ForEach-Object { "ui: " + $_.Current.Name }
if ($account -eq "current") {
    # Explorer belongs to the current account, so only that one may restart it.
    Press "^Restart Explorer$"
    Start-Sleep 8
    Save-Screen "3-explorer"
}

$expected = @(
    @("HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power", "HiberbootEnabled", 0),
    @("$hive\Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", 1),
    @("$hive\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "HideFileExt", 0)
)
foreach ($setting in $expected) {
    $value = (Get-ItemProperty $setting[0]).($setting[1])
    "$($setting[1]) = $value"
    if ($value -ne $setting[2]) { throw "$($setting[1]) should be $($setting[2])" }
}

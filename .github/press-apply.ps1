# Runs the real program without administrator rights, presses Apply, and checks what changed.
param($login)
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
if ($login -eq "normal") {
    & "$PSScriptRoot\as-user.ps1" "start postinstall.exe"
} else {
    runas.exe /trustlevel:0x20000 "$PWD\postinstall.exe"
}
$null = Find-Control "^Apply \d+$"
Save-Screen "1-before"
Press "^Apply \d+$"
$null = Find-Control "^Undo "
$null = Find-Control "^Apply$|^Apply \d+$|^Restart Explorer$"
Start-Sleep 2
Save-Screen "2-applied"
$window = [Windows.Automation.AutomationElement]::FromHandle((Get-Process postinstall)[0].MainWindowHandle)
$window.FindAll("Descendants", [Windows.Automation.Condition]::TrueCondition) | ForEach-Object { "ui: " + $_.Current.Name }
Press "^Restart Explorer$"
Start-Sleep 8
Save-Screen "3-explorer"

$expected = @(
    @("HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power", "HiberbootEnabled", 0),
    @("HKCU:\Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", 1),
    @("HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "HideFileExt", 0)
)
foreach ($setting in $expected) {
    $value = (Get-ItemProperty $setting[0]).($setting[1])
    "$($setting[1]) = $value"
    if ($value -ne $setting[2]) { throw "$($setting[1]) should be $($setting[2])" }
}

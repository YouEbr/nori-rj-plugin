param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('shot', 'click', 'type', 'hover', 'right', 'scroll')]
    [string]$Command,

    [int]$X = 0,
    [int]$Y = 0,
    [string]$Path = 'C:\Users\Yousef\AppData\Local\Temp\opencode\nori-ui.png',
    [string]$Text = ''
)


Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -Namespace Win32 -Name NoriNative -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool SetCursorPos(int X, int Y);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern void mouse_event(uint dwFlags, uint dx, uint dy, uint dwData, UIntPtr dwExtraInfo);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool SetForegroundWindow(IntPtr hWnd);
'@

function Get-NoriBounds {
    $process = Get-Process nori-desktop -ErrorAction SilentlyContinue |
        Where-Object MainWindowHandle -ne 0 |
        Select-Object -First 1
    if (-not $process) {
        throw 'Nori window not found. Open Nori first.'
    }

    $element = [System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
    $bounds = $element.Current.BoundingRectangle
    if ($bounds.Width -le 0 -or $bounds.Height -le 0) {
        throw 'Nori window has no usable bounds.'
    }
    return $bounds
}

function Focus-Nori {
    $process = Get-Process nori-desktop -ErrorAction SilentlyContinue |
        Where-Object MainWindowHandle -ne 0 |
        Select-Object -First 1
    if ($process) {
        [Win32.NoriNative]::SetForegroundWindow($process.MainWindowHandle) | Out-Null
    }
}

Focus-Nori
Start-Sleep -Milliseconds 250

if ($Command -eq 'type') {
    [System.Windows.Forms.SendKeys]::SendWait($Text)
    return
}

if ($Command -eq 'shot') {
    $bounds = Get-NoriBounds
    $bounds = Get-NoriBounds
    $bitmap = New-Object System.Drawing.Bitmap -ArgumentList ([int]$bounds.Width, [int]$bounds.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen(
        [int]$bounds.X,
        [int]$bounds.Y,
        0,
        0,
        [System.Drawing.Size]::new([int]$bounds.Width, [int]$bounds.Height)
    )
    $graphics.Dispose()
    $bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    Write-Output $Path
    return
}

if ($Command -eq 'scroll') {
    $bounds = Get-NoriBounds
    $screenX = [int]$bounds.X + $X
    $screenY = [int]$bounds.Y + $Y
    [Win32.NoriNative]::SetCursorPos($screenX, $screenY) | Out-Null
    $delta = if ($Y -ge 0) { -120 } else { 120 }
    [Win32.NoriNative]::mouse_event(0x0800, 0, 0, [uint32]([int64]$delta + 4294967296), [UIntPtr]::Zero)
    Write-Output "scrolled at window-relative ($X,$Y)"
    return
}

if ($Command -eq 'right') {
    $bounds = Get-NoriBounds
    $screenX = [int]$bounds.X + $X
    $screenY = [int]$bounds.Y + $Y
    [Win32.NoriNative]::SetCursorPos($screenX, $screenY) | Out-Null
    [Win32.NoriNative]::mouse_event(0x0008, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [Win32.NoriNative]::mouse_event(0x0010, 0, 0, 0, [UIntPtr]::Zero)
    Write-Output "right-clicked window-relative ($X,$Y)"
    return
}

if ($Command -eq 'hover') {
    $bounds = Get-NoriBounds
    $screenX = [int]$bounds.X + $X
    $screenY = [int]$bounds.Y + $Y
    [Win32.NoriNative]::SetCursorPos($screenX, $screenY) | Out-Null
    Write-Output "hovered window-relative ($X,$Y) at screen ($screenX,$screenY)"
    return
}

$bounds = Get-NoriBounds
$screenX = [int]$bounds.X + $X
$screenY = [int]$bounds.Y + $Y
[Win32.NoriNative]::SetCursorPos($screenX, $screenY) | Out-Null
[Win32.NoriNative]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 80
[Win32.NoriNative]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
Write-Output "clicked window-relative ($X,$Y) at screen ($screenX,$screenY)"

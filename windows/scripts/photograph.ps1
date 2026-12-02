# Starts Tint, waits for it to draw, saves a picture of the screen and the app's own
# log, and stops it. This is how a build gets looked at: nobody working on the Windows
# version has a Windows PC, so GitHub's machine is the only screen there is.
#
#   photograph.ps1 -Exe <Tint.exe> -Out <folder>
param(
    [Parameter(Mandatory)] [string] $Exe,
    [Parameter(Mandatory)] [string] $Out
)

New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

# The machine's screen starts at 1024x768, smaller than Tint's window.
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch { "Screen size not changed: $_" }

function Save-Screen([string] $name) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($area.Left, $area.Top, 0, 0, $bitmap.Size)
    $bitmap.Save((Join-Path $Out "$name.png"))
    $graphics.Dispose()
    $bitmap.Dispose()
}

$env:TINT_LOG = Join-Path $Out "tint.log"
Remove-Item $env:TINT_LOG -ErrorAction SilentlyContinue
$app = Start-Process $Exe -PassThru
Start-Sleep -Seconds 12
Save-Screen "window"

$failed = $false
if ($app.HasExited) {
    "Tint had already exited with code $($app.ExitCode)"
    $failed = $true
} else {
    # This machine has no GPU: Windows draws everything on the CPU here, so the
    # processor time is far above a real PC's. The memory figures are closer.
    $app.Refresh()
    "Memory: {0:N0} MB private, {1:N0} MB working set" -f ($app.PrivateMemorySize64 / 1MB), ($app.WorkingSet64 / 1MB)
    "Processor: {0:N1} s used in 12 s" -f $app.TotalProcessorTime.TotalSeconds
    Stop-Process -Id $app.Id -Force
}
Start-Sleep -Seconds 2
"--- log"
if (Test-Path $env:TINT_LOG) { Get-Content $env:TINT_LOG } else { "(no log written)"; $failed = $true }
if ($failed) { exit 1 }

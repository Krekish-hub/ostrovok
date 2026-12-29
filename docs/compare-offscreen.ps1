param(
    [Parameter(Mandatory)][string]$Before,
    [Parameter(Mandatory)][string]$After,
    [switch]$Drawing
)
$ErrorActionPreference='Stop'
$base=(Get-Item -LiteralPath $Before).FullName
$now=(Get-Item -LiteralPath $After).FullName
if ($base -eq $now) { throw 'Select different test binaries' }
$cases = if ($Drawing) { 'paint::one::together paint::one::folds paint::one::single' } else { 'paint::one::cached_labels --ignored' }
$passed = if ($Drawing) { '3 passed' } else { '1 passed' }
foreach ($i in 0..5) {
    $order = if ($i % 2) { @($now,$base) } else { @($base,$now) }
    foreach ($exe in $order) {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $info = [Diagnostics.ProcessStartInfo]::new($exe, "--exact $cases --test-threads=1 --nocapture")
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        $info.RedirectStandardOutput = $true
        $proc = [Diagnostics.Process]::Start($info)
        $peak = 0
        $cpu = 0
        while (!$proc.WaitForExit(10)) {
            $proc.Refresh()
            if (!$proc.HasExited) {
                $peak = [Math]::Max([long]$peak, [long]$proc.PrivateMemorySize64)
                $cpu = $proc.TotalProcessorTime.TotalMilliseconds
            }
        }
        $result = $proc.StandardOutput.ReadToEnd()
        $proc.WaitForExit()
        $clock.Stop()
        if ($proc.ExitCode -or !($result -match $passed) -or ($result -match 'Direct2D')) { throw $result }
        if ($i) {
            [pscustomobject]@{ version = if ($exe -eq $now) { 'candidate' } else { 'baseline' }; run = $i; cpu_ms=[int]$cpu; private_KiB=[int]($peak/1024); elapsed_ms = $clock.ElapsedMilliseconds; labels_us = if (!$Drawing) { [int](($result.Split('[')[1].Split(']')[0] -split ', ')[4]) } }
        }
    }
}

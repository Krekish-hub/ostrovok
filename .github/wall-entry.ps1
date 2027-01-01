#requires -Version 7.4
# Quiet bypasses desktop classification: this is entry/render/IPC/rest smoke only.
# Native classifier correctness uses separate Win32 fixtures; no full desktop collision claim.
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
# Must precede filesystem, process, registry, native/UI or network operations.
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or ![OperatingSystem]::IsWindows()) {
 throw 'Wall entry smoke requires an ephemeral GitHub-hosted Windows runner; no actions performed'
}
$exe=(Resolve-Path -LiteralPath (Join-Path $PWD 'target/debug/ostrovok.exe')).Path
if ([Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe)).IndexOf('OSTROVOK_QUIET',[StringComparison]::Ordinal) -lt 0) {
 throw 'REFUSED: fixed Debug executable lacks OSTROVOK_QUIET marker'
}
$lab=Join-Path $env:RUNNER_TEMP "wall-entry-$([guid]::NewGuid().ToString('N'))"
if (Test-Path $lab) { throw 'Smoke folder must be fresh' }
$profile=Join-Path $lab 'profile'; $temp=Join-Path $lab 'temp'
New-Item -ItemType Directory -Path $profile,$temp | Out-Null
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class WallEntryWindow {
 public delegate bool EnumProc(IntPtr h,IntPtr l);
 [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left,Top,Right,Bottom; }
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p,IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rect r);
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
 public static bool Owns(IntPtr h,uint pid) {
  uint owner; GetWindowThreadProcessId(h,out owner);
  var name=new StringBuilder(64); GetClassNameW(h,name,64);
  return owner==pid && name.ToString()=="OstrovokWall";
 }
 public static IntPtr Find(uint pid) {
  IntPtr result=IntPtr.Zero;
  EnumWindows((h,l)=> { if(Owns(h,pid)){result=h;return false;}return true;},IntPtr.Zero);
  return result;
 }
}
"@
$info=[Diagnostics.ProcessStartInfo]::new()
$info.FileName=$exe; $info.ArgumentList.Add('--wall')
$info.UseShellExecute=$false; $info.CreateNoWindow=$true
$info.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
$info.RedirectStandardInput=$true; $info.RedirectStandardOutput=$true; $info.RedirectStandardError=$true
$info.Environment['OSTROVOK_QUIET']='1'
$info.Environment['LOCALAPPDATA']=$profile
$info.Environment['TEMP']=$temp; $info.Environment['TMP']=$temp
$info.WorkingDirectory=$lab
$process=$null; $stdout=$null; $stderr=$null; $failure=$null
function Send-Wall($Message) {
 if ($process.HasExited) { throw "Wall worker exited early: $($process.ExitCode)" }
 $process.StandardInput.WriteLine(($Message | ConvertTo-Json -Compress -Depth 6))
 $process.StandardInput.Flush()
}
function Capture-Wall([string]$Name) {
 $deadline=[DateTime]::UtcNow.AddSeconds(20)
 $attempt=0; $colors=0
 do {
  if ($process.HasExited) { throw "Worker exited while awaiting $Name" }
  $window=[WallEntryWindow]::Find([uint32]$process.Id)
  if ($window -ne [IntPtr]::Zero) {
   $rect=[WallEntryWindow+Rect]::new()
   if (![WallEntryWindow]::GetWindowRect($window,[ref]$rect)) { throw 'Own window rectangle unavailable' }
   if ($rect.Right -gt 0) { throw 'REFUSED: quiet wall window is not wholly left of the desktop' }
   $width=$rect.Right-$rect.Left; $height=$rect.Bottom-$rect.Top
   if ($width -le 0 -or $height -le 0 -or [long]$width*$height -gt 33554432) { throw 'Invalid or excessive capture size' }
   if (![WallEntryWindow]::Owns($window,[uint32]$process.Id)) { throw 'Window ownership changed before capture' }
   $bitmap=[Drawing.Bitmap]::new($width,$height)
   $graphics=$null; $dc=[IntPtr]::Zero
   try {
    $graphics=[Drawing.Graphics]::FromImage($bitmap)
    $dc=$graphics.GetHdc()
    $ok=[WallEntryWindow]::PrintWindow($window,$dc,2)
    $graphics.ReleaseHdc($dc); $dc=[IntPtr]::Zero
    if (!$ok) { throw 'PrintWindow(2) failed; no replacement capture permitted' }
    $grid=[Collections.Generic.HashSet[int]]::new()
    foreach ($x in 1..16) { foreach ($y in 1..16) {
     [void]$grid.Add($bitmap.GetPixel([int](($width-1)*$x/17),[int](($height-1)*$y/17)).ToArgb())
    } }
    $colors=$grid.Count; $attempt++
    $bitmap.Save((Join-Path $lab "$Name.png"),[Drawing.Imaging.ImageFormat]::Png)
    Write-Host "$Name attempt=$attempt, ownedPid=$($process.Id), rectRight=$($rect.Right), size=${width}x${height}, gridColors=$colors, PrintWindow=true"
    if ($colors -ge 3) { return }
   } finally {
    if ($null -ne $graphics) {
     if ($dc -ne [IntPtr]::Zero) { $graphics.ReleaseHdc($dc) }
     $graphics.Dispose()
    }
    $bitmap.Dispose()
   }
  }
  Start-Sleep -Milliseconds 250
 } while ([DateTime]::UtcNow -lt $deadline)
 throw "No real colored own-window frame within 20s: $Name (gridColors=$colors)"
}
try {
 $process=[Diagnostics.Process]::Start($info)
 if ($null -eq $process) { throw 'Wall process did not start' }
 $null=$process.Handle
 # Drain both streams immediately so IPC cannot deadlock on a filled output pipe.
 $stdout=$process.StandardOutput.ReadToEndAsync()
 $stderr=$process.StandardError.ReadToEndAsync()
 Send-Wall @{id='stars';tone=0;calm=$true;play=$false}
 Send-Wall @{mouse=@(900,420)}
 Start-Sleep -Milliseconds 250
 Send-Wall @{mouse=@(900,420);tap=$true}
 Capture-Wall '01-stars-interaction'
 Send-Wall @{cover=$true}
 Start-Sleep -Milliseconds 1800 # >1s quiet rest, including the visibility poll interval.
 Send-Wall @{cover=$false}
 Capture-Wall '02-stars-resumed'
 Send-Wall @{id='city';tone=3;calm=$false;play=$false}
 Start-Sleep -Milliseconds 1200 # Allow the native old/new scene transition to complete.
 Capture-Wall '03-city'
 # Continuous builtin motion must contribute frame intervals to the existing journal.
 # The synthetic covered interval is below Paint's 5s cutoff: it must explicitly reset timing.
 Start-Sleep -Milliseconds 1000
 Send-Wall @{cover=$true}
 Start-Sleep -Milliseconds 3500
 Send-Wall @{cover=$false}
 Capture-Wall '04-city-resumed'
 Start-Sleep -Milliseconds 800
} catch { $failure=$_ }
finally {
 if ($null -ne $process) {
  try { $process.StandardInput.Close() } catch { if ($null -eq $failure) { $failure=$_ } }
  $exited=$process.WaitForExit(30000)
  $code=if ($exited) { $process.ExitCode } else { $null }
  Write-Host "stdin closed; exited=$exited; exitCode=$code; no force termination"
  if (!$exited -or $null -eq $code -or $code -ne 0) {
   if ($null -eq $failure) { $failure="Worker did not exit cleanly after stdin EOF (exited=$exited, code=$code)" }
  }
  if ($exited) {
   foreach ($stream in @($stdout,$stderr)) {
    if ($null -ne $stream -and !$stream.Wait(5000) -and $null -eq $failure) {
     $failure='Exited worker streams did not finish draining within 5s'
    }
   }
  }
  if ($null -ne $stdout) {
   $text=if ($stdout.IsCompleted) { $stdout.GetAwaiter().GetResult() } else { '<stream pending: worker did not terminate; no forced termination>' }
   [IO.File]::WriteAllText((Join-Path $lab 'stdout.log'),$text,[Text.UTF8Encoding]::new($false))
  }
  if ($null -ne $stderr) {
   $text=if ($stderr.IsCompleted) { $stderr.GetAwaiter().GetResult() } else { '<stream pending: worker did not terminate; no forced termination>' }
   [IO.File]::WriteAllText((Join-Path $lab 'stderr.log'),$text,[Text.UTF8Encoding]::new($false))
   if ($text.Trim() -and $null -eq $failure) { $failure='Worker wrote unexpected stderr; inspect stderr.log' }
  }
 }
 Write-Host "Wall entry smoke evidence: $lab"
}
if ($null -ne $failure) { throw $failure }
$journal=Join-Path $profile 'Ostrovok/log.txt'
$diagnostics=[regex]::Matches([IO.File]::ReadAllText($journal), 'обои: плавность, обои: кадров (?<frames>\d+), [^\r\n]*?худший (?<worst>\d+) мс')
$frames=0; $worst=0
foreach ($record in $diagnostics) {
 $frames += [int]$record.Groups['frames'].Value
 $worst=[Math]::Max($worst,[int]$record.Groups['worst'].Value)
}
if ($frames -lt 2) { throw "Continuous builtin wall frames missing from existing diagnostics ($frames intervals)" }
if ($worst -ge 3000) { throw "Unexpected multi-second interval in wall diagnostics ($worst ms); covered pause must not count" }
Write-Output "PASS wall diagnostic intervals=$frames; covered 3500ms pause excluded (worst=$worst ms)"
Write-Output 'PASS Debug --wall quiet entry/render/IPC/rest smoke: colored offscreen own-window PNGs, frame diagnostics and clean EOF exit; not desktop classification coverage'

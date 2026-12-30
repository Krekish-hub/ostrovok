#requires -Version 7.4
# Isolated Debug Start UX smoke with synthetic data. Timings are not Release performance measurements.
# No system hotkeys, real input, foreground changes or app launches are permitted.
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
# Must precede filesystem, process, registry, native/UI or network operations.
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or ![OperatingSystem]::IsWindows()) {
 throw 'Start UX smoke requires an ephemeral GitHub-hosted Windows runner; no actions performed'
}
$exe=(Resolve-Path -LiteralPath (Join-Path $PWD 'target/debug/ostrovok.exe')).Path
if ([Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe)).IndexOf('OSTROVOK_QUIET',[StringComparison]::Ordinal) -lt 0) {
 throw 'REFUSED: fixed Debug executable lacks OSTROVOK_QUIET marker'
}
$lab=Join-Path $env:RUNNER_TEMP "start-entry-$([guid]::NewGuid().ToString('N'))"
if (Test-Path $lab) { throw 'Smoke folder must be fresh' }
$profile=Join-Path $lab 'profile'; $temp=Join-Path $lab 'temp'; $roaming=Join-Path $lab 'roaming'
New-Item -ItemType Directory -Path $profile,$temp,$roaming | Out-Null
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class StartEntryWindow {
 public delegate bool EnumProc(IntPtr h,IntPtr l);
 [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left,Top,Right,Bottom; }
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p,IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rect r);
 [DllImport("user32.dll")] public static extern int GetSystemMetrics(int metric);
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
 public static bool Owns(IntPtr h,uint pid) {
  uint owner; GetWindowThreadProcessId(h,out owner);
  var name=new StringBuilder(64); GetClassNameW(h,name,64);
  return owner==pid && name.ToString()=="OstrovokIsle";
 }
 [StructLayout(LayoutKind.Sequential)] public struct CopyData { public IntPtr Id; public int Size; public IntPtr Data; }
 [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h,uint m,IntPtr w,ref CopyData d,uint flags,uint timeout,out IntPtr result);
 public static bool Say(IntPtr h,uint pid,string text) {
  if(!Owns(h,pid))return false;
  var data=new CopyData {Id=(IntPtr)9,Size=text.Length*2,Data=Marshal.StringToHGlobalUni(text)};
  try {IntPtr reply;return SendMessageTimeoutW(h,0x4A,IntPtr.Zero,ref data,2,5000,out reply)!=IntPtr.Zero && reply!=IntPtr.Zero;}
  finally {Marshal.FreeHGlobal(data.Data);}
 }
 public static IntPtr Find(uint pid) {
  IntPtr result=IntPtr.Zero;
  EnumWindows((h,l)=> { if(Owns(h,pid)){result=h;return false;}return true;},IntPtr.Zero);
  return result;
 }
}
"@
$info=[Diagnostics.ProcessStartInfo]::new()
$info.FileName=$exe; $info.ArgumentList.Add('--isle')
$info.UseShellExecute=$false; $info.CreateNoWindow=$true
$info.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
$info.RedirectStandardInput=$true; $info.RedirectStandardOutput=$true; $info.RedirectStandardError=$true
$info.Environment['OSTROVOK_QUIET']='1'
$info.Environment['LOCALAPPDATA']=$profile
$info.Environment['APPDATA']=$roaming
$info.Environment['TEMP']=$temp; $info.Environment['TMP']=$temp
$info.WorkingDirectory=$lab
$process=$null; $stdout=$null; $stderr=$null; $failure=$null
function Say-Isle($Message) {
 if ($process.HasExited) { throw 'Own isolated isle exited early' }
 $window=[StartEntryWindow]::Find([uint32]$process.Id)
 if ($window -eq [IntPtr]::Zero) { throw 'Own isle window unavailable' }
 $rect=[StartEntryWindow+Rect]::new()
 if (![StartEntryWindow]::GetWindowRect($window,[ref]$rect) -or $rect.Right -gt [StartEntryWindow]::GetSystemMetrics(76)) { throw 'REFUSED: own isle not wholly left of virtual desktop' }
 if (![StartEntryWindow]::Say($window,[uint32]$process.Id,($Message | ConvertTo-Json -Compress -Depth 10))) { throw 'Own WM_COPYDATA request failed' }
}
function Read-State {
 $file=Join-Path $lab "state-$([guid]::NewGuid().ToString('N')).json"
 Say-Isle @{do='state';say=$file}
 $deadline=[DateTime]::UtcNow.AddSeconds(5)
 do {
  if (Test-Path -LiteralPath $file) {
   try { return (Get-Content -LiteralPath $file -Raw | ConvertFrom-Json -AsHashtable) } catch { }
  }
  if ($process.HasExited) { throw 'Own isle exited before state response' }
  Start-Sleep -Milliseconds 100
 } while ([DateTime]::UtcNow -lt $deadline)
 throw 'State response timeout'
}
function Wait-State([scriptblock]$Predicate,[string]$Description) {
 $deadline=[DateTime]::UtcNow.AddSeconds(10)
 do {
  $state=Read-State
  if (& $Predicate $state) { Write-Host "PASS synthetic state: $Description"; return $state }
  Start-Sleep -Milliseconds 100
 } while ([DateTime]::UtcNow -lt $deadline)
 throw "Synthetic state assertion timeout: $Description"
}
function Capture-Start([string]$Name) {
 $deadline=[DateTime]::UtcNow.AddSeconds(20)
 $attempt=0; $colors=0
 do {
  if ($process.HasExited) { throw "Worker exited while awaiting $Name" }
  $window=[StartEntryWindow]::Find([uint32]$process.Id)
  if ($window -ne [IntPtr]::Zero) {
   $rect=[StartEntryWindow+Rect]::new()
   if (![StartEntryWindow]::GetWindowRect($window,[ref]$rect)) { throw 'Own window rectangle unavailable' }
   if ($rect.Right -gt [StartEntryWindow]::GetSystemMetrics(76)) { throw 'REFUSED: quiet isle window is not wholly left of the virtual desktop' }
   $width=$rect.Right-$rect.Left; $height=$rect.Bottom-$rect.Top
   if ($width -le 0 -or $height -le 0 -or [long]$width*$height -gt 33554432) { throw 'Invalid or excessive capture size' }
   if (![StartEntryWindow]::Owns($window,[uint32]$process.Id)) { throw 'Window ownership changed before capture' }
   $bitmap=[Drawing.Bitmap]::new($width,$height)
   $graphics=$null; $dc=[IntPtr]::Zero
   try {
    $graphics=[Drawing.Graphics]::FromImage($bitmap)
    $dc=$graphics.GetHdc()
    $ok=[StartEntryWindow]::PrintWindow($window,$dc,2)
    $graphics.ReleaseHdc($dc); $dc=[IntPtr]::Zero
    if (!$ok) { throw 'PrintWindow(2) failed; no replacement capture permitted' }
    $grid=[Collections.Generic.HashSet[int]]::new()
    foreach ($x in 1..16) { foreach ($y in 1..16) {
     [void]$grid.Add($bitmap.GetPixel([int](($width-1)*$x/17),[int](($height-1)*$y/17)).ToArgb())
    } }
    $colors=$grid.Count; $attempt++
    $bitmap.Save((Join-Path $lab "$Name.png"),[Drawing.Imaging.ImageFormat]::Png)
    Write-Host "$Name attempt=$attempt, ownedPid=$($process.Id), rectRight=$($rect.Right), size=${width}x${height}, gridColors=$colors, PrintWindow=true"
    if ($colors -gt 3) { return }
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
 if ($null -eq $process) { throw 'Own isle failed to start' }
 $null=$process.Handle
 $stdout=$process.StandardOutput.ReadToEndAsync();$stderr=$process.StandardError.ReadToEndAsync()
 $deadline=[DateTime]::UtcNow.AddSeconds(20)
 do {
  $window=[StartEntryWindow]::Find([uint32]$process.Id)
  if ($window -ne [IntPtr]::Zero) { break }
  if ($process.HasExited) { throw 'Isle exited before its own window appeared' }
  Start-Sleep -Milliseconds 200
 } while ([DateTime]::UtcNow -lt $deadline)
 if ($window -eq [IntPtr]::Zero) { throw 'Own isle readiness timeout' }
 $apps=@(foreach($n in 0..39) {
  $id='Synthetic{0:D2}' -f $n
  @{id=$id;name=if($n -lt 20){'Synthetic EN {0:D2}' -f $n}else{'Synthetic RU Пример {0:D2}' -f $n}}
 })
 Say-Isle @{do='feed';m=@{t='apps';list=$apps}}
 foreach($n in 0..39) { Say-Isle @{do='pic';id=('app:Synthetic{0:D2}' -f $n);w=64;h=64;c=(0x2860a0+$n*0x020301)} }
 Say-Isle @{do='feed';m=@{t='hotkey'}}
 $null=Wait-State {param($s) $s.held -eq $true -and $s.launch.all -eq 40 -and @($s.launch.list).Count -eq 40} 'opened with forty synthetic entries'
 Capture-Start '01-open'
 Say-Isle @{do='type';text='EN 0'}
 $state=Wait-State {param($s) $s.held -eq $true -and $s.launch.find -eq 'EN 0' -and @($s.launch.list).Count -eq 10} 'filtered ten EN entries'
 $selectedBefore=$state.launch.sel
 Say-Isle @{do='key';k=40} # Down only. Never Enter, launch/power/window commands or system input.
 $null=Wait-State {param($s) $null -ne $s.launch.sel -and $s.launch.sel -ge 0 -and $s.launch.sel -lt 10 -and $s.launch.sel -gt $selectedBefore} 'keyboard selection in filtered results'
 Capture-Start '02-search-selection'
 Say-Isle @{do='key';k=27}
 # Escape may clear the query first; repeat only if still held, then assert closed.
 $state=Read-State
 if ($state.held) { Say-Isle @{do='key';k=27} }
 $null=Wait-State {param($s) $s.held -eq $false} 'Escape closed Start'
 Say-Isle @{do='feed';m=@{t='hotkey'}}
 $null=Wait-State {param($s) $s.held -eq $true -and $s.launch.find -eq ''} 'reopened with empty query'
 Say-Isle @{do='feed';m=@{t='pins';list=@('Synthetic03','Synthetic25')}}
 $null=Wait-State {param($s) $s.launch.pins -eq 2 -and $s.launch.list[0] -eq 'Synthetic EN 03' -and $s.launch.list[1] -eq 'Synthetic RU Пример 25'} 'pin count and order preserved'
 Capture-Start '03-reopened-pins'
} catch { $failure=$_ }
finally {
 if ($null -ne $process) {
  if (!$process.HasExited) {
   try { Say-Isle @{do='quit'} } catch { if ($null -eq $failure) { $failure=$_ } }
  }
  $exited=$process.WaitForExit(30000)
  $code=if($exited){$process.ExitCode}else{$null}
  if (!$exited -or $null -eq $code -or $code -ne 0) { if ($null -eq $failure) { $failure="Own isle did not quit cleanly (exited=$exited, code=$code); no force termination" } }
  if ($exited) { foreach($stream in @($stdout,$stderr)) { if ($null -ne $stream -and !$stream.Wait(5000) -and $null -eq $failure) { $failure='Own output stream drain timeout' } } }
  foreach($entry in @(@{Name='stdout';Task=$stdout},@{Name='stderr';Task=$stderr})) {
   if ($null -ne $entry.Task) {
    $text=if($entry.Task.IsCompleted){$entry.Task.GetAwaiter().GetResult()}else{'<pending: process did not quit; no forced termination>'}
    [IO.File]::WriteAllText((Join-Path $lab ($entry.Name+'.log')),$text,[Text.UTF8Encoding]::new($false))
    if ($entry.Name -eq 'stderr' -and ![string]::IsNullOrWhiteSpace($text) -and $null -eq $failure) { $failure='Own isolated isle reported stderr' }
   }
  }
  Write-Host "Own isle graceful quit: exited=$exited; exitCode=$code"
 }
 Write-Host "Synthetic Start UX smoke evidence: $lab"
}
if ($null -ne $failure) { throw $failure }
Write-Output 'PASS isolated Debug Start UX smoke with forty synthetic apps: IPC/filter/selection/Escape/reopen/pins and three real colored PNGs; not Release performance'

#requires -Version 7.4
# Isolated Debug widget smoke with synthetic data. Timings are not Release performance measurements.
# No system hotkeys, real input, foreground changes or app launches are permitted.
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
# Must precede filesystem, process, registry, native/UI or network operations.
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or ![OperatingSystem]::IsWindows()) {
 throw 'widget smoke requires an ephemeral GitHub-hosted Windows runner; no actions performed'
}
$exe=(Resolve-Path -LiteralPath (Join-Path $PWD 'target/debug/ostrovok.exe')).Path
if ([Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe)).IndexOf('OSTROVOK_QUIET',[StringComparison]::Ordinal) -lt 0) {
 throw 'REFUSED: fixed Debug executable lacks OSTROVOK_QUIET marker'
}
$lab=Join-Path $env:RUNNER_TEMP "widget-entry-$([guid]::NewGuid().ToString('N'))"
if (Test-Path $lab) { throw 'Smoke folder must be fresh' }
$localHome=Join-Path $lab 'profile'; $temp=Join-Path $lab 'temp'; $roaming=Join-Path $lab 'roaming'
New-Item -ItemType Directory -Path $localHome,$temp,$roaming | Out-Null

Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class WidgetEntryWindow {
 public delegate bool EnumProc(IntPtr h,IntPtr l);
 [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left,Top,Right,Bottom; }
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p,IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rect r);
 [DllImport("user32.dll")] public static extern int GetSystemMetrics(int metric);

 [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h,uint cmd);
 public static bool Owns(IntPtr h,uint pid) {
  uint owner; GetWindowThreadProcessId(h,out owner);
  var name=new StringBuilder(64); GetClassNameW(h,name,64);
  return owner==pid && GetWindow(h,4)==IntPtr.Zero && name.ToString()=="OstrovokWid";
 }
 [StructLayout(LayoutKind.Sequential)] public struct CopyData { public IntPtr Id; public int Size; public IntPtr Data; }
 [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h,uint m,IntPtr w,ref CopyData d,uint flags,uint timeout,out IntPtr result);
 public static bool Say(IntPtr h,uint pid,string text) {
  if(!Owns(h,pid) || !GetWindowRect(h,out var rect) ||
     rect.Right<=rect.Left || rect.Right>GetSystemMetrics(76) || text.Length>32768) return false;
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
$info.FileName=$exe; $info.ArgumentList.Add('--wid')
$info.UseShellExecute=$false; $info.CreateNoWindow=$true
$info.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden

$info.Environment['OSTROVOK_QUIET']='1'
$info.Environment['LOCALAPPDATA']=$localHome
$info.Environment['APPDATA']=$roaming
$info.Environment['TEMP']=$temp; $info.Environment['TMP']=$temp
$info.WorkingDirectory=$lab

# Both the default quiet screen and the complete synthetic layout must be offscreen.
$left=[WidgetEntryWindow]::GetSystemMetrics(76)
if ($left -le -8160) { throw 'Unsafe virtual desktop geometry' }
$info.Environment['OSTROVOK_SCALE']='1.5'
$worker=$null
$window=[IntPtr]::Zero
$timer=[Diagnostics.Stopwatch]::StartNew()

function Send-Widget([hashtable]$Message) {
 if ($worker.HasExited) { throw "Widget worker exited early ($($worker.ExitCode))" }
 $json=ConvertTo-Json -InputObject $Message -Compress -Depth 8
 if (![WidgetEntryWindow]::Say($window,$worker.Id,$json)) { throw 'Unsafe window or widget IPC failure' }
}

function Read-Widget {
 $file=Join-Path $lab "state-$([guid]::NewGuid().ToString('N')).json"
 Send-Widget @{do='state';say=$file}
 $until=$timer.ElapsedMilliseconds+5000
 do {
  if ($worker.HasExited) { throw 'Widget worker exited during status request' }
  if ([IO.File]::Exists($file)) {
   try {
    $state=ConvertFrom-Json -InputObject ([IO.File]::ReadAllText($file)) -AsHashtable -Depth 24
   } catch { $state=$null } # The worker may still be writing.
   if ($null -ne $state) {
    if ($state.scene[2] -gt $left) { throw 'Widget scene reached desktop' }
    foreach ($tile in $state.tiles) {
     if ($tile.trap[2] -gt $left) { throw 'Widget trap reached desktop' }
    }
    return $state
   }
  }
  Start-Sleep -Milliseconds 40
 } while ($timer.ElapsedMilliseconds -lt $until)
 throw 'Widget state timeout'
}

function Wait-Widget([string]$Label,[scriptblock]$Ready) {
 $until=$timer.ElapsedMilliseconds+12000
 do {
  $s=Read-Widget
  if ($s.tiles.Count -eq 2) {
   $first=$s.tiles | Where-Object id -EQ 1
   $anchor=$s.tiles | Where-Object id -EQ 2
   if (!$first -or !$anchor) { throw 'Unexpected widget IDs' }
   if ($script:initialized -and (!$anchor.shown -or $anchor.screen -ne 'B' -or !$anchor.sheet -or $s.sheets -lt 2)) {
    throw "Stationary widget or surface lost during $Label"
   }
   if ($anchor.shown -and $anchor.sheet -and $anchor.screen -eq 'B' -and (& $Ready $s $first $anchor)) {
    Write-Host "PASS $Label paints=$($s.paints) sheets=$($s.sheets) counters=$($s.count -join ',')"
    return $s
   }
  }
  Start-Sleep -Milliseconds 100
 } while ($timer.ElapsedMilliseconds -lt $until -and $timer.Elapsed.TotalSeconds -lt 120)
 throw "Timeout during $Label, paints=$($s.paints) sheets=$($s.sheets) moving=$($s.moving)"
}

function Move-Widget([int]$Dx,[string]$Target) {
 # Logical point in the clock, then physical deltas relative to the press.
 Send-Widget @{do='down';id=1;x=76;y=25}
 Send-Widget @{do='move';x=$Dx;y=0}
 $null=Wait-Widget "drag to $Target" { param($s) $s.nest -and $s.nest[0] -eq $Target }
 Send-Widget @{do='up';x=$Dx;y=0}
}

$script:initialized=$false
try {
 $worker=[Diagnostics.Process]::Start($info)
 $null=$worker.Handle
 do {
  if ($worker.HasExited) { throw 'Widget worker exited before initialization' }
  $window=[WidgetEntryWindow]::Find($worker.Id)
  if ($window -ne [IntPtr]::Zero) { break }
  Start-Sleep -Milliseconds 100
 } while ($timer.Elapsed.TotalSeconds -lt 20)
 if ($window -eq [IntPtr]::Zero) { throw 'Own widget scene not found' }
 Send-Widget @{do='screens';all=@(
  @{id='screen-a';name='A';x=-12000;y=0;w=1920;h=1080;scale=1.5}
  @{id='screen-b';name='B';x=-10080;y=0;w=1920;h=1080;scale=1.0}
 )}
 Send-Widget @{do='time';v='2026-12-25T14:05:00'}
 Send-Widget @{on=$true;list=@(
  @{id=1;kind='clock';size=0;screen='A';id_screen='screen-a';x=150;y=150}
  @{id=2;kind='clock';size=0;screen='B';id_screen='screen-b';x=1150;y=150}
 )}
 $initial=Wait-Widget '150% and 100% clocks' {
  param($s,$a,$b)
  $s.gear -and !$s.moving -and $s.paints -eq 2 -and $s.sheets -eq 2 -and $s.count[1] -ge 2 -and
   $a.shown -and $a.screen -eq 'A' -and $a.sheet -and $a.sheet[0] -gt $b.sheet[0]
 }
 $script:initialized=$true
 Send-Widget @{edit=$true}
 $null=Wait-Widget 'edit enabled' { param($s) $s.edit -and $s.clicks -and !$s.moving }
 Move-Widget 1920 'B'
 $both=Wait-Widget 'both clocks at 100%' {
  param($s,$a,$b)
  !$s.nest -and !$s.moving -and $a.shown -and $a.screen -eq 'B' -and $a.sheet -and
   $a.sheet[0] -eq $b.sheet[0] -and $s.paints -eq 2 -and $s.sheets -eq 2 -and $s.count[1] -gt $initial.count[1]
 }
 # Force a sweep to mark the scale unused. A separate state request fences that tick.
 Send-Widget @{do='age-brushes';v=0}
 $null=Read-Widget
 Send-Widget @{do='age-brushes';v=61}
 $aged=Wait-Widget 'only the unused 150% brush retired' {
  param($s,$a)
  $s.paints -eq 1 -and $s.sheets -eq $both.sheets -and $a.shown -and $a.sheet -and $a.screen -eq 'B'
 }
 Move-Widget -1920 'A'
 $back=Wait-Widget '150% brush recreated' {
  param($s,$a)
  !$s.nest -and !$s.moving -and $s.paints -eq 2 -and $s.sheets -eq 2 -and $a.shown -and
   $a.screen -eq 'A' -and $a.sheet -and $a.sheet[0] -eq $initial.tiles[0].sheet[0] -and $s.count[1] -gt $aged.count[1]
 }
 Send-Widget @{edit=$false}
 $null=Wait-Widget 'edit disabled' { param($s) !$s.edit -and !$s.clicks -and !$s.moving }
 Send-Widget @{do='blind';ids=@(1)}
 $hidden=Wait-Widget 'first clock covered' { param($s,$a) !$a.shown -and !$s.asleep }
 Send-Widget @{do='blind';ids=@()}
 $null=Wait-Widget 'first clock visible again' {
  param($s,$a)
  $a.shown -and $a.sheet -and $s.paints -eq 2 -and $s.sheets -eq 2 -and $s.count[1] -gt $hidden.count[1]
 }
 Send-Widget @{do='quit'}
 if (!$worker.WaitForExit(8000) -or $worker.ExitCode -ne 0) { throw 'Worker did not exit cleanly' }
 Write-Host 'PASS isolated widget worker shutdown'
} finally {
 if ($worker) {
  if (!$worker.HasExited) {
   try { Send-Widget @{do='quit'} } catch { Write-Warning 'Worker IPC unavailable during cleanup' }
   if (!$worker.WaitForExit(3000)) { $worker.Kill(); [void]$worker.WaitForExit(3000) }
  }
  $worker.Dispose()
 }
}

#requires -Version 7.4
# Isolated Debug widget cover smoke with synthetic data. Timings are not Release performance measurements.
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
$lab=Join-Path $env:RUNNER_TEMP "widget-cover-entry-$([guid]::NewGuid().ToString('N'))"
if (Test-Path $lab) { throw 'Smoke folder must be fresh' }
$localHome=Join-Path $lab 'profile'; $temp=Join-Path $lab 'temp'; $roaming=Join-Path $lab 'roaming'
New-Item -ItemType Directory -Path $localHome,$temp,$roaming | Out-Null

Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class WidgetCoverWindow {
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
$left=[WidgetCoverWindow]::GetSystemMetrics(76)
if ($left -le -10080) { throw 'Unsafe virtual desktop geometry' }
$info.Environment['OSTROVOK_SCALE']='1.5'
$worker=$null
$window=[IntPtr]::Zero
$timer=[Diagnostics.Stopwatch]::StartNew()

function Send-Widget([hashtable]$Message) {
 if ($worker.HasExited) { throw "Widget worker exited early ($($worker.ExitCode))" }
 $json=ConvertTo-Json -InputObject $Message -Compress -Depth 8
 if (![WidgetCoverWindow]::Say($window,$worker.Id,$json)) { throw 'Unsafe window or widget IPC failure' }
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

# A solid 16x16 BGRA bitmap, encoded entirely in memory.
function New-Cover([byte]$Blue,[byte]$Red) {
 $bmp=[byte[]]::new(54+16*16*4)
 $bmp[0]=66; $bmp[1]=77
 $offset=2
 foreach ($word in @($bmp.Length,0,54,40,16,16,2097153,0,1024,0,0,0,0)) {
  [BitConverter]::GetBytes([int]$word).CopyTo($bmp,$offset)
  $offset+=4
 }
 for ($i=54; $i -lt $bmp.Length; $i+=4) {
  $bmp[$i]=$Blue; $bmp[$i+1]=20; $bmp[$i+2]=$Red; $bmp[$i+3]=255
 }
 return 'data:image/bmp;base64,'+[Convert]::ToBase64String($bmp)
}

function Wait-Widget([string]$Label,[scriptblock]$Ready) {
 $until=$timer.ElapsedMilliseconds+10000
 do {
  $s=Read-Widget
  if ($s.tiles.Count -eq 1) {
   $tile=$s.tiles[0]
   if ($tile.id -ne 1 -or $tile.kind -cne 'tune' -or $tile.cover_old -isnot [bool]) { throw 'Unexpected widget state' }
   if (& $Ready $s $tile) {
    Write-Host "PASS $Label old=$($tile.cover_old) shown=$($tile.shown) draws=$($s['count'][1])"
    return $s
   }
  }
  Start-Sleep -Milliseconds 40
 } while ($timer.ElapsedMilliseconds -lt $until)
 throw "Timeout: $Label"
}

function Wait-Draw([int]$Previous) {
 Wait-Widget 'music widget drawn' {
  param($s,$t)
  $t.shown -and $t.sheet -and !$t.cover_old -and !$s.asleep -and $s.gear -and
    $null -ne $s.songs -and $s['count'][1] -gt $Previous
 }
}

# A single tile makes count[1] specific to the music widget. No screen capture.
$artA=New-Cover 10 230
$artB=New-Cover 230 10
try {
 $worker=[Diagnostics.Process]::Start($info)
 $null=$worker.Handle
 do {
  if ($worker.HasExited) { throw 'Widget worker exited before initialization' }
  $window=[WidgetCoverWindow]::Find($worker.Id)
  if ($window -ne [IntPtr]::Zero) { break }
  Start-Sleep -Milliseconds 100
 } while ($timer.Elapsed.TotalSeconds -lt 20)
 if ($window -eq [IntPtr]::Zero) { throw 'Own widget scene not found' }
 Send-Widget @{do='time';v='2026-12-25T14:05:00'}
 Send-Widget @{do='feed';m=@{t='media';title='Fixture';artist='Test';playing=$false;pos=10;dur=100}}
 Send-Widget @{do='art';url=$artA}
 Send-Widget @{on=$true;list=@(@{id=1;kind='tune';size=0;screen='A';x=150;y=150})}
 $initial=Wait-Draw 0

 # Observe a rendered fade, then hide while the old artwork is still retained.
 $start=$timer.ElapsedMilliseconds
 Send-Widget @{do='art';url=$artB}
 $null=Wait-Widget 'A to B transition' {
  param($s,$t) $t.shown -and $t.cover_old -and $s['count'][1] -gt $initial['count'][1]
 }
 Send-Widget @{do='blind';ids=@(1)}
 $null=Wait-Widget 'hidden during transition' { param($s,$t) !$t.shown -and $t.cover_old }
 if ($timer.ElapsedMilliseconds-$start -ge 700) { throw 'Missed the 700ms transition window' }
 $hidden=Wait-Widget 'old artwork expired while hidden' {
  param($s,$t) !$t.shown -and !$t.cover_old -and !$s.asleep -and $s.gear
 }
 Send-Widget @{do='blind';ids=@()}
 $visible=Wait-Draw ($hidden['count'][1])

 # B was decoded if the next transition has an old cover. Sleep must clear it immediately.
 $start=$timer.ElapsedMilliseconds
 Send-Widget @{do='art';url=$artA}
 $null=Wait-Widget 'B to A transition' {
  param($s,$t) $t.shown -and $t.cover_old -and $s['count'][1] -gt $visible['count'][1]
 }
 Send-Widget @{do='covered';v=$true}
 $sleeping=Wait-Widget 'sleep releases old artwork and surfaces' {
  param($s,$t) $s.asleep -and !$s.gear -and !$t.shown -and !$t.cover_old -and !$t.sheet
 }
 if ($timer.ElapsedMilliseconds-$start -ge 700) { throw 'Sleep cleanup not proven before normal expiry' }
 Send-Widget @{do='covered';v=$false}
 $null=Wait-Draw ($sleeping['count'][1])
 Send-Widget @{do='blind';ids=@(1)}
 $hidden=Wait-Widget 'hidden again' { param($s,$t) !$t.shown -and !$t.cover_old -and !$s.asleep }
 Send-Widget @{do='blind';ids=@()}
 $null=Wait-Draw ($hidden['count'][1])
 # Exercise the actual widget worker with new and legacy clock faces, all sizes.
 function Wait-Clocks([int]$Offset,[int]$Previous) {
  $until=$timer.ElapsedMilliseconds+10000
  do {
   $state=Read-Widget
   $tiles=@($state.tiles | Where-Object { !$_.gone })
   $ok=$tiles.Count -eq 3 -and !$state.asleep -and $state.gear -and $state['count'][1] -ge $Previous+3
   foreach ($tile in $tiles) {
    $ok=$ok -and $tile.kind -ceq 'clock' -and $tile.shown -and $tile.sheet -and $tile.face -eq (($tile.id-1+$Offset)%6) -and $tile.size -eq ($tile.id-1)
   }
   if ($ok) { Write-Host "PASS clock face offset=$Offset (modulo six), three sizes"; return $state }
   Start-Sleep -Milliseconds 40
  } while ($timer.ElapsedMilliseconds -lt $until)
  throw "Clock faces $Offset did not render"
 }
 foreach ($offset in @(3,0)) {
  $before=Read-Widget
  $list=@(1..3 | ForEach-Object { @{id=$_;kind='clock';face=$_-1+$offset;size=$_-1;screen='A';x=80+($_-1)*350;y=100} })
  Send-Widget @{on=$true;list=$list}
  $drawn=Wait-Clocks $offset ($before['count'][1])
  Send-Widget @{do='covered';v=$true}
  $until=$timer.ElapsedMilliseconds+5000
  do { $sleep=Read-Widget; if ($sleep.asleep -and !$sleep.gear) {break}; Start-Sleep -Milliseconds 40 } while ($timer.ElapsedMilliseconds -lt $until)
  if (!$sleep.asleep -or $sleep.gear) { throw 'Clock worker did not release graphics for sleep' }
  Send-Widget @{do='covered';v=$false}
  $null=Wait-Clocks $offset ($sleep['count'][1])
 }
 # Use the same face button/hit handling as the user, then verify wraparound.
 Send-Widget @{do='right'}
 $until=$timer.ElapsedMilliseconds+10000
 do {
  $state=Read-Widget
  $ready=$state.edit -and @($state.tiles | Where-Object { !$_.gone }).Count -eq 3
  foreach ($tile in $state.tiles) { $ready=$ready -and @($tile.hits | Where-Object { $_[0] -ceq 'face' }).Count -eq 1 }
  if ($ready) {break}
  Start-Sleep -Milliseconds 40
 } while ($timer.ElapsedMilliseconds -lt $until)
 if (!$ready) {throw 'Clock face edit controls did not appear'}
 foreach ($step in 1..6) {
  $before=Read-Widget
  foreach ($id in 1..3) { Send-Widget @{do='tap';id=$id;key='face';n=0} }
  $null=Wait-Clocks ($step%6) ($before['count'][1])
 }
 Write-Host 'PASS actual clock face button cycles all six looks and wraps'
 # Reminder rendering uses the same note face button and sparse feed as the app.
 function Wait-Notes([int]$Face,[int]$Previous,[bool]$HasReminder,[long]$At=0) {
  $until=$timer.ElapsedMilliseconds+10000
  do {
   $state=Read-Widget
   $tiles=@($state.tiles | Where-Object { !$_.gone })
   $ok=$tiles.Count -eq 3 -and !$state.asleep -and $state.gear -and $state.notes -eq 2 -and $state['count'][1] -ge $Previous+3
   foreach ($tile in $tiles) { $ok=$ok -and $tile.kind -ceq 'note' -and $tile.face -eq $Face -and $tile.shown -and $tile.sheet }
   if ($HasReminder) { $ok=$ok -and $null -ne $state.reminder -and $state.reminder.at -eq $At -and $state.reminder.chars -eq 26 }
   else { $ok=$ok -and $null -eq $state.reminder }
   if ($ok) { Write-Host "PASS note face=$Face reminder=$HasReminder rendered in three sizes";return $state }
   Start-Sleep -Milliseconds 40
  } while ($timer.ElapsedMilliseconds -lt $until)
  throw 'Reminder widget did not render expected state'
 }
 $before=Read-Widget
 Send-Widget @{do='time';v='2026-05-14T10:09:00'}
 Send-Widget @{do='feed';m=@{t='wid';off=@();notes=@(@{id=1;text='Synthetic note';done=$false},@{id=2;text='Synthetic done';done=$true});reminder=$null}}
 Send-Widget @{on=$true;list=@(1..3 | ForEach-Object { @{id=$_;kind='note';face=0;size=$_-1;screen='A';x=80+($_-1)*350;y=100} })}
 $legacy=Wait-Notes 0 ($before['count'][1]) $false
 $until=$timer.ElapsedMilliseconds+10000
 do {
  $state=Read-Widget;$ready=$state.edit
  foreach($tile in $state.tiles){$ready=$ready -and @($tile.hits|Where-Object{$_[0] -ceq 'face'}).Count -eq 1}
  if($ready){break};Start-Sleep -Milliseconds 40
 } while($timer.ElapsedMilliseconds -lt $until)
 if(!$ready){throw 'Note face controls missing'}
 foreach($id in 1..3){Send-Widget @{do='tap';id=$id;key='face';n=0}}
 $empty=Wait-Notes 1 ($legacy['count'][1]) $false
 $due=[DateTimeOffset]::new(2026,5,14,10,14,0,[TimeSpan]::Zero).ToUnixTimeSeconds()
 Send-Widget @{do='feed';m=@{t='wid';reminder=@{text='Synthetic nearest reminder';at=$due}}}
 $nearest=Wait-Notes 1 ($empty['count'][1]) $true $due
 Send-Widget @{do='time';v='2026-05-14T10:12:00'}
 $minute=Wait-Notes 1 ($nearest['count'][1]) $true $due
 Write-Host 'PASS reminder minute change repaints without a new feed'
 Send-Widget @{do='feed';m=@{t='wid';reminder=$null}}
 $empty=Wait-Notes 1 ($minute['count'][1]) $false
 $past=$due-900
 Send-Widget @{do='feed';m=@{t='wid';reminder=@{text='Synthetic nearest reminder';at=$past}}}
 $overdue=Wait-Notes 1 ($empty['count'][1]) $true $past
 Send-Widget @{do='covered';v=$true};$until=$timer.ElapsedMilliseconds+5000
 do{$sleep=Read-Widget;if($sleep.asleep -and !$sleep.gear){break};Start-Sleep -Milliseconds 40}while($timer.ElapsedMilliseconds -lt $until)
 if(!$sleep.asleep -or $sleep.gear){throw 'Reminder sleep failed'}
 Send-Widget @{do='covered';v=$false}
 $awake=Wait-Notes 1 ($sleep['count'][1]) $true $past
 foreach($id in 1..3){Send-Widget @{do='tap';id=$id;key='face';n=0}}
 $legacy=Wait-Notes 0 ($awake['count'][1]) $true $past
 Send-Widget @{do='feed';m=@{t='wid';reminder=$null}}
 $null=Wait-Notes 0 ($legacy['count'][1]) $false
 Write-Host 'PASS reminder empty/due/clear/sleep states and legacy face wrap; original notes preserved'
 # Network is the third Computer face; synthetic sensor rates only.
 function Wait-Network([int]$Face,[int]$Previous,[bool]$Sample) {
  $until=$timer.ElapsedMilliseconds+10000
  do {
   $state=Read-Widget
   $tiles=@($state.tiles | Where-Object { !$_.gone })
   $ok=$tiles.Count -eq 3 -and !$state.asleep -and $state.gear -and $state['count'][1] -ge $Previous+3
   $ok=$ok -and $state.wants[2] -eq ($Face -eq 2) -and $state.wants[1] -eq ($Face -ne 2) -and $state.network_sample -eq $Sample
   foreach ($tile in $tiles) { $ok=$ok -and $tile.kind -ceq 'pc' -and $tile.face -eq $Face -and $tile.shown -and $tile.sheet }
   if ($ok) { return $state }
   Start-Sleep -Milliseconds 40
  } while ($timer.ElapsedMilliseconds -lt $until)
  throw "Network face $Face did not render expected state"
 }
 $before=Read-Widget
 Send-Widget @{do='feed';m=@{t='sys';cpu=17;ram=42}}
 Send-Widget @{on=$true;list=@(1..3 | ForEach-Object { @{id=$_;kind='pc';face=0;size=$_-1;screen='A';x=80+($_-1)*350;y=100} })}
 $pc=Wait-Network 0 ($before['count'][1]) $false
 $until=$timer.ElapsedMilliseconds+10000
 do {
  $state=Read-Widget;$ready=$state.edit
  foreach($tile in $state.tiles){$ready=$ready -and @($tile.hits|Where-Object{$_[0] -ceq 'face'}).Count -eq 1}
  if($ready){break};Start-Sleep -Milliseconds 40
 } while($timer.ElapsedMilliseconds -lt $until)
 if(!$ready){throw 'Computer face controls missing'}
 foreach($id in 1..3){Send-Widget @{do='tap';id=$id;key='face';n=0}}
 $pc=Wait-Network 1 ($pc['count'][1]) $false
 foreach($id in 1..3){Send-Widget @{do='tap';id=$id;key='face';n=0}}
 $net=Wait-Network 2 ($pc['count'][1]) $false
 Send-Widget @{do='feed';m=@{t='flow';net=@(48.21,0.07)}}
 $net=Wait-Network 2 ($net['count'][1]) $true
 Send-Widget @{do='covered';v=$true}
 $until=$timer.ElapsedMilliseconds+5000
 do { $sleep=Read-Widget;if($sleep.asleep -and !$sleep.gear -and !$sleep.wants[2] -and !$sleep.network_sample){break};Start-Sleep -Milliseconds 40 } while($timer.ElapsedMilliseconds -lt $until)
 if(!$sleep.asleep -or $sleep.gear -or $sleep.wants[2] -or $sleep.network_sample){throw 'Network demand or sample survived sleep'}
 Send-Widget @{do='covered';v=$false}
 $net=Wait-Network 2 ($sleep['count'][1]) $false
 Send-Widget @{do='feed';m=@{t='flow';net=@(0,0)}}
 $net=Wait-Network 2 ($net['count'][1]) $true
 foreach($id in 1..3){Send-Widget @{do='tap';id=$id;key='face';n=0}}
 $null=Wait-Network 0 ($net['count'][1]) $false
 Write-Host 'PASS network face samples in all sizes, no GPU demand, sleep clears, legacy face wrap'
 # The dated forecast reuses the ordinary sky feed; no additional sensor/network demand.
 function Wait-Weather([int]$Face,[int]$Previous) {
  $until=$timer.ElapsedMilliseconds+10000
  do {
   $state=Read-Widget
   $tiles=@($state.tiles | Where-Object { !$_.gone })
   $ok=$tiles.Count -eq 3 -and !$state.asleep -and $state.gear -and $state['count'][1] -ge $Previous+3
   $ok=$ok -and !$state.wants[0] -and !$state.wants[1] -and !$state.wants[2]
   foreach($tile in $tiles){$ok=$ok -and $tile.kind -ceq 'sky' -and $tile.face -eq $Face -and $tile.shown -and $tile.sheet}
   if($ok){return $state}
   Start-Sleep -Milliseconds 40
  } while($timer.ElapsedMilliseconds -lt $until)
  throw "Weather face $Face did not render expected state"
 }
 $before=Read-Widget
 $utc=[DateTimeOffset]::UtcNow
 $east=(12-$utc.Hour)*3600
 $today=[int][Math]::Floor(($utc.ToUnixTimeSeconds()+$east)/86400.0)
 $days=@(0..5 | ForEach-Object { @{d=($today+$_+3)%7;date=$today+$_;min=-7+$_;max=5+$_;code=71} })
 $weather=@{t='sky';state='ok';v=-2;feel=-4;code=71;day=$true;at=$utc.ToUnixTimeMilliseconds();local_day=$today;utc_offset=$east;days=$days}
 Send-Widget @{do='feed';m=@{t='wid';off=@()}}
 Send-Widget @{do='feed';m=$weather}
 Send-Widget @{on=$true;list=@(1..3 | ForEach-Object { @{id=$_;kind='sky';face=0;size=$_-1;screen='A';x=80+($_-1)*350;y=100} })}
 $sky=Wait-Weather 0 ($before['count'][1])
 $until=$timer.ElapsedMilliseconds+10000
 do {
  $state=Read-Widget;$ready=$state.edit
  foreach($tile in $state.tiles){$ready=$ready -and @($tile.hits|Where-Object{$_[0] -ceq 'face'}).Count -eq 1}
  if($ready){break};Start-Sleep -Milliseconds 40
 } while($timer.ElapsedMilliseconds -lt $until)
 if(!$ready){throw 'Weather face controls missing'}
 foreach($id in 1..3){Send-Widget @{do='tap';id=$id;key='face';n=0}}
 $forecast=Wait-Weather 1 ($sky['count'][1])
 $legacy=$weather.Clone();$legacy.Remove('local_day')
 Send-Widget @{do='feed';m=$legacy}
 $forecast=Wait-Weather 1 ($forecast['count'][1])
 Send-Widget @{do='feed';m=$weather}
 $forecast=Wait-Weather 1 ($forecast['count'][1])
 Send-Widget @{do='feed';m=@{t='wid';off=@('sky')}}
 $forecast=Wait-Weather 1 ($forecast['count'][1])
 Send-Widget @{do='feed';m=@{t='wid';off=@()}}
 Send-Widget @{do='feed';m=$weather}
 $forecast=Wait-Weather 1 ($forecast['count'][1])
 foreach($id in 1..3){Send-Widget @{do='tap';id=$id;key='face';n=0}}
 $null=Wait-Weather 0 ($forecast['count'][1])
 Write-Host 'PASS dated weather face in all sizes, legacy feed, module off/on and existing face wrap'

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

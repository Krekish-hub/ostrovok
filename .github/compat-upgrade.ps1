#requires -Version 7.4
# Ephemeral GitHub Windows runner only; never bypass this guard locally.
param(
 [Parameter(Mandatory)][ValidateSet('1.1.0','1.2.0','2.0.0','2.19.2')][string]$OldVersion,
 [string]$Setup,
 [switch]$ExerciseAutomatic,
 [switch]$ExerciseCommand
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
# No filesystem/network/registry/process/UI operations may precede this guard.
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or ![OperatingSystem]::IsWindows()) {
 throw 'Compatibility upgrade requires an ephemeral GitHub-hosted Windows runner; no actions performed'
}
if ($ExerciseCommand -and $ExerciseAutomatic) { throw 'ExerciseCommand and ExerciseAutomatic are mutually exclusive' }
if ($ExerciseCommand -and $OldVersion -ne '1.1.0') { throw 'ExerciseCommand is reviewed only for 1.1.0' }
if ($ExerciseAutomatic -and $OldVersion -eq '1.1.0') { throw '1.1.0 is command-only; autonomous update is unsupported/untested' }
if (Get-Process -Name ostrovok -ErrorAction SilentlyContinue) { throw 'Runner must not have another Ostrovok process' }
$Version='2.19.4'
$hashes=@{
 '1.1.0'='5ab0d8c1e99932d60db1ce0a7a0077befe01875a464c7d668212ed1fcbd117f5'
 '1.2.0'='d48ecc28f41cfa0f1728324d3117333da233907578cfb4ab7ea777382add2be0'
 '2.0.0'='bb07977d8694b5f165acc1e325c06f4ba0cd560254ede9dac3fdc1f795354764'
 '2.19.2'='058139bdcc0eef5e751d596e1bb5ef0e809a128ddf44a6e66917b1993c2577eb'
}
$currentHash='4c0ecf13b622bf7f353e3b47166e550342c0b368ae6981139e2f27146908c2fc'
$legacy=([version]$OldVersion -lt [version]'2.0.0')
if ($legacy) {
 $runtime=@("${env:ProgramFiles(x86)}\Microsoft\EdgeWebView\Application\*\msedgewebview2.exe","$env:ProgramFiles\Microsoft\EdgeWebView\Application\*\msedgewebview2.exe","$env:LOCALAPPDATA\Microsoft\EdgeWebView\Application\*\msedgewebview2.exe") | ForEach-Object { Get-Item $_ -ErrorAction SilentlyContinue }
 if (!$runtime) { throw 'BLOCKER: WebView2 runtime absent; test does not install it' }
}
$lab=Join-Path $env:RUNNER_TEMP "compat-$OldVersion-$Version-$([guid]::NewGuid().ToString('N'))"
if (Test-Path $lab) { throw 'Lab must be fresh' }
New-Item -ItemType Directory $lab | Out-Null
$dir=Join-Path $lab 'app'; $exe=Join-Path $dir 'ostrovok.exe'
$env:LOCALAPPDATA=Join-Path $lab 'profile'; $data=Join-Path $env:LOCALAPPDATA 'Ostrovok'
$env:TEMP=Join-Path $lab 'temp'; $env:TMP=$env:TEMP
New-Item -ItemType Directory -Path $data,$env:TEMP | Out-Null
$base='https://github.com/Krekish-hub/ostrovok/releases/download'
$old=Join-Path $lab "ostrovok-setup-$OldVersion.exe"
Invoke-WebRequest "$base/v$OldVersion/ostrovok-setup-$OldVersion.exe" -OutFile $old
if ((Get-FileHash $old).Hash -ne $hashes[$OldVersion]) { throw 'Old setup SHA256 mismatch' }
if (!$Setup) {
 $Setup=Join-Path $lab "ostrovok-setup-$Version.exe"
 Invoke-WebRequest "$base/v$Version/ostrovok-setup-$Version.exe" -OutFile $Setup
}
$Setup=(Resolve-Path $Setup).Path
if ((Get-FileHash $Setup).Hash -ne $currentHash) { throw 'Current setup SHA256 mismatch' }
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class CompatWindow {
 public delegate bool EnumProc(IntPtr h,IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb,IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h,StringBuilder s,int max);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);
 public static IntPtr Find(uint pid) {
  IntPtr found=IntPtr.Zero;
  EnumWindows((h,l)=> { uint owner; GetWindowThreadProcessId(h,out owner);
   var title=new StringBuilder(256); GetWindowTextW(h,title,256);
   if(owner==pid && title.ToString()=="Островок") { found=h; return false; } return true;
  },IntPtr.Zero); return found;
 }
}
"@
function Invoke-Installer([string]$File,[bool]$Update,[string]$InstallDir=$dir) {
 $args=@('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',"/DIR=`"$InstallDir`"","/LOG=`"$lab\setup-$Update.log`"")
 if ($Update) { $args+='/UPDATE' } else { $args+='/MERGETASKS="!autostart,!desktop"' }
 $process=Start-Process $File -ArgumentList $args -PassThru -WindowStyle Hidden
 if (!$process.WaitForExit(120000)) { throw 'Installer timeout; no forced termination attempted' }
 if ($process.ExitCode -ne 0) { throw "Installer exit $($process.ExitCode)" }
}
function Wait-Island([int]$ExpectedPid=0,[Diagnostics.Process]$StartedProcess=$null) {
 $deadline=[DateTime]::UtcNow.AddSeconds(45)
 do {
  foreach ($process in @(Get-Process -Name ostrovok -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe })) {
   if ($ExpectedPid -and $process.Id -ne $ExpectedPid) { continue }
   $window=[CompatWindow]::Find([uint32]$process.Id)
   if ($window -ne [IntPtr]::Zero) {
    # Retain a real OS handle BEFORE shutdown; Get-Process alone may lose ExitCode after exit.
    $tracked=if ($null -ne $StartedProcess) { $StartedProcess } else { $process }
    $null=$tracked.Handle
    Start-Sleep -Milliseconds 500
    if (!$tracked.HasExited) { return @{Process=$tracked;Window=$window} }
   }
  }
  Start-Sleep -Milliseconds 200
 } while ([DateTime]::UtcNow -lt $deadline)
 throw 'Expected isolated island window did not appear'
}
function Start-Island {
 # Explicit CreateProcess path: environment overrides must reach WebView2 children.
 # Do not rely on Start-Process/ShellExecute environment semantics; no global env mutation.
 $info=[Diagnostics.ProcessStartInfo]::new()
 $info.FileName=$exe
 $info.UseShellExecute=$false
 $info.CreateNoWindow=$true
 $info.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
 $debug=if ($legacy) { "--remote-debugging-port=$port --remote-debugging-address=127.0.0.1" } else { '' }
 $parentHasDebug=([string]$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS -match '--remote-debugging-port(?:=|\s)')
 if ($legacy) { $info.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS']=$debug }
 else { [void]$info.Environment.Remove('WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS') }
 Write-Host "Start isolated app: parentHasRemoteDebugFlag=$parentHasDebug; UseShellExecute=false; childDebugFlags='$debug'; profile unchanged"
 $started=[Diagnostics.Process]::Start($info)
 if ($null -eq $started) { throw 'Process.Start did not return an app process' }
 $script:legacyOwnerPid=$started.Id
 $script:legacyLaunchTrace=[ordered]@{utc=[DateTime]::UtcNow.ToString('o');pid=$started.Id;parentPid=$PID;useShellExecute=$info.UseShellExecute;createNoWindow=$info.CreateNoWindow;parentRemoteFlagPresent=$parentHasDebug;configuredChildDebugArguments=$debug;configuredEnvironmentContainsKey=$info.Environment.ContainsKey('WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS');configuredEnvironmentValueMatches=($info.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] -ceq $debug);actualNativeChildEnvironmentNotInspected=$true;profileOverride=$false}
 Write-Host "Launch configuration: $($script:legacyLaunchTrace | ConvertTo-Json -Compress)"
 $null=$started.Handle
 Wait-Island $started.Id $started
}
function Assert-ObservedExit([Diagnostics.Process]$Process,[string]$Phase) {
 # Caller retained Handle while alive. Never treat missing ExitCode as success.
 $clock=[Diagnostics.Stopwatch]::StartNew()
 $completed=$Process.WaitForExit(30000)
 $Process.Refresh()
 $code=if ($completed) { $Process.ExitCode } else { $null }
 $fall=Join-Path $data 'fall.txt'
 $diagnostic=[ordered]@{phase=$Phase;pid=$Process.Id;elapsedMs=$clock.ElapsedMilliseconds;completed=$completed;exitCode=$code;exitCodeNull=($null -eq $code);fallReport=(Test-Path -LiteralPath $fall)}
 if ($diagnostic.fallReport) { $diagnostic.fallReportSha256=(Get-FileHash -LiteralPath $fall).Hash }
 $line=$diagnostic | ConvertTo-Json -Compress
 Write-Host "Exit diagnostic: $line"
 Add-Content -LiteralPath (Join-Path $lab 'process-exits.jsonl') -Value $line -Encoding utf8NoBOM
 if (!$completed -or $null -eq $code -or $code -ne 0) { throw "Non-graceful exit in $Phase; fixture not safe to edit (completed=$completed, code=$code, null=$($null -eq $code))" }
}
function Stop-Island($Island) {
 # Browser shutdown may outlive the native owner. Retain actual handles BEFORE WM_CLOSE;
 # never copy a still-mutating WebView profile or paper over disappearing temporary files.
 $browserHandles=@()
 if ($legacy) {
  $beforeClose=Get-CompatBrowserSnapshot
  foreach ($entry in $beforeClose.webviews) {
   $browser=Get-Process -Id $entry.ProcessId -ErrorAction SilentlyContinue
   if ($null -eq $browser) { continue } # Already naturally exited since the snapshot.
   try { $null=$browser.Handle } catch { if ($browser.HasExited) { continue }; throw }
   $browserHandles+=,$browser
  }
 }
 if (![CompatWindow]::PostMessageW($Island.Window,16,[IntPtr]::Zero,[IntPtr]::Zero)) { throw 'WM_CLOSE failed' }
 Assert-ObservedExit $Island.Process 'WM_CLOSE'
 if ($legacy) {
  $clock=[Diagnostics.Stopwatch]::StartNew()
  $deadline=[DateTime]::UtcNow.AddSeconds(30)
  foreach ($browser in $browserHandles) {
   $remaining=[int][Math]::Max(0,($deadline-[DateTime]::UtcNow).TotalMilliseconds)
   if (!$browser.WaitForExit($remaining)) {
    Write-Host "WebView shutdown timeout: pid=$($browser.Id), retainedPids=$(@($browserHandles | ForEach-Object { $_.Id }) -join ','), elapsedMs=$($clock.ElapsedMilliseconds)"
    Write-CompatBrowserDiagnostic (Get-CompatBrowserSnapshot) @() 'Owned WebView did not exit naturally within 30s after owner exit'
    throw 'BLOCKER: WebView profile still live; no force termination, copy or fixture write allowed'
   }
  }
  Write-Host "WebView shutdown complete: retainedPids=$(@($browserHandles | ForEach-Object { $_.Id }) -join ','), elapsedMs=$($clock.ElapsedMilliseconds); safe to copy profile"
 }
}
function Assert-AutostartDisabled {
 if (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Ostrovok -ErrorAction SilentlyContinue) { throw 'Unexpected autostart registration' }
}
function Get-CompatBrowserSnapshot {
 # Ephemeral runner only: record test process descendants, never attach another browser.
 $all=@(Get-CimInstance Win32_Process)
 $owners=[Collections.Generic.HashSet[int]]::new()
 [void]$owners.Add([int]$script:legacyOwnerPid)
 do {
  $changed=$false
  foreach ($process in $all) {
   if ($owners.Contains([int]$process.ParentProcessId) -and $owners.Add([int]$process.ProcessId)) { $changed=$true }
  }
 } while ($changed)
 $webviews=@($all | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and ($owners.Contains([int]$_.ProcessId) -or $_.CommandLine -like "*$lab*") } | Select-Object ProcessId,ParentProcessId,CommandLine)
 $connections=@(Get-NetTCPConnection -LocalPort $port -ErrorAction SilentlyContinue | Select-Object LocalAddress,LocalPort,RemoteAddress,RemotePort,State,OwningProcess)
 @{rootPid=$script:legacyOwnerPid;expectedProfile=(Join-Path $data 'EBWebView');port=$port;descendants=@($owners);webviews=$webviews;connections=$connections}
}
function Get-CompatWebViewPolicies {
 # Read only allowlisted policy names; never print arbitrary browser arguments/secrets.
 $roots=@('Software\Policies\Microsoft\EdgeWebView2','Software\Policies\Microsoft\Edge\WebView2','Software\Policies\Microsoft\Edge')
 $settings=@('AdditionalBrowserArguments','DeveloperToolsAvailability','RemoteDebuggingAllowed')
 $records=@()
 foreach ($hive in @([Microsoft.Win32.RegistryHive]::CurrentUser,[Microsoft.Win32.RegistryHive]::LocalMachine)) {
  foreach ($view in @([Microsoft.Win32.RegistryView]::Registry64,[Microsoft.Win32.RegistryView]::Registry32)) {
   $base=$null
   try {
    $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey($hive,$view)
    foreach ($root in $roots) {
     foreach ($setting in $settings) {
      foreach ($subkey in @($false,$true)) {
       $path=if ($subkey) { "$root\$setting" } else { $root }
       $key=$null
       try {
        $key=$base.OpenSubKey($path,$false)
        if ($null -eq $key) { continue }
        $names=if ($subkey) { @('*','ostrovok.exe',$exe) } else { @($setting) }
        foreach ($name in $names) {
         $value=$key.GetValue($name,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
         if ($null -eq $value) { continue }
         $safe=if ($setting -eq 'AdditionalBrowserArguments') {
          @{present=$true;remoteDebugFlags=@([regex]::Matches([string]$value,'--remote-debugging-(?:port|address)(?:=|\s+)[A-Za-z0-9.:\[\]-]+') | ForEach-Object Value);otherArgumentsRedacted=$true}
         } elseif ($value -is [int] -or $value -is [long] -or [string]$value -match '^\d+$') { [string]$value }
         else { '<present; nonnumeric value redacted>' }
         $records+=@{hive=[string]$hive;view=[string]$view;path=$path;name=$name;setting=$setting;value=$safe}
        }
       } finally { if ($null -ne $key) { $key.Dispose() } }
      }
     }
    }
   } catch { $records+=@{hive=[string]$hive;view=[string]$view;readError=$_.Exception.GetType().FullName} }
   finally { if ($null -ne $base) { $base.Dispose() } }
  }
 }
 @{allowlistedValues=$records;absenceDoesNotProveNoEffectivePolicy=$true;registryWrites=$false}
}
function Write-CompatBrowserDiagnostic($Snapshot,$Targets,[string]$HttpError) {
 $details=[ordered]@{lastHttpError=$HttpError;targets=@($Targets | Select-Object id,type,url,title);browser=$Snapshot;launch=$script:legacyLaunchTrace;policies=(Get-CompatWebViewPolicies)}
 $json=$details | ConvertTo-Json -Depth 8
 Write-Host "CDP diagnostic: $json"
 Set-Content -LiteralPath (Join-Path $lab 'cdp-diagnostic.json') -Value $json -Encoding utf8NoBOM
}
function Invoke-LegacyStorage($Expected,[switch]$ReadOnly,[ValidateSet('None','Check','Observe','Install')][string]$CommandPhase='None') {
 # Actual old WebView writes LevelDB. Never count a parser-only fixture as old-client PASS.
 # Once per startup, expose actual descendant command lines before the HTTP probe.
 # This distinguishes lost environment flags from HTTP/target selection failures.
 if (!(Get-Variable -Name cdpLoggedPid -Scope Script -ErrorAction SilentlyContinue) -or $script:cdpLoggedPid -ne $script:legacyOwnerPid) {
  Write-CompatBrowserDiagnostic (Get-CompatBrowserSnapshot) @() 'Before first CDP request for this startup'
  $script:cdpLoggedPid=$script:legacyOwnerPid
 }
 $deadline=[DateTime]::UtcNow.AddSeconds(30); $target=$null; $targets=@(); $lastHttpError=''
 do {
  try {
   $response=Invoke-RestMethod "http://127.0.0.1:$port/json/list" -TimeoutSec 2 -NoProxy
   $targets=@(foreach ($entry in $response) { $entry })
   $main=@($targets | Where-Object { $_.type -ceq 'page' -and $_.url -ceq 'http://island.localhost/' -and $_.webSocketDebuggerUrl })
   if ($main.Count -gt 1) { throw 'Ambiguous exact main target' }
   $target=if ($main.Count -eq 1) { $main[0] } else { $null }
  } catch { $lastHttpError=$_.Exception.Message; $target=$null }
  if (!$target) { Start-Sleep -Milliseconds 250 }
 } while (!$target -and [DateTime]::UtcNow -lt $deadline)
 if (!$target) {
  $snapshot=Get-CompatBrowserSnapshot
  Write-CompatBrowserDiagnostic $snapshot $targets $lastHttpError
  throw 'BLOCKER: exact main WebView target unavailable; see cdp-diagnostic.json; no dock/profile fallback'
 }
 $json=$Expected | ConvertTo-Json -Compress -Depth 10
 # ui-1.1.0: store 391, picked 462/493, S 515, saveTimer/runTimer 680-692.
 # ui-1.2.0: store 432, picked 503/534, S 556, saveTimer/runTimer 858-870.
 # Neither page has unload/beforeunload persistence. Synchronize caches anyway;
 # read-only verification after a NEW startup proves disk flush and old-UI consumption.
 $write=if ($ReadOnly) { '' } else { 'for(const [k,v] of Object.entries(m))store.set(k,v);picked=[...m.rings];S.mins=m.mins;S.timer={...m.timer};S.sound=m.sound;if("upd" in S)S.upd=m.upd;saveTimer();runTimer();' }
 $expression="(()=>{const m=$json;if(typeof store==='undefined'||typeof S==='undefined'||typeof picked==='undefined')throw Error('Legacy UI not initialized');$write if(JSON.stringify(picked)!==JSON.stringify(m.rings)||S.mins!==m.mins||JSON.stringify(S.timer)!==JSON.stringify(m.timer)||S.sound!==m.sound)throw Error('Legacy UI cache differs from fixture');return Object.fromEntries(Object.keys(m).map(k=>[k,JSON.parse(localStorage.getItem(k))]));})()"
 if ($CommandPhase -ne 'None') {
  # Actual 1.1 handler (ui lines 1117,1129); no dispatchEvent/fake pointer click,
  # no writes to newer/onUpdate/native responses. Only native can supply newer.
  $action=switch ($CommandPhase) {
   'Check' { "if(newer==null)b.onclick();" }
   'Observe' { '' }
   'Install' { "if(newer==null||newer.v!=='2.19.4')throw Error('Expected real native 2.19.4 offer');b.onclick();" }
  }
  $expression="(()=>{if(typeof newer==='undefined')throw Error('Missing 1.1 update state');const b=document.querySelector('#s-update');if(!b||typeof b.onclick!=='function')throw Error('Missing real update handler');$action return {version:newer==null?null:newer.v};})()"
 }
 $socket=[Net.WebSockets.ClientWebSocket]::new(); $cancel=[Threading.CancellationTokenSource]::new(10000)
 try {
  $endpoint=[uri]$target.webSocketDebuggerUrl
  if ($endpoint.Scheme -cne 'ws' -or $endpoint.Host -cne '127.0.0.1' -or $endpoint.Port -ne $port) { throw 'CDP endpoint must remain on reserved loopback port' }
  $socket.ConnectAsync($endpoint,$cancel.Token).GetAwaiter().GetResult()
  $payload=@{id=1;method='Runtime.evaluate';params=@{expression=$expression;returnByValue=$true}} | ConvertTo-Json -Depth 20 -Compress
  $bytes=[Text.Encoding]::UTF8.GetBytes($payload)
  $socket.SendAsync([ArraySegment[byte]]::new($bytes),[Net.WebSockets.WebSocketMessageType]::Text,$true,$cancel.Token).GetAwaiter().GetResult()
  do {
   $buffer=[byte[]]::new(65536); $all=[IO.MemoryStream]::new()
   try {
    do {
     $received=$socket.ReceiveAsync([ArraySegment[byte]]::new($buffer),$cancel.Token).GetAwaiter().GetResult()
     if ($received.MessageType -ne [Net.WebSockets.WebSocketMessageType]::Text) { throw 'Unexpected CDP message' }
     $all.Write($buffer,0,$received.Count)
     if ($all.Length -gt 1MB) { throw 'Oversized CDP result' }
    } while (!$received.EndOfMessage)
    $reply=[Text.Encoding]::UTF8.GetString($all.ToArray()) | ConvertFrom-Json -AsHashtable
   } finally { $all.Dispose() }
  } while (!$reply.ContainsKey('id') -or $reply.id -ne 1)
  if ($reply.ContainsKey('error') -or $reply.result.ContainsKey('exceptionDetails') -or !$reply.result.result.ContainsKey('value')) { throw 'Real localStorage write/read failed' }
  if ($CommandPhase -ne 'None') { return $reply.result.result.value }
  foreach ($key in $Expected.Keys) {
   if (($reply.result.result.value[$key] | ConvertTo-Json -Compress -Depth 10) -cne ($Expected[$key] | ConvertTo-Json -Compress -Depth 10)) { throw "Legacy readback mismatch: $key" }
  }
 } finally { $socket.Dispose(); $cancel.Dispose() }
}
function Assert-Profile {
 $actual=Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable
 foreach ($key in $expected.Keys) {
  if (($actual[$key] | ConvertTo-Json -Compress -Depth 10) -cne ($expected[$key] | ConvertTo-Json -Compress -Depth 10)) { throw "Lost setting $key" }
 }
 if ($actual['island.schema'] -ne 1) { throw 'Missing schema 1' }
 foreach ($name in @('hours.json','clips.json')) { if ((Get-FileHash "$data/$name").Hash -ne $fixtureHashes[$name]) { throw "Changed disabled fixture $name" } }
 if (Test-Path "$data/fall.txt") { throw 'Crash report found' }
}
$listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
$listener.Start(); $port=$listener.LocalEndpoint.Port; $listener.Stop()
# Reference binary from the SAME pinned installer; no compilation/hash ambiguity.
# Reference install is silent (no app start), uninstalled before the old client is installed.
$reference=Join-Path $lab 'reference-app'
$profile=$env:LOCALAPPDATA
$env:LOCALAPPDATA=Join-Path $lab 'reference-profile'
New-Item -ItemType Directory $env:LOCALAPPDATA | Out-Null
try {
 Invoke-Installer $Setup $false $reference
 $referenceExe=Join-Path $reference 'ostrovok.exe'
 if ((Get-Item $referenceExe).VersionInfo.ProductVersion -ne $Version) { throw 'Reference version mismatch' }
 $exeHash=(Get-FileHash $referenceExe).Hash
 Copy-Item $referenceExe (Join-Path $lab 'reference.exe')
 $uninstall=Start-Process (Join-Path $reference 'unins000.exe') -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART' -PassThru -WindowStyle Hidden
 if (!$uninstall.WaitForExit(120000) -or $uninstall.ExitCode -ne 0 -or (Test-Path $referenceExe)) { throw 'Reference uninstall failed' }
} finally { $env:LOCALAPPDATA=$profile }
Invoke-Installer $old $false
$oldMetadata=(Get-Item $exe).VersionInfo.ProductVersion
if (![string]::IsNullOrWhiteSpace($oldMetadata) -and $oldMetadata -ne $OldVersion) { throw 'Old installed metadata version mismatch' }
# Early EXEs may lack version resources; identity is anchored by the pinned setup SHA256.
Write-Output "Old installer SHA256 verified: $OldVersion; optional EXE metadata: '$oldMetadata'"
$rule="Ostrovok compat $([guid]::NewGuid())"
New-NetFirewallRule -DisplayName $rule -Direction Outbound -Program $exe -Action Block | Out-Null
Assert-AutostartDisabled
# Real startup and orderly exit BEFORE all backup/fixture writes.
$before=Start-Island; Stop-Island $before
Copy-Item -LiteralPath $data -Destination "$lab/before-fixtures" -Recurse
$expected=@{lang='en';shift=27;hours=$false;clip=$false;shot=$false;upd=[bool]$ExerciseAutomatic;'part.cells'=$false;'part.notes'=$false;'part.shelf'=$false;'part.files'=$false;'part.tasks'=$false;'migration.canary'="synthetic-$OldVersion-to-$Version"}
# Real shared 1.1/1.2 UI keys and shapes, not invented native-only preferences.
# Paused timer: stable, non-expiring and silent; old runTimer uses paused ?? end-Date.now().
$expected.rings=@('cpu','ram')
$expected.mins=7
$expected.sound=$false
$expected.timer=[ordered]@{end=1700000300000L;paused=225000;total=300000}
if ($legacy) {
 if (Test-Path "$data/island.json") { throw 'Unexpected native settings in fresh legacy profile' }
 $before=Start-Island; Invoke-LegacyStorage $expected; Stop-Island $before
 $leveldb="$data/EBWebView/Default/Local Storage/leveldb"
 if (!(Test-Path $leveldb) -or !@(Get-ChildItem $leveldb -File | Where-Object Extension -in '.log','.ldb','.sst').Count) { throw 'BLOCKER: real legacy LevelDB not persisted at expected profile path' }
} else { $expected | ConvertTo-Json -Depth 10 | Set-Content "$data/island.json" -Encoding utf8NoBOM }
@{day=20000;hours=@(1..24);apps=@(@{path='C:\synthetic.exe';name='Synthetic';days=@(,@(20000,321))})} | ConvertTo-Json -Depth 10 | Set-Content "$data/hours.json" -Encoding utf8NoBOM
Add-Type -AssemblyName System.Security
$plain=[Text.Encoding]::UTF8.GetBytes('tSynthetic pinned text')
$sealed=[Security.Cryptography.ProtectedData]::Protect($plain,$null,[Security.Cryptography.DataProtectionScope]::CurrentUser)
@{pins=@(,@(1700000000000,[Convert]::ToBase64String($sealed)))} | ConvertTo-Json -Depth 10 | Set-Content "$data/clips.json" -Encoding utf8NoBOM
$statistics=Get-Content "$data/hours.json" -Raw | ConvertFrom-Json
$clipboard=Get-Content "$data/clips.json" -Raw | ConvertFrom-Json
if ($statistics.apps[0].days[0].Count -ne 2 -or $statistics.apps[0].days[0][1] -ne 321 -or $clipboard.pins[0].Count -ne 2) { throw 'Invalid synthetic fixture shape' }
$roundtrip=[Security.Cryptography.ProtectedData]::Unprotect([Convert]::FromBase64String($clipboard.pins[0][1]),$null,[Security.Cryptography.DataProtectionScope]::CurrentUser)
if ([Text.Encoding]::UTF8.GetString($roundtrip) -cne 'tSynthetic pinned text') { throw 'Invalid DPAPI fixture roundtrip' }
$fixtureHashes=@{}; foreach ($name in @('hours.json','clips.json')) { $fixtureHashes[$name]=(Get-FileHash "$data/$name").Hash }
Copy-Item -LiteralPath $data -Destination "$lab/fixtures" -Recurse
$before=Start-Island
if ($legacy) { Invoke-LegacyStorage $expected -ReadOnly }
if ($ExerciseCommand) {
 Remove-NetFirewallRule -DisplayName $rule
 $deadline=[DateTime]::UtcNow.AddSeconds(300)
 Write-Host 'COMMAND-ASSISTED 1.1 update via real handler; not physical click or autonomous update'
 $offer=Invoke-LegacyStorage $expected -CommandPhase Check
 while ($offer.version -ne $Version -and [DateTime]::UtcNow -lt $deadline) {
  if ($null -ne $offer.version) { throw "Unexpected native update offer: $($offer.version)" }
  if ($before.Process.HasExited) { throw 'Old process exited before real native offer' }
  Start-Sleep -Seconds 1
  $offer=Invoke-LegacyStorage $expected -CommandPhase Observe
 }
 if ($offer.version -ne $Version) { throw 'BLOCKER: native 1.1 check did not offer 2.19.4; no synthetic offer/fallback' }
 $null=Invoke-LegacyStorage $expected -CommandPhase Install
 do {
  try { $installed=(Get-Item $exe).VersionInfo.ProductVersion } catch { $installed=$null }
  if ($before.Process.HasExited -and $installed -eq $Version) { break }
  Start-Sleep -Milliseconds 500
 } while ([DateTime]::UtcNow -lt $deadline)
 if (!$before.Process.HasExited -or $installed -ne $Version) { throw 'BLOCKER: command-assisted update did not reach 2.19.4 within 300s; no installer fallback' }
 Assert-ObservedExit $before.Process 'command-assisted-update'
} elseif ($ExerciseAutomatic) {
 Remove-NetFirewallRule -DisplayName $rule
 # 1.2 requires 180s idle plus a 20s poll; leave bounded runner scheduling margin.
 $deadline=[DateTime]::UtcNow.AddSeconds(300)
 do {
  try { $installed=(Get-Item $exe).VersionInfo.ProductVersion } catch { $installed=$null }
  if ($before.Process.HasExited -and $installed -eq $Version) { break }
  Start-Sleep -Milliseconds 500
 } while ([DateTime]::UtcNow -lt $deadline)
 if (!$before.Process.HasExited -or $installed -ne $Version) { throw 'BLOCKER: autonomous update did not reach 2.19.4 within 300s; no command fallback' }
 Assert-ObservedExit $before.Process 'automatic-update'
} else {
 Invoke-Installer $Setup $true
 Assert-ObservedExit $before.Process 'installer-update'
}
if ((Get-Item $exe).VersionInfo.ProductVersion -ne $Version -or (Get-FileHash $exe).Hash -ne $exeHash) { throw 'Updated version or trusted binary hash mismatch' }
$after=Wait-Island
if ($after.Process.Id -eq $before.Process.Id) { throw 'Old process still owns window' }
$deadline=[DateTime]::UtcNow.AddSeconds(30)
do {
 $schema=$null
 if (Test-Path "$data/island.json") { $schema=(Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable)['island.schema'] }
 if ($schema -eq 1) { break }
 if ($after.Process.HasExited) { throw 'New process exited before migration' }
 Start-Sleep -Milliseconds 200
} while ([DateTime]::UtcNow -lt $deadline)
if ($schema -ne 1) { throw 'Schema migration timeout' }
Stop-Island $after; Assert-Profile; Assert-AutostartDisabled
$restarted=Start-Island; Stop-Island $restarted; Assert-Profile; Assert-AutostartDisabled
Write-Output "PASS installed $OldVersion -> $Version; automatic=$ExerciseAutomatic; commandAssisted=$ExerciseCommand; real settings, fixtures, schema, autostart, restart. Evidence: $lab"
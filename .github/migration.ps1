# Run only on an ephemeral GitHub-hosted Windows runner. Never run on a user's PC.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Version, [ValidateSet('2.0.0','2.19.2')][string]$FromVersion)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Migration requires an ephemeral GitHub-hosted Windows runner'
}
$baseline = switch ($Version) {
    '2.19.3' { @{ Version='2.19.2'; Sha='058139BDCC0EEF5E751D596E1BB5EF0E809A128DDF44A6E66917B1993C2577EB' } }
    '2.19.4' { @{ Version='2.19.3'; Sha='5AC2A999B773C4A4660A7CBF3D66DD4CF515C37A9830F13A10A23619BD654B95' } }
    '2.19.5' { @{ Version='2.19.4'; Sha='4C0ECF13B622BF7F353E3B47166E550342C0B368AE6981139E2F27146908C2FC' } }
    '2.19.6' { @{ Version='2.19.5'; Sha='C9393F69D65DD676CD3B9A6BB3ECB52261BD4F27617B54BFAB50D7561D3AD0D2' } }
    '2.19.7' { @{ Version='2.19.6'; Sha='BEEF6DB8A958CFBF758CBCA56932B2184B1DD6907EFF613A6A083B44D990CE6E' } }
    '2.19.8' { @{ Version='2.19.7'; Sha='E3340000A9589E9E3EBDD87988C74E54325FB25CB8C8920722815579CA610890' } }
    '2.19.9' { @{ Version='2.19.8'; Sha='C6B9F73E5344516A81BCC3DD340954B4C26D149C288A7FA7E110E4E817FBDF19' } }
    '2.19.10' { @{ Version='2.19.9'; Sha='B084F8EBCE69B3EB1DA3C77004E3D2287665DFFDC2881392CD64690F3C7763F3' } }
    '2.19.11' { @{ Version='2.19.10'; Sha='C55697F413F49AE4193D6C687D43ACB9B50675A66BBB34B0556A5AD9F75B785D' } }
    '2.19.12' { @{ Version='2.19.11'; Sha='F6A219C19B9483D04CFA688CF8ADA7A66F4782FC4E743DDEE2CD81A863906DE1' } }
    '2.19.13' { @{ Version='2.19.12'; Sha='F701B49EDEA68BCE45570E99B6A2C7BEB15CAA3BC5D22E273025EA43342A9082' } }
    '2.19.14' { @{ Version='2.19.13'; Sha='F851D63212EBC9995FA5A712741C5EE1CFADB92C7DAC8EF8CCED0F014F98EFC9' } }
    '2.19.15' { @{ Version='2.19.14'; Sha='2B351EBA87EA4053AD6B13A9FA879D4394DB642329E93857DBFE391950F6FE04' } }
    '2.19.16' { @{ Version='2.19.14'; Sha='2B351EBA87EA4053AD6B13A9FA879D4394DB642329E93857DBFE391950F6FE04' } }
    default { throw 'Review this migration scenario before using another version' }
}
# Additional exact historical installers for the combined release; each test
# uses a fresh directory, a synthetic profile and the ephemeral runner guard.
if ($FromVersion) {
    if ($Version -ne '2.19.16') { throw 'Extra migration baseline reviewed only for 2.19.16' }
    $baseline = switch ($FromVersion) {
        '2.0.0' { @{ Version='2.0.0'; Sha='BB07977D8694B5F165ACC1E325C06F4BA0CD560254EDE9DAC3FDC1F795354764' } }
        '2.19.2' { @{ Version='2.19.2'; Sha='058139BDCC0EEF5E751D596E1BB5EF0E809A128DDF44A6E66917B1993C2577EB' } }
    }
}
$previous = $baseline.Version
$lab = Join-Path $env:RUNNER_TEMP "migration-$Version"
if ($FromVersion) { $lab = Join-Path $env:RUNNER_TEMP "migration-$Version-from-$previous" }
if (Test-Path $lab) { throw 'Migration folder must be fresh' }
New-Item -ItemType Directory $lab | Out-Null
$Setup = (Resolve-Path $Setup).Path
$old = Join-Path $lab "ostrovok-setup-$previous.exe"
Invoke-WebRequest "https://github.com/Krekish-hub/ostrovok/releases/download/v$previous/ostrovok-setup-$previous.exe" -OutFile $old
if ((Get-FileHash $old).Hash -ne $baseline.Sha) { throw "Unexpected $previous installer" }
$dir = Join-Path $lab 'app'
$exe = Join-Path $dir 'ostrovok.exe'
$env:LOCALAPPDATA = Join-Path $lab 'profile'
$data = Join-Path $env:LOCALAPPDATA 'Ostrovok'
New-Item -ItemType Directory $data | Out-Null
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class MigrationWindow {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
}
'@
function Invoke-Installer([string]$File, [bool]$Update) {
    $args = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$dir`"", "/LOG=`"$lab\setup-$Update.log`"")
    if ($Update) { $args += '/UPDATE' } else { $args += '/MERGETASKS="!autostart,!desktop"' }
    $process = Start-Process $File -ArgumentList $args -PassThru -WindowStyle Hidden
    if (!$process.WaitForExit(120000)) { throw 'Installer timed out' }
    if ($process.ExitCode -ne 0) { throw "Installer exit $($process.ExitCode)" }
}
function Wait-Island([int]$ExpectedPid = 0) {
    $deadline = [DateTime]::UtcNow.AddSeconds(45)
    do {
        $window = [MigrationWindow]::FindWindowW('Window Class', 'Островок')
        [uint32]$owner = 0
        if ($window -ne [IntPtr]::Zero) {
            [void][MigrationWindow]::GetWindowThreadProcessId($window, [ref]$owner)
            $process = Get-Process -Id $owner -ErrorAction Stop
            $null = $process.Handle
            if ($process.Path -ne $exe) { throw 'Unexpected island executable' }
            if (!$ExpectedPid -or $owner -eq $ExpectedPid) {
                Start-Sleep -Seconds 3
                if ($process.HasExited) { throw 'Island exited during startup' }
                return @{ Process = $process; Window = $window }
            }
        }
        Start-Sleep -Milliseconds 200
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'Island window did not appear'
}
function Stop-Island($Island) {
    if (![MigrationWindow]::PostMessageW($Island.Window, 16, [IntPtr]::Zero, [IntPtr]::Zero)) { throw 'WM_CLOSE failed' }
    if (!$Island.Process.WaitForExit(30000)) { throw 'Island did not shut down gracefully' }
    if ($Island.Process.ExitCode -ne 0) { throw "Island exit $($Island.Process.ExitCode)" }
}
function Assert-Profile([bool]$Migrated) {
    $actual = Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable
    foreach ($key in $expected.Keys) {
        if (($actual[$key] | ConvertTo-Json -Compress -Depth 10) -cne ($expected[$key] | ConvertTo-Json -Compress -Depth 10)) { throw "Lost setting $key" }
    }
    if ($Migrated -and $actual['island.schema'] -ne 1) { throw 'Settings schema was not migrated' }
    if ((Get-FileHash "$data/hours.json").Hash -ne $hoursHash) { throw 'Disabled statistics changed' }
    if ((Get-FileHash "$data/clips.json").Hash -ne $clipsHash) { throw 'Disabled clipboard changed' }
    if ($Version -in @('2.19.11','2.19.14','2.19.15','2.19.16') -and (Get-FileHash "$data/jot.json").Hash -ne $jotHash) { throw 'Disabled notes/reminders changed' }
    if (Test-Path "$data/fall.txt") { throw 'Application reported a crash' }
}
Invoke-Installer $old $false
if ((Get-Item $exe).VersionInfo.ProductVersion -ne $previous) { throw 'Old version not installed' }
# Block all network traffic from either app version, including automatic updates.
New-NetFirewallRule -DisplayName 'Ostrovok migration offline' -Direction Outbound -Program $exe -Action Block | Out-Null
$expected = @{
    lang='en'; shift=27.0; hours=$false; clip=$false; shot=$false
    'part.cells'=$false; 'part.notes'=$false; 'part.shelf'=$false; 'part.files'=$false; 'part.tasks'=$false
    'migration.canary'='synthetic-profile-2.19.2'
}
if ($Version -eq '2.19.10') {
    $expected['wid'] = $false
    $expected['wid.list'] = @(0..2 | ForEach-Object {
        [ordered]@{face=$_;id=$_+1;kind='clock';screen='Synthetic';size=$_;x=150;y=150}
    })
}
if ($Version -eq '2.19.11') {
    $expected['wid']=$false; $expected['jot']=$false
    $expected['wid.list']=@(0..5 | ForEach-Object {
        [ordered]@{face=$_;id=$_+1;kind='clock';screen='Synthetic';size=$_%3;x=150;y=150}
    }) + @([ordered]@{face=0;id=7;kind='note';screen='Synthetic';size=0;x=150;y=150})
}
if ($Version -eq '2.19.12') {
    $expected['wid']=$false
    $expected['wid.list']=@(0..1 | ForEach-Object {
        [ordered]@{face=$_;id=$_+1;kind='pc';screen='Synthetic';size=$_;x=150;y=150}
    })
}
if ($Version -in @('2.19.14','2.19.15','2.19.16') -and !$FromVersion) {
    $expected['wid']=$false; $expected['jot']=$false
    $expected['wid.list']=@(0..5 | ForEach-Object {
        [ordered]@{face=$_;id=$_+1;kind='clock';screen='Synthetic';size=$_%3;x=150;y=150}
    }) + @(0..1 | ForEach-Object {
        [ordered]@{face=$_;id=$_+7;kind='note';screen='Synthetic';size=$_;x=150;y=150}
    }) + @(0..2 | ForEach-Object {
        [ordered]@{face=$_;id=$_+9;kind='pc';screen='Synthetic';size=$_;x=150;y=150}
    }) + @([ordered]@{face=0;id=12;kind='sky';screen='Synthetic';size=1;x=150;y=150})
}
if ($Version -in @('2.19.15','2.19.16') -and !$FromVersion) {
    $expected['pet.id']='fox'; $expected['pet.wear']='hat'
    $expected['wid.list']+=@([ordered]@{face=1;id=13;kind='sky';screen='Synthetic';size=2;x=150;y=150})
}
if ($FromVersion) {
    $expected['wid']=$false; $expected['jot']=$false
}
$expected | ConvertTo-Json -Depth 10 | Set-Content "$data/island.json" -Encoding utf8NoBOM
@{day=20000; hours=@(1..24); apps=@(@{path='C:\synthetic.exe'; name='Synthetic'; days=@(,@(20000,321))})} | ConvertTo-Json -Depth 10 | Set-Content "$data/hours.json" -Encoding utf8NoBOM
Add-Type -AssemblyName System.Security
$bytes = [Text.Encoding]::UTF8.GetBytes('tSynthetic pinned text')
$sealed = [Security.Cryptography.ProtectedData]::Protect($bytes, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
@{pins=@(,@(1700000000000,[Convert]::ToBase64String($sealed)))} | ConvertTo-Json -Depth 10 | Set-Content "$data/clips.json" -Encoding utf8NoBOM
$statistics = Get-Content "$data/hours.json" -Raw | ConvertFrom-Json
if ($statistics.apps[0].days[0].Count -ne 2 -or $statistics.apps[0].days[0][1] -ne 321) { throw 'Invalid statistics fixture' }
$clipboard = Get-Content "$data/clips.json" -Raw | ConvertFrom-Json
if ($clipboard.pins[0].Count -ne 2) { throw 'Invalid clipboard fixture' }
$roundtrip = [Security.Cryptography.ProtectedData]::Unprotect([Convert]::FromBase64String($clipboard.pins[0][1]), $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
if ([Text.Encoding]::UTF8.GetString($roundtrip) -cne 'tSynthetic pinned text') { throw 'Invalid DPAPI fixture' }
if ($Version -in @('2.19.11','2.19.14','2.19.15','2.19.16')) {
    @{notes=@(@{text='Synthetic timed reminder';at=1893456000},@{text='Synthetic done note';done=$true})} | ConvertTo-Json -Depth 10 | Set-Content "$data/jot.json" -Encoding utf8NoBOM
    $jotHash=(Get-FileHash "$data/jot.json").Hash
}
$hoursHash = (Get-FileHash "$data/hours.json").Hash
$clipsHash = (Get-FileHash "$data/clips.json").Hash
$started = Start-Process $exe -PassThru -WindowStyle Hidden
$before = Wait-Island $started.Id
Stop-Island $before
Assert-Profile $false
if ($Version -in @('2.19.15','2.19.16')) {
    $legacy = Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable
    foreach ($key in @('meet','meet.epoch','rest.width','open.size')) {
        if ($legacy.Contains($key)) { throw "Unexpected legacy setting $key" }
    }
}
Write-Output "PASS $previous launched and preserved the synthetic profile"
# Exercise update of a running app, graceful installer shutdown, restart and disabled autostart.
$started = Start-Process $exe -PassThru -WindowStyle Hidden
$before = Wait-Island $started.Id
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if (Get-ItemProperty $runKey -Name Ostrovok -ErrorAction SilentlyContinue) { throw 'Autostart must start disabled' }
Invoke-Installer $Setup $true
if (!$before.Process.WaitForExit(30000)) { throw 'Update did not close old process' }
if ($before.Process.ExitCode -ne 0) { throw 'Old process did not exit cleanly' }
if ((Get-Item $exe).VersionInfo.ProductVersion -ne $Version) { throw 'New version not installed' }
if ((Get-FileHash $exe).Hash -ne (Get-FileHash 'target/release/ostrovok.exe').Hash) { throw 'Installed binary differs from build' }
$after = Wait-Island
if ($after.Process.Id -eq $before.Process.Id) { throw 'Old process still owns window' }
$deadline = [DateTime]::UtcNow.AddSeconds(30)
while ((Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable)['island.schema'] -ne 1) {
    if ($after.Process.HasExited -or [DateTime]::UtcNow -gt $deadline) { throw 'Migration did not complete during startup' }
    Start-Sleep -Milliseconds 200
}
Stop-Island $after
Assert-Profile $true
if (Get-ItemProperty $runKey -Name Ostrovok -ErrorAction SilentlyContinue) { throw 'Update enabled autostart' }
Write-Output "PASS running $previous updated to $Version and preserved profile and disabled autostart"
if ($Version -in @('2.19.15','2.19.16')) {
    $profile = Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable
    if ($profile.Contains('rest.width') -or $profile.Contains('open.size')) { throw 'New sizes must default to Auto without changing legacy settings' }
    if ($profile['meet.epoch'] -cne $Version -or $profile['meet']['epoch'] -cne $Version) { throw 'Updated introduction not pending after launch and shutdown' }
    Write-Output 'PASS legacy pet and widget settings, adaptive width and pending introduction survived running update'
    # Persist the same profile edit as explicit acknowledgement: remove only the pending meet.
    $profile.Remove('meet')
    $expected['meet.epoch']=$Version
    $expected['pet.id']='capybara'; $expected['pet.wear']='glasses'; $expected['rest.width']=2
    if ($Version -eq '2.19.16') { $expected['open.size']=2; $profile['open.size']=2 }
    foreach ($key in @('pet.id','pet.wear','rest.width')) { $profile[$key]=$expected[$key] }
    $profile | ConvertTo-Json -Depth 10 | Set-Content "$data/island.json" -Encoding utf8NoBOM
}
# Preserve all old clock faces first, then persist each new world face on restart.
if ($Version -eq '2.19.10') {
    $expected['wid.list'] += @(3..5 | ForEach-Object {
        [ordered]@{face=$_;id=$_+1;kind='clock';screen='Synthetic';size=$_-3;x=150;y=150}
    })
    $profile = Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable
    $profile['wid.list'] = $expected['wid.list']
    $profile | ConvertTo-Json -Depth 10 | Set-Content "$data/island.json" -Encoding utf8NoBOM
}
if ($Version -eq '2.19.11') {
    $expected['wid.list']+=@([ordered]@{face=1;id=8;kind='note';screen='Synthetic';size=2;x=150;y=150})
    $profile=Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable
    $profile['wid.list']=$expected['wid.list']
    $profile | ConvertTo-Json -Depth 10 | Set-Content "$data/island.json" -Encoding utf8NoBOM
}
if ($Version -eq '2.19.12') {
    $expected['wid.list']+=@([ordered]@{face=2;id=3;kind='pc';screen='Synthetic';size=2;x=150;y=150})
    $profile=Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable
    $profile['wid.list']=$expected['wid.list']
    $profile | ConvertTo-Json -Depth 10 | Set-Content "$data/island.json" -Encoding utf8NoBOM
}
if ($Version -eq '2.19.14') {
    $expected['wid.list']+=@([ordered]@{face=1;id=13;kind='sky';screen='Synthetic';size=2;x=150;y=150})
    $profile=Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable
    $profile['wid.list']=$expected['wid.list']
    $profile | ConvertTo-Json -Depth 10 | Set-Content "$data/island.json" -Encoding utf8NoBOM
}
$started = Start-Process $exe -PassThru -WindowStyle Hidden
Stop-Island (Wait-Island $started.Id)
Assert-Profile $true
Write-Output "PASS $Version restarted and preserved profile"
if ($Version -in @('2.19.15','2.19.16')) {
    $profile = Get-Content "$data/island.json" -Raw | ConvertFrom-Json -AsHashtable
    if ($profile.Contains('meet')) { throw 'Acknowledged introduction reopened after restart' }
    Write-Output 'PASS persisted introduction acknowledgement, capybara, glasses, size settings and existing data survived restart'
}
if ($Version -eq '2.19.11') { Write-Output 'PASS all clock faces, legacy note face and next-reminder face survived restart; notes data unchanged' }
if ($Version -eq '2.19.10') { Write-Output 'PASS legacy clock faces 0-2 and world clock faces 3-5 survived restart' }
if ($Version -eq '2.19.12') { Write-Output 'PASS legacy Computer faces 0-1 and new network face 2 survived restart' }
if ($Version -eq '2.19.14') { Write-Output 'PASS legacy Clock/Notes/Computer/Weather faces and new dated Weather face survived restart; disabled notes data unchanged' }
$uninstall = Start-Process "$dir/unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -PassThru -WindowStyle Hidden
if (!$uninstall.WaitForExit(120000) -or $uninstall.ExitCode -ne 0) { throw 'Uninstall failed' }
if (Test-Path $exe) { throw 'Executable remains after uninstall' }
Assert-Profile $true
Write-Output 'PASS uninstall retained synthetic user data'

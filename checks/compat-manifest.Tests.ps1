#requires -Version 7.2
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../installer/compat-manifest.ps1"
$dir = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString('N'))
New-Item $dir -ItemType Directory | Out-Null
$sourceFile = Join-Path $dir 'update-v1.json'
$setup = Join-Path $dir 'setup.bin'
$dest = Join-Path $dir 'update.json'
$signer = [Security.Cryptography.ECDsaCng]::new(256)
$other = [Security.Cryptography.ECDsaCng]::new(256)
function PublicPin($ec) {
    $q = $ec.ExportParameters($false).Q
    [Convert]::ToHexString([byte[]]($q.X + $q.Y))
}
try {
    [IO.File]::WriteAllText($setup, 'fixture')
    $pin = PublicPin $signer
    $wrong = PublicPin $other
    $params = @{ManifestPath=$sourceFile; InstallerPath=$setup; Version='1.2.3'; Keys=@($wrong,$pin); OutputPath=$dest}
    $hash = (Get-FileHash $setup).Hash.ToLowerInvariant()
    $notes = 'Обновление — тест'
    $msg = [Text.Encoding]::UTF8.GetBytes("ostrovok`n1.2.3`n$hash`n$notes")
    $sig = [Convert]::ToHexString($signer.SignData($msg, [Security.Cryptography.HashAlgorithmName]::SHA256))
    $json = "{`"version`":`"1.2.3`",`"sha256`":`"$hash`",`"notes`":`"$notes`",`"sign`":`"$sig`"}`r`n"
    function Reject($name, $text, $keys = @($pin)) {
        $case = $params.Clone()
        $case.Keys = $keys
        [IO.File]::WriteAllText($sourceFile, $text)
        $before = if (Test-Path $dest) { (Get-FileHash $dest).Hash }
        $rejected = $false
        try { New-SignedCompatibilityManifest @case } catch { $rejected = $true }
        $after = if (Test-Path $dest) { (Get-FileHash $dest).Hash }
        if (!$rejected -or $before -ne $after) { throw "Failed: $name" }
        "PASS $name"
    }
    Reject unsigned ($json.Replace(",`"sign`":`"$sig`"", ''))
    Reject empty ($json.Replace($sig,''))
    Reject malformed '{'
    Reject duplicate ($json.Replace('{','{"version":"1.2.3",'))
    Reject fieldCase ($json.Replace('version','Version'))
    Reject hiddenCharacter ($json.Replace('1.2.3','1.2.3\u0000'))
    Reject wrongVersion ($json.Replace('1.2.3','1.2.4'))
    Reject wrongHash ($json.Replace($hash,('0'*64)))
    Reject tampered ($json.Replace($notes,'unsafe'))
    Reject badSignature ($json.Replace($sig,('0'*128)))
    Reject wrongKey $json @($wrong)
    Reject emptyKeys $json @()
    Reject badKey $json @('123')
    [IO.File]::WriteAllText($sourceFile, $json)
    New-SignedCompatibilityManifest @params
    if ((Get-FileHash $dest).Hash -ne (Get-FileHash $sourceFile).Hash) { throw 'Copy differs' }
    'PASS exact copy with key rotation'
    Reject preserveOutput ($json.Replace($notes,'unsafe'))
    Reject noOverwrite $json
} finally {
    $signer.Dispose()
    $other.Dispose()
    foreach ($file in $sourceFile,$setup,$dest) { [IO.File]::Delete($file) }
    [IO.Directory]::Delete($dir)
}

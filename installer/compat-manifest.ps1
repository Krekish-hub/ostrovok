#requires -Version 7.2
# Проверяет подписанный update-v1.json и создаёт точную копию для старых клиентов.
function New-SignedCompatibilityManifest {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$ManifestPath,
        [Parameter(Mandatory)][string]$InstallerPath,
        [Parameter(Mandatory)][string]$Version,
        [Parameter(Mandatory)][string[]]$Keys,
        [Parameter(Mandatory)][string]$OutputPath
    )
    $ErrorActionPreference = 'Stop'
    $paths = $ExecutionContext.SessionState.Path
    $source = $paths.GetUnresolvedProviderPathFromPSPath($ManifestPath)
    $output = $paths.GetUnresolvedProviderPathFromPSPath($OutputPath)
    $bytes = [IO.File]::ReadAllBytes($source)
    $utf8 = [Text.UTF8Encoding]::new($false, $true)
    $doc = [System.Text.Json.JsonDocument]::Parse($utf8.GetString($bytes))
    try {
        $fields = [hashtable]::new([StringComparer]::Ordinal)
        $names = [string[]]@('version','sha256','notes','sign')
        foreach ($p in $doc.RootElement.EnumerateObject()) {
            if ([Array]::IndexOf($names, $p.Name) -lt 0 -or $fields.ContainsKey($p.Name)) {
                throw 'Unexpected or duplicate manifest field'
            }
            $fields[$p.Name] = $p.Value.GetString()
        }
    } finally { $doc.Dispose() }

    if ($Version -cnotmatch '\A(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}\z' -or !$Version.Equals($fields.version)) {
        throw 'Unexpected version'
    }
    foreach ($part in $Version.Split('.')) { [void][uint32]::Parse($part) }
    if ([string]::IsNullOrWhiteSpace($fields.notes) -or $fields.sign -cnotmatch '\A[0-9a-fA-F]{128}\z') {
        throw 'Missing notes or invalid signature format'
    }
    $sum = (Get-FileHash -LiteralPath $InstallerPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($fields.sha256 -cnotmatch '\A[0-9a-fA-F]{64}\z' -or $fields.sha256 -ne $sum) { throw 'Installer hash mismatch' }
    $message = $utf8.GetBytes("ostrovok`n$Version`n$sum`n$($fields.notes)")
    $signature = [Convert]::FromHexString($fields.sign)
    $verified = $false
    foreach ($pin in $Keys) {
        if ($pin -cnotmatch '\A[0-9a-fA-F]{128}\z') { throw 'Invalid public key format' }
        # BCRYPT_ECDSA_PUBLIC_P256_MAGIC (ECS1), cbKey = 32, X || Y
        $blob = [Convert]::FromHexString("4543533120000000$pin")
        $public = [Security.Cryptography.CngKey]::Import($blob, [Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)
        try {
            $verifier = [Security.Cryptography.ECDsaCng]::new($public)
            try {
                if ($verifier.VerifyData($message, $signature, [Security.Cryptography.HashAlgorithmName]::SHA256)) {
                    $verified = $true
                }
            } finally { $verifier.Dispose() }
        } finally { $public.Dispose() }
    }
    if (!$verified) { throw 'Untrusted signature' }

    $temp = [IO.Path]::Combine([IO.Path]::GetDirectoryName($output), [IO.Path]::GetRandomFileName())
    $stream = [IO.File]::Open($temp, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try {
        try { $stream.Write($bytes, 0, $bytes.Length) } finally { $stream.Dispose() }
        [IO.File]::Move($temp, $output)
    } catch { [IO.File]::Delete($temp); throw }
}

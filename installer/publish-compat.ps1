#requires -Version 7.2
# Добавляет старым клиентам точную копию уже подписанного манифеста. Без Apply только проверяет.
param(
    [Parameter(Mandatory)][ValidatePattern('^v[0-9]+\.[0-9]+\.[0-9]+$')][string]$Tag,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [switch]$Apply
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = $OutputEncoding = [Text.UTF8Encoding]::new($false)
. "$PSScriptRoot/compat-manifest.ps1"
$repo = 'Krekish-hub/ostrovok'
$version = $Tag.Substring(1)
function Read-Api([string]$Path) {
    $raw = gh api "repos/$repo/$Path"
    if ($LASTEXITCODE) { throw "GitHub API failed ($Path)" }
    ($raw -join "`n") | ConvertFrom-Json -AsHashtable
}
function Assert-Tag {
    if ((Read-Api "commits/$Tag").sha -cne $Commit) { throw 'Tag changed or wrong commit' }
}
Assert-Tag
$release = Read-Api "releases/tags/$Tag"
if ($release.tag_name -cne $Tag) { throw 'Wrong release tag' }
$installerName = "ostrovok-setup-$version.exe"
$installerAsset = @($release.assets | Where-Object name -CEQ $installerName)
$modernAsset = @($release.assets | Where-Object name -CEQ 'update-v1.json')
$legacyAsset = @($release.assets | Where-Object name -CEQ 'update.json')
if ($installerAsset.Count -ne 1 -or $modernAsset.Count -ne 1 -or $legacyAsset.Count -gt 1) { throw 'Unexpected release assets' }
$source = Read-Api "contents/src/update.rs?ref=$Commit"
if ($source.encoding -ne 'base64') { throw 'Unexpected source encoding' }
$code = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($source.content))
$pins = [regex]::Match($code, '(?m)^const KEYS: &\[&str\] = &\[("[0-9a-fA-F]{128}"(?:,\s*"[0-9a-fA-F]{128}")*)\];\r?$')
if (!$pins.Success) { throw 'Missing trusted publisher key' }
$keys = @([regex]::Matches($pins.Groups[1].Value, '[0-9a-fA-F]{128}') | ForEach-Object Value)
$dir = Join-Path ([IO.Path]::GetTempPath()) ('ostrovok-compat-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory "$dir/staged" | Out-Null
gh release download $Tag --repo $repo --dir $dir --pattern $installerName --pattern update-v1.json
if ($LASTEXITCODE) { throw 'Release download failed' }
$installer = Join-Path $dir $installerName
$page = Join-Path $dir 'update-v1.json'
$alias = Join-Path "$dir/staged" 'update.json'
gh attestation verify $installer --repo $repo --signer-workflow "$repo/.github/workflows/release.yml" --source-ref "refs/tags/$Tag" --source-digest $Commit
if ($LASTEXITCODE) { throw 'Installer provenance not verified' }
New-SignedCompatibilityManifest -ManifestPath $page -InstallerPath $installer -Version $version -Keys $keys -OutputPath $alias
$expected = (Get-FileHash $alias).Hash
$needs = $legacyAsset.Count -eq 0
if (!$needs) {
    gh release download $Tag --repo $repo --dir $dir --pattern update.json
    if ($LASTEXITCODE -or (Get-FileHash (Join-Path $dir 'update.json')).Hash -cne $expected) { throw 'Existing compatibility manifest differs. Refusing overwrite.' }
}
if ($Apply -and $needs) {
    Assert-Tag
    $current = Read-Api "releases/$($release.id)"
    foreach ($asset in @($installerAsset[0], $modernAsset[0])) {
        $now = @($current.assets | Where-Object name -CEQ $asset.name)
        if ($now.Count -ne 1 -or $now[0].id -ne $asset.id) { throw 'Release asset changed during validation' }
    }
    if (@($current.assets | Where-Object name -CEQ 'update.json').Count) { throw 'Compatibility asset appeared concurrently' }
    # Не перезаписываем существующие файлы выпуска.
    gh release upload $Tag $alias --repo $repo
    if ($LASTEXITCODE) { throw 'Compatibility manifest upload failed' }
    New-Item -ItemType Directory "$dir/verify" | Out-Null
    gh release download $Tag --repo $repo --dir "$dir/verify" --pattern update.json --pattern update-v1.json
    if ($LASTEXITCODE) { throw 'Compatibility download verification failed' }
    foreach ($name in @('update.json','update-v1.json')) {
        if ((Get-FileHash (Join-Path "$dir/verify" $name)).Hash -cne $expected) { throw 'Published manifests are not identical' }
    }
}
[pscustomobject]@{Tag=$Tag; NeedsCompatibility=$needs -and !$Apply; Applied=$needs -and $Apply; ManifestSha256=$expected.ToLowerInvariant(); Directory=$dir}

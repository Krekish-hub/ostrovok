# Offline checks. Never load or execute sign.ps1.
$ErrorActionPreference = 'Stop'
$workflow = Get-Content .github/workflows/release.yml -Raw -Encoding utf8
$signer = Get-Content installer/sign.ps1 -Raw -Encoding utf8
$source = Get-Content src/update.rs -Raw -Encoding utf8
$errors = $null
[void][System.Management.Automation.Language.Parser]::ParseFile((Resolve-Path installer/sign.ps1), [ref]$null, [ref]$errors)
if ($errors) { throw $errors }
$rule = [regex]::Match($workflow, "-Pattern '(\^const KEYS[^']+)'").Groups[1].Value
$local = [regex]::Match($signer, 'Match\(\$code, ''([^'']+)''').Groups[1].Value
$one = '"' + ('ab' * 64) + '"'
foreach ($pattern in @($rule, $local)) {
    if (!$pattern) { throw 'Missing key rule' }
    foreach ($invalid in @('', '"wrong"', '"0123"', '""')) {
        if (("const KEYS: &[&str] = &[" + $invalid + "];") -cmatch $pattern) { throw 'Empty or malformed key accepted' }
    }
    foreach ($valid in @($one, "$one, $one")) {
        if (("const KEYS: &[&str] = &[" + $valid + "];") -cnotmatch $pattern) { throw 'Bad key-list syntax check' }
    }
}
$publish = @($workflow -split "\n" | Where-Object { $_ -match 'gh release (create|edit)' })
if ($publish.Count -ne 1 -or $publish[0] -notmatch ' --draft\s*$') { throw 'Draft-only policy broken' }
if ($workflow.Contains('update.json')) { throw 'Compatibility manifest must not be built or published unsigned by CI' }
if ($source.Contains('/download/update.json')) { throw 'Protected client must not fall back to the legacy feed' }
if (!$signer.Contains('New-SignedCompatibilityManifest') -or !$signer.Contains('gh release upload $Tag $page $compat')) { throw 'Signed compatibility publishing missing' }
foreach ($text in @($workflow, $source, $signer)) {
    if (!$text.Contains('update-v1.json')) { throw 'Signed feed mismatch' }
}
& "$PSScriptRoot/../checks/compat-manifest.Tests.ps1"
if (!$?) { throw 'Signed compatibility tests failed' }
'OK'

$ErrorActionPreference = 'Stop'
$base = 'C:\Users\35600\AppData\Local\Temp\opencode\webdav-data\live'
$api  = 'http://127.0.0.1:8080/api'
$key  = 'conversations/e2e00000-0000-4000-a000-000000000001.json'
$obj  = Join-Path $base 'conversations\e2e00000-0000-4000-a000-000000000001.json'
$mfPath = Join-Path $base 'manifest.json'
$e2eId = 'e2e00000-0000-4000-a000-000000000001'

function Set-ManifestEntry($objPath, $hash, $size, $updatedAt) {
  $mf = Get-Content $mfPath -Raw -Encoding UTF8 | ConvertFrom-Json
  $entry = [pscustomobject]@{ hash = $hash; size = $size; updatedAt = $updatedAt }
  $mf.objects | Add-Member -Force -NotePropertyName $objPath -NotePropertyValue $entry
  [System.IO.File]::WriteAllText($mfPath, ($mf | ConvertTo-Json -Depth 10 -Compress), [System.Text.UTF8Encoding]::new($false))
}

'=== A) CONFLICT: remote edit first, local edit right after, then syncNow ==='
# 1. remote edit: title -> phone-v4, updatedAt 10min future (phone should win LWW)
$raw = Get-Content $obj -Raw -Encoding UTF8
$curTitle = [regex]::Match($raw, '"title":"([^"]*)"').Groups[1].Value
$edited = $raw.Replace('"title":"' + $curTitle + '"', '"title":"E2E-phone-v4"')
if ($edited -eq $raw) { 'EDIT FAILED'; exit 1 }
$future = [DateTimeOffset]::new((Get-Date).ToUniversalTime()).AddMinutes(10).ToUnixTimeMilliseconds()
$editIso = ([DateTimeOffset]::FromUnixTimeMilliseconds($future)).UtcDateTime.ToString('yyyy-MM-ddTHH:mm:ss.fffZ')
$edited = $edited -replace '"updateAt":"[^"]*"', ('"updateAt":"' + $editIso + '"')
$bytes = [System.Text.Encoding]::UTF8.GetBytes($edited)
$sha = [System.BitConverter]::ToString(([System.Security.Cryptography.SHA256]::Create()).ComputeHash($bytes)).Replace('-','').ToLower()
[System.IO.File]::WriteAllBytes($obj, $bytes)
Set-ManifestEntry $key $sha $bytes.Length $future
# 2. local edit immediately (same cycle: local & remote both differ from baseline)
Invoke-RestMethod "$api/conversations/$e2eId/title" -Method Post -Body (@{ title = 'E2E-local-v2' } | ConvertTo-Json) -ContentType 'application/json; charset=utf-8' | Out-Null
# 3. sync now, before debounced auto-sync can push local
$r = Invoke-RestMethod "$api/sync/run" -Method Post -TimeoutSec 300
'sync: pushed=' + $r.pushed + ' pulled=' + $r.pulled + ' deleted=' + $r.deleted
'--- conflict copies on server (want conversations_...@rev holding E2E-local-v2) ---'
$conf = Get-ChildItem "$base\conflicts" -File -ErrorAction SilentlyContinue
if (-not $conf) { 'NO CONFLICT COPIES (bad)' }
$conf | ForEach-Object {
  $_.Name + ' : ' + [regex]::Match((Get-Content $_.FullName -Raw -Encoding UTF8), '"title":"[^"]*"').Value
}
'--- local title (want E2E-phone-v4) ---'
$conv = Invoke-RestMethod "$api/conversations?limit=100"
($conv | Where-Object { $_.id -eq $e2eId } | ForEach-Object { $_.title })

'=== B) REMOTE DELETE propagation ==='
Remove-Item $obj -Force
$mf = Get-Content $mfPath -Raw -Encoding UTF8 | ConvertFrom-Json
$mf.objects.PSObject.Properties.Remove($key)
[System.IO.File]::WriteAllText($mfPath, ($mf | ConvertTo-Json -Depth 10 -Compress), [System.Text.UTF8Encoding]::new($false))
$r2 = Invoke-RestMethod "$api/sync/run" -Method Post -TimeoutSec 300
'sync: pushed=' + $r2.pushed + ' pulled=' + $r2.pulled + ' deleted=' + $r2.deleted + '  (want deleted>=1 pushed=0)'
$conv2 = Invoke-RestMethod "$api/conversations?limit=100"
$found = $conv2 | Where-Object { $_.id -eq $e2eId }
if ($found) { 'STILL PRESENT (bad)' } else { 'deleted locally (good); total=' + $conv2.Count }

'=== C) settle: another run expect all zeros ==='
$r3 = Invoke-RestMethod "$api/sync/run" -Method Post -TimeoutSec 300
'sync: pushed=' + $r3.pushed + ' pulled=' + $r3.pulled + ' deleted=' + $r3.deleted + ' rev=' + $r3.revision

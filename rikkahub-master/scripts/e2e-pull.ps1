$ErrorActionPreference = 'Stop'
$base = 'C:\Users\35600\AppData\Local\Temp\opencode\webdav-data\live'
$api  = 'http://127.0.0.1:8080/api'
$obj  = Join-Path $base 'conversations/e2e00000-0000-4000-a000-000000000001.json'.Replace('/','\')
$mfPath = Join-Path $base 'manifest.json'
$key = 'conversations/e2e00000-0000-4000-a000-000000000001.json'

'=== 0) idle baseline state ==='
(Invoke-RestMethod "$api/sync/status") | ConvertTo-Json -Compress

'=== 1) simulate REMOTE edit (phone renames title -> E2E-from-phone) ==='
$raw = Get-Content $obj -Raw -Encoding UTF8
$edited = $raw.Replace('"title":"E2E-test"', '"title":"E2E-from-phone"')
# 模拟手机侧编辑：对象自身 updateAt 也要前进，否则引擎按 updatedAt 仲裁会正确地拒绝过期远端版本
$edited = $edited -replace '"updateAt":"[^"]*"', ('"updateAt":"' + (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ss.fffZ') + '"')
if ($edited -eq $raw) { 'EDIT FAILED'; exit 1 }
$bytes = [System.Text.Encoding]::UTF8.GetBytes($edited)
$sha = [System.BitConverter]::ToString(([System.Security.Cryptography.SHA256]::Create()).ComputeHash($bytes)).Replace('-','').ToLower()
[System.IO.File]::WriteAllBytes($obj, $bytes)

# manifest edit via real JSON parse (no manual string surgery this time)
$mf = Get-Content $mfPath -Raw -Encoding UTF8 | ConvertFrom-Json
$revBefore = $mf.revision
$entry = [pscustomobject]@{ hash = $sha; size = $bytes.Length; updatedAt = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() }
$mf.objects | Add-Member -Force -NotePropertyName $key -NotePropertyValue $entry
[System.IO.File]::WriteAllText($mfPath, ($mf | ConvertTo-Json -Depth 10 -Compress), [System.Text.UTF8Encoding]::new($false))
"manifest rev before = $revBefore; new remote hash = " + $sha.Substring(0,12)

'=== 2) trigger sync run: expect pulled=1 pushed=0 ==='
(Invoke-RestMethod "$api/sync/run" -Method Post -TimeoutSec 300) | ConvertTo-Json -Compress

'=== 3) verify local title applied ==='
$conv = Invoke-RestMethod "$api/conversations?limit=100"
($conv | Where-Object { $_.id -eq 'e2e00000-0000-4000-a000-000000000001' } | ForEach-Object { 'local title: ' + $_.title })

'=== 4) no-change cycle: expect revision unchanged ==='
$r1 = (Invoke-RestMethod "$api/sync/status").manifestRevision
(Invoke-RestMethod "$api/sync/run" -Method Post -TimeoutSec 300) | ConvertTo-Json -Compress
$r2 = (Invoke-RestMethod "$api/sync/status").manifestRevision
"revision before=$r1 after=$r2  (want equal)"
$mtime = (Get-Item $mfPath).LastWriteTime.ToString('HH:mm:ss')
"manifest mtime: $mtime"

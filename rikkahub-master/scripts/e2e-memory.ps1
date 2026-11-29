$ErrorActionPreference = 'Stop'
$api = 'http://127.0.0.1:8080/api'

'=== 0) pick assistant id ==='
# 没有 GET /api/settings（web-ui 走 SSE），用 e2e 克隆会话携带的真实助手 id
$assistantId = '0950e2dc-9bd5-4801-afa3-aa887aa36b4e'

'=== 1) list files (expect empty or existing) ==='
$r = Invoke-RestMethod "$api/memory/files?assistantId=$assistantId"
'files: ' + $r.files.Count + '  consolidation: pending=' + $r.consolidation.pendingTurns + ' running=' + $r.consolidation.running

'=== 2) create /e2e-memory.md ==='
$write = @{ assistantId = $assistantId; path = '/e2e-memory.md'; title = 'E2E Memory'; description = 'written by e2e test'; aliases = @('e2e'); body = '- [stated] hello from desktop' } | ConvertTo-Json -Depth 5
$d = Invoke-RestMethod "$api/memory/file" -Method Post -Body $write -ContentType 'application/json; charset=utf-8'
"created: title=$($d.title) version=$($d.version) body=$($d.body)"

'=== 3) read back ==='
$d2 = Invoke-RestMethod "$api/memory/file?assistantId=$assistantId&path=%2Fe2e-memory.md"
'read: title=' + $d2.title + ' aliases=' + ($d2.aliases -join ',')

'=== 4) overwrite with version (optimistic lock ok) ==='
$write2 = @{ assistantId = $assistantId; path = '/e2e-memory.md'; title = 'E2E Memory v2'; description = 'edited'; aliases = @(); body = '- edited body' ; version = $d2.version } | ConvertTo-Json -Depth 5
$d3 = Invoke-RestMethod "$api/memory/file" -Method Post -Body $write2 -ContentType 'application/json; charset=utf-8'
"updated: title=$($d3.title)"

'=== 5) stale version -> expect 409 ==='
try {
  Invoke-RestMethod "$api/memory/file" -Method Post -Body $write2 -ContentType 'application/json; charset=utf-8' | Out-Null
  'ERROR: stale version accepted!'
} catch {
  $resp = $_.Exception.Response
  'got status ' + [int]$resp.StatusCode + ' (want 409)'
}

'=== 6) invalid path -> expect 400 ==='
try {
  Invoke-RestMethod "$api/memory/file" -Method Post -Body (@{ assistantId = $assistantId; path = 'no-slash.txt'; body = 'x' } | ConvertTo-Json) -ContentType 'application/json; charset=utf-8' | Out-Null
  'ERROR: bad path accepted!'
} catch { 'got status ' + [int]$_.Exception.Response.StatusCode + ' (want 400)' }

'=== 7) delete ==='
Invoke-RestMethod "$api/memory/file?assistantId=$assistantId&path=%2Fe2e-memory.md" -Method Delete | ConvertTo-Json -Compress
'=== 8) list after delete ==='
(Invoke-RestMethod "$api/memory/files?assistantId=$assistantId").files | ForEach-Object { $_.path } | Out-String
'=== 9) organize endpoint reachable (skipped real run: would trigger LLM consolidation) ==='
# (Invoke-RestMethod "$api/memory/organize?assistantId=$assistantId" -Method Post) | ConvertTo-Json -Compress

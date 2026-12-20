<#
.SYNOPSIS
    Safe multi-account provisioning and preflight manager for ticklite-sync-server.
.DESCRIPTION
    Supports read-only preflight, Fail-Closed binary deployment, and multi-account management
    while preserving strict immunity for neighboring VPS services (reverse proxy, Docker containers, systemd units).
    Never prints or logs passwords, Bearer tokens, or pairing URIs.
#>
param(
    [ValidateSet("preflight", "deploy", "add-account", "list-accounts")]
    [string]$Action = "preflight",
    [string]$VpsHost = $env:TICKLITE_VPS_HOST,
    [string]$SshKey = $env:TICKLITE_VPS_SSH_KEY,
    [string]$BinaryPath = "",
    [string]$ServiceFile = (Join-Path $PSScriptRoot "ticklite-sync.service"),
    [string]$Endpoint = $env:TICKLITE_VPS_URL,
    [string]$ProtectedServices = "",
    [int]$MaxAccounts = 2,
    [int]$GlobalBlobQuotaMb = 1000,
    [int]$PerTenantQuotaMb = 500,
    [int]$MaxOpenDbs = 2,
    [string]$AccountId = "",
    [string]$Username = "",
    [string]$Label = "",
    [string]$Password = "",
    [switch]$AllowOverwriteUnit
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($VpsHost)) {
    throw "VpsHost is required (-VpsHost user@host or env TICKLITE_VPS_HOST)"
}
if ([string]::IsNullOrWhiteSpace($SshKey)) {
    throw "SshKey is required (-SshKey path or env TICKLITE_VPS_SSH_KEY)"
}
if ($Action -eq "deploy" -and [string]::IsNullOrWhiteSpace($Endpoint)) {
    throw "Endpoint is required for deploy (-Endpoint https://... or env TICKLITE_VPS_URL)"
}

if ($MaxAccounts -lt 1 -or $MaxAccounts -gt 10) {
    throw "MaxAccounts must be between 1 and 10 (got $MaxAccounts)"
}
if ($MaxOpenDbs -lt 1 -or $MaxOpenDbs -gt 4) {
    throw "MaxOpenDbs must be between 1 and 4 (got $MaxOpenDbs)"
}

$sshOpts = @(
    "-i", $SshKey,
    "-o", "StrictHostKeyChecking=no",
    "-o", "UserKnownHostsFile=/dev/null",
    "-o", "GlobalKnownHostsFile=/dev/null",
    "-o", "LogLevel=ERROR",
    "-o", "ConnectTimeout=15"
)

function Invoke-RemoteBash([string]$scriptText, [string]$stdinText = "") {
    $lf = $scriptText -replace "`r`n", "`n"
    $encoded = [Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($lf))
    if ($stdinText -ne "") {
        $tmpScript = "/tmp/tl_prov_$([Guid]::NewGuid().ToString('N')).sh"
        & ssh.exe @($sshOpts + @($VpsHost, "echo $encoded | base64 -d > $tmpScript && chmod 700 $tmpScript"))
        if ($LASTEXITCODE -ne 0) {
            throw "Remote script upload failed with exit code $LASTEXITCODE"
        }
        try {
            $stdinText | & ssh.exe @($sshOpts + @($VpsHost, "bash $tmpScript"))
            if ($LASTEXITCODE -ne 0) {
                throw "Remote command failed with exit code $LASTEXITCODE"
            }
        } finally {
            & ssh.exe @($sshOpts + @($VpsHost, "rm -f $tmpScript")) | Out-Null
        }
    } else {
        & ssh.exe @($sshOpts + @($VpsHost, "echo $encoded | base64 -d | bash"))
        if ($LASTEXITCODE -ne 0) {
            throw "Remote command failed with exit code $LASTEXITCODE"
        }
    }
}

function Get-ProtectedTimestamps() {
    $protFilter = $ProtectedServices.Trim()
    $cmd = @'
set -euo pipefail
for unit in ticklite-sync.service __EXTRA_UNITS__; do
  [ "$unit" = "__EXTRA_UNITS__" ] && continue
  ts="$(systemctl show -p ActiveEnterTimestamp "$unit" 2>/dev/null || echo 'ActiveEnterTimestamp=missing')"
  act="$(systemctl is-active "$unit" 2>/dev/null || echo 'inactive')"
  echo "${unit}|${act}|${ts}"
done
if command -v docker >/dev/null 2>&1; then
  docker ps --format '{{.Names}}|{{.Status}}' || true
fi
'@
    $extraUnits = if ($protFilter) { ($protFilter -split '[,\s]+' | Where-Object { $_ -and $_ -match '^[a-zA-Z0-9._@-]+$' }) -join ' ' } else { "" }
    $cmd = $cmd.Replace("__EXTRA_UNITS__", $extraUnits)
    return (Invoke-RemoteBash $cmd) -join "`n"
}

if ($Action -eq "preflight") {
    $script = @'
set -euo pipefail
echo "=== HOST_RESOURCES ==="
AVAIL_MB="$(awk '/MemAvailable/ {print int($2/1024)}' /proc/meminfo)"
TOTAL_MB="$(awk '/MemTotal/ {print int($2/1024)}' /proc/meminfo)"
DISK_AVAIL_MB="$(df -Pm /var/lib | awk 'NR==2 {print $4}')"
echo "MEM_TOTAL_MB=${TOTAL_MB}"
echo "MEM_AVAILABLE_MB=${AVAIL_MB}"
echo "DISK_VAR_LIB_AVAIL_MB=${DISK_AVAIL_MB}"
echo "=== EXISTING_SERVICES ==="
systemctl list-units --type=service --state=running --no-pager --no-legend | awk '{print $1}' | head -n 40 || true
if [ -n "${ticklite_unit_check:-}" ]; then true; fi
systemctl show -p ActiveEnterTimestamp,MemoryCurrent,MemoryHigh,MemoryMax ticklite-sync.service 2>/dev/null | tr '\n' ' ' || true
echo ""
if command -v docker >/dev/null 2>&1; then
  echo "=== DOCKER_CONTAINERS ==="
  docker ps --format '{{.Names}} | {{.Status}}'
fi
echo "=== TICKLITE_FILES ==="
ls -ld /var/lib/ticklite /var/lib/ticklite/tenants /etc/ticklite /opt/ticklite/bin/ticklite-sync-server 2>&1 || true
if [ -f /etc/ticklite/tenants.json ]; then
  echo "TENANTS_FILE_PRESENT=true"
else
  echo "TENANTS_FILE_PRESENT=false"
fi
if [ -f /var/lib/ticklite/sync.db ]; then
  echo "DEFAULT_DB_BYTES=$(stat -c%s /var/lib/ticklite/sync.db)"
fi
echo "=== LOCAL_HEALTH ==="
curl -fsS http://127.0.0.1:3202/health || echo "HEALTH_UNREACHABLE"
echo ""
if [ "$AVAIL_MB" -lt 60 ]; then
  echo "PREFLIGHT_ABORT=low_ram_lt_60mb"
  exit 42
fi
echo "PREFLIGHT_OK=true"
'@
    $out = Invoke-RemoteBash $script
    Write-Output ($out -join "`n")
    exit 0
}

if ($Action -eq "list-accounts") {
    $script = @'
set -euo pipefail
if [ ! -f /etc/ticklite/tenants.json ]; then
  echo "No /etc/ticklite/tenants.json yet (legacy single default account active)."
  exit 0
fi
/opt/ticklite/bin/ticklite-sync-server accounts list --config /etc/ticklite/tenants.json
'@
    $out = Invoke-RemoteBash $script
    Write-Output ($out -join "`n")
    exit 0
}

if ($Action -eq "add-account") {
    if ([string]::IsNullOrWhiteSpace($AccountId) -or [string]::IsNullOrWhiteSpace($Username) -or [string]::IsNullOrWhiteSpace($Password)) {
        throw "add-account requires -AccountId, -Username, and -Password"
    }
    if ($AccountId -notmatch '^[a-z0-9-]{1,32}$') {
        throw "AccountId must match ^[a-z0-9-]{1,32}$"
    }
    if ($Username -notmatch '^[a-zA-Z0-9._@-]{2,64}$') {
        throw "Username must match ^[a-zA-Z0-9._@-]{2,64}$"
    }
    $labelArg = if ([string]::IsNullOrWhiteSpace($Label)) { $Username } else { $Label }
    $b64Username = [Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($Username))
    $b64Label = [Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($labelArg))
    $script = @"
set -euo pipefail
USER_ARG="`$(echo '$b64Username' | base64 -d)"
LABEL="`$(echo '$b64Label' | base64 -d)"
mkdir -p /etc/ticklite /var/lib/ticklite/tenants
if [ ! -f /etc/ticklite/tenants.json ]; then
  /opt/ticklite/bin/ticklite-sync-server accounts init --config /etc/ticklite/tenants.json --max-tenants $MaxAccounts --global-quota-mb $GlobalBlobQuotaMb
fi
/opt/ticklite/bin/ticklite-sync-server accounts add --config /etc/ticklite/tenants.json --id '$AccountId' --username "`$USER_ARG" --label "`$LABEL" --quota-mb $PerTenantQuotaMb --max-tenants $MaxAccounts --global-quota-mb $GlobalBlobQuotaMb --password-stdin
chown root:ticklite /etc/ticklite/tenants.json
chmod 0640 /etc/ticklite/tenants.json
mkdir -p "/var/lib/ticklite/tenants/$AccountId"
chown -R ticklite:ticklite "/var/lib/ticklite/tenants/$AccountId"
systemctl restart ticklite-sync.service
sleep 2
systemctl is-active ticklite-sync.service
"@
    $out = Invoke-RemoteBash $script $Password
    Write-Output ($out -join "`n")
    exit 0
}

if ($Action -eq "deploy") {
    if ([string]::IsNullOrWhiteSpace($BinaryPath) -or -not (Test-Path $BinaryPath)) {
        throw "Provide a valid Linux musl binary via -BinaryPath <path/to/ticklite-sync-server>"
    }
    Write-Output "=== Step 1: Preflight & immunity baseline ==="
    $beforeImmunity = Get-ProtectedTimestamps
    $beforeLines = @($beforeImmunity -split "`n" | Where-Object { $_ -and $_ -notlike "ticklite-sync.service|*" })
    Write-Output ("BEFORE_NEIGHBORS_COUNT=" + $beforeLines.Count)

    $preflightOut = Invoke-RemoteBash @'
set -euo pipefail
AVAIL_MB="$(awk '/MemAvailable/ {print int($2/1024)}' /proc/meminfo)"
echo "MEM_AVAILABLE_MB=${AVAIL_MB}"
if [ "$AVAIL_MB" -lt 60 ]; then
  echo "LOW_RAM_ABORT"
  exit 42
fi
'@
    Write-Output ($preflightOut -join "`n")

    Write-Output "=== Step 2: Upload binary (atomic staging path) ==="
    & scp.exe @($sshOpts + @($BinaryPath, "${VpsHost}:/opt/ticklite/bin/ticklite-sync-server.new"))
    if ($LASTEXITCODE -ne 0) { throw "scp binary failed: $LASTEXITCODE" }

    if ($AllowOverwriteUnit -and (Test-Path $ServiceFile)) {
        & scp.exe @($sshOpts + @($ServiceFile, "${VpsHost}:/tmp/ticklite-sync.service.new"))
        if ($LASTEXITCODE -ne 0) { throw "scp service unit failed: $LASTEXITCODE" }
    }

    Write-Output "=== Step 3: Backup + atomic swap + env update + restart ==="
    $updateUnitFlag = if ($AllowOverwriteUnit) { "1" } else { "0" }
    $deployScript = @"
set -euo pipefail
TS="`$(date -u +%Y%m%dT%H%M%SZ)"
BACKUP_DIR="/var/backups/ticklite_multi_`$TS"
mkdir -p "`$BACKUP_DIR" /var/lib/ticklite/tenants /etc/ticklite

if [ -f /opt/ticklite/bin/ticklite-sync-server ]; then
  cp -pf /opt/ticklite/bin/ticklite-sync-server "`$BACKUP_DIR/ticklite-sync-server.bak"
  cp -pf /opt/ticklite/bin/ticklite-sync-server /opt/ticklite/bin/ticklite-sync-server.bak
fi
if [ -f /etc/ticklite/sync.env ]; then
  cp -pf /etc/ticklite/sync.env "`$BACKUP_DIR/sync.env.bak"
fi
if [ -f /etc/ticklite/tenants.json ]; then
  cp -pf /etc/ticklite/tenants.json "`$BACKUP_DIR/tenants.json.bak"
fi
if [ -f /etc/systemd/system/ticklite-sync.service ]; then
  cp -pf /etc/systemd/system/ticklite-sync.service "`$BACKUP_DIR/ticklite-sync.service.bak"
fi
backup_sqlite_db() {
  local src="`$1"
  local dst="`$2"
  if [ ! -f "`$src" ]; then
    return 0
  fi
  if command -v sqlite3 >/dev/null 2>&1; then
    sqlite3 "`$src" ".backup '`$dst'"
  else
    cp -pf "`$src" "`$dst"
    [ -f "`${src}-wal" ] && cp -pf "`${src}-wal" "`${dst}-wal" || true
    [ -f "`${src}-shm" ] && cp -pf "`${src}-shm" "`${dst}-shm" || true
  fi
}
WAS_ACTIVE=0
if ! command -v sqlite3 >/dev/null 2>&1 && systemctl is-active --quiet ticklite-sync.service; then
  WAS_ACTIVE=1
  systemctl stop ticklite-sync.service
fi
backup_sqlite_db /var/lib/ticklite/sync.db "`$BACKUP_DIR/sync.db.bak"
if [ -d /var/lib/ticklite/tenants ]; then
  mkdir -p "`$BACKUP_DIR/tenants"
  for tdb in /var/lib/ticklite/tenants/*/sync.db; do
    [ -f "`$tdb" ] || continue
    tid="`$(basename "`$(dirname "`$tdb")")"
    mkdir -p "`$BACKUP_DIR/tenants/`$tid"
    backup_sqlite_db "`$tdb" "`$BACKUP_DIR/tenants/`$tid/sync.db.bak"
  done
fi
if [ "`$WAS_ACTIVE" = "1" ]; then
  systemctl start ticklite-sync.service || true
fi

chown ticklite:ticklite /var/lib/ticklite/tenants
chmod 0750 /var/lib/ticklite/tenants

# Update multi-tenant env keys idempotently WITHOUT touching TICKLITE_TOKEN_SHA256
touch /etc/ticklite/sync.env
for kv in \
  "TICKLITE_MAX_TENANTS=$MaxAccounts" \
  "TICKLITE_MAX_OPEN_DBS=$MaxOpenDbs" \
  "TICKLITE_BLOB_QUOTA_MB=$PerTenantQuotaMb" \
  "TICKLITE_GLOBAL_BLOB_QUOTA_MB=$GlobalBlobQuotaMb" \
  "TICKLITE_TENANTS_ROOT=/var/lib/ticklite/tenants"; do
  KEY="`$(echo "`$kv" | cut -d= -f1)"
  if grep -q "^`${KEY}=" /etc/ticklite/sync.env; then
    sed -i "s|^`${KEY}=.*|`$kv|" /etc/ticklite/sync.env
  else
    echo "`$kv" >> /etc/ticklite/sync.env
  fi
done
if [ -f /etc/ticklite/tenants.json ]; then
  chown root:ticklite /etc/ticklite/tenants.json
  chmod 0640 /etc/ticklite/tenants.json
fi

if [ "$updateUnitFlag" = "1" ] && [ -f /tmp/ticklite-sync.service.new ]; then
  mv -f /tmp/ticklite-sync.service.new /etc/systemd/system/ticklite-sync.service
  systemctl daemon-reload
fi

chmod 0755 /opt/ticklite/bin/ticklite-sync-server.new
chown ticklite:ticklite /opt/ticklite/bin/ticklite-sync-server.new
mv -f /opt/ticklite/bin/ticklite-sync-server.new /opt/ticklite/bin/ticklite-sync-server

rollback() {
  echo "DEPLOY_FAILED_ROLLING_BACK"
  if [ -f "`$BACKUP_DIR/ticklite-sync-server.bak" ]; then
    cp -pf "`$BACKUP_DIR/ticklite-sync-server.bak" /opt/ticklite/bin/ticklite-sync-server
  fi
  if [ -f "`$BACKUP_DIR/sync.env.bak" ]; then
    cp -pf "`$BACKUP_DIR/sync.env.bak" /etc/ticklite/sync.env
  fi
  if [ -f "`$BACKUP_DIR/ticklite-sync.service.bak" ]; then
    cp -pf "`$BACKUP_DIR/ticklite-sync.service.bak" /etc/systemd/system/ticklite-sync.service
    systemctl daemon-reload || true
  fi
  systemctl restart ticklite-sync.service || true
  exit 1
}

systemctl restart ticklite-sync.service || rollback
sleep 2
if ! systemctl is-active --quiet ticklite-sync.service; then rollback; fi
HEALTH_JSON="`$(curl -fsS http://127.0.0.1:3202/health || true)"
if [ -z "`$HEALTH_JSON" ]; then rollback; fi

echo "BACKUP_DIR=`$BACKUP_DIR"
echo "LOCAL_HEALTH=`$HEALTH_JSON"
echo "BIN_SHA256=`$(sha256sum /opt/ticklite/bin/ticklite-sync-server | awk '{print `$1}')"
systemctl show -p ActiveEnterTimestamp,MemoryCurrent,MemoryHigh,MemoryMax ticklite-sync.service
"@
    $deployOut = Invoke-RemoteBash $deployScript
    Write-Output ($deployOut -join "`n")

    Write-Output "=== Step 4: Verify immunity & public endpoint ==="
    $afterImmunity = Get-ProtectedTimestamps
    $afterLines = @($afterImmunity -split "`n" | Where-Object { $_ -and $_ -notlike "ticklite-sync.service|*" })
    if (($beforeLines -join "`n") -ne ($afterLines -join "`n")) {
        Write-Warning "Neighbor service snapshot changed — verify manually:"
        Write-Output "BEFORE:"; $beforeLines
        Write-Output "AFTER:"; $afterLines
    } else {
        Write-Output ("NEIGHBOR_IMMUNITY_OK=true COUNT=" + $afterLines.Count)
    }

    $pubHealth = Invoke-RestMethod -Uri "$Endpoint/health" -Method Get -TimeoutSec 15
    Write-Output ("PUBLIC_HEALTH=" + ($pubHealth | ConvertTo-Json -Compress))
    try {
        Invoke-WebRequest -Uri "$Endpoint/v1/sync/pull" -Method Get -UseBasicParsing -TimeoutSec 15 | Out-Null
        throw "SECURITY_VIOLATION: unauthenticated /v1/sync/pull did not return 401"
    } catch {
        if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -eq 401) {
            Write-Output "UNAUTH_PULL_STATUS=401"
        } else {
            throw
        }
    }
    Write-Output "PROVISION_DEPLOY_OK=true"
}

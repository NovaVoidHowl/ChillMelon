$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$user = [System.Security.Principal.WindowsIdentity]::GetCurrent().User
$system = [System.Security.Principal.SecurityIdentifier]::new(
  [System.Security.Principal.WellKnownSidType]::LocalSystemSid, $null)
$administrators = [System.Security.Principal.SecurityIdentifier]::new(
  [System.Security.Principal.WellKnownSidType]::BuiltinAdministratorsSid, $null)
$everyone = [System.Security.Principal.SecurityIdentifier]::new(
  [System.Security.Principal.WellKnownSidType]::WorldSid, $null)
$allowed = @($user.Value, $system.Value, $administrators.Value)
$fullControl = [System.Security.AccessControl.FileSystemRights]::FullControl
$allow = [System.Security.AccessControl.AccessControlType]::Allow
$inherit = [System.Security.AccessControl.InheritanceFlags]::ContainerInherit -bor
  [System.Security.AccessControl.InheritanceFlags]::ObjectInherit
$noPropagation = [System.Security.AccessControl.PropagationFlags]::None

function Assert-Owner($Owner, [bool] $Directory, [string] $Path) {
  if ($Owner.Value -ne $user.Value -and ($Directory -or $Owner.Value -ne $administrators.Value)) {
    throw "Unexpected owner for ${Path}: $($Owner.Value)"
  }
}

function Assert-RestrictedAcl([string] $Path, [bool] $Directory) {
  $acl = Get-Acl -LiteralPath $Path
  if ($Directory -and -not $acl.AreAccessRulesProtected) {
    throw "Directory inherits permissions: $Path"
  }
  $owner = $acl.GetOwner([System.Security.Principal.SecurityIdentifier])
  Assert-Owner $owner $Directory $Path
  Write-Host "Owner for ${Path}: $($owner.Value)"
  $userRuleFound = $false
  foreach ($rule in $acl.GetAccessRules($true, $true, [System.Security.Principal.SecurityIdentifier])) {
    $sid = $rule.IdentityReference.Value
    if ($rule.AccessControlType -ne $allow -or $sid -notin $allowed) {
      throw "Unexpected access rule on ${Path}: $sid $($rule.AccessControlType) $($rule.FileSystemRights)"
    }
    if ($sid -eq $user.Value -and ($rule.FileSystemRights -band $fullControl) -eq $fullControl) {
      if (-not $Directory -or ($rule.InheritanceFlags -band $inherit) -eq $inherit) {
        $userRuleFound = $true
      }
    }
  }
  if (-not $userRuleFound) {
    throw "Current user lacks the expected full-control rule on $Path"
  }
}

function New-Rule($Sid, $Rights, $Inheritance) {
  return [System.Security.AccessControl.FileSystemAccessRule]::new(
    $Sid, $Rights, $Inheritance, $noPropagation, $allow)
}

function Set-RestrictedDirectory([string] $Path, [bool] $AddEveryone) {
  $acl = [System.Security.AccessControl.DirectorySecurity]::new()
  $acl.SetOwner($user)
  $acl.SetAccessRuleProtection($true, $false)
  foreach ($sid in @($user, $system, $administrators)) {
    $acl.AddAccessRule((New-Rule $sid $fullControl $inherit))
  }
  if ($AddEveryone) {
    $acl.AddAccessRule((New-Rule $everyone $fullControl $inherit))
  }
  Set-Acl -LiteralPath $Path -AclObject $acl
}

function Assert-Rejected([scriptblock] $Action, [string] $Description, [string] $Expected) {
  $rejected = $false
  try {
    & $Action
  } catch {
    if ($_.Exception.Message -notlike "*$Expected*") {
      throw
    }
    $rejected = $true
    Write-Host "Expected rejection ($Description): $($_.Exception.Message)"
  }
  if (-not $rejected) {
    throw "Expected rejection: $Description"
  }
}

function Start-Probe([string] $Directory, [string] $Mode) {
  Assert-RestrictedAcl $directory $true
  $database = Join-Path $Directory 'operations.sqlite3'
  $start = [System.Diagnostics.ProcessStartInfo]::new()
  $start.FileName = (Resolve-Path './target/debug/acl-sqlite-probe.exe').Path
  $start.ArgumentList.Add($database)
  $start.ArgumentList.Add($Mode)
  $start.UseShellExecute = $false
  $start.RedirectStandardInput = $true
  $start.RedirectStandardOutput = $true
  $start.RedirectStandardError = $true
  return [System.Diagnostics.Process]::Start($start)
}

function Test-SqliteSidecars([string] $Root, [string] $Mode) {
  $directory = Join-Path $Root $Mode
  New-Item -ItemType Directory -Path $directory | Out-Null
  Set-RestrictedDirectory $directory $false
  $database = Join-Path $directory 'operations.sqlite3'
  $process = Start-Probe $directory $Mode
  try {
    $ready = $process.StandardOutput.ReadLineAsync()
    if (-not $ready.Wait([TimeSpan]::FromSeconds(30))) {
      throw "SQLite $Mode probe timed out"
    }
    if ($ready.Result -ne 'ready') {
      throw "SQLite $Mode probe did not report readiness"
    }

    $suffixes = if ($Mode -eq 'wal') { @('', '-wal', '-shm') } else { @('', '-journal') }
    foreach ($suffix in $suffixes) {
      $path = "$database$suffix"
      if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Expected SQLite file not present: $path"
      }
      Assert-RestrictedAcl $path $false
      Write-Host "Validated $Mode file ACL: $suffix"
    }

    $sidecar = "$database$($suffixes[-1])"
    $acl = Get-Acl -LiteralPath $sidecar
    $acl.AddAccessRule((New-Rule $everyone ([System.Security.AccessControl.FileSystemRights]::Read) `
      ([System.Security.AccessControl.InheritanceFlags]::None)))
    Set-Acl -LiteralPath $sidecar -AclObject $acl
    Assert-Rejected { Assert-RestrictedAcl $sidecar $false } "permissive $Mode sidecar" 'Unexpected access rule'
  } finally {
    if (-not $process.HasExited) {
      $process.StandardInput.WriteLine('finish')
      if (-not $process.WaitForExit(30000)) {
        $process.Kill($true)
        $process.WaitForExit()
        throw "SQLite $Mode probe did not exit"
      }
    }
    $stderr = $process.StandardError.ReadToEnd()
    if ($process.ExitCode -ne 0) {
      throw "SQLite $Mode probe failed: $stderr"
    }
    $process.Dispose()
  }
}

function Invoke-InsecureProbe([string] $Directory) {
  $unexpected = Start-Probe $Directory 'wal'
  try {
    throw 'Probe unexpectedly accepted an insecure directory'
  } finally {
    if (-not $unexpected.HasExited) {
      $unexpected.Kill($true)
      $unexpected.WaitForExit()
    }
    $unexpected.Dispose()
  }
}

Assert-Owner $user $true 'user-owned directory'
Assert-Owner $user $false 'user-owned file'
Assert-Owner $administrators $false 'administrator-owned file'
Assert-Rejected { Assert-Owner $administrators $true 'administrator-owned directory' } `
  'administrator-owned directory' 'Unexpected owner'
Assert-Rejected { Assert-Owner $everyone $false 'untrusted-owned file' } `
  'untrusted-owned file' 'Unexpected owner'

$root = Join-Path ([System.IO.Path]::GetTempPath()) "chillmelon-acl-$([guid]::NewGuid())"
try {
  New-Item -ItemType Directory -Path $root | Out-Null
  Set-RestrictedDirectory $root $true
  Assert-Rejected { Assert-RestrictedAcl $root $true } 'explicit permissive ACL' 'Unexpected access rule'
  $insecure = Join-Path $root 'insecure'
  New-Item -ItemType Directory -Path $insecure | Out-Null
  $sentinel = Join-Path $insecure 'operations.sqlite3'
  Assert-Rejected { Invoke-InsecureProbe $insecure } 'inherited permissive ACL' 'Directory inherits permissions'
  if (Test-Path -LiteralPath $sentinel) {
    throw 'Rejection created a database'
  }
  [System.IO.File]::WriteAllText($sentinel, 'preserve')
  Assert-Rejected { Invoke-InsecureProbe $insecure } 'inherited permissive ACL with existing data' `
    'Directory inherits permissions'
  if ([System.IO.File]::ReadAllText($sentinel) -ne 'preserve') {
    throw 'Rejection modified the existing database'
  }
  Set-RestrictedDirectory $insecure $false
  Assert-RestrictedAcl $insecure $true
  Write-Host 'Restricted directory replaced permissive inheritance'

  Test-SqliteSidecars $root 'delete'
  Test-SqliteSidecars $root 'wal'
  Write-Host 'Windows ACL experiment passed'
} finally {
  if (Test-Path -LiteralPath $root) {
    Remove-Item -LiteralPath $root -Recurse -Force
  }
}

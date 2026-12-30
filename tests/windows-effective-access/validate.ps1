$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
  throw 'This account-creating experiment must run on a disposable GitHub-hosted runner.'
}

$probe = (Resolve-Path './target/debug/examples/windows_effective_access_probe.exe').Path
Add-Type -Path './tests/windows-effective-access/AccessProbe.cs'

function New-AccessRule($Sid, $Rights, $Inheritance) {
  return [System.Security.AccessControl.FileSystemAccessRule]::new(
    $Sid, $Rights, $Inheritance, [System.Security.AccessControl.PropagationFlags]::None,
    [System.Security.AccessControl.AccessControlType]::Allow)
}

function Test-StorageAccess([string] $Root, [string] $Mode, $User, $Password) {
  $testHome = Join-Path $Root $Mode
  New-Item -ItemType Directory -Path $testHome | Out-Null
  $start = [System.Diagnostics.ProcessStartInfo]::new()
  $start.FileName = $probe
  $start.ArgumentList.Add($testHome)
  $start.ArgumentList.Add($Mode)
  $start.UseShellExecute = $false
  $start.RedirectStandardInput = $true
  $start.RedirectStandardOutput = $true
  $start.RedirectStandardError = $true
  $process = [System.Diagnostics.Process]::Start($start)
  try {
    $configured = $process.StandardOutput.ReadLineAsync()
    if (-not $configured.Wait([TimeSpan]::FromSeconds(30)) -or $configured.Result -ne 'configured') {
      throw "Configuration setup failed before the $Mode access check"
    }
    $directory = Join-Path $testHome '.chillmelon'
    $settings = @((Join-Path $directory 'config.lock'), (Join-Path $directory 'config.yaml'))
    [AccessProbe]::Run(
      $User.Name, $Password, $User.SID.Value, $directory, [string[]] $settings,
      (Join-Path $Root 'control'), (Join-Path $Root 'control\file'))
    $process.StandardInput.WriteLine('checked')
    $ready = $process.StandardOutput.ReadLineAsync()
    if (-not $ready.Wait([TimeSpan]::FromSeconds(30))) {
      throw "SQLite $Mode probe timed out before readiness"
    }
    if ($ready.Result -ne 'ready') {
      if ($process.WaitForExit(5000)) {
        throw "SQLite $Mode probe did not report readiness: $($process.StandardError.ReadToEnd())"
      }
      throw "SQLite $Mode probe returned an unexpected readiness line"
    }
    $database = Join-Path $directory 'operations.sqlite3'
    $suffixes = if ($Mode -eq 'wal') { @('', '-wal', '-shm') } else { @('', '-journal') }
    $files = @($suffixes | ForEach-Object { "$database$_" })
    $files += (Join-Path $directory 'operations.lock')
    $files += $settings
    foreach ($path in $files) {
      if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Expected storage file not present: $path"
      }
    }
    [AccessProbe]::Run(
      $User.Name, $Password, $User.SID.Value, $directory, [string[]] $files,
      (Join-Path $Root 'control'), (Join-Path $Root 'control\file'))
    $process.StandardInput.WriteLine('finish')
    if (-not $process.WaitForExit(30000)) {
      throw "SQLite $Mode probe timed out during cleanup"
    }
    if ($process.ExitCode -ne 0) {
      throw "SQLite $Mode probe failed: $($process.StandardError.ReadToEnd())"
    }
  } finally {
    if (-not $process.HasExited) {
      $process.Kill($true)
      $process.WaitForExit()
    }
    $process.Dispose()
  }
}

function Test-ImpersonatedStore([string] $Root, $User, $Password, $Inheritance) {
  $testHome = Join-Path $Root 'impersonation'
  New-Item -ItemType Directory -Path $testHome | Out-Null
  # Neither the runner SID nor its inherited full control is trusted while impersonating.
  $acl = [System.Security.AccessControl.DirectorySecurity]::new()
  $acl.SetOwner($administrators)
  $acl.SetAccessRuleProtection($true, $false)
  foreach ($sid in @($system, $administrators)) {
    $acl.AddAccessRule((New-AccessRule $sid ([System.Security.AccessControl.FileSystemRights]::FullControl) $Inheritance))
  }
  $acl.AddAccessRule((New-AccessRule $User.SID ([System.Security.AccessControl.FileSystemRights]::FullControl) $Inheritance))
  Set-Acl -LiteralPath $testHome -AclObject $acl

  $start = [System.Diagnostics.ProcessStartInfo]::new()
  $start.FileName = $probe
  $start.ArgumentList.Add($testHome)
  $start.ArgumentList.Add('impersonated')
  $start.UseShellExecute = $false
  $start.RedirectStandardInput = $true
  $start.RedirectStandardOutput = $true
  $start.RedirectStandardError = $true
  $process = [System.Diagnostics.Process]::Start($start)
  try {
    $token = [AccessProbe]::DuplicateTokenForProcess($User.Name, $Password, $User.SID.Value, $process)
    $process.StandardInput.WriteLine($token)
    if (-not $process.WaitForExit(30000)) {
      throw 'Impersonated storage probe timed out'
    }
    if ($process.ExitCode -ne 0) {
      throw "Impersonated storage probe failed: $($process.StandardError.ReadToEnd())"
    }
    Write-Host ($process.StandardOutput.ReadToEnd())
  } finally {
    if (-not $process.HasExited) {
      $process.Kill($true)
      $process.WaitForExit()
    }
    $process.Dispose()
  }
}

$id = [guid]::NewGuid().ToString('N')
$name = "cm-$($id.Substring(0, 16))"
$root = Join-Path ($env:SystemDrive + '\') "chillmelon-access-test-$id"
$userCreated = $false
$rootCreated = $false
try {
  $bytes = [byte[]]::new(32)
  [System.Security.Cryptography.RandomNumberGenerator]::Fill($bytes)
  $password = ConvertTo-SecureString ("aA1!" + [Convert]::ToBase64String($bytes)) -AsPlainText -Force
  $user = New-LocalUser -Name $name -Password $password
  $userCreated = $true
  New-Item -ItemType Directory -Path $root | Out-Null
  $rootCreated = $true

  $current = [System.Security.Principal.WindowsIdentity]::GetCurrent().User
  if ($current.Value -eq $user.SID.Value) {
    throw 'The test account must differ from the runner account.'
  }
  $system = [System.Security.Principal.SecurityIdentifier]::new(
    [System.Security.Principal.WellKnownSidType]::LocalSystemSid, $null)
  $administrators = [System.Security.Principal.SecurityIdentifier]::new(
    [System.Security.Principal.WellKnownSidType]::BuiltinAdministratorsSid, $null)
  $inherit = [System.Security.AccessControl.InheritanceFlags]::ContainerInherit -bor
    [System.Security.AccessControl.InheritanceFlags]::ObjectInherit
  $acl = [System.Security.AccessControl.DirectorySecurity]::new()
  $acl.SetOwner($administrators)
  $acl.SetAccessRuleProtection($true, $false)
  foreach ($sid in @($system, $administrators)) {
    $acl.AddAccessRule((New-AccessRule $sid ([System.Security.AccessControl.FileSystemRights]::FullControl) $inherit))
  }
  $acl.AddAccessRule((New-AccessRule $user.SID ([System.Security.AccessControl.FileSystemRights]::ReadAndExecute) $inherit))
  Set-Acl -LiteralPath $root -AclObject $acl

  $control = Join-Path $root 'control'
  New-Item -ItemType Directory -Path $control | Out-Null
  $controlAcl = Get-Acl -LiteralPath $control
  $controlAcl.AddAccessRule((New-AccessRule $user.SID ([System.Security.AccessControl.FileSystemRights]::FullControl) $inherit))
  Set-Acl -LiteralPath $control -AclObject $controlAcl
  [System.IO.File]::WriteAllText((Join-Path $control 'file'), 'positive control')

  Test-StorageAccess $root 'delete' $user $password
  Test-StorageAccess $root 'wal' $user $password
  Test-ImpersonatedStore $root $user $password $inherit
  Write-Host 'Separate-user effective-access experiment passed.'
} finally {
  try {
    if ($rootCreated) {
      Remove-Item -LiteralPath $root -Recurse -Force
    }
  } finally {
    if ($userCreated) {
      Remove-LocalUser -Name $name
    }
  }
}

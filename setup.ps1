<#
.SYNOPSIS
    OTDB (One Tool DB) - Windows Setup & Dependency Installer
.DESCRIPTION
    Checks and installs required languages/toolchains (Rust/Cargo, Node.js/npm),
    installs backend & frontend dependencies, initializes local .env & directories,
    and optionally builds the frontend for single-server mode.
.PARAMETER CheckOnly
    Only check languages, dependencies, and local files without installing or modifying anything.
.PARAMETER SkipBuild
    Skip building the Rust backend and frontend production bundle.
.EXAMPLE
    .\setup.ps1
    .\setup.ps1 -CheckOnly
    .\setup.ps1 -SkipBuild
#>
[CmdletBinding()]
param(
    [switch]$CheckOnly,
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Parent $MyInvocation.MyCommand.Path

function Write-Step([string]$Message) {
    Write-Host "`n==> $Message" -ForegroundColor Cyan
}

function Write-Ok([string]$Message) {
    Write-Host "  [OK] $Message" -ForegroundColor Green
}

function Write-Warn([string]$Message) {
    Write-Host "  [WARN] $Message" -ForegroundColor Yellow
}

function Write-Err([string]$Message) {
    Write-Host "  [MISSING] $Message" -ForegroundColor Red
}

function Refresh-Path {
    $machinePath = [System.Environment]::GetEnvironmentVariable('Path', 'Machine')
    $userPath = [System.Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = "$userPath;$machinePath"
}

function Test-Command([string]$Name) {
    return [bool](Get-Command $Name -ErrorAction SilentlyContinue)
}

function New-RandomHexKey([int]$ByteCount = 32) {
    $bytes = New-Object byte[] $ByteCount
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try {
        $rng.GetBytes($bytes)
    }
    finally {
        $rng.Dispose()
    }
    return -join ($bytes | ForEach-Object { $_.ToString('x2') })
}

$missingItems = @()

# ---------------------------------------------------------------------------
# 1. Check & Install Languages / Toolchains
# ---------------------------------------------------------------------------
Write-Step "Checking required languages and toolchains"

# Rust (rustc & cargo)
if ((Test-Command 'rustc') -and (Test-Command 'cargo')) {
    $rustVer = (& rustc --version)
    $cargoVer = (& cargo --version)
    Write-Ok "Rust installed: $rustVer | $cargoVer"
}
else {
    Write-Err "Rust toolchain (rustc / cargo) not found."
    if ($CheckOnly) {
        $missingItems += 'Rust (rustc, cargo)'
    }
    else {
        Write-Host "  Installing Rust via rustup..." -ForegroundColor Yellow
        if (Test-Command 'winget') {
            winget install --id Rustlang.Rustup -e --accept-package-agreements --accept-source-agreements
            Refresh-Path
            if (Test-Command 'rustup') {
                & rustup default stable
            }
        }
        else {
            $rustupInit = Join-Path $env:TEMP 'rustup-init.exe'
            Invoke-WebRequest -Uri 'https://win.rustup.rs/x86_64' -OutFile $rustupInit
            & $rustupInit -y --default-toolchain stable
            Remove-Item $rustupInit -Force -ErrorAction SilentlyContinue
            $env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
        }

        if ((Test-Command 'rustc') -and (Test-Command 'cargo')) {
            Write-Ok "Rust installed successfully: $(& rustc --version)"
        }
        else {
            throw "Rust installation completed, but 'rustc'/'cargo' are not in PATH yet. Restart your terminal and re-run .\setup.ps1."
        }
    }
}

# Node.js & npm
$nodeOk = $false
if ((Test-Command 'node') -and (Test-Command 'npm')) {
    $nodeVerRaw = (& node --version).Trim()
    $nodeMajor = [int]($nodeVerRaw.TrimStart('v').Split('.')[0])
    $npmVer = (& npm --version).Trim()
    if ($nodeMajor -ge 18) {
        Write-Ok "Node.js installed: $nodeVerRaw | npm v$npmVer"
        $nodeOk = $true
    }
    else {
        Write-Warn "Node.js $nodeVerRaw found, but >= v18 is recommended."
        $nodeOk = $true
    }
}
else {
    Write-Err "Node.js / npm not found."
    if ($CheckOnly) {
        $missingItems += 'Node.js >= 18 & npm'
    }
    else {
        if (Test-Command 'winget') {
            Write-Host "  Installing Node.js LTS via winget..." -ForegroundColor Yellow
            winget install --id OpenJS.NodeJS.LTS -e --accept-package-agreements --accept-source-agreements
            Refresh-Path
            if ((Test-Command 'node') -and (Test-Command 'npm')) {
                Write-Ok "Node.js installed successfully: $(& node --version)"
                $nodeOk = $true
            }
            else {
                throw "Node.js installed, but 'node'/'npm' are not in PATH yet. Restart your terminal and re-run .\setup.ps1."
            }
        }
        else {
            throw "Node.js >= 18 is required and winget is unavailable. Install Node.js LTS from https://nodejs.org/ and re-run .\setup.ps1."
        }
    }
}

# ---------------------------------------------------------------------------
# 2. Create Local Configuration & Directories
# ---------------------------------------------------------------------------
Write-Step "Checking local configuration and directories"

$envExample = Join-Path $RepoRoot '.env.example'
$envFile = Join-Path $RepoRoot '.env'

if (Test-Path $envFile) {
    Write-Ok ".env already exists"
}
elseif ($CheckOnly) {
    Write-Err ".env not found (will be created from .env.example)"
    $missingItems += '.env'
}
else {
    if (-not (Test-Path $envExample)) {
        throw "Missing .env.example at $envExample"
    }
    $content = Get-Content $envExample -Raw
    $generatedKey = New-RandomHexKey -ByteCount 32
    $content = $content -replace 'OTDB_SECRET_KEY=\*\*\*', "OTDB_SECRET_KEY=$generatedKey"
    Set-Content -Path $envFile -Value $content -Encoding UTF8
    Write-Ok "Created .env with a generated 256-bit OTDB_SECRET_KEY"
}

foreach ($dir in @('backend\data', 'backups')) {
    $fullDir = Join-Path $RepoRoot $dir
    if (Test-Path $fullDir) {
        Write-Ok "Directory exists: $dir"
    }
    elseif ($CheckOnly) {
        Write-Warn "Directory not created yet: $dir"
    }
    else {
        New-Item -ItemType Directory -Path $fullDir -Force | Out-Null
        Write-Ok "Created directory: $dir"
    }
}

# ---------------------------------------------------------------------------
# 3. Check & Install Project Dependencies
# ---------------------------------------------------------------------------
Write-Step "Checking project dependencies"

$frontendDir = Join-Path $RepoRoot 'frontend'
$nodeModules = Join-Path $frontendDir 'node_modules'

if (Test-Path $nodeModules) {
    Write-Ok "Frontend node_modules already present"
}
elseif ($CheckOnly) {
    Write-Err "Frontend dependencies not installed (frontend/node_modules missing)"
    $missingItems += 'frontend npm packages'
}

if (-not $CheckOnly) {
    Push-Location $frontendDir
    try {
        if (-not (Test-Path $nodeModules)) {
            Write-Host "  Installing frontend npm dependencies..."
            if (Test-Path (Join-Path $frontendDir 'package-lock.json')) {
                & npm ci --no-audit --no-fund
            }
            else {
                & npm install --no-audit --no-fund
            }
            if ($LASTEXITCODE -ne 0) { throw "npm install failed with exit code $LASTEXITCODE" }
            Write-Ok "Frontend dependencies installed"
        }
        else {
            Write-Host "  Verifying frontend npm dependencies..."
            & npm install --no-audit --no-fund
            if ($LASTEXITCODE -ne 0) {
                Write-Warn "npm install returned exit code $LASTEXITCODE (a file in node_modules may be locked by a running process); continuing with existing node_modules."
            }
            else {
                Write-Ok "Frontend dependencies verified"
            }
        }

        if (-not $SkipBuild) {
            Write-Host "  Building frontend bundle (frontend/dist)..."
            & npm run build
            if ($LASTEXITCODE -ne 0) { throw "npm run build failed with exit code $LASTEXITCODE" }
            Write-Ok "Frontend built successfully"
        }
    }
    finally {
        Pop-Location
    }
}

$backendDir = Join-Path $RepoRoot 'backend'
if (-not $CheckOnly) {
    Push-Location $backendDir
    try {
        Write-Host "  Fetching Rust crate dependencies..."
        & cargo fetch
        if ($LASTEXITCODE -ne 0) { throw "cargo fetch failed with exit code $LASTEXITCODE" }
        Write-Ok "Backend crates fetched"

        if (-not $SkipBuild) {
            Write-Host "  Building Rust backend (cargo build)..."
            & cargo build
            if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
            Write-Ok "Backend built successfully"
        }
    }
    finally {
        Pop-Location
    }
}

# ---------------------------------------------------------------------------
# Summary
# ---------------------------------------------------------------------------
Write-Step "Setup Summary"
if ($CheckOnly) {
    if ($missingItems.Count -eq 0) {
        Write-Ok "All checked prerequisites and files are present."
    }
    else {
        Write-Warn ("Missing items: " + ($missingItems -join ', '))
        Write-Host "  Run .\setup.ps1 without -CheckOnly to install and initialize."
        exit 1
    }
}
else {
    Write-Ok "OTDB setup complete!"
    Write-Host @"

  Next steps:
  1. Load .env variables in PowerShell and start the backend:
     Get-Content .env | ForEach-Object { if (`$_ -match '^\s*([^#][^=]+)=(.*)$') { [Environment]::SetEnvironmentVariable(`$matches[1].Trim(), `$matches[2].Trim(), 'Process') } }
     cd backend; cargo run

  2. (Optional dev mode) Start the frontend dev server in another terminal:
     cd frontend; npm run dev

  3. Single-server mode serves the built UI on http://localhost:8080
"@
}

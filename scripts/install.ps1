# Install the Coolify CLI on Windows from GitHub releases.
#
#   irm https://raw.githubusercontent.com/ShadowsWorkshop/coolify-cli-v2/main/scripts/install.ps1 | iex
#
# Options (environment variables):
#   COOLIFY_VERSION       Release to install. Default: the latest stable release,
#                         or the newest pre-release if there is no stable one.
#   COOLIFY_INSTALL_DIR   Default: %LOCALAPPDATA%\Programs\coolify
#   COOLIFY_DOWNLOAD_URL  Base URL of a mirror with the release files. It needs
#                         COOLIFY_VERSION. Default: GitHub releases.
#   COOLIFY_REQUIRE_SIGNATURE=1  Stop when the release signature can't be
#                         checked (no cosign, or a release without one).
#
# The script needs no administrator rights. It installs only an archive whose
# SHA-256 matches the release's checksums.txt, and adds the folder to the user
# PATH. When cosign is installed, it also checks that this repository's
# release workflow signed checksums.txt. It works in Windows PowerShell 5.1
# and PowerShell 7.

& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    Set-StrictMode -Version Latest
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

    $Repo = 'ShadowsWorkshop/coolify-cli-v2'
    # The repository before it moved. Its release workflow signed the releases up to 0.1.0-alpha.4.
    $OldRepo = 'ShadowArcanist/coolify-cli-v2'

    function Fail([string] $Message) {
        throw "error: $Message"
    }

    $Arch = $null
    try {
        $Arch = [string] [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
    } catch {
        $Arch = $env:PROCESSOR_ARCHITECTURE
    }
    switch -Regex ($Arch) {
        '^(X64|AMD64)$' { $Arch = 'amd64' }
        '^(Arm64|ARM64)$' { $Arch = 'arm64' }
        default { Fail "unsupported CPU architecture: $Arch" }
    }

    $Version = $env:COOLIFY_VERSION
    $BaseUrl = $env:COOLIFY_DOWNLOAD_URL
    if (-not $Version) {
        if ($BaseUrl) { Fail 'COOLIFY_DOWNLOAD_URL needs COOLIFY_VERSION' }
        $Api = "https://api.github.com/repos/$Repo/releases"
        try {
            $Version = (Invoke-RestMethod -UseBasicParsing "$Api/latest").tag_name
        } catch {
            # No stable release yet: use the newest pre-release, but not a build for a coming
            # Coolify version (2.1.0-v5.20261202.1).
            $Newest = @(@(Invoke-RestMethod -UseBasicParsing "${Api}?per_page=100") |
                Where-Object { $_ -and $_.tag_name -notmatch '-v[0-9]+\.' })
            if ($Newest.Count -gt 0) {
                $Version = $Newest[0].tag_name
                Write-Host "No stable release yet. Installing pre-release $Version."
            }
        }
        if (-not $Version) { Fail "found no release of $Repo" }
    }
    $Version = $Version -replace '^v', ''
    if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$') {
        Fail "invalid version: $Version"
    }
    if ($BaseUrl -like 'http://*') {
        Write-Warning "downloading over plain HTTP from $BaseUrl"
    }

    $Dir = $env:COOLIFY_INSTALL_DIR
    if (-not $Dir) { $Dir = Join-Path $env:LOCALAPPDATA 'Programs\coolify' }
    if (-not $BaseUrl) { $BaseUrl = "https://github.com/$Repo/releases/download/v$Version" }
    $BaseUrl = $BaseUrl.TrimEnd('/')
    $Archive = "coolify_${Version}_windows_$Arch.zip"

    $Tmp = Join-Path ([IO.Path]::GetTempPath()) ("coolify-" + [Guid]::NewGuid())
    New-Item -ItemType Directory -Path $Tmp | Out-Null
    try {
        Write-Host "Downloading Coolify CLI $Version (windows/$Arch)..."
        Invoke-WebRequest -UseBasicParsing "$BaseUrl/$Archive" -OutFile (Join-Path $Tmp $Archive)
        Invoke-WebRequest -UseBasicParsing "$BaseUrl/checksums.txt" -OutFile (Join-Path $Tmp 'checksums.txt')

        # The signature says who made checksums.txt: the release workflow of
        # this repository at the tag of the version (Sigstore keyless
        # signing). The checksum then says what the archive is.
        $Sums = Join-Path $Tmp 'checksums.txt'
        $Bundle = Join-Path $Tmp 'checksums.txt.sigstore.json'
        $Unsigned = $null
        if (-not (Get-Command cosign -ErrorAction SilentlyContinue)) {
            $Unsigned = 'cosign is not installed, so the release signature was not checked'
        } else {
            try {
                Invoke-WebRequest -UseBasicParsing "$BaseUrl/checksums.txt.sigstore.json" -OutFile $Bundle
            } catch {
                $Unsigned = 'this release has no signature'
            }
        }
        if ($Unsigned) {
            if ($env:COOLIFY_REQUIRE_SIGNATURE) { Fail "$Unsigned; nothing was installed (COOLIFY_REQUIRE_SIGNATURE is set)" }
            Write-Host "$Unsigned; checked the SHA-256 only."
        } else {
            # cosign 3 reads the bundle as it is; cosign 2.4 to 2.6 needs the flag.
            $Valid = $false
            foreach ($Owner in @($Repo, $OldRepo)) {
                $Identity = "https://github.com/$Owner/.github/workflows/release.yml@refs/tags/v$Version"
                $Common = @('--bundle', $Bundle, '--certificate-identity', $Identity,
                    '--certificate-oidc-issuer', 'https://token.actions.githubusercontent.com', $Sums)
                foreach ($Extra in @(@(), @('--new-bundle-format'))) {
                    $Arguments = @('verify-blob') + $Extra + $Common
                    $ErrorActionPreference = 'Continue'
                    & cosign @Arguments *> $null
                    $ErrorActionPreference = 'Stop'
                    if ($LASTEXITCODE -eq 0) { $Valid = $true; break }
                }
                if ($Valid) { break }
            }
            if (-not $Valid) { Fail 'the release signature is not valid; nothing was installed' }
            Write-Host 'The release signature is valid.'
        }

        $Expected = $null
        foreach ($Line in Get-Content (Join-Path $Tmp 'checksums.txt')) {
            $Fields = $Line -split '\s+'
            if ($Fields.Count -ge 2 -and $Fields[1].TrimStart('*') -eq $Archive) { $Expected = $Fields[0] }
        }
        if (-not $Expected) { Fail "checksums.txt has no entry for $Archive" }
        $Actual = (Get-FileHash -Algorithm SHA256 (Join-Path $Tmp $Archive)).Hash
        if ($Actual -ne $Expected) { Fail "checksum mismatch for $Archive; nothing was installed" }

        Expand-Archive -LiteralPath (Join-Path $Tmp $Archive) -DestinationPath (Join-Path $Tmp 'x')
        $New = Join-Path $Tmp 'x\coolify.exe'
        $Installed = (& $New version | Out-String).Trim()
        if ($Installed -ne $Version) { Fail "the archive has version $Installed, expected $Version" }

        New-Item -ItemType Directory -Force -Path $Dir | Out-Null
        $Target = Join-Path $Dir 'coolify.exe'
        # Windows cannot overwrite a running .exe, but it can rename it.
        if (Test-Path $Target) {
            Remove-Item -Force -ErrorAction SilentlyContinue "$Target.old"
            Move-Item -Force $Target "$Target.old"
        }
        Copy-Item $New $Target
        Remove-Item -Force -ErrorAction SilentlyContinue "$Target.old"
    } finally {
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $Tmp
    }

    $UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not $UserPath) { $UserPath = '' }
    if (($UserPath -split ';') -notcontains $Dir) {
        [Environment]::SetEnvironmentVariable('Path', (($UserPath.TrimEnd(';'), $Dir) -join ';').TrimStart(';'), 'User')
        $env:Path = "$env:Path;$Dir"
        Write-Host "Added $Dir to your user PATH. Open a new terminal to use it."
    }
    Write-Host "Installed Coolify CLI $Version to $Target"
    # Another coolify before it in PATH, such as the Go CLI (v1), still runs when you type coolify.
    $First = Get-Command coolify -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($First -and [IO.Path]::GetFullPath($First.Source) -ne [IO.Path]::GetFullPath($Target)) {
        Write-Host "Warning: coolify runs $($First.Source), not this install, because it comes first in PATH."
        Write-Host "Remove $($First.Source), or put $Dir before it in PATH."
    }
}

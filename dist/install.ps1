# Installs Yai on Windows.
#
#   irm https://github.com/andreiseabra/yai/releases/latest/download/install.ps1 | iex
#
# $env:YAI_BIN_DIR   where to put it (default: %LOCALAPPDATA%\Programs\yai)
# $env:YAI_BASE_URL  where to download from (default: the latest release)

# In a block, so that nothing runs unless the whole script arrived, and nothing
# set here stays in the user's shell.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

    $base = $env:YAI_BASE_URL
    if (-not $base) { $base = 'https://github.com/andreiseabra/yai/releases/latest/download' }
    $bin = $env:YAI_BIN_DIR
    if (-not $bin) { $bin = Join-Path $env:LOCALAPPDATA 'Programs\yai' }

    # The system's architecture, even from an emulated shell.
    $arch = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment').PROCESSOR_ARCHITECTURE
    switch ($arch) {
        'AMD64' { $target = 'x86_64-pc-windows-msvc' }
        'ARM64' { $target = 'aarch64-pc-windows-msvc' }
        default { throw "yai: sem binario para $arch / no binary for $arch" }
    }
    $name = "yai-$target.exe"
    $work = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
    New-Item -ItemType Directory -Path $work | Out-Null
    try {
        Invoke-WebRequest -UseBasicParsing "$base/$name" -OutFile "$work\$name"
        Invoke-WebRequest -UseBasicParsing "$base/SHA256SUMS" -OutFile "$work\SHA256SUMS"
        $wanted = Get-Content "$work\SHA256SUMS" |
            ForEach-Object { , ($_ -split '\s+') } |
            Where-Object { $_[1] -eq $name } |
            ForEach-Object { $_[0] }
        $found = (Get-FileHash -Algorithm SHA256 "$work\$name").Hash
        if (-not $wanted -or $wanted -ne $found) {
            throw 'yai: o arquivo baixado nao confere / the download does not match'
        }
        New-Item -ItemType Directory -Force -Path $bin | Out-Null
        Move-Item -Force "$work\$name" (Join-Path $bin 'yai.exe')
    } finally {
        Remove-Item -Recurse -Force $work
    }
    Write-Host "Yai instalada em / installed in $bin\yai.exe"
    if (($env:Path -split ';') -notcontains $bin) {
        Write-Host "Adicione ao PATH / add to your PATH: $bin"
    }
}

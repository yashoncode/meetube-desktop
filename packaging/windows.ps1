# Builds MeeTube for Windows into target\dist: a portable zip, the installer when Inno Setup 6 is
# there (-Installer: fail without it), and their checksums. Changes nothing outside target\.
param([switch]$Installer)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$dist = "$root\target\dist"
$app = "$dist\MeeTube"
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value

# libmpv as shinchiro builds it. SourceForge keeps old builds; the GitHub releases go after a while.
$mpv = 'mpv-dev-x86_64-20261108-git-55d3feb45c'
$mpvSha = '7c147cb7ceaba717414e782ef4398de728f679db6e86daaa8aeb175670cb7994'
# libmpv-2.dll can't load without vulkan-1.dll, which a PC gets only with a graphics driver that has
# Vulkan. Old PCs and virtual machines have none; with this loader there, video plays without Vulkan.
$vulkan = '1.4.370.0'
$vulkanSha = 'c6da9e9a9cd77302e93fa4d1c5e1bbe7587abad80108d5dbebebe0d9ee9dd82f'

function Test-Exit([string]$what) { if ($LASTEXITCODE) { throw "$what failed ($LASTEXITCODE)" } }

if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force "$app\licenses" | Out-Null

$archive = "$root\target\$mpv.7z"
if (-not (Test-Path $archive)) {
    curl.exe -sSfL --retry 5 --retry-all-errors -o $archive "https://downloads.sourceforge.net/project/mpv-player-windows/libmpv/$mpv.7z"
    Test-Exit 'downloading libmpv'
}
if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $mpvSha) {
    Remove-Item $archive
    throw 'libmpv is not the pinned file: its checksum differs'
}
# Windows 11's tar reads 7z too.
if (Get-Command 7z -ErrorAction SilentlyContinue) { 7z e $archive "-o$app" libmpv-2.dll -y | Out-Null } else { & "$env:SystemRoot\System32\tar.exe" -xf $archive -C $app libmpv-2.dll }
Test-Exit 'unpacking libmpv'

$archive = "$root\target\vulkan-runtime-$vulkan.zip"
if (-not (Test-Path $archive)) {
    curl.exe -sSfL --retry 5 --retry-all-errors -o $archive "https://sdk.lunarg.com/sdk/download/$vulkan/windows/vulkan-runtime-components.zip"
    Test-Exit 'downloading the Vulkan loader'
}
if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $vulkanSha) {
    Remove-Item $archive
    throw 'the Vulkan loader is not the pinned file: its checksum differs'
}
Expand-Archive $archive "$root\target\vulkan" -Force
$runtime = "$root\target\vulkan\VulkanRT-X64-$vulkan-Components"
Copy-Item "$runtime\x64\vulkan-1.dll" $app
Copy-Item "$runtime\VulkanRT-License.txt" "$app\licenses\vulkan-loader.txt"

# Every DLL that libmpv needs is Windows 10's own or in the app. Not a test load: this PC may have more
# than others do. A new one here: ship it, or add it once it is known to be in every Windows 10.
$inWindows = 'advapi32 avicap32 avrt bcrypt bcryptprimitives crypt32 d2d1 dwmapi dwrite gdi32 imm32 iphlpapi kernel32 normaliz ntdll ole32 oleaut32 opengl32 secur32 setupapi shcore shell32 shlwapi user32 uxtheme version winmm wldap32 ws2_32'.Split(' ')
$b = [IO.File]::ReadAllBytes("$app\libmpv-2.dll")
$pe = [BitConverter]::ToInt32($b, 60)
$sections = $pe + 24 + [BitConverter]::ToUInt16($b, $pe + 20)
function Get-Offset([uint32]$rva) {
    for ($i = 0; $i -lt [BitConverter]::ToUInt16($b, $pe + 6); $i++) {
        $s = $sections + 40 * $i
        $va = [BitConverter]::ToUInt32($b, $s + 12)
        if ($rva -ge $va -and $rva -lt $va + [BitConverter]::ToUInt32($b, $s + 16)) { return $rva - $va + [BitConverter]::ToUInt32($b, $s + 20) }
    }
    throw "libmpv-2.dll: no section has $rva"
}
$needs = @()
for ($d = Get-Offset ([BitConverter]::ToUInt32($b, $pe + 24 + 120)); $name = [BitConverter]::ToUInt32($b, $d + 12); $d += 20) {
    $at = Get-Offset $name
    $needs += [Text.Encoding]::ASCII.GetString($b, $at, [Array]::IndexOf($b, [byte]0, [int]$at) - $at)
}
if (-not $needs) { throw 'libmpv-2.dll: no imports found' }
$missing = $needs | Where-Object { $_ -notlike 'api-ms-win-*' -and ($_ -replace '\.dll$') -notin $inWindows -and -not (Test-Path "$app\$_") }
if ($missing) { throw "libmpv-2.dll needs $($missing -join ', '), which not every PC has" }

Push-Location $root
try {
    # The C runtime linked in: a new Windows has no VCRUNTIME140.dll.
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
    cargo build --release --locked
    Test-Exit 'cargo build'
    Copy-Item target\release\meetube.exe, LICENSE, README.md, THIRD_PARTY.md $app
    Copy-Item LICENSE "$app\licenses\libmpv-GPL-3.0.txt"
    Copy-Item assets\fonts\OFL.txt "$app\licenses\SchibstedGrotesk-OFL.txt"
    # The licences of the crates in the exe, from their sources.
    $meta = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    Test-Exit 'cargo metadata'
}
finally {
    Pop-Location
    Remove-Item Env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
}
$used = @{}
$meta.resolve.nodes | ForEach-Object { $used[$_.id] = $true }
$meta.packages | Where-Object { $_.source -and $used[$_.id] } | Sort-Object name | ForEach-Object {
    "`r`n==== $($_.name) $($_.version) ($($_.license)) $($_.repository)"
    $dir = Split-Path $_.manifest_path
    # egui's fonts have theirs beside them.
    Get-ChildItem $dir, "$dir\fonts" -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(licen[cs]e|copying|notice|unlicense)' -or $_.FullName -like '*\fonts\*.txt' } | ForEach-Object { Get-Content $_.FullName -Raw -Encoding UTF8 }
} | Out-File "$app\licenses\rust-crates.txt" -Encoding utf8

$zip = "$dist\MeeTube-$version-windows-x64.zip"
Compress-Archive $app $zip

$iscc = @((Get-Command iscc -ErrorAction SilentlyContinue).Source, "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if ($iscc) {
    & $iscc /Qp "/DVersion=$version" "$PSScriptRoot\windows.iss"
    Test-Exit 'Inno Setup'
}
elseif ($Installer) { throw 'no Inno Setup 6 here' }
else { Write-Warning 'no Inno Setup 6 here: only the zip was made' }

Get-ChildItem $dist -File | ForEach-Object { "$((Get-FileHash $_.FullName).Hash.ToLower())  $($_.Name)" } | Tee-Object -Variable sums
[IO.File]::WriteAllText("$dist\SHA256SUMS.txt", ($sums -join "`n") + "`n")

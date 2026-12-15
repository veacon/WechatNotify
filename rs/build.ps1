# 编译包装：先加载 MSVC 环境（link.exe / LIB / INCLUDE），再跑 cargo
param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$CargoArgs = @('build', '--release')
)

# 按 --target 自动选 MSVC 环境
$joined = ($CargoArgs -join ' ').ToLower()
$buildDir = 'C:\BuildTools\VC\Auxiliary\Build'
if ($joined -match 'i686-pc-windows-msvc') {
    $vcvars = Join-Path $buildDir 'vcvars32.bat'
    $vcArgs = ''
} elseif ($joined -match 'aarch64-pc-windows-msvc') {
    $vcvars = Join-Path $buildDir 'vcvarsall.bat'
    $vcArgs = 'amd64_arm64'
} else {
    $vcvars = Join-Path $buildDir 'vcvars64.bat'
    $vcArgs = ''
}
if (-not (Test-Path $vcvars)) { throw "找不到 $vcvars，MSVC 未正确安装" }

$envDump = if ($vcArgs) {
    cmd /c "`"$vcvars`" $vcArgs >nul 2>&1 && set"
} else {
    cmd /c "`"$vcvars`" >nul 2>&1 && set"
}
foreach ($line in $envDump) {
    if ($line -match '^([^=]+)=(.*)$') {
        $name = $matches[1]
        $value = $matches[2]
        if ($name -in @('PATH', 'LIB', 'INCLUDE', 'LIBPATH', 'VSINSTALLDIR', 'VCINSTALLDIR', 'WindowsSdkDir', 'WindowsSDKVersion', 'VCToolsInstallDir', 'UCRTVersion', 'VCToolsVersion', 'Platform')) {
            Set-Item -Path "env:$name" -Value $value
        }
    }
}
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

Push-Location -LiteralPath $PSScriptRoot
try {
    & cargo @CargoArgs
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
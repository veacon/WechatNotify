# 编译包装：先加载 MSVC 环境（link.exe / LIB / INCLUDE），再跑 cargo
param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$CargoArgs = @('build', '--release')
)

$vcvars = 'C:\BuildTools\VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path $vcvars)) {
    $vcvars = (Get-ChildItem 'C:\BuildTools\VC\Auxiliary\Build\vcvars64.bat' -ErrorAction SilentlyContinue).FullName
}
if (-not (Test-Path $vcvars)) { throw "找不到 vcvars64.bat，MSVC 未正确安装" }

$envDump = cmd /c "`"$vcvars`" >nul 2>&1 && set"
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
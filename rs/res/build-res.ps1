# 用 Windows SDK 的 rc.exe 把 app.rc 编译成 app.res（图标 + 版本信息）
# 生成的 app.res 会被 build.rs 通过 cargo:rustc-link-arg 链接进 exe
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot

$sdkBin = 'C:\Program Files (x86)\Windows Kits\10\bin'
$rc = Get-ChildItem $sdkBin -Directory |
      Sort-Object Name -Descending |
      ForEach-Object { Join-Path $_.FullName 'x64\rc.exe' } |
      Where-Object { Test-Path $_ } |
      Select-Object -First 1
if (-not $rc) { throw "找不到 rc.exe，请安装 Windows SDK" }

$inc = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\Include' -Directory |
       Sort-Object Name -Descending | Select-Object -First 1
if (-not $inc) { throw "找不到 Windows SDK Include 目录" }

# 图标源
$srcIco = Join-Path $here '..\..\assets\app.ico'
Copy-Item -LiteralPath $srcIco -Destination (Join-Path $here 'app.ico') -Force

& $rc /nologo /I (Join-Path $inc.FullName 'um') /I (Join-Path $inc.FullName 'shared') `
    /fo (Join-Path $here 'app.res') (Join-Path $here 'app.rc')
if ($LASTEXITCODE -ne 0) { throw "rc.exe 失败，退出码 $LASTEXITCODE" }

$out = Join-Path $here 'app.res'
"{0} -> {1:N0} B" -f $rc, (Get-Item $out).Length
(Get-Item $out).FullName
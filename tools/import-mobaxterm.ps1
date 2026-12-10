<#
.SYNOPSIS
  MobaXterm 세션을 SimpleXterm 주소록(sessions.ini)으로 가져옵니다.

.DESCRIPTION
  MobaXterm.ini(또는 MobaXterm에서 내보낸 .mxtsessions 파일)의 [Bookmarks*] 섹션에서
  SSH 세션을 읽어 %APPDATA%\ShellStation\sessions.ini 에 추가합니다.
  - 폴더 구조(SubRep)는 그대로 옮깁니다. -Folder 를 주면 그 폴더 아래로 넣습니다.
  - 이미 있는 세션(같은 폴더, 호스트, 포트, 사용자)은 건너뜁니다.
  - 기존 sessions.ini 는 sessions.ini.bak-<시각> 으로 먼저 백업합니다.
  - SSH가 아닌 세션(RDP, VNC, Telnet 등)은 SimpleXterm에 없는 종류라 건너뜁니다.
  SimpleXterm이 실행 중이면 끝날 때 주소록을 다시 써서 가져온 내용이 사라지므로,
  먼저 SimpleXterm을 종료하세요.

.PARAMETER Source
  MobaXterm.ini 또는 .mxtsessions 경로. 생략하면 %APPDATA%\MobaXterm\MobaXterm.ini,
  그다음 문서\MobaXterm\MobaXterm.ini 를 찾습니다.

.PARAMETER Folder
  가져온 세션을 모두 이 폴더 아래에 넣습니다(예: "MobaXterm"). 생략하면 원래 폴더 그대로.

.PARAMETER DryRun
  파일을 바꾸지 않고 무엇을 가져올지만 보여 줍니다.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File import-mobaxterm.ps1 -DryRun
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File import-mobaxterm.ps1 -Folder MobaXterm
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File import-mobaxterm.ps1 -Source D:\backup\sessions.mxtsessions
#>
[CmdletBinding()]
param(
    [string]$Source,
    [string]$Folder = '',
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'

# ---- 1. 원본 파일 찾기 ------------------------------------------------------
if (-not $Source) {
    $candidates = @(
        (Join-Path $env:APPDATA 'MobaXterm\MobaXterm.ini'),
        (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'MobaXterm\MobaXterm.ini')
    )
    $Source = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $Source) {
        Write-Host '[오류] MobaXterm.ini 를 찾지 못했습니다. -Source 로 경로를 지정하세요.' -ForegroundColor Red
        Write-Host '       (포터블 MobaXterm은 실행 파일과 같은 폴더에 MobaXterm.ini 가 있습니다)'
        exit 1
    }
}
if (-not (Test-Path -LiteralPath $Source)) {
    Write-Host "[오류] 파일이 없습니다: $Source" -ForegroundColor Red
    exit 1
}

# MobaXterm은 INI를 ANSI(한국어 Windows는 CP949)로 저장합니다. UTF-8 BOM이 있으면 UTF-8로 읽습니다.
$bytes = [IO.File]::ReadAllBytes($Source)
if ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) {
    $srcText = [Text.Encoding]::UTF8.GetString($bytes, 3, $bytes.Length - 3)
} else {
    # PowerShell 7의 Encoding.Default 는 UTF-8이므로 Windows ANSI 코드 페이지를 직접 씁니다.
    $acp = [Globalization.CultureInfo]::CurrentCulture.TextInfo.ANSICodePage
    $srcText = [Text.Encoding]::GetEncoding($acp).GetString($bytes)
}

# ---- 2. 대상 파일 ------------------------------------------------------------
$destDir = Join-Path $env:APPDATA 'ShellStation'
$dest = Join-Path $destDir 'sessions.ini'

$running = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -in @('SimpleXterm', 'shellstation') }
if ($running -and -not $DryRun) {
    Write-Host '[오류] SimpleXterm이 실행 중입니다. 종료한 뒤 다시 실행하세요.' -ForegroundColor Red
    Write-Host '       (실행 중이면 종료할 때 주소록을 다시 써서 가져온 세션이 사라집니다)'
    exit 1
}

# ---- 도우미 ------------------------------------------------------------------
# MobaXterm이 값 안에서 쓰는 치환 문자열을 원래 글자로 되돌립니다.
function ConvertFrom-MobaValue([string]$s) {
    return $s.Replace('__PTVIRG__', ';').Replace('__DBLQUO__', '"').Replace('__PIPE__', '|').Replace('__DIEZE__', '#').Replace('__PERCENT__', '%')
}
# SimpleXterm(sessions.rs의 esc)과 같은 방식: % → __PCT__, ; → __PTVIRG__
function ConvertTo-SxValue([string]$s) {
    return $s.Replace('%', '__PCT__').Replace(';', '__PTVIRG__')
}
# 개인 키 경로의 MobaXterm 자리 표시자를 실제 경로로 바꿉니다.
function Resolve-MobaPath([string]$p) {
    $p = $p.Replace('_ProfileDir_', $env:USERPROFILE)
    $p = $p.Replace('_CurrentDrive_', $env:SystemDrive)
    $p = $p.Replace('_MyDocuments_', [Environment]::GetFolderPath('MyDocuments'))
    $p = $p.Replace('_AppDataDir_', $env:APPDATA)
    return $p
}
function Join-Folder([string]$parent, [string]$name) {
    if (-not $parent) { return $name }
    if (-not $name) { return $parent }
    return "$parent\$name"
}
function Get-SessionKey([string]$folder, [string]$hostName, [string]$port, [string]$user) {
    return ('{0}|{1}|{2}|{3}' -f $folder, $hostName.ToLowerInvariant(), $port, $user)
}

# ---- 3. MobaXterm 세션 읽기 -------------------------------------------------
# 한 줄: 이름=#109#0%호스트%포트%사용자%%-1%-1%명령%...   (이름 뒤 공백이 있을 수도 있음)
# 확인된 필드: 0 호스트, 1 포트, 2 사용자, 6 로그인 후 실행할 명령
# 14 개인 키 경로(추정: 이 PC의 MobaXterm.ini 에는 개인 키를 쓴 세션이 없어 확인하지 못함)
# 18~20 SSH 게이트웨이(점프 호스트), 25 프록시 명령 → SimpleXterm에 없는 기능이라 경고만 표시
$imported = New-Object System.Collections.Generic.List[object]
$skippedOther = 0
$warnings = New-Object System.Collections.Generic.List[string]
$folders = New-Object System.Collections.Generic.List[string]

$section = ''
$curFolder = ''
foreach ($raw in ($srcText -split "`r?`n")) {
    $line = $raw.TrimEnd()
    if ($line -match '^\[(.+)\]$') {
        $section = $matches[1]
        $curFolder = ''
        continue
    }
    if ($section -ne 'Bookmarks' -and $section -notlike 'Bookmarks_*') { continue }
    if ($line -match '^SubRep=(.*)$') {
        $curFolder = $matches[1].Trim()
        if ($curFolder) {
            $f = Join-Folder $Folder $curFolder
            if (-not $folders.Contains($f)) { $folders.Add($f) }
        }
        continue
    }
    if ($line -match '^ImgNum=') { continue }
    # 세션 줄: 이름은 "=#숫자#" 바로 앞에서 끝납니다(이름에 = 가 있어도 안전).
    if ($line -notmatch '^(.*?)=\s?#(\d+)#\d+%(.*)$') { continue }
    $name = ConvertFrom-MobaValue $matches[1].Trim()
    $type = $matches[2]
    if ($type -ne '109') { $skippedOther++; continue }

    $fields = ($matches[3] -split '#', 2)[0] -split '%'
    $get = { param($i) if ($i -lt $fields.Count) { ConvertFrom-MobaValue $fields[$i] } else { '' } }
    $hostName = (& $get 0).Trim()
    $port = (& $get 1).Trim()
    if ($port -notmatch '^\d+$' -or [int]$port -lt 1 -or [int]$port -gt 65535) { $port = '22' }
    $user = (& $get 2).Trim()
    $command = (& $get 6).Trim()
    $key = (& $get 14).Trim()
    if ($key -and $key -notmatch '[\\/]|\.(ppk|pem|key)$') { $key = '' }
    $key = Resolve-MobaPath $key
    if (-not $hostName) { continue }

    $folderPath = Join-Folder $Folder $curFolder
    if ((& $get 19).Trim()) { $warnings.Add("[$name] SSH 게이트웨이(점프 호스트) 설정은 옮기지 못했습니다.") }
    if ((& $get 25).Trim()) { $warnings.Add("[$name] 프록시 명령 설정은 옮기지 못했습니다.") }
    if ($key -match '\.ppk$') { $warnings.Add("[$name] PuTTY 형식 키(.ppk)는 OpenSSH가 읽지 못합니다. PuTTYgen으로 OpenSSH 형식으로 변환하세요: $key") }

    $imported.Add([pscustomobject]@{
        Name = $name; Folder = $folderPath; Host = $hostName; Port = $port
        User = $user; Key = $key; Command = $command
    })
}
if ($Folder -and -not $folders.Contains($Folder)) { $folders.Insert(0, $Folder) }

# ---- 4. 기존 주소록과 비교 ---------------------------------------------------
$existingText = ''
if (Test-Path -LiteralPath $dest) {
    $existingText = [IO.File]::ReadAllText($dest, (New-Object Text.UTF8Encoding($false)))
}
$existingKeys = New-Object 'System.Collections.Generic.HashSet[string]'
$existingFolders = New-Object 'System.Collections.Generic.HashSet[string]'
$maxSection = 0
$section = ''
$curFolder = ''
foreach ($raw in ($existingText -split "`r?`n")) {
    $line = $raw.TrimEnd()
    if ($line -match '^\[Bookmarks(?:_(\d+))?\]$') {
        if ($matches[1] -and [int]$matches[1] -gt $maxSection) { $maxSection = [int]$matches[1] }
        $curFolder = ''
        continue
    }
    if ($line -match '^SubRep=(.*)$') {
        $curFolder = $matches[1]
        if ($curFolder) { [void]$existingFolders.Add($curFolder) }
        continue
    }
    if ($line -match '^(.*?)= #109#0%(.*)$') {
        $f = $matches[2] -split '%'
        $u = if ($f.Count -gt 2) { $f[2] } else { '' }
        [void]$existingKeys.Add((Get-SessionKey $curFolder $f[0] $f[1] $u))
    }
}

$toAdd = New-Object System.Collections.Generic.List[object]
$dupes = 0
foreach ($s in $imported) {
    $k = Get-SessionKey $s.Folder $s.Host $s.Port $s.User
    if ($existingKeys.Contains($k)) { $dupes++; continue }
    [void]$existingKeys.Add($k)
    $toAdd.Add($s)
}
$newFolders = @($folders | Where-Object { -not $existingFolders.Contains($_) })

# ---- 5. 결과 보여 주기 -------------------------------------------------------
Write-Host ''
Write-Host "원본: $Source"
Write-Host "대상: $dest"
Write-Host ''
Write-Host ("SSH 세션 {0}개를 찾았습니다. 새로 추가 {1}개, 이미 있어서 건너뜀 {2}개, SSH가 아닌 세션 {3}개 건너뜀." -f $imported.Count, $toAdd.Count, $dupes, $skippedOther)
if ($newFolders.Count) { Write-Host ("새 폴더 {0}개: {1}" -f $newFolders.Count, ($newFolders -join ', ')) }
if ($toAdd.Count) {
    $toAdd | Sort-Object Folder, Name | Format-Table @{n='폴더';e={$_.Folder}}, @{n='이름';e={$_.Name}}, @{n='주소';e={ $(if ($_.User) { "$($_.User)@" }) + $_.Host + ':' + $_.Port }} -AutoSize | Out-Host
}
foreach ($w in $warnings) { Write-Host "[주의] $w" -ForegroundColor Yellow }

if ($DryRun) {
    Write-Host ''
    Write-Host '-DryRun: 파일은 바꾸지 않았습니다.' -ForegroundColor Cyan
    exit 0
}
if ($toAdd.Count -eq 0 -and $newFolders.Count -eq 0) {
    Write-Host ''
    Write-Host '추가할 것이 없습니다. 파일은 바꾸지 않았습니다.' -ForegroundColor Cyan
    exit 0
}

# ---- 6. 쓰기 -----------------------------------------------------------------
New-Item -ItemType Directory -Force -Path $destDir | Out-Null
if (Test-Path -LiteralPath $dest) {
    $backup = "$dest.bak-$(Get-Date -Format 'yyyyMMdd-HHmmss')"
    Copy-Item -LiteralPath $dest -Destination $backup
    Write-Host "백업: $backup"
}

$sb = New-Object System.Text.StringBuilder
if ($existingText) {
    [void]$sb.Append($existingText.TrimEnd("`r", "`n"))
    [void]$sb.Append("`r`n`r`n")
} else {
    [void]$sb.Append("[Bookmarks]`r`nSubRep=`r`nImgNum=42`r`n`r`n")
}

# 새 섹션: 최상위 세션은 [Bookmarks] 형식의 루트 섹션, 폴더마다 [Bookmarks_N] 하나.
# SimpleXterm은 같은 SubRep가 여러 번 나와도 하나의 폴더로 읽고, 다음 저장 때 정리해서 씁니다.
$n = $maxSection
$groups = $toAdd | Group-Object Folder
$allFolders = @($newFolders) + @($groups | ForEach-Object { $_.Name } | Where-Object { $_ -and ($newFolders -notcontains $_) })
$rootGroup = $groups | Where-Object { -not $_.Name }
if ($rootGroup) {
    $n++
    [void]$sb.Append("[Bookmarks_$n]`r`nSubRep=`r`nImgNum=42`r`n")
    foreach ($s in $rootGroup.Group) {
        [void]$sb.Append(('{0}= #109#0%{1}%{2}%{3}%{4}%{5}' -f (ConvertTo-SxValue $s.Name), (ConvertTo-SxValue $s.Host), $s.Port, (ConvertTo-SxValue $s.User), (ConvertTo-SxValue $s.Key), (ConvertTo-SxValue $s.Command)) + "`r`n")
    }
    [void]$sb.Append("`r`n")
}
foreach ($f in $allFolders) {
    $n++
    [void]$sb.Append("[Bookmarks_$n]`r`nSubRep=$f`r`nImgNum=41`r`n")
    $g = $groups | Where-Object { $_.Name -eq $f }
    if ($g) {
        foreach ($s in $g.Group) {
            [void]$sb.Append(('{0}= #109#0%{1}%{2}%{3}%{4}%{5}' -f (ConvertTo-SxValue $s.Name), (ConvertTo-SxValue $s.Host), $s.Port, (ConvertTo-SxValue $s.User), (ConvertTo-SxValue $s.Key), (ConvertTo-SxValue $s.Command)) + "`r`n")
        }
    }
    [void]$sb.Append("`r`n")
}

# SimpleXterm은 sessions.ini 를 BOM 없는 UTF-8로 읽습니다.
[IO.File]::WriteAllText($dest, $sb.ToString(), (New-Object Text.UTF8Encoding($false)))
Write-Host ''
Write-Host ("완료: 세션 {0}개, 새 폴더 {1}개를 추가했습니다. SimpleXterm을 실행하면 주소록에 보입니다." -f $toAdd.Count, $newFolders.Count) -ForegroundColor Green

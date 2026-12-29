<#
Compares WinAnalyzer with WinDirStat and WizTree on the same folder or drive.

Measures the time from starting each program until it exits. WinDirStat and WizTree can only
do this by exporting a CSV file, so their times include writing it. All programs run with the
rights of the calling shell: start an elevated shell to measure their NTFS mode.

  pwsh scripts/compare.ps1 -Path C:\ -WinDirStat D:\t\WinDirStat.exe -WizTree D:\t\WizTree64.exe
#>
param(
    [Parameter(Mandatory)] [string] $Path,
    [string] $WinDirStat,
    [string] $WizTree,
    [int] $Rounds = 3,
    [int] $TimeoutSeconds = 600,
    [switch] $AllowBusy
)
$ErrorActionPreference = 'Stop'

# A trailing backslash would escape the closing quote. All programs read `C:` as the drive.
$Path = $Path.TrimEnd('\')
$elevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')

$ours = Join-Path $PSScriptRoot '..\target\release\winanalyzer.exe'
if (-not (Test-Path $ours)) { throw 'Build first: cargo build --release' }

# Other programs competing for the CPU make the numbers worthless.
$load = 1..5 | ForEach-Object {
    (Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'").PercentProcessorTime
    Start-Sleep -Milliseconds 500
} | Measure-Object -Average
if ($load.Average -gt 15 -and -not $AllowBusy) {
    throw "The computer is busy ($([int]$load.Average) % CPU). Close other programs, or pass -AllowBusy."
}

$work = Join-Path ([IO.Path]::GetTempPath()) "winanalyzer-compare-$PID"
New-Item -ItemType Directory $work | Out-Null
try {
    # The CSV path is a placeholder that is replaced for every run.
    $tools = [ordered]@{ WinAnalyzer = @($ours, @("`"$Path`"")) }
    if ($WinDirStat) {
        # A WinDirStat.ini beside the program keeps it away from the user's own settings.
        $copy = Join-Path $work 'WinDirStat.exe'
        Copy-Item $WinDirStat $copy
        New-Item -ItemType File (Join-Path $work 'WinDirStat.ini') | Out-Null
        $version = (Get-Item $copy).VersionInfo
        $flag = if ([version]"$($version.FileMajorPart).$($version.FileMinorPart)" -lt [version]'2.9') { '/savetocsv' } else { '/SaveTo' }
        $tools.WinDirStat = @($copy, @($flag, '"{csv}"', "`"$Path`""))
    }
    if ($WizTree) {
        $tools.WizTree = @($WizTree, @("`"$Path`"", '/export="{csv}"', "/admin=$([int]$elevated)"))
    }

    $names = @($tools.Keys)
    $results = foreach ($round in 0..$Rounds) {
        foreach ($i in 0..($names.Count - 1)) {
            # Rotate the order so that no program always profits from the others' cache.
            $name = $names[($i + $round) % $names.Count]
            $exe, $arguments = $tools[$name]
            $csv = Join-Path $work "$name.csv"
            Remove-Item $csv -ErrorAction Ignore
            $arguments = $arguments | ForEach-Object { $_.Replace('{csv}', $csv) }

            $watch = [Diagnostics.Stopwatch]::StartNew()
            $process = Start-Process $exe $arguments -PassThru -WindowStyle Hidden
            $finished = $process.WaitForExit($TimeoutSeconds * 1000)
            $watch.Stop()
            if (-not $finished) { $process.Kill() }
            $ok = $finished -and ($name -eq 'WinAnalyzer' -or (Test-Path $csv))
            # Round 0 only fills the cache.
            [pscustomobject]@{ Round = $round; Tool = $name; Seconds = $watch.Elapsed.TotalSeconds; Ok = $ok }
        }
    }

    $results | Where-Object { -not $_.Ok } | ForEach-Object { Write-Warning "$($_.Tool), round $($_.Round): no result" }
    $results | Where-Object { $_.Round -gt 0 -and $_.Ok } | Group-Object Tool | ForEach-Object {
        $group = $_
        $sorted = @($_.Group.Seconds | Sort-Object)
        [pscustomobject]@{
            Tool   = $_.Name
            Median = [math]::Round($sorted[[math]::Floor($sorted.Count / 2)], 2)
            Min    = [math]::Round($sorted[0], 2)
            Max    = [math]::Round($sorted[-1], 2)
            Warmup = [math]::Round(($results | Where-Object { $_.Tool -eq $group.Name -and $_.Round -eq 0 }).Seconds, 2)
        }
    } | Sort-Object Median | Format-Table
}
finally {
    # The CSV files contain file names, so they must not stay behind.
    Remove-Item -Recurse -Force $work -ErrorAction Continue
}

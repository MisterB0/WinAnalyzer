<#
Compares WinAnalyzer with WinDirStat and WizTree on the same folder or drive.

Total is the time from starting each program until it exits. WinDirStat and WizTree can only
run unattended by exporting a CSV file, which WinAnalyzer does not do. Scan is therefore the
fairer number: for them it ends when the CSV file appears, right after scanning. All programs run with the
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
            # A new name each time: Windows gives a recreated file its old creation time back.
            $csv = Join-Path $work "$name-$round.csv"
            $arguments = $arguments | ForEach-Object { $_.Replace('{csv}', $csv) }

            $watch = [Diagnostics.Stopwatch]::StartNew()
            $process = Start-Process $exe $arguments -PassThru -WindowStyle Hidden
            $finished = $process.WaitForExit($TimeoutSeconds * 1000)
            $watch.Stop()
            if (-not $finished) { $process.Kill() }
            $total = $watch.Elapsed.TotalSeconds
            $ok = $finished -and ($name -eq 'WinAnalyzer' -or (Test-Path $csv))
            $scan = if ($name -ne 'WinAnalyzer' -and $ok) { ((Get-Item $csv).CreationTime - $process.StartTime).TotalSeconds } else { $total }
            Remove-Item $csv -ErrorAction Ignore
            # Round 0 only fills the cache.
            [pscustomobject]@{ Round = $round; Tool = $name; Scan = $scan; Total = $total; Ok = $ok }
        }
    }

    $results | Where-Object { -not $_.Ok } | ForEach-Object { Write-Warning "$($_.Tool), round $($_.Round): no result" }
    $results | Where-Object { $_.Round -gt 0 -and $_.Ok } | Group-Object Tool | ForEach-Object {
        $scans = @($_.Group.Scan | Sort-Object)
        $totals = @($_.Group.Total | Sort-Object)
        $middle = [math]::Floor($scans.Count / 2)
        $first = $results | Where-Object Round -EQ 0 | Where-Object Tool -EQ $_.Name
        [pscustomobject]@{
            Tool        = $_.Name
            ScanMedian  = [math]::Round($scans[$middle], 2)
            ScanMin     = [math]::Round($scans[0], 2)
            ScanMax     = [math]::Round($scans[-1], 2)
            TotalMedian = [math]::Round($totals[$middle], 2)
            FirstScan   = [math]::Round($first.Scan, 2)
        }
    } | Sort-Object ScanMedian | Format-Table
}
finally {
    # The CSV files contain file names, so they must not stay behind.
    Remove-Item -Recurse -Force $work -ErrorAction Continue
}

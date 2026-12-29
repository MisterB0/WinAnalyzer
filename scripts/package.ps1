<#
Builds the programs and packs them for a release: dist\winanalyzer-<version>-windows-x64.zip
#>
#Requires -Version 7.4
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $target = 'x86_64-pc-windows-msvc'
    $metadata = cargo metadata --format-version 1 --locked --filter-platform $target | ConvertFrom-Json
    $app = $metadata.packages | Where-Object name -EQ 'winanalyzer-app'
    $name = "winanalyzer-$($app.version)-windows-x64"
    $folder = "dist\$name"
    cargo build --release --locked

    if (Test-Path $folder) { Remove-Item -Recurse $folder }
    New-Item -ItemType Directory $folder | Out-Null
    $built = Join-Path $metadata.target_directory 'release'
    Copy-Item "$built\winanalyzer-app.exe", "$built\winanalyzer.exe",
        LICENSE-MIT, LICENSE-APACHE, CHANGELOG.md $folder

    # The licenses of the libraries ask for their text to be passed on with the programs.
    $note = 'Libraries listed without a text are used under the Apache License 2.0 (see LICENSE-APACHE) or need none.'
    $texts = foreach ($package in $metadata.packages | Where-Object source | Sort-Object name, version) {
        $root = Split-Path $package.manifest_path
        "=" * 80
        "$($package.name) $($package.version) ($($package.license))"
        $package.repository
        ''
        Get-ChildItem $root -Recurse -File |
            Where-Object {
                ($_.Name -match '^(LICEN[SC]E|COPYING|NOTICE|OFL|UFL)' -and $_.Extension -in '', '.txt', '.md', '.mit') -or
                # Fonts are part of the program and carry their license in a text file beside them.
                ($_.FullName -match '\\fonts\\' -and $_.Extension -eq '.txt')
            } |
            ForEach-Object { $_.Name; ''; Get-Content -Raw $_.FullName; '' }
    }
    foreach ($font in 'Bitstream Vera', 'SIL Open Font License', 'UBUNTU FONT LICENCE') {
        if (-not ($texts -match $font)) { throw "The license text for '$font' is missing." }
    }
    @($note, '') + $texts | Set-Content "$folder\THIRD-PARTY-LICENSES.txt"

    $zip = "dist\$name.zip"
    Compress-Archive -Force $folder $zip
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    # Unix line ending, because sha256sum takes a carriage return for a part of the name.
    "$hash  $name.zip`n" | Set-Content -NoNewline "$zip.sha256"
    "$zip, $([math]::Round((Get-Item $zip).Length / 1MB, 1)) MB, $hash"
}
finally { Pop-Location }

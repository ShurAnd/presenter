<#
.SYNOPSIS
    Собирает файлы Rust-проекта в один текстовый файл для анализа.

.EXAMPLE
    .\collect_rust_project.ps1
    .\collect_rust_project.ps1 -ProjectDir "C:\dev\my_project" -Output "dump.txt"
#>
param(
    [string]$ProjectDir = ".",
    [string]$Output = "rust_project_dump.txt"
)

$ExcludeDirs = @('target', 'node_modules', '.git', '.idea', '.vscode', 'dist', 'out')
$IncludePatterns = @('*.rs', '*.toml', '*.md', 'build.rs')

$root = (Resolve-Path $ProjectDir).Path

# Рекурсивно находим файлы, исключая ненужные директории
$files = Get-ChildItem -Path $root -Recurse -File | Where-Object {
    $rel = $_.FullName.Substring($root.Length).TrimStart('\', '/')
    $inExcluded = $false
    foreach ($d in $ExcludeDirs) {
        if ($rel -like "$d\*" -or $rel -like "*/$d/*") { $inExcluded = $true; break }
    }
    if ($inExcluded) { return $false }
    foreach ($p in $IncludePatterns) {
        if ($_.Name -like $p) { return $true }
    }
    return $false
} | Sort-Object FullName

# Пишем дамп
$stream = [System.IO.StreamWriter]::new((Resolve-Path .).Path + "\" + $Output, $false, [System.Text.Encoding]::UTF8)
$stream.WriteLine("# Rust project dump")
$stream.WriteLine("# Generated: $(Get-Date -Format o)")
$stream.WriteLine("# Root: $root")
$stream.WriteLine()

foreach ($f in $files) {
    $rel = $f.FullName.Substring($root.Length).TrimStart('\', '/')
    $stream.WriteLine("================================================================")
    $stream.WriteLine("FILE: $rel")
    $stream.WriteLine("================================================================")
    $stream.WriteLine([System.IO.File]::ReadAllText($f.FullName))
    $stream.WriteLine()
}
$stream.Close()

$size = (Get-Item $Output).Length
$kb = [math]::Round($size / 1KB, 1)
Write-Host "Готово: $Output ($(($files | Measure-Object).Count) файлов, $kb KB)"
